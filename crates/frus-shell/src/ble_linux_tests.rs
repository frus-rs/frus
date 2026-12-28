// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Bluetooth on Linux against a BlueZ made for the tests, on a bus of their own: no radio, and
//! nothing of the machine's own Bluetooth is touched. The tests that need the bus's program
//! (`dbus-daemon`) are ignored where it may be missing, and run by CI on Linux:
//! `cargo test -p frus-shell --features ble --lib -- --ignored bluez`.

use std::io::BufRead;
use std::process::{Child, Command, Stdio};

use zbus::message::Header;
use zbus::{interface, ObjectPath, OwnedObjectPath};

use super::*;
use crate::ble;

/// The bus of the test that runs; they take turns.
pub(super) static BUS_ADDRESS: Mutex<Option<String>> = Mutex::new(None);
static TURN: Mutex<()> = Mutex::new(());

const HCI: &str = "/org/bluez/hci0";
const STRAP: &str = "AA:BB:CC:DD:EE:01";
const HEART: Uuid = Uuid::from_u16(0x180D);
const RATE: Uuid = Uuid::from_u16(0x2A37);
const PLACE: Uuid = Uuid::from_u16(0x2A38);
const CONTROL: Uuid = Uuid::from_u16(0x2A39);

/// What the clients asked BlueZ, and who asked.
type Log = Arc<Mutex<Vec<(String, String)>>>;

fn note(log: &Log, what: impl Into<String>, header: &Header<'_>) {
    let who = header.sender().map(|s| s.to_string()).unwrap_or_default();
    lock(log).push((what.into(), who));
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum Refused {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    InProgress(String),
    NotReady(String),
}

struct Adapter {
    log: Log,
    powered: bool,
    /// Who scans: BlueZ refuses the same client twice.
    scanning: Vec<String>,
}

#[interface(name = "org.bluez.Adapter1")]
impl Adapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        self.powered
    }

    fn set_discovery_filter(
        &self,
        filter: HashMap<String, OwnedVariant>,
        #[zbus(header)] header: Header<'_>,
    ) {
        let transport: Option<String> = get(&filter, "Transport");
        note(&self.log, format!("filter {}", transport.unwrap()), &header);
    }

    fn start_discovery(&mut self, #[zbus(header)] header: Header<'_>) -> Result<(), Refused> {
        if !self.powered {
            return Err(Refused::NotReady("Resource Not Ready".into()));
        }
        let who = header.sender().unwrap().to_string();
        if self.scanning.contains(&who) {
            return Err(Refused::InProgress("Operation already in progress".into()));
        }
        self.scanning.push(who);
        note(&self.log, "scan", &header);
        Ok(())
    }

    fn stop_discovery(&mut self, #[zbus(header)] header: Header<'_>) {
        let who = header.sender().unwrap().to_string();
        self.scanning.retain(|w| *w != who);
        note(&self.log, "stop scan", &header);
    }
}

#[derive(Default)]
struct Link {
    connected: bool,
    resolved: bool,
}

struct Device {
    log: Log,
    address: String,
    path: String,
    link: Arc<Mutex<Link>>,
    /// Out of reach: a connection fails.
    gone: bool,
}

#[interface(name = "org.bluez.Device1")]
impl Device {
    #[zbus(property)]
    fn address(&self) -> String {
        self.address.clone()
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        lock(&self.link).connected
    }

    #[zbus(property)]
    fn services_resolved(&self) -> bool {
        lock(&self.link).resolved
    }

    async fn connect(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bluez: &zbus::Connection,
    ) -> Result<(), Refused> {
        note(&self.log, "connect", &header);
        if self.gone {
            return Err(Refused::Failed("le-connection-abort-by-local".into()));
        }
        if std::mem::replace(&mut lock(&self.link).connected, true) {
            return Ok(());
        }
        changed(bluez, &self.path, DEVICE, [("Connected", true.into())]).await;
        // The services come after the answer, as they do.
        let (bluez, path) = (bluez.clone(), self.path.clone());
        let link = self.link.clone();
        std::thread::spawn(move || {
            async_io::block_on(async {
                async_io::Timer::after(Duration::from_millis(100)).await;
                lock(&link).resolved = true;
                changed(&bluez, &path, DEVICE, [("ServicesResolved", true.into())]).await;
            });
        });
        Ok(())
    }

    async fn disconnect(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bluez: &zbus::Connection,
    ) {
        note(&self.log, "disconnect", &header);
        // The answer comes with the link closed; meanwhile the device answers the others.
        async_io::Timer::after(Duration::from_millis(300)).await;
        *lock(&self.link) = Link::default();
        changed(bluez, &self.path, DEVICE, [("Connected", false.into())]).await;
    }
}

struct Gatt {
    uuid: Uuid,
}

#[interface(name = "org.bluez.GattService1")]
impl Gatt {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        self.uuid.to_string()
    }
}

struct Value {
    log: Log,
    uuid: Uuid,
    path: String,
    flags: Vec<String>,
    value: Vec<u8>,
    following: Vec<String>,
}

#[interface(name = "org.bluez.GattCharacteristic1")]
impl Value {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        self.uuid.to_string()
    }

    #[zbus(property)]
    fn flags(&self) -> Vec<String> {
        self.flags.clone()
    }

    fn read_value(&self, _options: HashMap<String, OwnedVariant>) -> Result<Vec<u8>, Refused> {
        if self.value.is_empty() {
            return Err(Refused::Failed(
                "Operation failed with ATT error: 0x05".into(),
            ));
        }
        Ok(self.value.clone())
    }

    fn write_value(
        &mut self,
        value: Vec<u8>,
        options: HashMap<String, OwnedVariant>,
        #[zbus(header)] header: Header<'_>,
    ) {
        let kind: String = get(&options, "type").unwrap();
        note(&self.log, format!("write {kind} {value:?}"), &header);
        self.value = value;
    }

    async fn start_notify(
        &mut self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bluez: &zbus::Connection,
    ) -> Result<(), Refused> {
        let who = header.sender().unwrap().to_string();
        if self.following.contains(&who) {
            return Err(Refused::InProgress("Operation already in progress".into()));
        }
        self.following.push(who);
        note(&self.log, "follow", &header);
        // More signals before the answer than a client keeps waiting.
        let device = self.path.split("/service").next().unwrap();
        for _ in 0..200 {
            changed(bluez, device, DEVICE, [("RSSI", (-50i16).into())]).await;
        }
        // And a value: it must not be missed.
        changed(
            bluez,
            &self.path,
            CHARACTERISTIC,
            [("Value", vec![0u8, 60].into())],
        )
        .await;
        Ok(())
    }

    fn stop_notify(&mut self, #[zbus(header)] header: Header<'_>) {
        let who = header.sender().unwrap().to_string();
        self.following.retain(|w| *w != who);
        note(&self.log, "unfollow", &header);
    }
}

struct Battery;

#[interface(name = "org.bluez.Battery1")]
impl Battery {
    #[zbus(property)]
    fn percentage(&self) -> u8 {
        87
    }
}

/// Says that properties changed.
async fn changed<const N: usize>(
    bluez: &zbus::Connection,
    path: &str,
    interface: &str,
    props: [(&str, Variant<'_>); N],
) {
    let body = (interface, HashMap::from(props), Vec::<&str>::new());
    bluez
        .emit_signal(None::<&str>, path, PROPERTIES, "PropertiesChanged", &body)
        .await
        .unwrap();
}

/// A bus with BlueZ on it.
struct World {
    daemon: Child,
    bluez: Option<zbus::Connection>,
    log: Log,
    _turn: MutexGuard<'static, ()>,
}

impl Drop for World {
    fn drop(&mut self) {
        // What a test let go of ends on its own threads.
        self.wait("nothing held", |_| {
            lock(&HELD).as_ref().is_none_or(HashMap::is_empty)
        });
        *lock(&BUS_ADDRESS) = None;
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

impl World {
    fn new(powered: bool) -> World {
        let mut world = World::empty();
        let log = world.log.clone();
        world.bluez = Some(async_io::block_on(async {
            let adapter = Adapter {
                log,
                powered,
                scanning: Vec::new(),
            };
            bus()
                .serve_at("/", zbus::fdo::ObjectManager)
                .serve_at(HCI, adapter)
                .name(BLUEZ)
                .build()
                .await
                .unwrap()
        }));
        world
    }

    /// A bus with nobody on it.
    fn empty() -> World {
        let turn = lock(&TURN);
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is needed (package dbus)");
        let mut address = String::new();
        std::io::BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        *lock(&BUS_ADDRESS) = Some(address.trim().to_string());
        World {
            daemon,
            bluez: None,
            log: Log::default(),
            _turn: turn,
        }
    }

    fn bluez(&self) -> &zbus::Connection {
        self.bluez.as_ref().unwrap()
    }

    async fn device(&self, address: &str, connected: bool, gone: bool) -> String {
        let path = format!("{HCI}/dev_{}", address.replace(':', "_"));
        let device = Device {
            log: self.log.clone(),
            address: address.into(),
            path: path.clone(),
            link: Arc::new(Mutex::new(Link {
                connected,
                resolved: connected,
            })),
            gone,
        };
        let server = self.bluez().object_server();
        server.at(path.as_str(), device).await.unwrap();
        path
    }

    /// The strap, with its heart-rate service.
    async fn strap(&self, connected: bool) -> String {
        let path = self.device(STRAP, connected, false).await;
        let service = format!("{path}/service000a");
        let server = self.bluez().object_server();
        server
            .at(service.as_str(), Gatt { uuid: HEART })
            .await
            .unwrap();
        for (at, uuid, flags, value) in [
            ("char000b", RATE, &["notify"][..], vec![]),
            ("char000e", PLACE, &["read", "authorize"], vec![1]),
            ("char0010", CONTROL, &["write", "read"], vec![]),
        ] {
            let path = format!("{service}/{at}");
            let value = Value {
                log: self.log.clone(),
                uuid,
                path: path.clone(),
                flags: flags.iter().map(|f| f.to_string()).collect(),
                value,
                following: Vec::new(),
            };
            server.at(path.as_str(), value).await.unwrap();
        }
        path
    }

    async fn rate(&self, strap: &str, value: Vec<u8>) {
        let path = format!("{strap}/service000a/char000b");
        changed(
            self.bluez(),
            &path,
            CHARACTERISTIC,
            [("Value", value.into())],
        )
        .await;
    }

    /// The strap goes out of reach.
    async fn lose(&self, strap: &str) {
        let device = self
            .bluez()
            .object_server()
            .interface::<_, Device>(strap)
            .await
            .unwrap();
        *lock(&device.get().await.link) = Link::default();
        changed(self.bluez(), strap, DEVICE, [("Connected", false.into())]).await;
    }

    fn asked(&self, what: &str) -> usize {
        lock(&self.log).iter().filter(|(w, _)| w == what).count()
    }

    fn wait(&self, why: &str, done: impl Fn(&World) -> bool) {
        for _ in 0..200 {
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if !std::thread::panicking() {
            panic!("never came: {why}; asked: {:?}", lock(&self.log));
        }
    }

    /// Whether the client that asked `what` is still on the bus.
    fn client_there(&self, what: &str) -> bool {
        let log = lock(&self.log);
        let (_, who) = log.iter().find(|(w, _)| w == what).unwrap();
        async_io::block_on(async {
            self.bluez()
                .call_method(Some(BUS), "/", Some(BUS), "NameHasOwner", who)
                .await
                .unwrap()
                .body()
                .deserialize()
                .unwrap()
        })
    }
}

/// Runs a test, which fails rather than waits for ever.
fn run<T>(test: impl Future<Output = T>) -> T {
    async_io::block_on(within(Duration::from_secs(20), test)).expect("the test never ended")
}

fn id(address: &str) -> DeviceId {
    DeviceId::from_string(address)
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_scan_hears_devices_and_stops() {
    let world = World::new(true);
    assert_eq!(ble::availability(), Availability::Enabled);
    run(async {
        let mut scan = ble::scan(ScanFilter::new().service(HEART));
        let next = async { scan.next().await };
        let speak = async {
            world.wait("a scan", |w| w.asked("scan") == 1);
            let device = format!("{HCI}/dev_X");
            let path = OwnedObjectPath::try_from(device.as_str()).unwrap();
            let props = |address: &str, uuid: Uuid| {
                HashMap::from([
                    ("Address", Variant::from(address.to_string())),
                    ("Name", Variant::from("Polar H10")),
                    ("RSSI", Variant::from(-60i16)),
                    ("TxPower", Variant::from(4i16)),
                    ("UUIDs", Variant::from(vec![uuid.to_string()])),
                    (
                        "ManufacturerData",
                        Variant::from(HashMap::from([
                            (0x006Bu16, Variant::from(vec![1u8, 2])),
                            (0x004Cu16, Variant::from(vec![3u8])),
                        ])),
                    ),
                    (
                        "ServiceData",
                        Variant::from(HashMap::from([(
                            HEART.to_string(),
                            Variant::from(vec![9u8]),
                        )])),
                    ),
                ])
            };
            // One the filter leaves out, then the strap.
            let other = ObjectPath::try_from(format!("{HCI}/dev_Y")).unwrap();
            for (path, address, uuid) in [
                (&other, "AA:BB:CC:DD:EE:02", BATTERY_SERVICE),
                (&*path, STRAP, HEART),
            ] {
                let body = (path, HashMap::from([(DEVICE, props(address, uuid))]));
                world
                    .bluez()
                    .emit_signal(None::<&str>, "/", OBJECTS, "InterfacesAdded", &body)
                    .await
                    .unwrap();
            }
            device
        };
        let (heard, device) = futures_lite::future::zip(next, speak).await;
        let heard = heard.unwrap();
        assert_eq!(heard.device, id(STRAP));
        assert_eq!(heard.name.as_deref(), Some("Polar H10"));
        assert_eq!((heard.rssi, heard.tx_power), (Some(-60), Some(4)));
        assert_eq!(heard.services, [HEART]);
        assert_eq!(
            heard.manufacturer_data,
            [(0x004C, vec![3]), (0x006B, vec![1, 2])]
        );
        assert_eq!(heard.service_data, [(HEART, vec![9])]);
        assert_eq!(world.asked("filter le"), 1);

        // It advertises again: what did not change is kept.
        let bluez = world.bluez();
        changed(bluez, &device, DEVICE, [("Paired", true.into())]).await;
        changed(bluez, &device, DEVICE, [("RSSI", (-48i16).into())]).await;
        let again = scan.next().await.unwrap();
        assert_eq!(again.rssi, Some(-48));
        assert_eq!(again.name.as_deref(), Some("Polar H10"));

        assert!(world.client_there("scan"));
        drop(scan);
        world.wait("the scan's end", |w| !w.client_there("scan"));
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_scan_ends_with_the_radio() {
    let world = World::new(true);
    run(async {
        let mut scan = ble::scan(ScanFilter::new());
        let off = async {
            world.wait("a scan", |w| w.asked("scan") == 1);
            changed(world.bluez(), HCI, ADAPTER, [("Powered", false.into())]).await;
        };
        let (ended, ()) = futures_lite::future::zip(scan.next(), off).await;
        assert_eq!(ended, Err(BleError::Disabled));
        assert_eq!(scan.next().await, Err(BleError::Disabled));
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_off_or_missing() {
    let off = World::new(false);
    assert_eq!(ble::availability(), Availability::Disabled);
    run(async {
        let heard = ble::scan(ScanFilter::new()).next().await;
        assert_eq!(heard, Err(BleError::Disabled));
        let refused = ble::connect(&id(STRAP)).await.unwrap_err();
        assert_eq!(refused, BleError::Disabled);
    });
    drop(off);

    let _nobody = World::empty();
    if radio() {
        return; // The machine's own service could be started.
    }
    assert_eq!(ble::availability(), Availability::Unsupported);
    run(async {
        let heard = ble::scan(ScanFilter::new()).next().await;
        assert_eq!(heard, Err(BleError::Unsupported));
        let refused = ble::connect(&id(STRAP)).await.unwrap_err();
        assert_eq!(refused, BleError::Unsupported);
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_service_stopping_ends_a_scan() {
    let mut world = World::new(true);
    run(async {
        let mut scan = ble::scan(ScanFilter::new());
        let stop = async {
            world.wait("a scan", |w| w.asked("scan") == 1);
            world.bluez.take().unwrap().close().await.unwrap();
        };
        let (ended, ()) = futures_lite::future::zip(scan.next(), stop).await;
        assert!(matches!(ended, Err(BleError::Failed(_))), "{ended:?}");
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_connects_reads_writes_and_follows() {
    let world = World::new(true);
    run(async {
        let strap = world.strap(false).await;
        // The case of a kept address does not matter.
        let peripheral = ble::connect(&id(&STRAP.to_lowercase())).await.unwrap();
        let services = peripheral.services().await.unwrap();
        assert_eq!(services.len(), 1);
        assert_eq!(services[0].uuid, HEART);
        let uuids: Vec<Uuid> = services[0].characteristics.iter().map(|c| c.uuid).collect();
        assert_eq!(uuids, [RATE, PLACE, CONTROL]);
        assert!(services[0].characteristics[0].properties.notify);
        assert!(!services[0].characteristics[0].properties.read);

        assert_eq!(peripheral.read(HEART, PLACE).await.unwrap(), [1]);
        // Not paired.
        assert_eq!(
            peripheral.read(HEART, CONTROL).await,
            Err(BleError::PermissionDenied)
        );
        peripheral
            .write(HEART, CONTROL, &[7, 8], true)
            .await
            .unwrap();
        assert_eq!(world.asked("write request [7, 8]"), 1);
        assert_eq!(peripheral.read(HEART, CONTROL).await.unwrap(), [7, 8]);

        assert_eq!(
            peripheral.read(HEART, RATE).await,
            Err(BleError::NotPermitted)
        );
        assert_eq!(
            peripheral.write(HEART, CONTROL, &[1], false).await,
            Err(BleError::NotPermitted)
        );
        assert_eq!(
            peripheral.subscribe(HEART, PLACE).await.unwrap_err(),
            BleError::NotPermitted
        );
        assert_eq!(
            peripheral.read(BATTERY_SERVICE, BATTERY_LEVEL).await,
            Err(BleError::NoService(BATTERY_SERVICE))
        );
        assert_eq!(
            peripheral.read(HEART, BATTERY_LEVEL).await,
            Err(BleError::NoCharacteristic(BATTERY_LEVEL))
        );

        // Two followers of the same values.
        let mut one = peripheral.subscribe(HEART, RATE).await.unwrap();
        assert_eq!(one.next().await.unwrap(), [0, 60]);
        let mut two = peripheral.subscribe(HEART, RATE).await.unwrap();
        assert_eq!(two.next().await.unwrap(), [0, 60]);
        assert_eq!(one.next().await.unwrap(), [0, 60]);
        // The same value twice is two values.
        for value in [61, 61, 62] {
            world.rate(&strap, vec![0, value]).await;
        }
        for value in [61, 61, 62] {
            assert_eq!(one.next().await.unwrap(), [0, value]);
            assert_eq!(two.next().await.unwrap(), [0, value]);
        }
        drop(one);
        world.wait("the first follower's end", |w| w.asked("unfollow") == 1);
        world.rate(&strap, vec![0, 63]).await;
        assert_eq!(two.next().await.unwrap(), [0, 63]);
        assert_eq!(world.asked("disconnect"), 0);
        drop((two, peripheral));
        world.wait("the end", |w| {
            w.asked("unfollow") == 2 && w.asked("disconnect") == 1
        });
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_a_lost_device_ends_its_notifications() {
    let world = World::new(true);
    run(async {
        let strap = world.strap(false).await;
        let peripheral = ble::connect(&id(STRAP)).await.unwrap();
        let mut rates = peripheral.subscribe(HEART, RATE).await.unwrap();
        world.rate(&strap, vec![0, 70]).await;
        world.lose(&strap).await;
        // What came before the loss is still given.
        assert_eq!(rates.next().await.unwrap(), [0, 60]);
        assert_eq!(rates.next().await.unwrap(), [0, 70]);
        assert_eq!(rates.next().await, Err(BleError::Disconnected));
        assert_eq!(rates.next().await, Err(BleError::Disconnected));
        assert_eq!(peripheral.services().await, Err(BleError::Disconnected));
        assert_eq!(
            peripheral.subscribe(HEART, RATE).await.unwrap_err(),
            BleError::Disconnected
        );
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_connection_is_shared_and_closed_once() {
    let world = World::new(true);
    run(async {
        world.strap(false).await;
        let one = ble::connect(&id(STRAP)).await.unwrap();
        let two = ble::connect(&id(STRAP)).await.unwrap();
        drop(one);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(world.asked("disconnect"), 0);
        assert_eq!(two.read(HEART, PLACE).await.unwrap(), [1]);
        drop(two);
        // Connecting again while it closes waits, and is not closed by it.
        let again = ble::connect(&id(STRAP)).await.unwrap();
        assert_eq!(world.asked("disconnect"), 1);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(again.services().await.unwrap().len(), 1);
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_leaves_a_device_the_desktop_connected() {
    let world = World::new(true);
    run(async {
        world.strap(true).await;
        let peripheral = ble::connect(&id(STRAP)).await.unwrap();
        assert_eq!(peripheral.read(HEART, PLACE).await.unwrap(), [1]);
        drop(peripheral);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(world.asked("disconnect"), 0);
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_looks_for_a_device_it_forgot() {
    let world = World::new(true);
    run(async {
        let come = async {
            // Without holding the thread: the connection being opened runs on it.
            while world.asked("scan") == 0 {
                async_io::Timer::after(Duration::from_millis(10)).await;
            }
            world.strap(false).await;
        };
        let strap = id(STRAP);
        let (peripheral, ()) = futures_lite::future::zip(ble::connect(&strap), come).await;
        let peripheral = peripheral.unwrap();
        assert_eq!(world.asked("stop scan"), 1);
        assert_eq!(peripheral.read(HEART, PLACE).await.unwrap(), [1]);

        for (address, gone) in [("AA:BB:CC:DD:EE:09", false), ("AA:BB:CC:DD:EE:08", true)] {
            if gone {
                world.device(address, false, true).await;
            }
            let refused = ble::connect(&id(address)).await.unwrap_err();
            assert_eq!(refused, BleError::NotFound, "{address}");
        }
        let refused = ble::connect(&id("a chosen name")).await.unwrap_err();
        assert_eq!(refused, BleError::NotFound);
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_battery_it_keeps_is_given_back() {
    let world = World::new(true);
    run(async {
        let strap = world.strap(false).await;
        let server = world.bluez().object_server();
        server.at(strap.as_str(), Battery).await.unwrap();
        let peripheral = ble::connect(&id(STRAP)).await.unwrap();
        let services = peripheral.services().await.unwrap();
        assert_eq!(services.last().unwrap().uuid, BATTERY_SERVICE);
        let level = peripheral.read(BATTERY_SERVICE, BATTERY_LEVEL).await;
        assert_eq!(level.unwrap(), [87]);
        let mut levels = peripheral
            .subscribe(BATTERY_SERVICE, BATTERY_LEVEL)
            .await
            .unwrap();
        changed(
            world.bluez(),
            &strap,
            BATTERY,
            [("Percentage", 86u8.into())],
        )
        .await;
        assert_eq!(levels.next().await.unwrap(), [86]);
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn bluez_many_signals_do_not_block_the_calls() {
    let world = World::new(true);
    run(async {
        let strap = world.strap(false).await;
        let peripheral = ble::connect(&id(STRAP)).await.unwrap();
        let noise = async {
            for n in 0..2000i32 {
                let rssi = (-(n % 90) as i16).into();
                changed(world.bluez(), &strap, DEVICE, [("RSSI", rssi)]).await;
            }
        };
        let work = async {
            for _ in 0..5 {
                let mut rates = peripheral.subscribe(HEART, RATE).await.unwrap();
                assert_eq!(rates.next().await.unwrap(), [0, 60]);
            }
        };
        futures_lite::future::zip(noise, work).await;
    });
}

#[test]
fn error_replies_say_what_happened() {
    let bluez = |name: &str, text: &str| refusal(&format!("org.bluez.Error.{name}"), text);
    assert_eq!(bluez("NotReady", ""), BleError::Disabled);
    assert_eq!(bluez("NotConnected", ""), BleError::Disconnected);
    assert_eq!(bluez("NotSupported", ""), BleError::NotPermitted);
    assert_eq!(bluez("Failed", "Not connected"), BleError::Disconnected);
    assert_eq!(
        bluez("Failed", "le-connection-abort-by-local"),
        BleError::NotFound
    );
    assert_eq!(
        bluez("Failed", "Operation failed with ATT error: 0x0f"),
        BleError::PermissionDenied
    );
    assert_eq!(
        bluez("Failed", "Operation failed with ATT error: 0x80"),
        BleError::Failed("Operation failed with ATT error: 0x80".into())
    );
    assert_eq!(
        bluez("Failed", ""),
        BleError::Failed("org.bluez.Error.Failed".into())
    );
    let bus = |name: &str| refusal(&format!("org.freedesktop.DBus.Error.{name}"), "");
    assert_eq!(bus("AccessDenied"), BleError::PermissionDenied);
    assert_eq!(bus("ServiceUnknown"), BleError::Unsupported);
    assert_eq!(bus("UnknownObject"), BleError::Disconnected);
}

#[test]
fn addresses_and_paths() {
    assert_eq!(address("aa:bb:cc:dd:ee:0f").unwrap(), "AA:BB:CC:DD:EE:0F");
    for bad in ["", "aa:bb:cc:dd:ee", "aa:bb:cc:dd:ee:0g", "aabbccddee0f"] {
        assert_eq!(address(bad), None, "{bad}");
    }
    assert!(under("/org/bluez/hci0/dev_A", "/org/bluez/hci0"));
    assert!(under("/org/bluez/hci0", "/org/bluez/hci0"));
    assert!(!under("/org/bluez/hci01/dev_A", "/org/bluez/hci0"));
}

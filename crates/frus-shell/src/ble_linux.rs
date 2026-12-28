// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Bluetooth Low Energy on Linux: BlueZ, the system's Bluetooth service, over D-Bus.
//!
//! Four things about BlueZ shape this file:
//!
//! - It counts a scan and a subscription **per D-Bus client**: a client asking twice is
//!   refused, and a client that goes away is forgotten. So each scan and each subscription is
//!   a client of its own, and a program that stops, even badly, leaves nothing running.
//! - A **connection belongs to the whole system**. Two peripherals of one application share
//!   it, and so may the desktop (a mouse, a headset): the last peripheral closes it, and only
//!   if frus opened it.
//! - It may keep the **battery service** to itself, and give the level through an interface of
//!   its own. The service is put back here, or the most common one would be missing.
//! - Asking for it can **start** it, which waits a long time on a machine without Bluetooth.
//!
//! BlueZ also tells the followers of a characteristic what a read answered: a read of a
//! characteristic an application follows comes as a notification too.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::{pin, Pin};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::Poll;
use std::time::Duration;

use futures_core::Stream;
use zbus::fdo::ManagedObjects;
use zbus::message::Type;
use zbus::{DBusError, Message, MessageStream, OwnedVariant, Variant};

use crate::ble::{
    Advertisement, Availability, BleError, Characteristic, DeviceId, Feed, Properties, ScanFilter,
    Service, Uuid,
};

pub(crate) const ONE_DEVICE_PER_SCAN: bool = false;

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const SERVICE: &str = "org.bluez.GattService1";
const CHARACTERISTIC: &str = "org.bluez.GattCharacteristic1";
const BATTERY: &str = "org.bluez.Battery1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const OBJECTS: &str = "org.freedesktop.DBus.ObjectManager";
const BUS: &str = "org.freedesktop.DBus";

const BATTERY_SERVICE: Uuid = Uuid::from_u16(0x180F);
const BATTERY_LEVEL: Uuid = Uuid::from_u16(0x2A19);

/// How long a device BlueZ does not know is looked for before a connection gives up.
const LOOK_FOR: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// How long a connection may take: BlueZ gives up by itself well before.
const CONNECT_FOR: Duration = Duration::from_secs(45);
/// How long the services may take to be discovered, once connected.
const DISCOVER_FOR: Duration = Duration::from_secs(30);

/// An object's properties on one interface.
type Props = HashMap<String, OwnedVariant>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Another client is connecting the same device.
const IN_PROGRESS: &str = "another connection to the device is being opened";

/// What an error reply means, by its name and text.
fn refusal(name: &str, text: &str) -> BleError {
    let failed = || {
        BleError::Failed(if text.is_empty() {
            name.to_string()
        } else {
            text.to_string()
        })
    };
    if let Some(name) = name.strip_prefix("org.bluez.Error.") {
        return match name {
            "NotReady" => BleError::Disabled,
            "NotAuthorized"
            | "AuthenticationFailed"
            | "AuthenticationRejected"
            | "AuthenticationCanceled"
            | "AuthenticationTimeout" => BleError::PermissionDenied,
            "NotConnected" => BleError::Disconnected,
            "DoesNotExist" | "ConnectionAttemptFailed" => BleError::NotFound,
            "NotPermitted" | "NotSupported" => BleError::NotPermitted,
            // Only `connect` meets it, and waits for the other's connection.
            "InProgress" => BleError::Failed(IN_PROGRESS.into()),
            _ => {
                let text = text.to_ascii_lowercase();
                // `Operation failed with ATT error: 0x05`: insufficient authentication,
                // authorization or encryption.
                let att = text
                    .split("att error: 0x")
                    .nth(1)
                    .and_then(|code| u8::from_str_radix(code.get(..2)?, 16).ok());
                if matches!(att, Some(0x05 | 0x08 | 0x0F)) {
                    BleError::PermissionDenied
                } else if text.contains("not connected") || text.contains("abort-by-remote") {
                    BleError::Disconnected
                } else if ["abort-by-local", "timeout", "timed out", "host is down"]
                    .iter()
                    .any(|gone| text.contains(gone))
                {
                    BleError::NotFound
                } else {
                    failed()
                }
            }
        };
    }
    match name.strip_prefix("org.freedesktop.DBus.Error.") {
        Some("AccessDenied" | "AuthFailed") => BleError::PermissionDenied,
        // No Bluetooth service, or none that could be started.
        Some("ServiceUnknown" | "NameHasNoOwner" | "Disconnected" | "NoServer") => {
            BleError::Unsupported
        }
        // The object went: BlueZ forgot the device, or the adapter was unplugged.
        Some("UnknownObject" | "UnknownMethod" | "UnknownInterface") => BleError::Disconnected,
        _ => failed(),
    }
}

fn error(e: zbus::Error) -> BleError {
    match &e {
        zbus::Error::MethodError(name, text, _) => {
            refusal(name.as_str(), text.as_deref().unwrap_or_default())
        }
        zbus::Error::FDO(e) => refusal(e.name().as_str(), e.description().unwrap_or_default()),
        _ => BleError::Failed(e.to_string()),
    }
}

/// `future`, or `None` once `limit` has passed.
async fn within<T>(limit: Duration, future: impl Future<Output = T>) -> Option<T> {
    futures_lite::future::or(async { Some(future.await) }, async {
        async_io::Timer::after(limit).await;
        None
    })
    .await
}

/// The bus BlueZ is on: the system's, or the one the tests started.
fn bus() -> zbus::connection::Builder<'static> {
    #[cfg(test)]
    if let Some(address) = lock(&tests::BUS_ADDRESS).as_deref() {
        return zbus::connection::Builder::address(address);
    }
    zbus::connection::Builder::system()
}

/// A client of BlueZ. An error when there is no Bluetooth here.
async fn open() -> Result<zbus::Connection, BleError> {
    let client = bus().build().await.map_err(|e| {
        log::debug!("bluetooth: no system bus ({e})");
        BleError::Unsupported
    })?;
    let there: bool = client
        .call_method(Some(BUS), "/", Some(BUS), "NameHasOwner", &BLUEZ)
        .await
        .and_then(|reply| reply.body().deserialize())
        .map_err(error)?;
    // Nobody there: a call would start the service. Without a Bluetooth radio it declines to
    // start and the bus waits for it all the same, for half a minute.
    if !there && !radio() {
        return Err(BleError::Unsupported);
    }
    Ok(client)
}

/// Whether the kernel knows a Bluetooth radio.
fn radio() -> bool {
    std::fs::read_dir("/sys/class/bluetooth").is_ok_and(|mut radios| radios.next().is_some())
}

/// Calls BlueZ.
async fn call<B>(
    client: &zbus::Connection,
    path: &str,
    interface: &str,
    method: &str,
    body: &B,
) -> Result<Message, BleError>
where
    B: serde::Serialize + zbus::DynamicType,
{
    client
        .call_method(Some(BLUEZ), path, Some(interface), method, body)
        .await
        .map_err(error)
}

/// Every object BlueZ has: the adapters, the devices, their services.
async fn objects(client: &zbus::Connection) -> Result<ManagedObjects, BleError> {
    call(client, "/", OBJECTS, "GetManagedObjects", &())
        .await?
        .body()
        .deserialize()
        .map_err(error)
}

/// The objects having `interface`, with its properties, in the order of their paths, which is
/// the order of the device's own table for services and characteristics.
fn having<'a>(
    objects: &'a ManagedObjects,
    interface: &str,
) -> Vec<(&'a str, &'a HashMap<String, OwnedVariant>)> {
    let mut found: Vec<_> = objects
        .iter()
        .filter_map(|(path, interfaces)| {
            let (_, props) = interfaces.iter().find(|(i, _)| i.as_str() == interface)?;
            Some((path.as_str(), props))
        })
        .collect();
    found.sort_by_key(|(path, _)| *path);
    found
}

/// A property, when it is there and of that type.
fn get<T: TryFrom<OwnedVariant>>(props: &Props, name: &str) -> Option<T> {
    T::try_from(props.get(name)?.clone()).ok()
}

/// Whether `path` is `parent` or under it.
fn under(path: &str, parent: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The adapter to use: the first one switched on.
fn adapter(objects: &ManagedObjects) -> Result<String, BleError> {
    let adapters = having(objects, ADAPTER);
    if adapters.is_empty() {
        return Err(BleError::Unsupported);
    }
    adapters
        .iter()
        .find(|(_, props)| get(props, "Powered") == Some(true))
        .map(|(path, _)| path.to_string())
        .ok_or(BleError::Disabled)
}

/// What a client hears from BlueZ.
#[derive(Debug)]
enum Event {
    /// An object came, or gained interfaces.
    Added(String, HashMap<String, Props>),
    /// An object lost these interfaces.
    Removed(String, Vec<String>),
    /// An object's properties on an interface changed; those named last have no value now.
    Changed(String, String, Props, Vec<String>),
    /// BlueZ stopped, or started again: what it had is gone.
    Restarted,
}

fn event(message: &Message) -> Option<Event> {
    if message.message_type() != Type::Signal {
        return None;
    }
    let header = message.header();
    let path = header.path()?.as_str().to_string();
    let body = message.body();
    match header.member()?.as_str() {
        "InterfacesAdded" => {
            let (path, interfaces): (zbus::OwnedObjectPath, HashMap<String, Props>) =
                body.deserialize().ok()?;
            Some(Event::Added(path.as_str().to_string(), interfaces))
        }
        "InterfacesRemoved" => {
            let (path, interfaces): (zbus::OwnedObjectPath, Vec<String>) =
                body.deserialize().ok()?;
            Some(Event::Removed(path.as_str().to_string(), interfaces))
        }
        "PropertiesChanged" => {
            let (interface, changed, gone): (String, Props, Vec<String>) =
                body.deserialize().ok()?;
            Some(Event::Changed(path, interface, changed, gone))
        }
        "NameOwnerChanged" => {
            let (name, _, _): (String, String, String) = body.deserialize().ok()?;
            (name == BLUEZ).then_some(Event::Restarted)
        }
        _ => None,
    }
}

/// A client of BlueZ that also hears its signals, in the order they were sent.
struct Listener {
    client: zbus::Connection,
    stream: MessageStream,
    /// Heard while a call was waiting for its answer.
    early: VecDeque<Event>,
}

impl Listener {
    async fn new() -> Result<Listener, BleError> {
        let client = open().await?;
        let mut listener = Listener {
            stream: MessageStream::from(&client),
            client,
            early: VecDeque::new(),
        };
        listener
            .hear(&format!(
                "type='signal',sender='{BUS}',member='NameOwnerChanged',arg0='{BLUEZ}'"
            ))
            .await?;
        listener
            .hear(&format!(
                "type='signal',sender='{BLUEZ}',interface='{OBJECTS}'"
            ))
            .await?;
        Ok(listener)
    }

    /// Asks the bus for the signals `rule` matches.
    async fn hear(&mut self, rule: &str) -> Result<(), BleError> {
        let client = self.client.clone();
        self.during(async {
            client
                .call_method(Some(BUS), "/", Some(BUS), "AddMatch", &rule)
                .await
                .map(drop)
                .map_err(error)
        })
        .await
    }

    /// Asks for the changes of properties at `path` and under it.
    async fn hear_changes(&mut self, path: &str) -> Result<(), BleError> {
        self.hear(&format!(
            "type='signal',sender='{BLUEZ}',interface='{PROPERTIES}',path_namespace='{path}'"
        ))
        .await
    }

    /// Runs `future`, putting aside what is heard meanwhile: the client reads nothing more
    /// once enough signals wait, not even the answer `future` is waiting for.
    async fn during<T>(&mut self, future: impl Future<Output = T>) -> T {
        let mut future = pin!(future);
        std::future::poll_fn(|cx| {
            while let Poll::Ready(Some(message)) = Pin::new(&mut self.stream).poll_next(cx) {
                self.early.extend(message.ok().as_ref().and_then(event));
            }
            future.as_mut().poll(cx)
        })
        .await
    }

    /// The next signal; `None` once the bus is gone.
    async fn next(&mut self) -> Option<Event> {
        loop {
            if let Some(event) = self.early.pop_front() {
                return Some(event);
            }
            let message =
                std::future::poll_fn(|cx| Pin::new(&mut self.stream).poll_next(cx)).await?;
            self.early.extend(message.ok().as_ref().and_then(event));
        }
    }
}

/// Work on a thread of its own, told to stop when this is dropped.
struct Work {
    stop: Arc<Feed<()>>,
}

impl Work {
    /// Runs `work` until it ends or this is dropped, then `after`.
    fn start(
        name: &str,
        work: impl Future<Output = ()> + Send + 'static,
        after: impl Future<Output = ()> + Send + 'static,
    ) -> Result<Work, BleError> {
        let stop = Feed::new();
        let stopped = stop.clone();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                async_io::block_on(async {
                    futures_lite::future::or(
                        async {
                            let _ = stopped.next().await;
                        },
                        work,
                    )
                    .await;
                    after.await;
                });
            })
            .map_err(|e| BleError::Failed(e.to_string()))?;
        Ok(Work { stop })
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.stop.end(BleError::Cancelled);
    }
}

pub(crate) fn availability() -> Availability {
    let asked = async {
        let client = open().await?;
        adapter(&objects(&client).await?)
    };
    // The service may be starting; an interface asking must not wait for it long.
    match async_io::block_on(within(Duration::from_secs(3), asked)) {
        Some(Ok(_)) => Availability::Enabled,
        Some(Err(BleError::Disabled)) => Availability::Disabled,
        _ => Availability::Unsupported,
    }
}

pub(crate) struct Scanning {
    _work: Work,
}

/// What a device said, from its properties.
fn advertisement(props: &Props) -> Option<Advertisement> {
    let address: String = get(props, "Address")?;
    let mut out = Advertisement::new(DeviceId(address));
    out.name = get(props, "Name");
    out.rssi = get(props, "RSSI");
    out.tx_power = get(props, "TxPower");
    out.services = get::<Vec<String>>(props, "UUIDs")
        .unwrap_or_default()
        .iter()
        .filter_map(|uuid| Uuid::parse(uuid))
        .collect();
    out.manufacturer_data = get::<HashMap<u16, OwnedVariant>>(props, "ManufacturerData")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(company, data)| Some((company, Vec::<u8>::try_from(data).ok()?)))
        .collect();
    out.manufacturer_data.sort();
    out.service_data = get::<HashMap<String, OwnedVariant>>(props, "ServiceData")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(uuid, data)| Some((Uuid::parse(&uuid)?, Vec::<u8>::try_from(data).ok()?)))
        .collect();
    out.service_data.sort();
    Some(out)
}

/// The devices of an adapter, as a scan hears them.
struct Heard {
    adapter: String,
    devices: HashMap<String, Props>,
}

impl Heard {
    /// Takes `event` in: the advertisement it makes, or the reason the scan is over.
    fn take(&mut self, event: Event) -> Result<Option<Advertisement>, BleError> {
        match event {
            Event::Restarted => Err(BleError::Failed("the Bluetooth service stopped".into())),
            Event::Added(path, mut interfaces) => {
                let Some(props) = interfaces.remove(DEVICE) else {
                    return Ok(None);
                };
                if !under(&path, &self.adapter) {
                    return Ok(None);
                }
                let said = advertisement(&props);
                self.devices.insert(path, props);
                Ok(said)
            }
            Event::Removed(path, interfaces) => {
                if path == self.adapter && interfaces.iter().any(|i| i == ADAPTER) {
                    // The radio was unplugged.
                    return Err(BleError::Unsupported);
                }
                if interfaces.iter().any(|i| i == DEVICE) {
                    self.devices.remove(&path);
                }
                Ok(None)
            }
            Event::Changed(path, interface, changed, gone) => {
                if interface == ADAPTER && path == self.adapter {
                    return match get(&changed, "Powered") {
                        Some(false) => Err(BleError::Disabled),
                        _ => Ok(None),
                    };
                }
                let Some(props) = self.devices.get_mut(&path).filter(|_| interface == DEVICE)
                else {
                    return Ok(None);
                };
                // What an advertisement changes. The rest is about connections and pairing.
                let advertised = ["RSSI", "ManufacturerData", "ServiceData", "UUIDs", "Name"]
                    .iter()
                    .any(|name| changed.contains_key(*name));
                props.extend(changed);
                for name in &gone {
                    props.remove(name);
                }
                // BlueZ gives a strength to the devices in reach only.
                Ok((advertised && props.contains_key("RSSI"))
                    .then(|| advertisement(props))
                    .flatten())
            }
        }
    }
}

/// Starts hearing the devices around, on `listener`'s behalf, and those heard already.
async fn discover(listener: &mut Listener) -> Result<Heard, BleError> {
    let client = listener.client.clone();
    let known = listener.during(objects(&client)).await?;
    let adapter = adapter(&known)?;
    // Before asking, or the first devices would be missed.
    listener.hear_changes(&adapter).await?;
    let known = listener.during(objects(&client)).await?;
    let devices = having(&known, DEVICE)
        .into_iter()
        .filter(|(path, _)| under(path, &adapter))
        .map(|(path, props)| (path.to_string(), props.clone()))
        .collect();
    let filter = HashMap::from([
        ("Transport", Variant::from("le")),
        // Every advertisement, not only the first of each device.
        ("DuplicateData", Variant::from(true)),
    ]);
    listener
        .during(async {
            call(&client, &adapter, ADAPTER, "SetDiscoveryFilter", &(filter,)).await?;
            call(&client, &adapter, ADAPTER, "StartDiscovery", &()).await
        })
        .await?;
    Ok(Heard { adapter, devices })
}

pub(crate) fn scan(
    _filter: &ScanFilter,
    feed: Arc<Feed<Advertisement>>,
) -> Result<Scanning, BleError> {
    let hear = async move {
        let heard = async {
            let mut listener = Listener::new().await?;
            let mut heard = discover(&mut listener).await?;
            // Another application is scanning: what it hears now was not announced to us.
            for props in heard.devices.values() {
                if props.contains_key("RSSI") {
                    advertisement(props).into_iter().for_each(|a| feed.push(a));
                }
            }
            while let Some(event) = listener.next().await {
                heard.take(event)?.into_iter().for_each(|a| feed.push(a));
            }
            Err::<(), _>(BleError::Failed("the system bus closed".into()))
        };
        if let Err(error) = heard.await {
            feed.end(error);
        }
    };
    // Nothing to say at the end: the client goes, and BlueZ ends its scan.
    Ok(Scanning {
        _work: Work::start("frus-ble-scan", hear, async {})?,
    })
}

/// The connections this application holds, by the device's path.
static HELD: Mutex<Option<HashMap<String, Held>>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Held {
    /// How many peripherals share it.
    peripherals: usize,
    /// Whether frus opened it, and so closes it.
    ours: bool,
    /// Whether it is being closed.
    closing: bool,
}

/// A share of the connection to a device; the last one closes it.
struct Hold {
    client: zbus::Connection,
    device: String,
}

impl Hold {
    /// Takes a share of the connection to `device`, waiting for one being closed.
    async fn new(client: &zbus::Connection, device: &str) -> Result<Hold, BleError> {
        loop {
            let connected = property(client, device, DEVICE, "Connected").await? == Some(true);
            {
                let mut held = lock(&HELD);
                let held = held.get_or_insert_default();
                match held.get_mut(device) {
                    Some(share) if share.closing => {}
                    share => {
                        match share {
                            Some(share) => share.peripherals += 1,
                            None => {
                                held.insert(
                                    device.to_string(),
                                    Held {
                                        peripherals: 1,
                                        ours: !connected,
                                        closing: false,
                                    },
                                );
                            }
                        }
                        return Ok(Hold {
                            client: client.clone(),
                            device: device.to_string(),
                        });
                    }
                }
            }
            async_io::Timer::after(Duration::from_millis(50)).await;
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        {
            let mut held = lock(&HELD);
            let held = held.get_or_insert_default();
            let Some(share) = held.get_mut(&self.device) else {
                return;
            };
            share.peripherals -= 1;
            if share.peripherals > 0 {
                return;
            }
            if !share.ours {
                held.remove(&self.device);
                return;
            }
            share.closing = true;
        }
        let (client, device) = (self.client.clone(), self.device.clone());
        // BlueZ answers once the device is disconnected, a second or two later.
        let close = move || {
            async_io::block_on(within(
                Duration::from_secs(5),
                call(&client, &device, DEVICE, "Disconnect", &()),
            ));
            if let Some(held) = lock(&HELD).as_mut() {
                held.remove(&device);
            }
        };
        let thread = std::thread::Builder::new().name("frus-ble-close".into());
        if let Err(e) = thread.spawn(close) {
            log::warn!("bluetooth: a device was not disconnected ({e})");
            if let Some(held) = lock(&HELD).as_mut() {
                held.remove(&self.device);
            }
        }
    }
}

/// One property of an object, `None` when it has none of that name.
async fn property<T: TryFrom<OwnedVariant>>(
    client: &zbus::Connection,
    path: &str,
    interface: &str,
    name: &str,
) -> Result<Option<T>, BleError> {
    let all: Props = call(client, path, PROPERTIES, "GetAll", &interface)
        .await?
        .body()
        .deserialize()
        .map_err(error)?;
    Ok(get(&all, name))
}

/// `AA:BB:CC:DD:EE:FF`, whatever its case; `None` when it is no address.
fn address(id: &str) -> Option<String> {
    let bytes: Vec<&str> = id.split(':').collect();
    let byte = |b: &&str| b.len() == 2 && b.chars().all(|c| c.is_ascii_hexdigit());
    (bytes.len() == 6 && bytes.iter().all(byte)).then(|| id.to_ascii_uppercase())
}

/// The path of the device with this address, on `adapter`.
fn device(objects: &ManagedObjects, adapter: &str, address: &str) -> Option<String> {
    having(objects, DEVICE)
        .into_iter()
        .find(|(path, props)| {
            under(path, adapter) && get::<String>(props, "Address").as_deref() == Some(address)
        })
        .map(|(path, _)| path.to_string())
}

/// Looks around for a device BlueZ has forgotten, or never met.
async fn look_for(address: &str) -> Result<String, BleError> {
    let mut listener = Listener::new().await?;
    let mut heard = discover(&mut listener).await?;
    let path = |heard: &Heard| {
        heard
            .devices
            .iter()
            .find(|(_, props)| get::<String>(props, "Address").as_deref() == Some(address))
            .map(|(path, _)| path.clone())
    };
    let found = within(LOOK_FOR, async {
        loop {
            if let Some(path) = path(&heard) {
                return Ok(path);
            }
            let event = listener.next().await.ok_or(BleError::Disconnected)?;
            heard.take(event)?;
        }
    })
    .await
    .unwrap_or(Err(BleError::NotFound));
    // Not left to the client's end: a radio that scans connects badly.
    let client = listener.client.clone();
    let _ = listener
        .during(call(&client, &heard.adapter, ADAPTER, "StopDiscovery", &()))
        .await;
    found
}

/// Why a device is lost, if `event` says it is.
fn lost(event: &Event, device: &str) -> bool {
    match event {
        Event::Restarted => true,
        Event::Removed(path, interfaces) => {
            path == device && interfaces.iter().any(|i| i == DEVICE)
        }
        Event::Changed(path, interface, changed, _) => {
            path == device && interface == DEVICE && get(changed, "Connected") == Some(false)
        }
        Event::Added(..) => false,
    }
}

pub(crate) async fn connect(id: &DeviceId) -> Result<Connection, BleError> {
    let client = open().await?;
    let known = objects(&client).await?;
    let adapter = adapter(&known)?;
    let address = address(id.as_str()).ok_or(BleError::NotFound)?;
    let device = match device(&known, &adapter, &address) {
        Some(device) => device,
        None => look_for(&address).await?,
    };
    let unknown = |e| match e {
        // Forgotten between the scan and now.
        BleError::Disconnected => BleError::NotFound,
        e => e,
    };
    let hold = Hold::new(&client, &device).await.map_err(unknown)?;

    let mut listener = Listener::new().await?;
    listener.hear_changes(&device).await?;
    // A device already connected answers at once.
    let asked = listener
        .during(within(
            CONNECT_FOR,
            call(&client, &device, DEVICE, "Connect", &()),
        ))
        .await
        .unwrap_or(Err(BleError::NotFound));
    match asked {
        Ok(_) => {}
        // Someone else is connecting it: its services are waited for all the same.
        Err(BleError::Failed(why)) if why == IN_PROGRESS => {}
        Err(e) => return Err(unknown(e)),
    }
    let resolved = async {
        let known = listener
            .during(property(&client, &device, DEVICE, "ServicesResolved"))
            .await?;
        if known == Some(true) {
            return Ok(());
        }
        while let Some(event) = listener.next().await {
            if lost(&event, &device) {
                return Err(BleError::Disconnected);
            }
            if let Event::Changed(path, interface, changed, _) = event {
                if path == device
                    && interface == DEVICE
                    && get(&changed, "ServicesResolved") == Some(true)
                {
                    return Ok(());
                }
            }
        }
        Err(BleError::Disconnected)
    };
    within(DISCOVER_FOR, resolved).await.unwrap_or_else(|| {
        Err(BleError::Failed(
            "the device's services could not be discovered".into(),
        ))
    })?;
    let connection = Connection {
        table: Mutex::new(Arc::new(Vec::new())),
        hold,
    };
    connection.refresh().await?;
    Ok(connection)
}

/// A characteristic and where BlueZ keeps it.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    uuid: Uuid,
    path: String,
    properties: Properties,
    /// The battery level BlueZ keeps to itself, on the device's own object.
    battery: bool,
}

type Table = Vec<(Uuid, Vec<Entry>)>;

/// The property bits of `GattCharacteristic1.Flags`.
fn properties(flags: &[String]) -> Properties {
    Properties::from_bits(flags.iter().fold(0, |bits, flag| {
        bits | match flag.as_str() {
            "read" => 0x02,
            "write-without-response" => 0x04,
            "write" => 0x08,
            "notify" => 0x10,
            "indicate" => 0x20,
            _ => 0,
        }
    }))
}

/// The services and characteristics of `device`.
fn table(objects: &ManagedObjects, device: &str) -> Table {
    let characteristics = having(objects, CHARACTERISTIC);
    let mut table: Table = having(objects, SERVICE)
        .into_iter()
        .filter(|(path, _)| under(path, device))
        .filter_map(|(service, props)| {
            let uuid = Uuid::parse(&get::<String>(props, "UUID")?)?;
            let entries = characteristics
                .iter()
                .filter(|(path, _)| under(path, service))
                .filter_map(|(path, props)| {
                    Some(Entry {
                        uuid: Uuid::parse(&get::<String>(props, "UUID")?)?,
                        path: path.to_string(),
                        properties: properties(&get::<Vec<String>>(props, "Flags")?),
                        battery: false,
                    })
                })
                .collect();
            Some((uuid, entries))
        })
        .collect();
    let level = having(objects, BATTERY)
        .into_iter()
        .any(|(path, _)| path == device);
    if level && !table.iter().any(|(uuid, _)| *uuid == BATTERY_SERVICE) {
        table.push((
            BATTERY_SERVICE,
            vec![Entry {
                uuid: BATTERY_LEVEL,
                path: device.to_string(),
                properties: Properties::from_bits(0x02 | 0x10),
                battery: true,
            }],
        ));
    }
    table
}

fn find(table: &Table, service: Uuid, characteristic: Uuid) -> Result<Entry, BleError> {
    let mut services = table.iter().filter(|(uuid, _)| *uuid == service).peekable();
    if services.peek().is_none() {
        return Err(BleError::NoService(service));
    }
    // A device may have a service several times (one for each battery, say).
    services
        .flat_map(|(_, entries)| entries)
        .find(|entry| entry.uuid == characteristic)
        .cloned()
        .ok_or(BleError::NoCharacteristic(characteristic))
}

pub(crate) struct Connection {
    table: Mutex<Arc<Table>>,
    hold: Hold,
}

impl Connection {
    /// Reads the device's table again.
    async fn refresh(&self) -> Result<Arc<Table>, BleError> {
        let objects = objects(&self.hold.client).await?;
        let connected = having(&objects, DEVICE)
            .into_iter()
            .any(|(path, props)| path == self.hold.device && get(props, "Connected") == Some(true));
        if !connected {
            return Err(BleError::Disconnected);
        }
        let table = Arc::new(table(&objects, &self.hold.device));
        *lock(&self.table) = table.clone();
        Ok(table)
    }

    async fn find(&self, service: Uuid, characteristic: Uuid) -> Result<Entry, BleError> {
        let table = lock(&self.table).clone();
        match find(&table, service, characteristic) {
            Ok(entry) => Ok(entry),
            // It may have come since.
            Err(_) => find(&*self.refresh().await?, service, characteristic),
        }
    }

    pub(crate) async fn services(&self) -> Result<Vec<Service>, BleError> {
        Ok(self
            .refresh()
            .await?
            .iter()
            .map(|(uuid, entries)| Service {
                uuid: *uuid,
                characteristics: entries
                    .iter()
                    .map(|entry| Characteristic {
                        uuid: entry.uuid,
                        properties: entry.properties,
                    })
                    .collect(),
            })
            .collect())
    }

    pub(crate) async fn read(
        &self,
        service: Uuid,
        characteristic: Uuid,
    ) -> Result<Vec<u8>, BleError> {
        let entry = self.find(service, characteristic).await?;
        let client = &self.hold.client;
        if entry.battery {
            let level: Option<u8> = property(client, &entry.path, BATTERY, "Percentage").await?;
            // BlueZ takes the interface away with the connection.
            return level.map(|l| vec![l]).ok_or(BleError::Disconnected);
        }
        if !entry.properties.read {
            return Err(BleError::NotPermitted);
        }
        let options = HashMap::<&str, Variant>::new();
        call(
            client,
            &entry.path,
            CHARACTERISTIC,
            "ReadValue",
            &(options,),
        )
        .await?
        .body()
        .deserialize()
        .map_err(error)
    }

    pub(crate) async fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        value: &[u8],
        with_response: bool,
    ) -> Result<(), BleError> {
        let entry = self.find(service, characteristic).await?;
        let (allowed, kind) = if with_response {
            (entry.properties.write, "request")
        } else {
            (entry.properties.write_without_response, "command")
        };
        if !allowed {
            return Err(BleError::NotPermitted);
        }
        let options = HashMap::from([("type", Variant::from(kind))]);
        call(
            &self.hold.client,
            &entry.path,
            CHARACTERISTIC,
            "WriteValue",
            &(value, options),
        )
        .await
        .map(drop)
    }

    pub(crate) async fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
        feed: Arc<Feed<Vec<u8>>>,
    ) -> Result<Subscription, BleError> {
        let entry = self.find(service, characteristic).await?;
        if !entry.properties.notify && !entry.properties.indicate {
            return Err(BleError::NotPermitted);
        }
        let device = self.hold.device.clone();
        let mut listener = Listener::new().await?;
        listener.hear_changes(&device).await?;
        let client = listener.client.clone();
        if !entry.battery {
            listener
                .during(call(
                    &client,
                    &entry.path,
                    CHARACTERISTIC,
                    "StartNotify",
                    &(),
                ))
                .await?;
        }
        // The connection lost before the changes were listened to would never be told.
        let connected = listener
            .during(property(&client, &device, DEVICE, "Connected"))
            .await?;
        if connected != Some(true) {
            return Err(BleError::Disconnected);
        }
        let stop = entry.clone();
        let hear = async move {
            while let Some(event) = listener.next().await {
                if lost(&event, &device) {
                    break;
                }
                feed_value(event, &entry, &feed);
            }
            feed.end(BleError::Disconnected);
        };
        let after = async move {
            if !stop.battery {
                let _ = call(&client, &stop.path, CHARACTERISTIC, "StopNotify", &()).await;
            }
        };
        Ok(Subscription {
            _work: Work::start("frus-ble-notify", hear, after)?,
        })
    }
}

/// Gives `feed` the value of `entry` that `event` holds, if it does.
fn feed_value(event: Event, entry: &Entry, feed: &Feed<Vec<u8>>) {
    let Event::Changed(path, interface, changed, _) = event else {
        return;
    };
    if path != entry.path {
        return;
    }
    let value = if entry.battery {
        (interface == BATTERY)
            .then(|| get::<u8>(&changed, "Percentage"))
            .flatten()
            .map(|level| vec![level])
    } else {
        (interface == CHARACTERISTIC)
            .then(|| get::<Vec<u8>>(&changed, "Value"))
            .flatten()
    };
    if let Some(value) = value {
        feed.push(value);
    }
}

pub(crate) struct Subscription {
    _work: Work,
}

#[cfg(test)]
#[path = "ble_linux_tests.rs"]
mod tests;

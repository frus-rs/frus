// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Bluetooth Low Energy** (feature `ble`, milestone 940): finding the devices around, then
//! reading, writing and following their characteristics, as the central of a connection.
//!
//! ```no_run
//! use frus_shell::ble::{self, ScanFilter, Uuid};
//!
//! # async fn f() -> Result<(), ble::BleError> {
//! // A heart-rate strap: the standard service 0x180D, its measurement 0x2A37.
//! let heart_rate = Uuid::from_u16(0x180D);
//! let mut scan = ble::scan(ScanFilter::new().service(heart_rate));
//! let strap = scan.next().await?;
//! drop(scan);
//!
//! let peripheral = ble::connect(&strap.device).await?;
//! let mut beats = peripheral.subscribe(heart_rate, Uuid::from_u16(0x2A37)).await?;
//! while let Ok(value) = beats.next().await {
//!     println!("{} bpm", value.get(1).copied().unwrap_or(0));
//! }
//! # Ok(()) }
//! ```
//!
//! A **scan** reports what devices advertise: their name, signal strength, services, and the
//! data they put in the advertisement (a beacon's, a sensor's reading). It runs from the first
//! [`BleScan::next`] until the scan is dropped. A [`ScanFilter`] keeps the devices offering a
//! service or whose name starts a certain way; frus checks it on every platform, whatever the
//! platform's own filtering does.
//!
//! [`connect`] opens a connection to one device. Its [`Peripheral`] lists the device's
//! **GATT** services and their characteristics, reads and writes a characteristic, and
//! [`subscribes`](Peripheral::subscribe) to one, whose new values then come as notifications
//! until the [`Notifications`] are dropped. Dropping the peripheral closes the connection.
//!
//! UUIDs are [`Uuid`]: the 16-bit numbers of the standard services and characteristics
//! ([`Uuid::from_u16`]) and full 128-bit ones ([`Uuid::parse`]).
//!
//! What each platform does:
//!
//! - **Windows**: the system's Bluetooth stack (`Windows.Devices.Bluetooth`). The radio must
//!   be on: [`availability`] says [`Availability::Disabled`] when it is off.
//! - **The web**: Web Bluetooth (`navigator.bluetooth`), in Chrome and Edge. A page cannot scan
//!   freely: each [`BleScan::next`] opens the browser's chooser, which lists the devices the
//!   filter keeps, and answers the one the person picks; call it from a tap. The services the
//!   page will use must be named in the filter ([`ScanFilter::service`] or
//!   [`ScanFilter::optional_service`]), or the browser refuses them. Advertisement data is not
//!   given.
//! - **Android, iOS, macOS, Linux**: [`BleError::Unsupported`] for now.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

#[cfg(web)]
use crate::ble_web as platform;
#[cfg(windows)]
use crate::ble_windows as platform;
#[cfg(not(any(windows, web)))]
use unsupported as platform;

/// A Bluetooth UUID, naming a service, a characteristic or a descriptor.
///
/// ```
/// use frus_shell::ble::Uuid;
///
/// let battery = Uuid::from_u16(0x180F);
/// assert_eq!(battery.to_string(), "0000180f-0000-1000-8000-00805f9b34fb");
/// assert_eq!(battery.short(), Some(0x180F));
/// assert_eq!(Uuid::parse("180f"), Some(battery));
/// assert_eq!(Uuid::parse("0000180F-0000-1000-8000-00805F9B34FB"), Some(battery));
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Uuid(pub u128);

/// The Bluetooth base UUID, `00000000-0000-1000-8000-00805F9B34FB`: a 16- or 32-bit number
/// stands for this with its first 32 bits replaced.
const BASE: u128 = 0x0000_0000_0000_1000_8000_0080_5F9B_34FB;

impl Uuid {
    /// A standard 16-bit UUID, as the Bluetooth specifications number services and
    /// characteristics: `0x180D` is the heart-rate service.
    pub const fn from_u16(short: u16) -> Uuid {
        Uuid::from_u32(short as u32)
    }

    /// A 32-bit UUID.
    pub const fn from_u32(short: u32) -> Uuid {
        Uuid(BASE | ((short as u128) << 96))
    }

    /// Reads `0000180f-0000-1000-8000-00805f9b34fb`, with or without hyphens or braces, or a
    /// short form of 4 or 8 hexadecimal digits. Case does not matter.
    pub fn parse(text: &str) -> Option<Uuid> {
        let text = text.trim().trim_start_matches('{').trim_end_matches('}');
        let digits: String = text.chars().filter(|c| *c != '-').collect();
        if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        match digits.len() {
            4 | 8 if !text.contains('-') => {
                u32::from_str_radix(&digits, 16).ok().map(Uuid::from_u32)
            }
            32 => {
                // Hyphens, if any, only where they belong.
                if text.contains('-') {
                    let groups: Vec<usize> = text.split('-').map(str::len).collect();
                    if groups != [8, 4, 4, 4, 12] {
                        return None;
                    }
                }
                u128::from_str_radix(&digits, 16).ok().map(Uuid)
            }
            _ => None,
        }
    }

    /// The 16-bit number this stands for, when it is one on the base UUID.
    pub fn short(self) -> Option<u16> {
        let value = self.0 >> 96;
        (self.0 & !(0xFFFF_FFFF_u128 << 96) == BASE && value <= 0xFFFF).then_some(value as u16)
    }

    /// The 128 bits.
    pub const fn as_u128(self) -> u128 {
        self.0
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = self.0;
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            v >> 96,
            (v >> 80) & 0xFFFF,
            (v >> 64) & 0xFFFF,
            (v >> 48) & 0xFFFF,
            v & 0xFFFF_FFFF_FFFF
        )
    }
}

impl fmt::Debug for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.short() {
            Some(short) => write!(f, "Uuid({short:#06x})"),
            None => write!(f, "Uuid({self})"),
        }
    }
}

/// A device, as the platform names it: its address on Windows, the browser's own identifier
/// on the web. Good for [`connect`] and for telling devices apart, not for showing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeviceId(pub(crate) String);

impl DeviceId {
    /// The identifier as text, for keeping it to connect again later.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// An identifier kept from [`DeviceId::as_str`].
    pub fn from_string(id: impl Into<String>) -> DeviceId {
        DeviceId(id.into())
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether the device can use Bluetooth Low Energy now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Availability {
    /// No Bluetooth, or none this platform gives to frus applications.
    Unsupported,
    /// Bluetooth is there and switched off.
    Disabled,
    /// Scans and connections can start.
    Enabled,
}

/// Why a scan, a connection or an operation on it gave nothing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BleError {
    /// No Bluetooth, or none this platform gives to frus applications.
    Unsupported,
    /// Bluetooth is switched off.
    Disabled,
    /// The person, the system or the browser refused.
    PermissionDenied,
    /// The person closed the browser's chooser without picking a device.
    Cancelled,
    /// No device with that identifier is known, or it is out of reach.
    NotFound,
    /// The connection was lost, or closed.
    Disconnected,
    /// The device has no service with this UUID (or, on the web, the filter did not name it).
    NoService(Uuid),
    /// The service has no characteristic with this UUID.
    NoCharacteristic(Uuid),
    /// The characteristic does not allow this: reading one that cannot be read, following one
    /// that neither notifies nor indicates.
    NotPermitted,
    /// The platform failed; the text says why.
    Failed(String),
}

impl fmt::Display for BleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BleError::Unsupported => f.write_str("Bluetooth Low Energy is not available here"),
            BleError::Disabled => f.write_str("Bluetooth is switched off"),
            BleError::PermissionDenied => f.write_str("Bluetooth was refused"),
            BleError::Cancelled => f.write_str("no device was picked"),
            BleError::NotFound => f.write_str("the device is not in reach"),
            BleError::Disconnected => f.write_str("the device is disconnected"),
            BleError::NoService(uuid) => write!(f, "the device has no service {uuid}"),
            BleError::NoCharacteristic(uuid) => {
                write!(f, "the service has no characteristic {uuid}")
            }
            BleError::NotPermitted => f.write_str("the characteristic does not allow this"),
            BleError::Failed(why) => write!(f, "Bluetooth failed: {why}"),
        }
    }
}

impl std::error::Error for BleError {}

/// Which devices a scan keeps: those offering any of the [services](ScanFilter::service), and
/// whose name starts with the [prefix](ScanFilter::name_prefix). An empty filter keeps them
/// all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanFilter {
    /// A device is kept when it advertises any of these services; none keeps every device.
    pub services: Vec<Uuid>,
    /// A device is kept when its advertised name starts with this.
    pub name_prefix: Option<String>,
    /// Services the application will use without filtering on them. Only the web needs them
    /// named (the browser refuses the others); elsewhere they change nothing.
    pub optional_services: Vec<Uuid>,
}

impl ScanFilter {
    /// A filter that keeps every device.
    pub fn new() -> ScanFilter {
        ScanFilter::default()
    }

    /// Keeps the devices advertising `uuid` (or any other service added so).
    pub fn service(mut self, uuid: Uuid) -> ScanFilter {
        self.services.push(uuid);
        self
    }

    /// Keeps the devices whose name starts with `prefix`.
    pub fn name_prefix(mut self, prefix: impl Into<String>) -> ScanFilter {
        self.name_prefix = Some(prefix.into());
        self
    }

    /// Names a service the application will use, for the web.
    pub fn optional_service(mut self, uuid: Uuid) -> ScanFilter {
        self.optional_services.push(uuid);
        self
    }

    /// Whether `advertisement` passes.
    pub fn keeps(&self, advertisement: &Advertisement) -> bool {
        let service = self.services.is_empty()
            || self
                .services
                .iter()
                .any(|s| advertisement.services.contains(s));
        let name = match &self.name_prefix {
            None => true,
            Some(prefix) => advertisement
                .name
                .as_deref()
                .is_some_and(|name| name.starts_with(prefix.as_str())),
        };
        service && name
    }
}

/// What a device said about itself, heard by a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Advertisement {
    /// The device, for [`connect`].
    pub device: DeviceId,
    /// Its advertised name, if it gave one.
    pub name: Option<String>,
    /// The signal's strength, in dBm (about -30 next to it, -90 at the edge of reach).
    pub rssi: Option<i16>,
    /// The transmission power it advertised, in dBm: with `rssi`, a rough distance.
    pub tx_power: Option<i16>,
    /// The services it advertised.
    pub services: Vec<Uuid>,
    /// Data for a company, by its Bluetooth company identifier (`0x004C` is Apple, `0x0059`
    /// Nordic Semiconductor...): beacons and many sensors put their values there.
    pub manufacturer_data: Vec<(u16, Vec<u8>)>,
    /// Data for a service, by the service's UUID.
    pub service_data: Vec<(Uuid, Vec<u8>)>,
}

impl Advertisement {
    /// An advertisement from `device`, with nothing else said.
    pub fn new(device: DeviceId) -> Advertisement {
        Advertisement {
            device,
            name: None,
            rssi: None,
            tx_power: None,
            services: Vec::new(),
            manufacturer_data: Vec::new(),
            service_data: Vec::new(),
        }
    }
}

/// What a characteristic allows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Properties {
    /// It can be read.
    pub read: bool,
    /// It can be written, the device answering.
    pub write: bool,
    /// It can be written without the device answering.
    pub write_without_response: bool,
    /// Its new values come as notifications.
    pub notify: bool,
    /// Its new values come as indications, which the central acknowledges.
    pub indicate: bool,
}

impl Properties {
    /// From the property bits of the GATT declaration: 0x02 read, 0x04 write without
    /// response, 0x08 write, 0x10 notify, 0x20 indicate.
    pub fn from_bits(bits: u32) -> Properties {
        Properties {
            read: bits & 0x02 != 0,
            write_without_response: bits & 0x04 != 0,
            write: bits & 0x08 != 0,
            notify: bits & 0x10 != 0,
            indicate: bits & 0x20 != 0,
        }
    }
}

/// A characteristic of a [`Service`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Characteristic {
    /// Its UUID.
    pub uuid: Uuid,
    /// What it allows.
    pub properties: Properties,
}

/// A GATT service of a connected device.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Service {
    /// Its UUID.
    pub uuid: Uuid,
    /// Its characteristics.
    pub characteristics: Vec<Characteristic>,
}

/// What the device can do about Bluetooth Low Energy now.
pub fn availability() -> Availability {
    platform::availability()
}

/// Hears the devices around, from the first [`BleScan::next`] until the scan is dropped.
pub fn scan(filter: ScanFilter) -> BleScan {
    BleScan {
        filter,
        feed: Feed::new(),
        running: None,
    }
}

/// The advertisements heard, from [`scan`](fn@scan).
pub struct BleScan {
    filter: ScanFilter,
    feed: Arc<Feed<Advertisement>>,
    /// What keeps the platform listening; dropped, it stops.
    running: Option<platform::Scanning>,
}

impl fmt::Debug for BleScan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BleScan")
            .field("filter", &self.filter)
            .field("started", &self.running.is_some())
            .finish_non_exhaustive()
    }
}

impl BleScan {
    /// The next advertisement the filter keeps; a device advertising again comes again.
    /// Starts listening the first time.
    pub async fn next(&mut self) -> Result<Advertisement, BleError> {
        if platform::ONE_DEVICE_PER_SCAN {
            // A chooser per device, which applies the filter itself.
            self.feed = Feed::new();
            self.running = Some(platform::scan(&self.filter, self.feed.clone())?);
            let feed = self.feed.clone();
            return std::future::poll_fn(move |cx| feed.poll(cx.waker())).await;
        }
        if self.running.is_none() {
            match platform::scan(&self.filter, self.feed.clone()) {
                Ok(running) => self.running = Some(running),
                Err(error) => return Err(error),
            }
        }
        loop {
            let feed = self.feed.clone();
            let advertisement = std::future::poll_fn(move |cx| feed.poll(cx.waker())).await?;
            if self.filter.keeps(&advertisement) {
                return Ok(advertisement);
            }
        }
    }
}

/// Opens a connection to `device`, heard by a scan or kept from an earlier one.
pub async fn connect(device: &DeviceId) -> Result<Peripheral, BleError> {
    let connection = platform::connect(device).await?;
    Ok(Peripheral {
        device: device.clone(),
        connection,
    })
}

/// A connected device. Dropping it closes the connection.
pub struct Peripheral {
    device: DeviceId,
    connection: platform::Connection,
}

impl fmt::Debug for Peripheral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Peripheral")
            .field("device", &self.device)
            .finish_non_exhaustive()
    }
}

impl Peripheral {
    /// The device.
    pub fn device(&self) -> &DeviceId {
        &self.device
    }

    /// The device's GATT services and their characteristics.
    pub async fn services(&self) -> Result<Vec<Service>, BleError> {
        self.connection.services().await
    }

    /// Reads a characteristic's value.
    pub async fn read(&self, service: Uuid, characteristic: Uuid) -> Result<Vec<u8>, BleError> {
        self.connection.read(service, characteristic).await
    }

    /// Writes a characteristic's value: with `with_response`, the device answers and the call
    /// waits for it; without, the value is sent and the call returns.
    pub async fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        value: &[u8],
        with_response: bool,
    ) -> Result<(), BleError> {
        self.connection
            .write(service, characteristic, value, with_response)
            .await
    }

    /// Follows a characteristic: its new values come, as the device notifies or indicates
    /// them, until the [`Notifications`] are dropped.
    pub async fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
    ) -> Result<Notifications, BleError> {
        let feed = Feed::new();
        let running = self
            .connection
            .subscribe(service, characteristic, feed.clone())
            .await?;
        Ok(Notifications {
            feed,
            _running: running,
        })
    }
}

/// A characteristic's new values, from [`Peripheral::subscribe`]. Dropping it stops them.
pub struct Notifications {
    feed: Arc<Feed<Vec<u8>>>,
    _running: platform::Subscription,
}

impl fmt::Debug for Notifications {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Notifications").finish_non_exhaustive()
    }
}

impl Notifications {
    /// The next value; [`BleError::Disconnected`] once the connection is lost.
    pub async fn next(&mut self) -> Result<Vec<u8>, BleError> {
        let feed = self.feed.clone();
        std::future::poll_fn(move |cx| feed.poll(cx.waker())).await
    }
}

/// Values a platform pushes from its own threads or callbacks, and a waiter takes in order.
/// Once ended, the values still queued come first, then the error, again and again.
pub(crate) struct Feed<T> {
    state: Mutex<FeedState<T>>,
}

struct FeedState<T> {
    queue: VecDeque<T>,
    ended: Option<BleError>,
    waker: Option<Waker>,
}

/// At most this many values wait; past it the oldest go. A scan nobody reads must not grow.
const FEED_LIMIT: usize = 256;

impl<T> Feed<T> {
    pub(crate) fn new() -> Arc<Feed<T>> {
        Arc::new(Feed {
            state: Mutex::new(FeedState {
                queue: VecDeque::new(),
                ended: None,
                waker: None,
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, FeedState<T>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Queues `value` for the waiter; nothing once ended.
    #[cfg_attr(not(any(windows, web)), allow(dead_code))]
    pub(crate) fn push(&self, value: T) {
        let waker = {
            let mut state = self.lock();
            if state.ended.is_some() {
                return;
            }
            if state.queue.len() == FEED_LIMIT {
                state.queue.pop_front();
            }
            state.queue.push_back(value);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Ends the feed with `error`; the first end stays.
    #[cfg_attr(not(any(windows, web)), allow(dead_code))]
    pub(crate) fn end(&self, error: BleError) {
        let waker = {
            let mut state = self.lock();
            if state.ended.is_none() {
                state.ended = Some(error);
            }
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn poll(&self, waker: &Waker) -> Poll<Result<T, BleError>> {
        let mut state = self.lock();
        if let Some(value) = state.queue.pop_front() {
            return Poll::Ready(Ok(value));
        }
        if let Some(error) = &state.ended {
            return Poll::Ready(Err(error.clone()));
        }
        state.waker = Some(waker.clone());
        Poll::Pending
    }
}

/// Every platform without Bluetooth Low Energy in frus yet.
#[cfg(not(any(windows, web)))]
mod unsupported {
    use std::sync::Arc;

    use super::{Availability, BleError, DeviceId, Feed, ScanFilter, Service, Uuid};

    pub(crate) const ONE_DEVICE_PER_SCAN: bool = false;

    pub(crate) struct Scanning;
    pub(crate) struct Subscription;
    pub(crate) struct Connection;

    pub(crate) fn availability() -> Availability {
        Availability::Unsupported
    }

    pub(crate) fn scan(
        _: &ScanFilter,
        _: Arc<Feed<super::Advertisement>>,
    ) -> Result<Scanning, BleError> {
        Err(BleError::Unsupported)
    }

    pub(crate) async fn connect(_: &DeviceId) -> Result<Connection, BleError> {
        Err(BleError::Unsupported)
    }

    impl Connection {
        pub(crate) async fn services(&self) -> Result<Vec<Service>, BleError> {
            Err(BleError::Unsupported)
        }

        pub(crate) async fn read(&self, _: Uuid, _: Uuid) -> Result<Vec<u8>, BleError> {
            Err(BleError::Unsupported)
        }

        pub(crate) async fn write(
            &self,
            _: Uuid,
            _: Uuid,
            _: &[u8],
            _: bool,
        ) -> Result<(), BleError> {
            Err(BleError::Unsupported)
        }

        pub(crate) async fn subscribe(
            &self,
            _: Uuid,
            _: Uuid,
            _: Arc<Feed<Vec<u8>>>,
        ) -> Result<Subscription, BleError> {
            Err(BleError::Unsupported)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_read_and_write_every_form() {
        let heart = Uuid::from_u16(0x180D);
        assert_eq!(heart.to_string(), "0000180d-0000-1000-8000-00805f9b34fb");
        assert_eq!(heart.short(), Some(0x180D));
        assert_eq!(format!("{heart:?}"), "Uuid(0x180d)");
        for text in [
            "180d",
            "180D",
            "0000180d",
            "0000180D-0000-1000-8000-00805F9B34FB",
            "0000180d00001000800000805f9b34fb",
            "{0000180d-0000-1000-8000-00805f9b34fb}",
        ] {
            assert_eq!(Uuid::parse(text), Some(heart), "{text}");
        }
        let nordic = Uuid::parse("6e400001-b5a3-f393-e0a9-e50e24dcca9e").unwrap();
        assert_eq!(nordic.short(), None);
        assert_eq!(nordic.to_string(), "6e400001-b5a3-f393-e0a9-e50e24dcca9e");
        assert_eq!(Uuid::from_u32(0x1234_5678).short(), None);
        for bad in [
            "",
            "18",
            "180g",
            "0000180d-00001000-8000-00805f9b34fb",
            "18-0d",
        ] {
            assert_eq!(Uuid::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_filter_keeps_by_service_and_name() {
        let heart = Uuid::from_u16(0x180D);
        let mut strap = Advertisement::new(DeviceId::from_string("a"));
        strap.name = Some("Polar H10".into());
        strap.services = vec![Uuid::from_u16(0x180F), heart];
        let quiet = Advertisement::new(DeviceId::from_string("b"));
        assert!(ScanFilter::new().keeps(&strap));
        assert!(ScanFilter::new().keeps(&quiet));
        assert!(ScanFilter::new().service(heart).keeps(&strap));
        assert!(!ScanFilter::new().service(heart).keeps(&quiet));
        assert!(ScanFilter::new()
            .service(Uuid::from_u16(0x1816))
            .service(heart)
            .keeps(&strap));
        assert!(ScanFilter::new().name_prefix("Polar").keeps(&strap));
        assert!(!ScanFilter::new().name_prefix("Garmin").keeps(&strap));
        assert!(!ScanFilter::new().name_prefix("").keeps(&quiet));
        // Optional services filter nothing.
        assert!(ScanFilter::new()
            .optional_service(Uuid::from_u16(0x1234))
            .keeps(&quiet));
    }

    #[test]
    fn properties_read_the_declaration_bits() {
        let p = Properties::from_bits(0x02 | 0x10);
        assert!(p.read && p.notify && !p.write && !p.indicate && !p.write_without_response);
        let p = Properties::from_bits(0x04 | 0x08 | 0x20);
        assert!(p.write && p.write_without_response && p.indicate && !p.read);
    }

    fn block<F: std::future::Future>(future: F) -> F::Output {
        let mut cx = std::task::Context::from_waker(Waker::noop());
        let mut future = std::pin::pin!(future);
        loop {
            if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
                return value;
            }
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_feed_gives_values_in_order_then_its_end() {
        let feed = Feed::new();
        feed.push(1);
        feed.push(2);
        feed.end(BleError::Disconnected);
        feed.push(3);
        feed.end(BleError::NotFound);
        let next = || block(std::future::poll_fn(|cx| feed.poll(cx.waker())));
        assert_eq!(next(), Ok(1));
        assert_eq!(next(), Ok(2));
        assert_eq!(next(), Err(BleError::Disconnected));
        assert_eq!(next(), Err(BleError::Disconnected));
    }

    #[test]
    fn a_feed_nobody_reads_keeps_the_latest() {
        let feed = Feed::new();
        for i in 0..FEED_LIMIT + 10 {
            feed.push(i);
        }
        let first = block(std::future::poll_fn(|cx| feed.poll(cx.waker())));
        assert_eq!(first, Ok(10));
    }

    #[test]
    fn a_value_pushed_from_another_thread_wakes_the_waiter() {
        let feed = Feed::new();
        let pusher = {
            let feed = feed.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(20));
                feed.push("beat");
            })
        };
        let got = block(std::future::poll_fn(|cx| feed.poll(cx.waker())));
        pusher.join().unwrap();
        assert_eq!(got, Ok("beat"));
    }

    #[cfg(not(any(windows, web)))]
    #[test]
    fn elsewhere_everything_is_unsupported() {
        assert_eq!(availability(), Availability::Unsupported);
        let mut scan = scan(ScanFilter::new());
        assert_eq!(block(scan.next()), Err(BleError::Unsupported));
        let id = DeviceId::from_string("x");
        assert_eq!(block(connect(&id)).err(), Some(BleError::Unsupported));
    }
}

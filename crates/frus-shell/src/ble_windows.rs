// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Bluetooth Low Energy on Windows** (milestone 940): `Windows.Devices.Bluetooth`.
//!
//! A scan is an advertisement watcher in active mode, so that the names devices give only in
//! their scan responses come too; a connection is a `BluetoothLEDevice`, which Windows opens
//! when its GATT services are first asked for and closes when the device and its services
//! are closed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use windows::core::{Ref, GUID};
use windows::Devices::Bluetooth::Advertisement::{
    BluetoothLEAdvertisement, BluetoothLEAdvertisementReceivedEventArgs,
    BluetoothLEAdvertisementWatcher, BluetoothLEAdvertisementWatcherStoppedEventArgs,
    BluetoothLEScanningMode,
};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattCharacteristicProperties,
    GattClientCharacteristicConfigurationDescriptorValue, GattCommunicationStatus,
    GattDeviceService, GattValueChangedEventArgs, GattWriteOption,
};
use windows::Devices::Bluetooth::{
    BluetoothAdapter, BluetoothCacheMode, BluetoothConnectionStatus, BluetoothError,
    BluetoothLEDevice,
};
use windows::Devices::Radios::RadioState;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter, IBuffer};

use crate::ble::{
    Advertisement, Availability, BleError, Characteristic, DeviceId, Feed, Properties, ScanFilter,
    Service, Uuid,
};

/// A scan hears every device until it is dropped.
pub(crate) const ONE_DEVICE_PER_SCAN: bool = false;

pub(crate) fn availability() -> Availability {
    let Ok(adapter) = BluetoothAdapter::GetDefaultAsync().and_then(|op| op.join()) else {
        return Availability::Unsupported;
    };
    if !adapter.IsLowEnergySupported().unwrap_or(false)
        || !adapter.IsCentralRoleSupported().unwrap_or(false)
    {
        return Availability::Unsupported;
    }
    match adapter
        .GetRadioAsync()
        .and_then(|op| op.join())
        .and_then(|radio| radio.State())
    {
        Ok(state) if state == RadioState::On => Availability::Enabled,
        Ok(_) => Availability::Disabled,
        Err(_) => Availability::Unsupported,
    }
}

/// A frus UUID as a Windows GUID, and back.
pub(crate) fn guid(uuid: Uuid) -> GUID {
    GUID::from_u128(uuid.0)
}

pub(crate) fn uuid(guid: GUID) -> Uuid {
    Uuid(guid.to_u128())
}

/// A 48-bit address as `AA:BB:CC:DD:EE:FF`, and back.
pub(crate) fn address_text(address: u64) -> String {
    (0..6)
        .rev()
        .map(|i| format!("{:02X}", (address >> (i * 8)) & 0xFF))
        .collect::<Vec<_>>()
        .join(":")
}

pub(crate) fn address(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() != 6 || parts.iter().any(|p| p.len() != 2) {
        return None;
    }
    parts.iter().try_fold(0u64, |acc, p| {
        Some((acc << 8) | u64::from_str_radix(p, 16).ok()?)
    })
}

fn bytes(buffer: &IBuffer) -> Vec<u8> {
    let Ok(len) = buffer.Length() else {
        return Vec::new();
    };
    let mut out = vec![0u8; len as usize];
    if len > 0 {
        let read = DataReader::FromBuffer(buffer).and_then(|reader| reader.ReadBytes(&mut out));
        if read.is_err() {
            return Vec::new();
        }
    }
    out
}

fn buffer(value: &[u8]) -> windows::core::Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(value)?;
    writer.DetachBuffer()
}

/// The service data of an advertisement's data sections: types 0x16, 0x20 and 0x21 hold a
/// 16-, 32- or 128-bit service UUID (little-endian), then the data.
pub(crate) fn service_data(kind: u8, data: &[u8]) -> Option<(Uuid, Vec<u8>)> {
    let (len, uuid) = match kind {
        0x16 if data.len() >= 2 => (2, Uuid::from_u16(u16::from_le_bytes([data[0], data[1]]))),
        0x20 if data.len() >= 4 => (
            4,
            Uuid::from_u32(u32::from_le_bytes([data[0], data[1], data[2], data[3]])),
        ),
        0x21 if data.len() >= 16 => {
            let mut le = [0u8; 16];
            le.copy_from_slice(&data[..16]);
            (16, Uuid(u128::from_le_bytes(le)))
        }
        _ => return None,
    };
    Some((uuid, data[len..].to_vec()))
}

fn advertisement(
    args: &BluetoothLEAdvertisementReceivedEventArgs,
    names: &Mutex<HashMap<u64, String>>,
) -> windows::core::Result<Advertisement> {
    let address = args.BluetoothAddress()?;
    let ad: BluetoothLEAdvertisement = args.Advertisement()?;
    let mut out = Advertisement::new(DeviceId(address_text(address)));
    // A name comes in the scan response, not in every advertisement: the last one heard
    // stands for the device's.
    let given = ad
        .LocalName()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    {
        let mut names = names.lock().unwrap_or_else(|e| e.into_inner());
        if given.is_empty() {
            out.name = names.get(&address).cloned();
        } else {
            names.insert(address, given.clone());
            out.name = Some(given);
        }
    }
    out.rssi = args.RawSignalStrengthInDBm().ok();
    out.tx_power = args
        .TransmitPowerLevelInDBm()
        .ok()
        .and_then(|level| level.Value().ok());
    if let Ok(services) = ad.ServiceUuids() {
        out.services = services.into_iter().map(uuid).collect();
    }
    if let Ok(data) = ad.ManufacturerData() {
        for item in data {
            if let (Ok(company), Ok(value)) = (item.CompanyId(), item.Data()) {
                out.manufacturer_data.push((company, bytes(&value)));
            }
        }
    }
    if let Ok(sections) = ad.DataSections() {
        for section in sections {
            if let (Ok(kind), Ok(value)) = (section.DataType(), section.Data()) {
                if let Some(entry) = service_data(kind, &bytes(&value)) {
                    out.service_data.push(entry);
                }
            }
        }
    }
    Ok(out)
}

/// A running watcher; dropped, it stops.
pub(crate) struct Scanning {
    watcher: BluetoothLEAdvertisementWatcher,
}

impl Drop for Scanning {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
    }
}

pub(crate) fn scan(
    filter: &ScanFilter,
    feed: Arc<Feed<Advertisement>>,
) -> Result<Scanning, BleError> {
    match availability() {
        Availability::Enabled => {}
        Availability::Disabled => return Err(BleError::Disabled),
        _ => return Err(BleError::Unsupported),
    }
    let watcher = BluetoothLEAdvertisementWatcher::new().map_err(failed)?;
    watcher
        .SetScanningMode(BluetoothLEScanningMode::Active)
        .map_err(failed)?;
    // One service is filtered by Windows too; frus checks the whole filter on each one.
    if let [service] = filter.services[..] {
        let _ = watcher
            .AdvertisementFilter()
            .and_then(|f| f.Advertisement())
            .and_then(|ad| ad.ServiceUuids())
            .and_then(|uuids| uuids.Append(guid(service)));
    }
    let names = Arc::new(Mutex::new(HashMap::new()));
    {
        let feed = feed.clone();
        watcher
            .Received(&TypedEventHandler::new(
                move |_, args: Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
                    if let Ok(args) = args.ok() {
                        if let Ok(ad) = advertisement(args, &names) {
                            feed.push(ad);
                        }
                    }
                    Ok(())
                },
            ))
            .map_err(failed)?;
    }
    watcher
        .Stopped(&TypedEventHandler::new(
            move |_, args: Ref<BluetoothLEAdvertisementWatcherStoppedEventArgs>| {
                let error = args.ok().and_then(|a| a.Error()).ok();
                feed.end(match error {
                    Some(e) if e == BluetoothError::RadioNotAvailable => BleError::Disabled,
                    Some(e) if e == BluetoothError::DisabledByPolicy => BleError::PermissionDenied,
                    Some(e) if e == BluetoothError::DisabledByUser => BleError::PermissionDenied,
                    Some(e) if e == BluetoothError::NotSupported => BleError::Unsupported,
                    Some(e) if e == BluetoothError::Success => BleError::Disconnected,
                    other => BleError::Failed(format!("the scan stopped ({other:?})")),
                });
                Ok(())
            },
        ))
        .map_err(failed)?;
    watcher.Start().map_err(failed)?;
    Ok(Scanning { watcher })
}

fn failed(error: windows::core::Error) -> BleError {
    BleError::Failed(error.message().to_string())
}

/// A GATT operation's status as an error.
pub(crate) fn status(status: GattCommunicationStatus) -> Result<(), BleError> {
    match status {
        s if s == GattCommunicationStatus::Success => Ok(()),
        s if s == GattCommunicationStatus::Unreachable => Err(BleError::Disconnected),
        s if s == GattCommunicationStatus::AccessDenied => Err(BleError::PermissionDenied),
        s if s == GattCommunicationStatus::ProtocolError => Err(BleError::NotPermitted),
        other => Err(BleError::Failed(format!("GATT status {}", other.0))),
    }
}

pub(crate) fn properties(p: GattCharacteristicProperties) -> Properties {
    Properties::from_bits(p.0)
}

pub(crate) struct Connection {
    device: BluetoothLEDevice,
    /// The services opened, closed with the device: an open service keeps the link up.
    opened: Mutex<Vec<GattDeviceService>>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        for service in self
            .opened
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            let _ = service.Close();
        }
        let _ = self.device.Close();
    }
}

pub(crate) async fn connect(device: &DeviceId) -> Result<Connection, BleError> {
    match availability() {
        Availability::Enabled => {}
        Availability::Disabled => return Err(BleError::Disabled),
        _ => return Err(BleError::Unsupported),
    }
    let address = address(device.as_str()).ok_or(BleError::NotFound)?;
    let device = BluetoothLEDevice::FromBluetoothAddressAsync(address)
        .map_err(failed)?
        .await
        .map_err(|_| BleError::NotFound)?;
    Ok(Connection {
        device,
        opened: Mutex::new(Vec::new()),
    })
}

impl Connection {
    fn keep(&self, service: &GattDeviceService) {
        self.opened
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(service.clone());
    }

    async fn service(&self, uuid: Uuid) -> Result<GattDeviceService, BleError> {
        let result = self
            .device
            .GetGattServicesForUuidWithCacheModeAsync(guid(uuid), BluetoothCacheMode::Uncached)
            .map_err(failed)?
            .await
            .map_err(failed)?;
        status(result.Status().map_err(failed)?)?;
        let service = result
            .Services()
            .map_err(failed)?
            .into_iter()
            .next()
            .ok_or(BleError::NoService(uuid))?;
        self.keep(&service);
        Ok(service)
    }

    async fn characteristic(
        &self,
        service: Uuid,
        characteristic: Uuid,
    ) -> Result<GattCharacteristic, BleError> {
        let service = self.service(service).await?;
        let result = service
            .GetCharacteristicsForUuidAsync(guid(characteristic))
            .map_err(failed)?
            .await
            .map_err(failed)?;
        status(result.Status().map_err(failed)?)?;
        result
            .Characteristics()
            .map_err(failed)?
            .into_iter()
            .next()
            .ok_or(BleError::NoCharacteristic(characteristic))
    }

    pub(crate) async fn services(&self) -> Result<Vec<Service>, BleError> {
        let result = self
            .device
            .GetGattServicesWithCacheModeAsync(BluetoothCacheMode::Uncached)
            .map_err(failed)?
            .await
            .map_err(failed)?;
        status(result.Status().map_err(failed)?)?;
        let mut out = Vec::new();
        for service in result.Services().map_err(failed)? {
            self.keep(&service);
            let mut characteristics = Vec::new();
            let found = service
                .GetCharacteristicsAsync()
                .map_err(failed)?
                .await
                .map_err(failed)?;
            if status(found.Status().map_err(failed)?).is_ok() {
                for c in found.Characteristics().map_err(failed)? {
                    characteristics.push(Characteristic {
                        uuid: uuid(c.Uuid().map_err(failed)?),
                        properties: properties(c.CharacteristicProperties().map_err(failed)?),
                    });
                }
            }
            out.push(Service {
                uuid: uuid(service.Uuid().map_err(failed)?),
                characteristics,
            });
        }
        Ok(out)
    }

    pub(crate) async fn read(
        &self,
        service: Uuid,
        characteristic: Uuid,
    ) -> Result<Vec<u8>, BleError> {
        let c = self.characteristic(service, characteristic).await?;
        if !properties(c.CharacteristicProperties().map_err(failed)?).read {
            return Err(BleError::NotPermitted);
        }
        let result = c
            .ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)
            .map_err(failed)?
            .await
            .map_err(failed)?;
        status(result.Status().map_err(failed)?)?;
        Ok(bytes(&result.Value().map_err(failed)?))
    }

    pub(crate) async fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        value: &[u8],
        with_response: bool,
    ) -> Result<(), BleError> {
        let c = self.characteristic(service, characteristic).await?;
        let allowed = properties(c.CharacteristicProperties().map_err(failed)?);
        if !(if with_response {
            allowed.write
        } else {
            allowed.write_without_response
        }) {
            return Err(BleError::NotPermitted);
        }
        let option = if with_response {
            GattWriteOption::WriteWithResponse
        } else {
            GattWriteOption::WriteWithoutResponse
        };
        let result = c
            .WriteValueWithResultAndOptionAsync(&buffer(value).map_err(failed)?, option)
            .map_err(failed)?
            .await
            .map_err(failed)?;
        status(result.Status().map_err(failed)?)
    }

    pub(crate) async fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
        feed: Arc<Feed<Vec<u8>>>,
    ) -> Result<Subscription, BleError> {
        let c = self.characteristic(service, characteristic).await?;
        let allowed = properties(c.CharacteristicProperties().map_err(failed)?);
        let config = if allowed.notify {
            GattClientCharacteristicConfigurationDescriptorValue::Notify
        } else if allowed.indicate {
            GattClientCharacteristicConfigurationDescriptorValue::Indicate
        } else {
            return Err(BleError::NotPermitted);
        };
        let values = {
            let feed = feed.clone();
            c.ValueChanged(&TypedEventHandler::new(
                move |_, args: Ref<GattValueChangedEventArgs>| {
                    if let Ok(value) = args.ok().and_then(|a| a.CharacteristicValue()) {
                        feed.push(bytes(&value));
                    }
                    Ok(())
                },
            ))
            .map_err(failed)?
        };
        let lost = self
            .device
            .ConnectionStatusChanged(&TypedEventHandler::new(
                move |device: Ref<BluetoothLEDevice>, _| {
                    if let Ok(device) = device.ok() {
                        if device.ConnectionStatus() == Ok(BluetoothConnectionStatus::Disconnected)
                        {
                            feed.end(BleError::Disconnected);
                        }
                    }
                    Ok(())
                },
            ))
            .map_err(failed)?;
        let subscription = Subscription {
            characteristic: c.clone(),
            device: self.device.clone(),
            values,
            lost,
        };
        let result = c
            .WriteClientCharacteristicConfigurationDescriptorWithResultAsync(config)
            .map_err(failed)?
            .await
            .map_err(failed)?;
        status(result.Status().map_err(failed)?)?;
        Ok(subscription)
    }
}

/// A characteristic followed; dropped, its handlers go and the device is told to stop.
pub(crate) struct Subscription {
    characteristic: GattCharacteristic,
    device: BluetoothLEDevice,
    values: i64,
    lost: i64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.characteristic.RemoveValueChanged(self.values);
        let _ = self.device.RemoveConnectionStatusChanged(self.lost);
        // Not waited for: the device stops sending, or the link is gone anyway.
        let _ = self
            .characteristic
            .WriteClientCharacteristicConfigurationDescriptorAsync(
                GattClientCharacteristicConfigurationDescriptorValue::None,
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_read_and_write() {
        assert_eq!(address_text(0x00_1A_7D_DA_71_13), "00:1A:7D:DA:71:13");
        assert_eq!(address("00:1A:7D:DA:71:13"), Some(0x00_1A_7D_DA_71_13));
        assert_eq!(address("00:1a:7d:da:71:13"), Some(0x00_1A_7D_DA_71_13));
        for bad in [
            "",
            "00:1A:7D:DA:71",
            "001A7DDA7113",
            "00:1A:7D:DA:71:1G",
            "0:1A:7D:DA:71:13",
        ] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn uuids_cross_to_guids() {
        let heart = Uuid::from_u16(0x180D);
        let g = guid(heart);
        assert_eq!(g.data1, 0x0000_180D);
        assert_eq!(g.data2, 0x0000);
        assert_eq!(g.data3, 0x1000);
        assert_eq!(g.data4, [0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB]);
        assert_eq!(uuid(g), heart);
    }

    #[test]
    fn service_data_reads_its_uuid_little_endian() {
        assert_eq!(
            service_data(0x16, &[0x0F, 0x18, 87]),
            Some((Uuid::from_u16(0x180F), vec![87]))
        );
        assert_eq!(
            service_data(0x20, &[0x78, 0x56, 0x34, 0x12, 1, 2]),
            Some((Uuid::from_u32(0x1234_5678), vec![1, 2]))
        );
        let nordic = Uuid::parse("6e400001-b5a3-f393-e0a9-e50e24dcca9e").unwrap();
        let mut data = nordic.0.to_le_bytes().to_vec();
        data.push(9);
        assert_eq!(service_data(0x21, &data), Some((nordic, vec![9])));
        assert_eq!(service_data(0x16, &[0x0F]), None);
        assert_eq!(service_data(0xFF, &[1, 2, 3]), None);
    }

    #[test]
    fn statuses_become_errors() {
        assert_eq!(status(GattCommunicationStatus::Success), Ok(()));
        assert_eq!(
            status(GattCommunicationStatus::Unreachable),
            Err(BleError::Disconnected)
        );
        assert_eq!(
            status(GattCommunicationStatus::AccessDenied),
            Err(BleError::PermissionDenied)
        );
        assert_eq!(
            status(GattCommunicationStatus::ProtocolError),
            Err(BleError::NotPermitted)
        );
    }

    #[test]
    fn the_properties_bits_are_windows_own() {
        let p =
            properties(GattCharacteristicProperties::Read | GattCharacteristicProperties::Notify);
        assert!(p.read && p.notify && !p.write);
        let p = properties(
            GattCharacteristicProperties::Write
                | GattCharacteristicProperties::WriteWithoutResponse
                | GattCharacteristicProperties::Indicate,
        );
        assert!(p.write && p.write_without_response && p.indicate && !p.read);
    }

    fn block<F: std::future::Future>(future: F) -> F::Output {
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let mut future = std::pin::pin!(future);
        loop {
            if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut cx) {
                return value;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// This PC's adapter, whatever its state: an answer, never a panic.
    #[test]
    fn availability_answers() {
        let now = availability();
        assert!(matches!(
            now,
            Availability::Enabled | Availability::Disabled | Availability::Unsupported
        ));
    }

    /// Hears the devices around for five seconds and says how many; prints no address or
    /// name. Run by hand, with Bluetooth on.
    #[test]
    #[ignore = "listens to the radio"]
    fn a_scan_hears_the_devices_around() {
        let mut scan = crate::ble::scan(ScanFilter::new());
        let mut seen = std::collections::HashSet::new();
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(5) {
            match block(scan.next()) {
                Ok(ad) => {
                    seen.insert(ad.device);
                }
                Err(e) => panic!("{e}"),
            }
        }
        eprintln!("{} devices", seen.len());
    }
}

# Milestone 940: Bluetooth Low Energy

Audit item T-35 (Bluetooth Low Energy). A frus application could not talk to a heart-rate
strap, a sensor, a lock or any other BLE device: no scan, no connection, no GATT.

## API

`frus::ble`, in frus-shell, behind the `ble` feature. The application is the central of the
connection; the device is the peripheral.

```rust
use frus::ble::{self, ScanFilter, Uuid};

let heart_rate = Uuid::from_u16(0x180D);
let mut scan = ble::scan(ScanFilter::new().service(heart_rate));
let strap = scan.next().await?;
drop(scan);

let peripheral = ble::connect(&strap.device).await?;
let mut beats = peripheral.subscribe(heart_rate, Uuid::from_u16(0x2A37)).await?;
while let Ok(value) = beats.next().await { /* ... */ }
```

- `availability()`: `Unsupported`, `Disabled` (the radio is off) or `Enabled`.
- `scan(filter)` gives a `BleScan`; each `next()` answers an `Advertisement`: the device, its
  name, RSSI, transmit power, services, manufacturer data and service data. The platform scan
  runs from the first `next()` until the scan is dropped.
- `ScanFilter`: services, a name prefix, and optional services (the web needs every service
  the page will use named up front). frus checks the filter itself on every platform, whatever
  the platform's own filtering keeps (`ScanFilter::keeps`).
- `connect(&device)` gives a `Peripheral`: `services()` (each characteristic with its
  `Properties`), `read`, `write(service, characteristic, bytes, with_response)` and
  `subscribe`, which answers `Notifications`. Dropping the notifications unsubscribes;
  dropping the peripheral closes the connection.
- `Uuid` holds 128 bits. `from_u16` and `from_u32` place the standard short numbers on the
  Bluetooth base UUID, `parse` reads the hyphenated form or a short hex number, and `short()`
  gives the 16-bit number back. `Debug` prints `Uuid(0x180d)` for a standard one.
- `BleError`: `Unsupported`, `Disabled`, `PermissionDenied`, `Cancelled` (the web's chooser was
  closed), `NotFound`, `Disconnected`, `NoService(uuid)`, `NoCharacteristic(uuid)`,
  `NotPermitted` (the characteristic cannot be read, written or followed), `Failed(why)`.

**Feeds.** Advertisements and notifications reach the application through a bounded queue
(256 values) that the platform's callbacks push into from any thread. Past the bound the
oldest values go: a slow reader loses old readings, not the newest. A lost connection ends the
notifications with `Disconnected`.

## Per platform

| Platform | Through | Scan |
| --- | --- | --- |
| Windows | `Windows.Devices.Bluetooth` | free, every advertisement |
| The web | Web Bluetooth (`navigator.bluetooth`) | the browser's chooser, one device per `next()` |
| Android, iOS, macOS, Linux | `Unsupported` for now | |

- **Windows**: `BluetoothLEAdvertisementWatcher` in active mode (so scan responses bring the
  names), one service filter given to the watcher when there is exactly one. A device's name
  often comes only in its scan response, so the last name heard per address is kept and given
  with later advertisements. `availability` reads the default adapter (LE and central role
  supported) and its radio's state.
  - Connections go through `BluetoothLEDevice::FromBluetoothAddressAsync`. Lookups read the
    device (`BluetoothCacheMode::Uncached`), so a characteristic added since the last
    connection is found.
  - Following a characteristic writes its client configuration descriptor (notify, or
    indicate when the characteristic only indicates); dropping the notifications removes the
    handlers and writes it back to none.
  - GATT statuses map to the errors: unreachable is `Disconnected`, access denied is
    `PermissionDenied`, a protocol error is `NotPermitted`.
- **The web**: a page cannot scan freely. Each `next()` opens the browser's chooser, filtered
  by the scan filter, and answers the device the person picks, with its name and nothing else
  (the browser gives no advertisement data there). It must run from a tap. Services not named
  in the filter are refused by the browser, which frus reports as `NoService`.
  - `writeValueWithResponse` and `writeValueWithoutResponse`, falling back to `writeValue` in
    older browsers.
  - The `DOMException` names map to the errors: `NotFoundError` from the chooser is
    `Cancelled`, a security error is `PermissionDenied`, a network error is `Disconnected`.

## Checked

- Unit tests: UUIDs (short forms, parsing, display), the filter, properties, the feed (order,
  end, bound, waking across threads), Windows' address and GUID conversions, service data
  kinds, GATT status mapping, and `Unsupported` everywhere else.
- **The web, against an emulated peripheral.** Headless Edge's DevTools emulate a Bluetooth
  adapter and a peripheral (`BluetoothEmulation`) and answer the chooser (`DeviceAccess`). A
  small wasm page built on `frus::ble` ran 22 checks: the chooser closed (`Cancelled`) and
  picked, connection, an unknown device, services with their properties, reads, a read of a
  notify-only characteristic (`NotPermitted`), a missing characteristic and a service outside
  the filter (named errors), writes with and without response as the peripheral received
  them, subscribing and unsubscribing as the peripheral saw them, and a lost connection
  ending the notifications with `Disconnected`.
  - The emulation answers on the browser target only, not on a page's session.
  - The emulated characteristic needs a client configuration descriptor (0x2902), or
    `startNotifications` fails with `NotSupportedError`.
- **Windows**: an ignored test, `a_scan_hears_the_devices_around`, scans for a few seconds and
  prints how many devices it heard (never their names or addresses). It needs the radio on.

## Not done

- Android (next milestone), iOS and macOS (CoreBluetooth), Linux (BlueZ over D-Bus).
- The peripheral role (advertising, a GATT server), descriptors beyond the client
  configuration, bonding, MTU and connection parameters.

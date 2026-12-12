# Milestone 941: Bluetooth Low Energy on Android

Audit item T-35, its Android half. Milestone 940 gave `frus::ble` on Windows and the web; on
Android every call answered `Unsupported`.

## What it does

The same API as milestone 940, with nothing Android-only: `availability`, `scan`, `connect`,
`services`, `read`, `write`, `subscribe`. Device identifiers are Bluetooth addresses, as on
Windows.

- **`FrusBle.java`**, in the bundled dex. Scans, connections and operations are numbered by
  frus, and `FrusBle` answers with those numbers, from the system's Bluetooth threads, through
  five natives: an advertisement, a scan that failed, a connection ready or closed, an
  operation done, a characteristic's new value.
- **Advertisements** come as the raw record (`ScanRecord.getBytes()`), read by
  `ble::from_advertising_data`, a parser of the Core Specification's sections (service lists
  in their three sizes, both names, transmit power, service data, manufacturer data) that runs
  and is tested on every host. The name falls back to the device's when the record has none
  and `BLUETOOTH_CONNECT` is granted.
- **A service filter** goes to the system's scanner as well (one `ScanFilter` per service),
  which lets Android keep scanning with the screen off; frus still checks the filter itself.
- **One operation at a time.** Android refuses a second GATT request while one is under way,
  so each connection queues them on the Java side and starts the next from the previous one's
  callback. Turning notifications off when `Notifications` are dropped is queued the same way,
  answered to nobody, so a read right after it is not refused.
- **Android 13 changed the GATT calls**: `writeCharacteristic(c, value, type)` and
  `writeDescriptor(d, value)` return a status, and the read and change callbacks carry the
  value. `FrusBle` uses those from API 33 and the older calls before, and overrides both
  callback forms.
- **A connection is ready** once its services are discovered (LE transport, `autoConnect`
  off). A connection closed before that answers from its GATT status: 133 (`GATT_ERROR`), 147
  and 8 (timeouts) are `NotFound`, 5 and 15 (authentication, encryption) `PermissionDenied`. A
  connection lost later ends every pending operation and every subscription with
  `Disconnected`.
- **GATT statuses of operations**: 2, 3 and 6 (not permitted, not supported) are
  `NotPermitted`; 5, 8 and 15 `PermissionDenied`; any other `Failed("GATT status n")`.

## Permissions

Asked for on first use, from a thread of their own (the question blocks):

| Android | Scanning | Connecting |
| --- | --- | --- |
| 12 and later | `BLUETOOTH_SCAN` and `BLUETOOTH_CONNECT` ("Nearby devices") | `BLUETOOTH_CONNECT` |
| 11 and earlier | `ACCESS_FINE_LOCATION`, and the location switched on | nothing to ask (`BLUETOOTH`) |

A refusal ends the scan, or the connection, with `PermissionDenied`.

`android_permission` now asks for a raw list of Android permissions (`ask_every`), every one
needed, besides the public `Permission` kinds; its waiting is unchanged.

**The `frus` tool** knows `bluetooth` in `[package.metadata.frus.permissions]`. It declares
`BLUETOOTH_SCAN`, `BLUETOOTH_CONNECT`, `BLUETOOTH`, `BLUETOOTH_ADMIN` and
`ACCESS_FINE_LOCATION`, and writes `NSBluetoothAlwaysUsageDescription` on Apple platforms.
cargo-apk cannot write two attributes these need, so the packaging step adds them to the
manifest, keeping any the application wrote: `usesPermissionFlags="neverForLocation"` on
`BLUETOOTH_SCAN` (without it, Android 12 and later hand out scan results only with the
location granted), and `maxSdkVersion="30"` on `BLUETOOTH` and `BLUETOOTH_ADMIN`.

## Checked

- Unit tests on every host: the advertisement parser (every section kind, padding, a section
  cut short), the mapping of `FrusBle`'s answers and GATT statuses to errors, the service list
  text, the `bluetooth` declaration and the manifest attributes.
- Clippy for Android with and without the feature, Linux, Windows and wasm.

## Not done

- iOS and macOS (CoreBluetooth), Linux (BlueZ).
- Bonding, MTU requests, connection priority, descriptors other than the client
  configuration, the peripheral role.
- `frus run` in hot reload builds through its engine's own manifest, which does not take the
  application's declared permissions yet (for any permission, not only Bluetooth): check
  Bluetooth with `frus run --no-hot` or `frus build`.

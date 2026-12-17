# Milestone 896: geolocation

## Objective

Applications ask where the device is: maps, delivery, check-ins, weather. frus could ask for
the location *permission* (milestone 730) but had no way to read the location itself (audit
T-30).

## What was built

`frus::geolocation`, on top of the existing permission:

- `current_position() -> Result<Position, LocationError>`: the position now.
- `watch_position() -> PositionWatch`, whose `next().await` answers each new position. The
  platform keeps reporting until the watch is dropped. Positions reported while nobody waits
  are not queued; the freshest one is kept.
- `Position { latitude, longitude, accuracy, altitude, speed, heading, timestamp }`, the last
  three `Option`s because a provider often does not know them (a network fix has no speed).
- `LocationError { PermissionDenied, ServiceDisabled, Timeout, Unavailable, Unsupported }`,
  `#[non_exhaustive]`.

### Permission stays separate

Reading does not ask. The application asks with `Permission::Location.request()` when it
chooses, after explaining why, and a read without the permission answers `PermissionDenied`.
Asking inside the read would take that moment away from the application, and a watch started
at launch would put the system's dialog in front of a screen that has not said what it wants
the location for.

### Android

`FrusLocation.java` in the bundled dex listens to the GPS and network providers together, on
the UI thread's looper, and keeps the latest fix in a `double[]`. The Rust side polls it every
100 ms on a `blocking` thread, never on the interface's: a NativeActivity cannot be called back
from Java, the same reason the permission request polls (milestone 730).

Listening is shared by count. The first reader starts it, the last one stops it, so a single
read during a watch does not stop the watch. A read that hears nothing fresh within 15 seconds
returns the newest last-known fix a provider holds, and `Timeout` only if there is none. That
is the usual indoors case, where satellites are not seen and the network provider may be slow.
A watch checks about once a second whether the person turned the location off, and answers
`ServiceDisabled` if so.

The fused provider of Play services is not used. It would bring a dependency on Play services,
which many devices do not have. The plain `LocationManager`
providers are on every Android.

### Web

`navigator.geolocation.getCurrentPosition` and `watchPosition` with `enableHighAccuracy`, a
15-second timeout and `maximumAge: 0`, through `js_sys::Reflect` like the permissions.
`clearWatch` runs on drop. The error codes map to 1 `PermissionDenied`, 3 `Timeout`, and
anything else `Unavailable`. A page that is not a secure context gets `Unsupported`, since
the browser refuses there anyway. This side compiles for wasm but has not been tried in a
browser.

### Desktops and iOS

`Unsupported`. Windows (`Windows.Devices.Geolocation`), macOS and iOS (`CLLocationManager`)
and Linux (GeoClue) are each a project of their own. Applications see the same API and can
fall back on an address the person types.

## Checked on a device

Huawei STK-L21, Android 10, from a temporary button in the dio example:

- Permission granted: the first read answered the network fix (accuracy 100 m). The watch then
  gave two more network fixes and a satellite fix (accuracy 19 m, a different altitude).
- `dumpsys location`: both providers requested at 1 s while reading. No active record left
  for the application once the watch was dropped.
- Location turned off: `ServiceDisabled` from the read and from the watch.
- Permission refused: `PermissionDenied` from both.

## Tests

`geolocation::tests`: the parsing of the Java fix (all fields, the unknown ones as `None`,
malformed arrays refused) and the desktop answering `Unsupported`.

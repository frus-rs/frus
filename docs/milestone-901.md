# Milestone 901 — Motion sensors

Audit item T-32. A level, a compass, a game steered by tilting, shake-to-undo: all need the
device's motion sensors, and frus had none to offer (only a JNI example in the rustdoc showing
how an application could reach them itself).

## API

`frus::sensors`, in frus-shell:

```rust
use frus::sensors::{self, Sensor, SensorWatch};

let mut tilt = sensors::watch(Sensor::Accelerometer).interval(SensorWatch::UI);
while let Ok(reading) = tilt.next().await {
    // reading.x, reading.y, reading.z, reading.timestamp
}
```

- `Sensor`: `Accelerometer` (gravity included), `UserAccelerometer` (gravity taken out),
  `Gyroscope`, `Magnetometer`, `Barometer`.
- `watch(sensor)` → `SensorWatch`, with `.interval(d)` (`NORMAL` 200 ms by default, `UI`
  ≈ 67 ms, `GAME` 20 ms, the Android pace names). `next().await` answers a `Reading`
  (`x`, `y`, `z`, `timestamp`, plus `magnitude()` and `pressure()`) or a `SensorError`
  (`NotAvailable`, `PermissionDenied`, `Unsupported`).
- `is_available(sensor)`.

The shape is the reference's sensors plugin: one stream per sensor, the same four paces, the
same units and axes. A watch, not a broadcast stream: each reader owns its subscription and
the sensor is let go of when the last one is dropped, which is what keeps a sensor from
running the battery down after the page that wanted it is gone.

**Axes and units are the same on every platform**: the device's own axes in its natural
orientation (x to the right edge, y to the top, z out of the screen), m/s², rad/s, µT, hPa.
Android's are already these. Windows reports acceleration in g with gravity's sign reversed
(lying face up it says z = -1), and rotation in degrees per second; the web's `rotationRate`
is in degrees per second with its own names (alpha around z, beta around x, gamma around y).
Each platform's half converts.

**The pace is a ceiling.** Platforms deliver faster than asked (Android often does, and a
browser picks its own rate), so the queue drops a reading that comes sooner than 90% of the
interval after the last one kept. A reader that falls behind finds up to 128 readings
waiting; older ones go. A clock going back (a new subscription) starts afresh rather than
dropping everything.

## Design

`sensors::Queue` is shared by every platform: a `Mutex` around the readings, the waker of the
reader waiting, and the reason the stream ended. Platforms push into it from whatever thread
the system calls back on, and `SensorWatch::next` is a `poll_fn` over it. Nothing polls.

- **Android**: `FrusSensors.java` in the bundled dex registers a `SensorEventListener` per
  watch, keyed by a number, on a `HandlerThread` of its own, so a busy interface thread delays
  no reading and a fast sensor does not load it. Each reading comes back through the native
  `nativeReading(id, x, y, z, nanos)`, which finds the watch's queue in a map of weak
  references. A pace under 5 ms is taken as 5 ms: faster needs
  `HIGH_SAMPLING_RATE_SENSORS` from Android 12. No permission is needed otherwise.
- **Windows**: `Windows.Devices.Sensors` (`Accelerometer` with the standard and linear reading
  types, `Gyrometer`, `Magnetometer`, `Barometer`), a `ReadingChanged` handler per watch, the
  report interval no shorter than the sensor's minimum. Dropping the watch removes the handler
  and gives the sensor its default interval back.
- **The web**: `devicemotion` for the two accelerometers and the gyroscope, the Generic Sensor
  API's `Magnetometer` where the browser has one (with its `frequency` from the interval), no
  barometer. Safari's `DeviceMotionEvent.requestPermission()` is called when the watch starts,
  which must be inside a tap's handler; a refusal ends the watch with `PermissionDenied`. A
  desktop browser has the events and no hardware: `is_available` says yes and nothing comes.
- **macOS, iOS, Linux**: `Unsupported`. macOS laptops have no public motion sensor API; iOS
  waits for Core Motion with the rest of the iOS work; Linux has iio-sensor-proxy for the
  accelerometer only, left for a later milestone.

## The pedometer

The audit item names it. Android's step counter needs `ACTIVITY_RECOGNITION`, a runtime
permission from Android 10, and `Permission` has no variant for it: widening that enum is
audit item T-38, so the step counter goes with it.

## Checked

- **Windows (this PC)**: accelerometer and gyrometer present, no magnetometer, barometer or
  linear accelerometer. The accelerometer reads |a| ≈ 9.74 m/s² with the lid upright
  (y ≈ +9.1, z ≈ +3.4: the screen leaning back), readings 20 ms apart at `GAME`; the
  gyroscope reads about 0 at rest.
- **The phone** (EMUI 10, API 29): accelerometer, linear accelerometer, gyroscope and
  magnetometer present, no barometer (`NotAvailable` at once). Lying flat, face up:
  z ≈ 9.63 m/s², the linear accelerometer and the gyroscope about 0, a field of about 36 µT.
  Readings 19.85 ms apart at `GAME`, about 200 ms at `NORMAL`. After the watches were dropped,
  `dumpsys sensorservice` showed none of these sensors active and no connection of the
  application left.
- **The web**: compiled and linted for wasm, not run in a browser: a desktop browser sends no
  motion events. Run it on a phone's browser before relying on it.

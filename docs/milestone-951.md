# Milestone 951 — The pedometer, and the sensors on the main line

## Objective

The stability audit's T-32 asks for the device's sensors: the accelerometer, the gyroscope,
the magnetometer and a pedometer. Milestone 901 built the first three, and the barometer, but
on a branch of its own that never joined the others. It left the pedometer for later, because
Android's step counter needs the physical activity permission and `Permission` had no variant
for it. Milestone 904 (T-38) added that variant, also on a branch of its own.

This milestone brings both onto the main line of work and adds the step counter.

## Bringing 901 and 904 in

- **901.** The sensors applied cleanly once the later work was kept beside them: the Windows
  feature list (`Devices_Sensors` beside PDF printing's), the Android modules, the facade's
  re-exports, and the dex. The dex is rebuilt from every Java source, so it carries
  `FrusSensors` together with the NFC, contacts, printing, passkey and Bluetooth classes.
- **904.** The wider permissions met the NFC (934) and Bluetooth (941) work, which had
  declared those two in the frus tool's table without a `Permission` variant.
  - **The tool's table.** It now knows eleven keys: the four first ones, `nfc`, `bluetooth`,
    and 904's contacts, calendar, photos, activity and background location. Bluetooth keeps
    941's manifest names and flags.
  - **Android's side.** It keeps 941's shape (`Wanted`, `ask`, `ask_every` for the Bluetooth
    scan) and takes 904's rules:
    - the names follow the device's Android version;
    - a version with nothing to ask reads `Granted`;
    - the background location is asked after the location;
    - the version is read once.
  - **Tests.** The tool's test of the known keys lists all eleven.

## The step counter

`Sensor::StepCounter` is one more sensor of `frus::sensors`:

- **Readings.** A reading is the count since the device last started, in `x`, read with
  `Reading::steps()`. A reading comes when the count changes.
- **Pace.** The interval is not applied to it. A count is not a stream of samples, and dropping
  a change because it came soon after the last one could lose the newest count for good.
- **Android.**
  - It is `Sensor.TYPE_STEP_COUNTER`, kind 5 of `FrusSensors`.
  - From Android 10 the step counter registers without the physical activity permission but
    never reports. So the watch reads `Permission::ActivityRecognition` first, and ends with
    `SensorError::PermissionDenied` when it is not granted.
  - `SensorError::PermissionDenied` now says "the permission the sensor needs was refused",
    no longer "the motion sensors".
- **Windows and the web.** They answer `Unsupported`.
  - Windows has a `Pedometer` class, but this PC has no such sensor to check it against.
  - Browsers give pages no step counter.

## Checked on the phone

The phone runs Android 10 (EMUI) and has `android.sensor.step_counter`, which needs
`ACTIVITY_RECOGNITION`. A temporary probe in `frus-hello` (not committed) asked for the
permission and watched the sensors:

- **Freshly installed.**
  - The status read `Ask`, and the request showed the system's question "Allow frus hello to
    access your physical activity data?".
  - Allow gave `Granted`.
  - Three accelerometer readings came 20 ms apart at `GAME`, z ≈ 9.64 m/s² lying flat.
  - The step counter gave its first reading at once: 5 489 steps since the phone started.
- **Permission revoked** (`pm revoke`).
  - The status read `Blocked`.
  - The accelerometer still read.
  - The step watch ended at once with `PermissionDenied`.
- **Walking.** The permission was granted again and the probe was relaunched. Its first
  reading was 5 489. The phone was unplugged and carried while walking, then plugged back. The
  same process had then reported 5 983: the counts came in as the steps were taken, with no
  restart. The phone's log buffer is small and kept only the latest reading, so the steps in
  between are not listed here.

fmt, the shell's 865 tests and the tool's permission tests pass. So does clippy on Linux,
Android, wasm and Windows.

## Left open

- Windows' `Pedometer` and Linux's sensors (iio-sensor-proxy), each needing hardware to check
  against.
- Core Motion on iOS and macOS, with the rest of the Apple work.
- 901's web half still has not run in a phone's browser.

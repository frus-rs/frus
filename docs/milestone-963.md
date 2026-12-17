# Milestone 963 — The body sensors and the heart rate

The last of audit item T-38. Milestone 904 widened `Permission` to Bluetooth, the contacts, the
calendar, the photos, the physical activity and the location in the background; the body
sensors were left, because frus read no sensor that needs them. This milestone adds the
permission and the sensor together.

## Objective

- `Permission::BodySensors`: Android's `BODY_SENSORS`, asked like the others; `Unavailable` on
  Windows, Linux and the web, which give no such sensor to an application.
- `Sensor::HeartRate`: the device's heart rate monitor, in beats per minute
  (`Reading::beats_per_minute`), a reading each time the rate changes.
- `body_sensors = "…"` in `[package.metadata.frus.permissions]`: `BODY_SENSORS` in the Android
  manifest, `NSHealthShareUsageDescription` for Apple's platforms.

## Design

The heart rate follows the step counter of milestone 951 throughout:

- **Android** reads `TYPE_HEART_RATE` through the bundled `FrusSensors`, kind 6. The sensor
  registers without the permission and then never reports, so the watch checks
  `Permission::BodySensors` first and ends with `SensorError::PermissionDenied`, as the step
  counter does for the physical activity.
- **A rate is kept whole**: like a count, it reports when it changes, so no reading is dropped
  for the interval.
- **A reading with no contact is left out.** A monitor off the skin keeps reporting, with the
  accuracy `SENSOR_STATUS_NO_CONTACT` and a rate it did not measure; `FrusSensors` drops those.
- **Windows and the web** have no heart rate for frus: `Unsupported`. `is_available` is the way
  to know whether a device has one; most phones do not.

On Android 13 and later, reading the body sensors in the background needs
`BODY_SENSORS_BACKGROUND` too. frus reads sensors while a page is open, so it is not asked.

## Tests

`permission::tests`: `BODY_SENSORS` is what stands for the body sensors on every version, and a
desktop has none to grant. `sensors::tests`: the rate reads in beats per minute, and a platform
without sensors answers `Unsupported` for it. `frus-cli` `permissions::tests`: `body_sensors`
writes `BODY_SENSORS` and the Health usage string.

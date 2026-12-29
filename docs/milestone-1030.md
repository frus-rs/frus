# Milestone 1030: the sensors on Linux

`frus::sensors` answered `Unsupported` on Linux. It now reads the accelerometer, the acceleration
without gravity, the gyroscope, the magnetometer, the barometer and the step counter there.

## Where the numbers come from

The kernel shows each sensor as a few files under `/sys/bus/iio/devices`: a raw number, an offset
and a scale, which any program may read. A thread reads them at the interval asked for, 5 ms at the
least, until the watch is dropped.

The other ways considered:

- **`iio-sensor-proxy`**, the desktops' service, says which way up the screen is, not what the
  sensors measure, and keeps its compass for the location service.
- **The kernel's buffered mode** (`/dev/iio:device*`) is faster, but only root may open it.

## Which way is up

A chip may be mounted sideways, so a matrix turns its axes into the device's. For the
accelerometer, systemd's list of devices (`ACCEL_MOUNT_MATRIX`, from udev) goes before the kernel's
own files, as for the desktops' screen rotation. That list was made for accelerometers: it is
applied to the same chip's gyroscope and magnetometer only when the kernel says nothing, and only
when it turns the axes without mirroring one.

The accelerometer's sign is then changed. The kernel's documentation says a device held upright
reads +9.8 on y, as frus does, but in practice Linux desktops expect −9.8: the screen rotation
service, systemd's list and Chromium all agree on it. The other sensors keep their sign.

A folding laptop may have two accelerometers. The one the kernel or udev places in the keyboard's
half is read only when there is no other.

## Without gravity

Few devices take gravity out themselves (`in_accel_linear_*`). Elsewhere frus estimates it: an
average that follows the accelerometer with a time constant of half a second, read at least fifteen
times a second whatever the interval. A quick push shows nearly whole; a slow one is partly taken
for gravity, and just after the device is turned the old gravity takes a moment to leave.

## When a sensor does not answer

A driver refuses these reads while another program uses its buffered mode. The watch waits three
seconds, then ends with `NotAvailable`. A step counter that is off is turned on; where only root may
do that, the watch answers `PermissionDenied`. The kernel has no kind of sensor for the heart rate:
`Unsupported`.

## Checked

Sixteen tests run against a folder laid out like the kernel's: units, offsets, matrices, the
choice between two accelerometers, the estimate of gravity, a busy and a lost sensor, the steps, and
the thread's end when the watch is dropped.

**Not checked: a real sensor.** No Linux tablet or folding laptop was at hand, so the sign and the
matrices rest on what the programs above do.

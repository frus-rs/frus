# Milestone 1027: Bluetooth Low Energy on Linux

`frus::ble` answered `Unsupported` on Linux. It now scans, connects, reads, writes and follows
characteristics there, through BlueZ, the Bluetooth service of every Linux desktop, over D-Bus.
Nothing changes for an application: the same calls, the same errors.

## Why D-Bus directly

`zbus` was already in the tree (the taskbar, the secure store). The crates that wrap BlueZ bring
an async runtime of their own, or a C library. What frus needs is a dozen calls and four signals.

## What BlueZ imposes

- **A scan and a subscription are counted per client.** The same client asking twice is refused.
  Each scan and each subscription is therefore a client of its own, on a thread that sleeps
  between signals. BlueZ forgets a client that goes away, so a program that crashes leaves no scan
  running.
- **A connection belongs to the whole system.** Two peripherals of one application share it, and
  the last one dropped closes it. A device that was connected before frus asked (a mouse, a
  headset) is left alone. Connecting again while the connection closes waits for the end of it;
  otherwise the new connection would be closed by the old one.
- **The battery service may be missing.** BlueZ may keep it and give the level through
  `org.bluez.Battery1`. frus puts the service `0x180F` back, with its level to read and follow.
- **Calling BlueZ may start it.** Without a radio it declines to start, and the bus waits half a
  minute. frus asks first whether the service is there, then whether the kernel has a radio, and
  answers `Unsupported` at once when neither is.
- **A forgotten device has no object.** BlueZ drops the devices it no longer hears, so an address
  kept from an earlier scan is looked for, for ten seconds, before `NotFound`.

Signals are heard on the connection that also makes the calls. The bus client stops reading once 64
messages wait, and would then never read the answer to a call. What arrives during a call is put
aside, in order, and handled after it.

One thing is left as BlueZ does it: a read of a characteristic that is also followed comes as a
notification too. The guide says so.

## Tests

Eleven tests run against a BlueZ written for them, on a private bus: scanning and filtering, the
radio switched off or missing, the service stopping, reads, writes and refusals, two followers of
the same values, a lost device, shared connections, a device the desktop connected, a forgotten
device, the battery, and two thousand signals during calls. They need `dbus-daemon`, so they are
ignored by default, and CI runs them on Linux.

## On a real radio

Run in WSL with the PC's Intel adapter lent to it, against a small sensor application on an Android
10 phone:

- scanning, with the services, the manufacturer data, the service data and the strength;
- connecting, twelve times out of twelve, in two to five seconds;
- reading, writing with and without an answer, a 200-byte value written and read back;
- following a characteristic, connecting again right after closing;
- the link cut while following (`Disconnected`), the radio switched off during a scan (`Disabled`,
  from the scan and from `availability`), and an address nobody has (`NotFound`).

With another version of the sensor, which also opened a connection from the phone's side, some
connections failed or were lost; one recorded was a radio timeout (reason `0x08`). frus answered
`Disconnected` or `NotFound`.

Not checked: pairing, a device the desktop had connected already (the fake covers it), and a
battery service kept by BlueZ (this version gives it like any other).

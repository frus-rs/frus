# Milestone 904 — Wider permissions

Audit item T-38: `Permission` knew the camera, the microphone, the location and notifications.
Bluetooth scanning on Android 12, a contact picker, a calendar entry, the photo library, a step
counter and a tracker that keeps the location with the screen off each needed a plugin before
they could ask for anything.

## API

`Permission` gains six variants and becomes `#[non_exhaustive]`, so the next one is not a
breaking change:

- `Bluetooth`: finding and connecting to nearby devices.
- `Contacts`: reading the address book.
- `Calendar`: reading and writing the calendar.
- `Photos`: the photo and video library.
- `ActivityRecognition`: the physical activity, for steps and motion.
- `LocationAlways`: the location while the application is in the background.

`Permission::ALL` lists the ten. A `match` outside frus now needs a `_` arm; the widgets example
has one.

## Platforms

- **Android**: the names follow the version (`android_names(permission, sdk)`, tested per
  version). Bluetooth is `BLUETOOTH_SCAN` with `BLUETOOTH_CONNECT` from 31, nothing to ask
  before (the install-time `BLUETOOTH` grants it); the photos are `READ_MEDIA_IMAGES` with
  `READ_MEDIA_VIDEO` from 33, `READ_EXTERNAL_STORAGE` before; the activity is
  `ACTIVITY_RECOGNITION` from 29; the background location is `ACCESS_BACKGROUND_LOCATION` from
  29 and the plain location before. An empty list reads `Granted`, which also replaces the
  notifications' own pre-33 check. From 29 the system will not ask for the background location
  before the location, so a request asks for the location first. The SDK level is read once.
- **The web**: the browser has no question for most of them. Bluetooth is `Granted` where
  `navigator.bluetooth` exists, since the browser asks when a device is chosen; the photos are
  `Granted`, since a page only reads the files the person picks; the contacts, the calendar,
  the activity and the background location are `Unavailable`.
- **Windows** and **Linux**: no contacts, calendar or activity to give, so `Unavailable`. The
  background location reads the location's privacy setting on Windows. Bluetooth and the photos
  are granted, as for any desktop application.
- **macOS**: `Unavailable` for the six for now. Each needs its own framework (CoreBluetooth,
  Contacts, EventKit, Photos, CoreMotion, CoreLocation's always authorisation), and none can be
  tested here.

## The `frus` tool

`[package.metadata.frus.permissions]` takes `bluetooth`, `contacts`, `calendar`, `photos`,
`activity` and `location_always`, each with its reason. They write:

- the `Info.plist` keys `NSBluetoothAlwaysUsageDescription`, `NSContactsUsageDescription`,
  `NSCalendarsUsageDescription` (with iOS 17's `NSCalendarsFullAccessUsageDescription`),
  `NSPhotoLibraryUsageDescription`, `NSMotionUsageDescription` and
  `NSLocationAlwaysAndWhenInUseUsageDescription`;
- the Android permissions for every version: the newer names with the older ones
  (`BLUETOOTH`, `BLUETOOTH_ADMIN`, `READ_EXTERNAL_STORAGE`), since the manifest serves them all.

`location_always` without `location` is an error, because neither platform grants the first
without the second. An unknown key's error now lists the ten.

## Alternatives weighed

- **A `Permission::Other(&str)` for any Android name.** It would cover everything, but the name
  means nothing on another platform and the status could not be honest there. Named variants
  with a status per platform were kept.
- **Asking for the background location on its own.** Android 11 and later refuse to show it
  before the location is granted; asking for both in sequence is what the system documents.
- **Writing only the newest Android names.** The manifest is shared by every version, and an
  Android 11 phone asked for `BLUETOOTH_SCAN` has never heard of it.

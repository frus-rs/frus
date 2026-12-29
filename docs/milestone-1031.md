# Milestone 1031: a plugin names a vendor's Android library

A plugin's Java or Kotlin often sits on a vendor's library: Firebase for push messages, WebRTC for
calls, CameraX. Until now the plugin had to ship it, with everything it depends on: 48 libraries
for Firebase Messaging alone. It now names it, as the vendor's instructions for Gradle do:

```toml
[package.metadata.frus.plugin.android]
maven = ["com.google.firebase:firebase-messaging:24.1.2"]
```

## What the build does

It reads each library's POM (parents, properties, imported bills of materials), follows what runs
with it, honours the exclusions, and keeps the newest of two versions, as Gradle does. Files come
from Google's repository and Maven Central, after those the plugin names in `repositories`, over
`https` only, and are kept in `~/.frus/android/m2`. A version that changes with time is refused.

Then each library's manifest, resources, assets and native code join the package. Two libraries
that declare one element add to each other: Firebase finds its parts that way, each library adding
a line to one service. The code is cut by R8 to what the plugins reach, under each library's own
rules. A plugin's own classes are kept whole, as before. When the application also uses frus's
purchases or SMS codes, Google's libraries for those are resolved together with the plugins', so
that a class is not there twice.

Under hot reload, the engine already runs Gradle: it is given the coordinates.

The other way considered was to run Gradle for the ordinary build too. It would ask every
application's developer for Gradle and a project to keep, which frus avoids.

## `google-services.json`

Firebase reads its project from resources that Google's Gradle plugin makes from this file. frus
makes them from the file beside the application's `Cargo.toml` (or `google-services.<flavor>.json`),
for the application's id.

## A fault found on the way

`frus::platform::android::with_env` promised the activity and gave the `Application`: the library
under winit records that one. A debug build with a Java plugin ended at the first call, on Android's
check of the arguments, and in a release build `getActivity()` was not an activity. It is one now.

## Checked

A throwaway application with a small Java plugin naming Firebase Messaging was built and run on an
Android 14 emulator, with `frus build apk` and with hot reload. The merged manifest names all seven
of Firebase's parts, Firebase starts with the values of `google-services.json`, and the plugin's
calls answer. The libraries add 0.7 MB of code to the package.

The emulator has no Google Play services and the project was made up, so no token was given and no
message came: that waits for a real project.

Nineteen faults put into the code on purpose: the tests caught eighteen, and the last one was in a
line nothing used, now gone. An ignored test resolves and fetches the real library.

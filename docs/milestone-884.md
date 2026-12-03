# Milestone 884 — A plugin's Android library (`.aar`) taken whole

Part of #216. A plugin's `jars` may name an Android library, an `.aar`. Since J862 frus took
its `classes.jar` and nothing else, in `frus build apk` and (since J880) under hot reload. An
`.aar` also holds resources, the manifest entries the library needs, assets, native libraries
and further jars. A library that shows a screen of its own, reads one of its strings, opens one
of its assets or loads its native code failed at run time, and the guide said "an `.aar`'s code
only".

## Objective

An `.aar` a plugin ships works in the application as it would in a Gradle build: its code, its
resources and the `R` class its code reads them through, its manifest's entries, its assets and
its native libraries, in every package frus makes (`frus run --no-hot`, `frus build apk`, a
flavor, `--split-per-abi`, the App Bundle) and under hot reload.

## Design

### Unpacked once (`plugins::aar`)

An `.aar` is unpacked into the system's temporary folder, under a name made from its path, size
and time, by the system's unpacker (`setup::extract`, as for an `.aar`'s code before): a later
build finds it unpacked. `Aar` gives its package (`<manifest package>`), its `res/`, `assets/`,
`jni/<abi>/*.so`, and its code: `classes.jar` and `libs/*.jar` (which were left out before).

### The manifest

`Aar::declarations` reads the library's manifest as a plugin's table would write it: the elements
under `<manifest>` (permissions, features, queries...) and under `<application>` (activities,
services, receivers, providers, meta-data...), each as one element. As Android's manifest merger
does, a relative class name (`.ScanActivity`, `Uploader`) is made whole with the library's
package, on `android:name` of the components and `android:targetActivity`; `tools:` attributes
are dropped, and an element marked `tools:node="remove"` is left out. `uses-sdk` and the
`<application>` element's own attributes are not taken.

`plugins::android::merge` adds them after the plugin's own declarations, so they reach every
manifest frus writes (the plain package's and the hot-reload engine's) with the checks J862
gives the plugin's: `${applicationId}` replaced, two plugins declaring one element differently
reported. What the plugin or the application declares of the same element wins over the
library's, without a conflict: the library's manifest is what Gradle would merge under them.

### The plain package (`app_links::finish_package`, `aapt`)

- **Resources**: each library's `res/` is given to `aapt` after the application's (`-S app -S
  library… --auto-add-overlay`): a resource of the same name is the application's.
- **`R`**: a library's code was compiled against an `R` whose fields are not constants, so it
  reads them at run time. A first pass of `aapt` over the same inputs (`-m -J gen
  --extra-packages <their packages>`) writes their `R.java` with this link's ids, which are
  compiled (`javac`, D8) into one more dex of the package (`aar::r_dex`).
- **Native libraries**: each library's `jni/<abi>/*.so`, for the processors the package holds,
  goes into `lib/<abi>/`; one named like a library of the application's is an error naming both.
- **Assets**: each library's, those the application's assets do not have.

`aar::Taken` records beside the package what was taken (the `R` dex's name, the packages, the
resource folders, the assets), for the packages made again from it.

### The packages made again (`android_pack`, `aapt2`)

A flavor's package, a split per processor and the App Bundle link the resources again with
`aapt2`. With libraries, their compiled resources come first and the application's and the
flavor's are laid over them (`-R`, `--auto-add-overlay`); the link writes the `R` classes again
(`--java --extra-packages`), and the dex recorded is made again from them, so the ids the code
reads are this link's. The libraries' assets go to the APKs (`-A`) and to the bundle's
`assets/`; their native libraries are where the plain package left them.

### Under hot reload

The Gradle plugin J880 writes now hands Gradle the `.aar` itself (`implementation
files("….aar")`), not its `classes.jar`: the Android Gradle plugin merges its resources, manifest,
assets and native libraries and makes its `R` class, as for any Android library. The keep rules
come from all its jars.

## Alternatives weighed

- **`R` classes that look the ids up at run time** (`Resources.getIdentifier`), the same for
  every link. No ids to keep in step between `aapt` and `aapt2`, but every field read costs a
  lookup, a styleable's array needs every attribute's name, and a class's static initializer has
  no context to ask with.
- **Making `aapt2` reuse `aapt`'s ids** (`--stable-ids`). It would keep one `R` dex for every
  package, but depends on the ids `aapt` dumps being complete; linking again and making `R` again
  is what Gradle does for each variant, and costs a second.
- **Fetching a library's dependencies** (its `pom`). That is Gradle's job and needs a
  repository; a plugin ships the libraries its library needs, as the guide says.

## Tests

`frus-cli`:

- `plugins::aar::tests::a_library_s_manifest_becomes_declarations`: an `.aar` made in the test is
  unpacked once (the same folder the second time), its parts found (resources, assets, the native
  library of one processor and none of another, `classes.jar` then `libs/extra.jar`), its
  manifest read into declarations: the permission kept and the one marked `tools:node="remove"`
  left out, `.ScanActivity` and `Uploader` made whole, `tools:replace` dropped, the intent
  filter kept, `${applicationId}` left for the merge; a zip without a manifest named "not an
  Android library".
- `plugins::aar::tests::what_was_taken_is_read_back_beside_the_package`: the record written and
  read back; nothing taken, no record.
- `plugins::android::tests::a_library_s_manifest_is_merged_with_the_plugin_s`: a plugin shipping
  the `.aar` gets the library's permission, feature, activity and service in its merge, no
  conflict, its own provider winning over the library's, and the application's manifest written
  with them.
- `plugins::hot`: the Gradle plugin's tests, unchanged for jars.

## Evidence

An Android library made for the check, `scan.aar` (package `com.acme.scan`): a string resource
`scan_title` ("Title from the library resources"), an asset `scan.txt` ("asset from the aar"),
and two classes compiled against an `R` whose field is not constant, then left out of
`classes.jar`, as a library's build does: `Scanner` (reads `R.string.scan_title` and the asset)
and `ScanActivity` (shows the string), the activity declared in the library's manifest only, as
`.ScanActivity`. J867's `battery_plugin` ships it (`jars = ["android/libs/scan.aar"]`), and its
Java handler logs what `Scanner` reads. On the Huawei STK-L21, from this branch's CLI:

- **`frus run --no-hot`**: `FRUS-884: title=Title from the library resources asset=asset from
  the aar` from process 14628: the library's code read its resource through the `R` class frus
  made, and its asset. `adb shell am start -n
  dev.example.battery_app/com.acme.scan.ScanActivity` opened the library's screen, its manifest
  entry merged with the class name made whole: `ScanActivity shows: Title from the library
  resources`, and the screenshot shows the text.
- **`frus run`** (hot reload): "Into the package, from the plugins' compiled code: scan.aar.";
  the same two lines from process 26873 and the activity opened the same way. The label saved:
  "Patched src\counter.rs in 7.0 s.", `PLUGIN-CHECK a3 aar patched pid=26873 count=30`, the
  library still answering from 26873.

- **`frus build apk --debug --split-per-abi`** (the packages made again with `aapt2`): the
  record beside the package read `r classes3.dex`, `package com.acme.scan`, the library's
  resource folder and the assets; `battery_app-arm64-v8a.apk` installed and started gave the same
  `title=Title from the library resources asset=asset from the aar` (process 31759) and
  `ScanActivity shows: Title from the library resources`: the `R` classes made again from the
  new link read the right ids.

The first hot run failed with `NoClassDefFoundError: com/acme/scan/R$string`: the test library
had no `R.txt`, from which the Android Gradle plugin makes a library's `R` (every `.aar` a
library's build makes has one). With it, as above. frus's own packages make `R` with `aapt` and
need no `R.txt`; the guide says a library made by hand needs one under hot reload.

The first plain run also stopped with "Apostrophe not preceded by \\" from `aapt` on the
library's string: the error comes through whole, naming the library's file and line.

## What is left

- A library's dependencies are not fetched: a plugin ships them as further `jars`.
- `R` is made for the libraries' packages only: a library whose code reads another library's
  `R` through its own package is served, one that names the other's package needs that one
  shipped too (as Gradle would require).

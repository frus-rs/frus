# Milestone 862 — Plugins: the crate convention, and how the build takes it in

Part of #216 (its third point). The first of three steps that finish the issue.

## Objective

J839 built the bridge: Rust can call Java (`with_env`), run on Android's main thread, and be
called back through `java.lang.reflect.Proxy`. What it left out is what makes a platform
capability a **package** someone else can add with one line: a way for a crate to say "my
Android side needs this permission, this receiver in the manifest and this Java; my iOS side
needs this `Info.plist` key and this entitlement", and a build that picks it up from the
dependency graph without the application copying anything into its own manifest.

The owner decided to go ahead with the convention rather than hold the discussion the issue
asked for; this note is the design record, and the issue carries a short summary.

## The convention

A plugin is an ordinary crate. What its platform side needs beside its Rust, it declares in
its own `Cargo.toml`, under `[package.metadata.frus.plugin.<platform>]`:

```toml
[package.metadata.frus.plugin.android]
permissions = ["android.permission.BLUETOOTH_CONNECT"]
# Elements under <manifest>: uses-feature, queries, permission, uses-permission (with
# maxSdkVersion), supports-screens...
manifest = ['<uses-feature android:name="android.hardware.bluetooth" android:required="false"/>']
# Elements under <application>: activity, activity-alias, service, receiver, provider,
# meta-data, uses-library, uses-native-library, property, profileable.
application = [
  '''<receiver android:name="com.acme.ping.PingReceiver" android:exported="false">
       <intent-filter><action android:name="com.acme.ping.PING"/></intent-filter>
     </receiver>''',
  '<provider android:name="com.acme.ping.Files" android:authorities="${applicationId}.ping"/>',
]
java = ["android/java"]          # folders of .java sources
kotlin = ["android/kotlin"]      # folders of .kt sources
dex = ["android/prebuilt.dex"]   # compiled dex
jars = ["android/libs/x.aar"]    # .jar, or an .aar's classes.jar
handler = "com.acme.ping.PingPlugin"   # answers the plugin's named calls (J863)

[package.metadata.frus.plugin.apple]   # iOS and macOS both
info_plist = { NSBluetoothAlwaysUsageDescription = "Finds your tags." }

[package.metadata.frus.plugin.ios]     # iOS only; wins over `apple` for a key in both
entitlements = { "com.apple.developer.nfc.readersession.formats" = ["TAG"] }
swift = ["ios/Sources"]
objc = ["ios/objc"]
frameworks = ["CoreNFC"]
handler = "PingPlugin"                 # a Swift or Objective-C class (J863)

[package.metadata.frus.plugin.macos]   # same keys as ios

[package.metadata.frus.plugin.web]
scripts = ["https://cdn.example/sdk.js"]
handler = "pingPlugin"                 # the name a plugin script registers (J863)

[package.metadata.frus.plugin.windows] # and .linux
files = ["windows/x64/vendor.dll"]
handler = "ping_plugin::windows::handler"
```

- Every path is relative to the crate's `Cargo.toml` and inside it: a published crate carries
  only its own files, so `..` and absolute paths are refused.
- Every key is checked: a misspelt platform or key (`permision`) is an error naming the crate,
  not something silently ignored.
- `${applicationId}` in a manifest entry is the application's id.
- `handler`, on every platform, names the native entry point that will answer the plugin's
  named calls and events once J863 connects them (below): a Java/Kotlin class qualified by its
  package, a Swift or Objective-C class, the name a script registers, a Rust path. J862 reads,
  checks and lists it, so the table has its place before the connector exists.
- **An application carries its own native code the same way**: the same table in its own
  `Cargo.toml`, pointing at its own `android/java`, `ios/` folders. No separate crate needed.

### How the build finds plugins

`frus build` and `frus run` ask cargo which packages the application's build compiles, for
each target it builds (every processor of an APK): `cargo tree -e normal --target <triple> -p
<app>` with the build's features. That resolves features as the build does. `cargo metadata`'s
graph does not: it unifies features across the dev-dependencies and the workspace, so an
optional plugin that only a test helper or a sibling package turns on would be taken in (the
review of #528 caught it; `tests/plugins.rs` holds the case). Normal dependencies only: a dev or
build dependency never ends up in the application. `cfg(target_os = "android")` dependencies
count for Android and not for iOS. The tables themselves come from `cargo metadata
--filter-platform <triple>`, which hands every package's `[package.metadata]` as JSON, read
with the JSON reader frus already has; a package is a plugin when it has the table and the
build compiles it. They are ordered by name, the application last.

No new file format, no registry, no build-script handshake.

### Merging, and conflicts

- **Android manifest**: entries and the manifest are read as XML (a small reader in
  `plugins::xml`), so quotes, spacing around `=` and attribute order do not matter. An element
  is known by its tag and `android:name`, and only a direct child of `<manifest>` or
  `<application>` counts as the same element: an activity's own `<meta-data>` is not the
  application's. The same element declared twice is added once. Two plugins that declare it
  differently stop the build with both texts and both crates:

  ```text
  two plugins declare <meta-data android:name="com.acme.key"> differently:
    left-plugin 0.1.0: <meta-data android:name="com.acme.key" android:value="1"/>
    right-plugin 0.1.0: <meta-data android:name="com.acme.key" android:value="2"/>
  The application chooses by declaring it in its own [package.metadata.frus.plugin.android] `application`.
  ```

  The application's declarations are taken first and win, whether in its own table or already
  in the manifest cargo-apk wrote from its `[package.metadata.android]`: a conflict between two
  plugins is kept until the manifest is written, and only one the application does not settle
  stops the build. Elements without a name (`<queries>`) are kept once per distinct text. A
  permission is the widest declared: one without `maxSdkVersion` over one with, a higher limit
  over a lower; the manifest's own is widened when a plugin needs more of it. An entry must be
  exactly one element of a tag that belongs at its level; a `<service>` in `manifest` is told it
  goes in `application`.
- **Apple**: `apple`, then the platform's own table over it, per plugin. Across plugins a key
  with the same value is taken once; lists are joined (`UIBackgroundModes`: one plugin plays
  audio, another follows the location); any other difference stops the build, naming both. The
  application's declarations are taken first and win, and so do the usage strings of its
  `[package.metadata.frus.permissions]`, settling two plugins that disagree on the key. The keys
  frus writes itself (`CFBundleIdentifier`, versions, minimum OS...) are refused.
- The plugins' tables are read **before** cargo-apk compiles, so a mistake in one costs a
  second. A conflict between two plugins is judged once cargo-apk has written the manifest,
  which may settle it; `frus plugins` reports it at once.

### What the build does with it

- **Android** (`frus build apk|appbundle`, `frus run -d android`): after cargo-apk writes the
  package, frus already makes it again around its own activity (J801), billing (J807) and job
  service (J828). The plugins' permissions and elements are merged into that manifest, and
  their code is compiled and added as dex files numbered after frus's own (`classes2.dex`,
  `classes3.dex`...; native multidex, every supported Android). The split APKs and the App
  Bundle (`android_pack`) carry the same files.
- **macOS** (`frus build desktop`, `frus run`, the installer): the merged keys go into the
  bundle's `Info.plist`, the merged entitlements into `<name>.entitlements`, which `codesign`
  is given. That signature is for this machine alone (ad hoc), and macOS refuses to start a
  program signed so that claims an entitlement only a provisioning profile grants
  (`com.apple.developer.*`, `aps-environment`, `keychain-access-groups`...), though `codesign`
  succeeds: those are left out of the ad-hoc signature, with a warning naming them.
- **iOS**: frus does not build for iOS yet (#19). The merge and the iOS `Info.plist` are
  written and tested (`bundle::info_plist_for(Platform::Ios, ...)`), and `frus plugins ios`
  prints the keys and the entitlements file the bundle will take in. The iOS build step, when
  #19 lands, calls the same functions.
- **`frus plugins [<platform>]`** lists every plugin of the graph for a platform and what the
  build merges, and reports a conflict exactly as the build would.

### Finding a plugin's classes from Rust

The plugins' classes are in the package, loaded by the application's class loader. JNI's
`FindClass` from a thread Rust started looks with the system class loader and cannot see
them, which is the classic trap. `frus::platform::android::app_class(env, activity, name)`
asks the activity's class loader instead; `with_env` + `app_class` + `call_static_method` is
the whole Rust side of a call into plugin Java.

## The decision: who compiles a plugin's Java and Kotlin

A published plugin must work for a consumer who has no JDK.

**Chosen: frus compiles the plugin's sources when it builds the application**, with the JDK it
already needs. Building any Android package already runs Java: `apksigner` and `d8` are Java
programs, and `setup::java` finds a JDK or installs one into `~/.frus/jdk` (the "CLI installs
what it needs" rule). A full JDK has `javac`, so Java costs the consumer nothing more. For
Kotlin, frus fetches the Kotlin compiler (2.1.21, about 86 MB, once) into `~/.frus/tools` the
first time a plugin has `.kt` sources, and compiles with it on the same JDK; Java and Kotlin
in one plugin can call each other. The archive is checked against the SHA-256 JetBrains
publishes beside it (a pure-Rust SHA-256: the tool takes no dependency for it), unpacked into a
folder of its own, renamed into place and marked whole by a file written last; two builds that
need it at once take turns on a lock. The source lists go to `javac` and the Kotlin compiler in
argument files, past Windows' 32 KB command line. The code is compiled for the application's
`min_sdk_version`. Then:

- Java only: D8 turns every class, jar and prebuilt dex into dex files.
- With Kotlin: R8 does, keeping every class the plugins wrote or shipped whole (a class Rust
  calls by name must never be removed) and only what they reach of the Kotlin standard
  library. The test plugin (two Java classes, one Kotlin object using `listOf` and
  `joinToString`) made a 13 KB dex, its Kotlin standard library part included, where the
  standard library's jar alone is 1.7 MB.
- The result is kept in the target directory with a fingerprint of every input (path, size,
  time) and of the tools: a rebuild with no change to a plugin's sources does not run them.

**Prebuilt code is accepted too** (`dex`, `jars`, `.aar`): a plugin whose Java comes from a
vendor's SDK ships the jar, and a plugin author who wants nothing compiled can ship a dex.

### Alternatives weighed

- **The plugin compiles its own Java in `build.rs`** (what the J791 template does, and what
  frus-shell does for its own bridges): javac + d8 in the build script, the dex
  `include_bytes!`-ed and loaded with an `InMemoryDexClassLoader`. It works with plain
  `cargo apk`, but a class loaded that way is not in the package: the system can never make it
  from the manifest, so **no service, receiver, activity or provider** — the very thing #216
  needs. It also needs `ANDROID_HOME` and a JDK in the environment of every `cargo build`, and
  `InMemoryDexClassLoader` needs Android 8. Kept for what it is good at: a crate that only
  needs plain classes and must also work under bare `cargo apk`.
- **Prebuilt dex only, made by the plugin's author at publish time.** Consumers need nothing,
  but the dex and the sources drift, every author needs the Android toolchain to publish, a
  reviewer cannot read what is shipped, and Kotlin's standard library would be duplicated in
  every plugin's dex. Accepted as an option (`dex`), not the rule.
- **Gradle** (an Android library project per plugin, the way most cross-platform toolkits do
  it): the full Android ecosystem (Maven dependencies, resources, manifest merger), at the cost
  of a Gradle install, a 1 GB cache, minutes of configuration per build, and a second build
  system next to cargo. frus's builds are Gradle-free on purpose; the hot-reload engine is the
  one exception, and only for its own project.
- **A `build.rs` handshake** (`cargo:rustc-env` / `DEP_*` variables, or files written to
  `OUT_DIR` that frus collects): needs a build script in every plugin, and `DEP_*` only reaches
  direct dependents. `cargo metadata` gives every package's table, for the exact graph and
  features, with no code run.
- **A `frus.toml` beside the crate's `Cargo.toml`**: one more file to package and keep in sync;
  `[package.metadata]` is where cargo already keeps tool configuration (cargo-apk's own tables
  live there).

## Tests

- `plugins::tests`: every platform's table read; mistakes named (unknown platform or key,
  `..` and absolute paths, a permission without a dot, a null in a plist value); the walk over a
  cut-down `cargo metadata` follows normal dependencies only (dev and build ones left out),
  transitively, from any package, the application last.
- `plugins::android::tests`: entries reach the manifest once (whitespace ignored, permissions
  deduplicated, `${applicationId}` replaced, applied twice = applied once); two plugins that
  differ stop the build naming both; the application's table and the manifest cargo-apk wrote
  win; a permission written as an element is the element's; an entry is one element of its
  level; elements are found by tag and name (`<services>` is not `<service>`).
- `plugins::apple::tests`: `apple` + `ios`/`macos` per plugin, lists joined, integers and reals,
  entitlements file; conflicts named; the application chooses; frus's own keys refused.
- `tests/plugins.rs` runs `frus plugins` on applications made in a temporary directory, with
  cargo's real graph: a plugin reached through another only on Android, a dev dependency left
  out, iOS keys joined, a conflict and a typo both reported with their crates.
- `main::tests`: `frus plugins`, `frus plugins ios`, `frus help plugins`, a wrong platform.

## Device check

A third-party plugin crate, `ping-plugin`, made outside the repository with no change to frus:
two Java classes (`Ping`, called from Rust; `PingReceiver`, a `BroadcastReceiver`), one Kotlin
object they both call, and in its `Cargo.toml` a permission (`BLUETOOTH`), a `<uses-feature>`,
the receiver with its intent filter, and a `<meta-data>` whose value uses `${applicationId}`;
for iOS, an `Info.plist` key and an NFC entitlement. An application made with `frus create`
added it as one path dependency.

- `frus plugins` and `frus plugins ios` listed it and the merged manifest lines, `Info.plist`
  key and entitlements file.
- `frus build apk --debug` compiled the Java and Kotlin ("Compiling the plugins' Android code
  (ping-plugin)…"): `classes2.dex`, 13 KB, holding `Ping`, `PingKotlin`, `PingReceiver` and the
  few Kotlin standard library classes they reach. `aapt dump xmltree` of the APK shows the
  permission, the feature, the receiver with its action, and the meta-data with
  `hello from dev.example.pingapp`.
- On the phone (Huawei STK-L21, Android 10), installed with `adb install -r`:
  `adb shell am broadcast -a dev.example.ping.PING -n dev.example.pingapp/dev.example.ping.PingReceiver`
  logged `PingReceiver got dev.example.ping.PING: Kotlin says hi to the receiver`. The system
  made the receiver from the manifest entry, from the package's own dex, and its Java called
  the Kotlin. `dumpsys package` lists the receiver's filter and
  `android.permission.BLUETOOTH: granted=true`.
- Not seen: the application's own window. The phone was locked with a PIN, so the activity
  never drew a frame, and the Rust side of the call (`with_env` + `app_class` +
  `Ping.hello`, shown on screen and logged as `PING-PLUGIN:`) did not run. It is compiled and
  linted for Android (`clippy --target aarch64-linux-android`).

## What is left

- **Swift and Objective-C sources, frameworks** are read, checked and listed, not compiled or
  linked: that needs a Mac (CI has one) and is J863's, with the iOS bridge helpers.
- **Web `scripts` and desktop `files`** are read, checked and listed; adding them to the page and
  beside the program is J863's.
- **Android resources from an `.aar`** (layouts, strings): only its `classes.jar` is used. An aar
  whose code needs its resources needs `aapt2` linking with the application's; not done.
- **Maven dependencies** (a plugin that needs `androidx.core`): a plugin ships the jar for now.
- **Hot reload on Android** builds through the dx engine's Gradle project, which does not take
  the plugins' manifest entries or code yet: `frus run -d android --no-hot`, or a build, does.
- **The iOS bundle step** itself (#19).

## The rest of #216

- **J863 — a named, typed call connector between native code and Rust, on all six
  platforms**: the equivalent of a method channel and an event channel, typed.
  - Rust side: `plugin.invoke("name", &args).await -> Result<T, PluginError>` with serde
    types, and `plugin.events("name")` as an async stream.
  - Native side: the plugin's `handler` (the key J862 reserves) registers its handlers in
    Kotlin or Java, Swift, Windows (C# / C++ or Rust) and JavaScript, without writing JNI or
    `objc2`: frus ships the small runtime on each side (Java/Kotlin in the dex frus already
    carries, a Swift package, a JS module) that receives a call by name and answers it.
  - A compact binary codec on the wire, typed errors that cross it (a native exception arrives
    as `PluginError` with its class and message), calls answered on the thread the native API
    wants and delivered back to the interface's thread.
  - Ideally one Rust declaration (a macro over a trait) generates both sides, the Rust client
    and the native stubs to fill in, so names and types cannot drift.
  - The direct calls of J839 (`with_env`, `app_class`, `objc2`, `web_sys`) stay available for
    hot paths.
- **J863 — the bridges and the template on six platforms.** iOS/macOS: an `objc2` re-export,
  a main-thread helper, the current `UIViewController` / `NSWindow`, delegate callbacks (a
  Rust object that implements an Objective-C protocol), and Swift/ObjC compiled from the
  `swift`/`objc` keys and linked, `frameworks` linked. Windows: the `HWND`, a `windows` crate
  re-export, WinRT async to a Rust future. Linux: the display connection, D-Bus. Web `scripts`
  added to the page in `frus run -d web` and `frus build web`; desktop `files` placed beside
  the program and in the installers. The `frus create --template plugin` template filled in for
  all six using this convention (its Java moves from `build.rs` to the `android` table), with
  one real plugin — battery level — answering on each.
- **J864 — the guide and the proof.** "Write, test and publish a plugin": the convention, the
  threading rules, testing a plugin's Rust on the desktop and its platform side on a device,
  versioning, `cargo publish` (what `include` must keep: the `android/`, `ios/` folders), a
  plugin's README template. The battery plugin run in a browser and on the phone, published (or
  dry-run) to crates.io, and a fresh application that adds it with one `cargo add` and nothing
  else.

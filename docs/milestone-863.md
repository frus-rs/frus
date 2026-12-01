# Milestone 863 — Plugins: named, typed calls to a plugin's native side, on six platforms

Part of #216. The second of three steps that finish the issue (J862 the convention, J863 the
connector, J864 the guide and the proof on devices).

## Objective

J862 let a crate declare its platform side in its `Cargo.toml` and made the build take it in.
What a plugin's Rust still had to do to *talk* to that side was the hard part: JNI by hand on
Android (classes, signatures, local references, exceptions), `objc2` messages on Apple systems,
`web_sys` / `js_sys` reflection in the browser. This milestone builds the connector the
reference's plugins are known for, a **method channel and an event channel**, typed:

```rust
static PLUGIN: Plugin = Plugin::new(env!("CARGO_PKG_NAME"));
let battery: Battery = PLUGIN.invoke("battery", &()).await?;      // a serde type, or PluginError
let mut changes = PLUGIN.events::<Battery>("changed");             // a Stream, on the UI thread
```

and, on each platform, a small runtime the plugin author writes against instead of the
bridge: `FrusPlugin` in Java/Kotlin, `FrusPluginHandler` in Swift, a plain object in
JavaScript, a Rust `Handler` or a C library on the desktops. The `handler` key J862 reserved
names that class or object.

## Design

### The Rust side (`frus_shell::plugin`, `frus::plugin`)

- `Plugin` is a `const`-constructible name (the package's), optionally with a Rust handler
  (`with_handler(fn() -> Box<dyn Handler>)`) for platforms whose side is Rust.
- `invoke(method, &args) -> Invoke<T>`: the call is made at once; `Invoke` is a named future,
  awaited anywhere. The answer travels back through `platform::channel` (J839), so a native side
  answering from any thread wakes the awaiting task, and that wake asks the window for a frame.
- `events::<T>(name) -> Events<T>`: `next().await` and `futures_core::Stream`. The first
  subscriber to `(plugin, event)` calls the side's `listen` with an `EventSink`; dropping the
  last calls `cancel`. Every subscriber gets every item (fan-out under the registry's lock, sent
  outside it). An `end` from the side ends every subscriber's stream, and the next subscriber
  starts the side again.
- `PluginError { code, message, details: Value }` with frus's own codes as constants:
  `unavailable`, `unimplemented`, `codec`, `cancelled`, `exception`, `unsupported`.
- **Who answers**: a handler `register`ed (tests, or a plugin registering itself), else the
  plugin's own `with_handler`, else the platform's runtime (Android, Apple, web). Found once, on
  the first call, and kept.
- **Nothing hangs.** A `Reply` dropped unanswered answers `cancelled`; dropped while unwinding
  (the handler panicked) it answers `exception`. Java's `PluginResult` and Swift's
  `FrusPluginResult` do the same from their finalizer / `deinit`. A second answer is ignored.
- `register` exists for tests: the template's `tests/plugin_test.rs` stands a Rust handler in
  for the phone, so the typed API is tested on any computer.

### The wire

`Value` is the shared shape (null, bool, i64, f64, text, bytes, list, map), converted from and
to `serde` types by a `Serializer`/`Deserializer` of our own (struct → map keyed by field,
unit variant → its name, other variants → `{name: content}`, `None` → null; a `u64` past
`i64::MAX` is refused, not wrapped; an integral float is accepted for an integer, because
JavaScript's numbers are floats).

The **binary codec** (`plugin::codec`): a version byte (1), then tagged values; integers as
zigzag LEB128 (`42` is 3 bytes with its tag and version), floats 8 bytes little-endian, lengths
as varints. The reader refuses a newer version by name ("a message of version 2; this side
reads up to version 1"), unknown tags, lengths past the end (never trusted for an allocation),
nesting deeper than 128, trailing bytes. The same format is written by `PluginCodec.java` and
`FrusPluginCodec` in Swift, and by a C library behind `CHandler`; a test pins the exact bytes
(any change is a new version).

In the browser the values are converted to JavaScript values directly (`Uint8Array` for bytes,
`BigInt` past 2^53, an object for a text-keyed map), with no encoding step: one thread, one
heap, and decoding in JS would only cost.

### Android

- `dev.frus.plugin.{FrusPlugin, PluginCall, PluginResult, PluginEventSink, PluginCodec,
  PluginRuntime}` live as Java sources in `crates/frus-cli/java/dev/frus/plugin/`. `frus build`
  compiles them first, with the plugins' code, into the package's dex, and every plugin's Java
  and Kotlin compiles against them (they are on the class path). They are kept whole by R8's
  rules like every class a plugin ships.
- They are **sources compiled per build, not a prebuilt dex**: a plugin's classes extend
  `FrusPlugin`, so the classes must be on `javac`'s class path, and in the package's own dex,
  loaded by the application's class loader (frus-shell's bundled dex is loaded by an
  `InMemoryDexClassLoader` the package's classes cannot see).
- The `handler` becomes `<meta-data android:name="dev.frus.plugin.<plugin>"
  android:value="<class>"/>` in the merged manifest; `PluginRuntime` reads it and makes the
  class once. A plugin with only a `handler` (its code in a jar) still gets the runtime.
- Rust loads `PluginRuntime` through the activity's class loader (`app_class`), registers its
  two natives (`nativeReply`, `nativeEvent`) once, and calls the static `invoke` / `listen` with
  the encoded arguments and a call number. Calls run on Android's main thread
  (`Handler(Looper.getMainLooper())`), which is what Android's APIs want; answers come back
  from any thread.

### iOS and macOS

- `crates/frus-cli/swift/FrusPluginRuntime.swift`: `FrusPluginHandler` (an `@objc` protocol:
  `handle(_:result:)`, optional `listen(_:sink:)`, `cancel(_:)`), `FrusPluginCall`,
  `FrusPluginResult`, `FrusPluginEventSink`, the codec, and `FrusPluginRuntime`.
- `frus build` on a Mac (`plugins::swift`) writes a **registry** (`frusPluginHandlers`: each
  plugin's name to `{ BatteryPlugin() }`), so a misnamed Swift handler is a compile error;
  an Objective-C handler is found with `NSClassFromString`. `swiftc` compiles runtime,
  registry and every plugin's Swift into one static library (module `FrusPlugins`, its
  Objective-C header written for the `.m` files), `clang` the `.m` files, `libtool` joins them.
  The library is named by a hash of its bytes, and the program built with `cargo rustc --bin
  <app> -- -C link-arg=...` (`-force_load`, Swift's library folders, `-framework` per
  framework): only the program is linked again, and a changed library changes the link line.
  The inputs are fingerprinted, so an unchanged plugin is not compiled again.
- Rust reaches `FrusPluginRuntime` **by name** through the Objective-C runtime and hands it two
  C function addresses for the answers: neither side needs the other's symbols at link time, so
  a program built without plugins (or with plain `cargo build`) links, and answers
  `unavailable`.
- Not compiled here (no Mac): the command lines are unit-tested; a test that really compiles
  the runtime with the template's battery plugin runs on a Mac only, so CI's macOS job compiles
  it (`plugins::swift::tests::on_a_mac_the_runtime_and_the_battery_plugin_compile`). The
  Rust side is checked for `aarch64-apple-ios` and `aarch64-apple-darwin`.

### The web

`frus run -d web` and `frus build web` add each plugin's `scripts` at the end of the page's
`<head>` (an address as it is; a file of the plugin served under `frus-plugins/<plugin>/`,
copied into the site or served from the target directory), and one inline script recording
`globalThis.__frusPlugins[plugin] = handler`. Rust finds the object, calls the method of the
call's name with the arguments, awaits a returned promise, and turns a thrown `{code,
message, details}` (or an `Error`) into `PluginError`. `listen(event, sink)` gets a sink of
three closures (`success`, `error`, `end`) and returns its stop function.

### Windows and Linux

The side is Rust: a `Handler` given to `Plugin::with_handler`, or `CHandler` for a C, C++ or
C# (Native AOT) library: `<prefix>_call(method, args, len, call, reply)` and optional
`_listen` / `_cancel`, in the same wire format, linked (`from_fns`) or loaded at run time
(`load`, `LoadLibraryW` / `dlopen`, looked for beside the program, then in
`../lib/<program>/` where a Linux package installs a plugin's files). Streams handed to a C
library are numbers, not pointers: an emit after `cancel` finds nothing.

`files` are placed beside the program by `frus build desktop`, the copy `frus run` starts and
the installers (NSIS and MSIX beside the program; `.deb`, `.rpm`, AppImage in
`usr/lib/<program>/`). Two plugins shipping a file of one name stop the build, naming both.

### Under hot reload

`frus run` patches a debug build by default, and the hot-reload engine builds the desktop
program itself: it neither places a plugin's `files` beside it nor compiles and links its Swift.
A plugin answering through `CHandler::load` or a Swift side would answer `unavailable`. So a
desktop run whose plugins have such a side (`plugins::desktop_native_sides`) restarts to reload
instead, and says so; `--hot` asked for explicitly is an error naming the plugins. Android's
hot reload builds through the engine's Gradle project, which does not take plugins either
(J862's note: `--no-hot`). The web's hot run serves the plugins' scripts like the plain one.

### Review fixes

- The event streams handed to C sides are forgotten by number, the one this side was given:
  stopping one plugin's `changed` no longer drops another plugin's stream of the same name,
  and a stream the C side ends itself is forgotten too.
- Starting and stopping a side is ordered per `(plugin, event)` by a lock of its own (never the
  registry's, which a side's emit takes): a last subscriber leaving while a first one arrives
  leaves the side started, and a failed start ends every subscriber that joined while it was
  being started. A Rust side's `listen` must not subscribe to its own event (it would wait on
  that lock).
- `from_js` refuses an object that contains itself and nesting deeper than 128, as the codec
  does; a script's `listen` that throws, or a stream the script ends, lets its sink go (after
  the call returns: a closure is not dropped while it runs).
- `PluginCodec.java`'s length check divides instead of multiplying (no overflow); iOS's
  `rootViewController` may be nil; a call posted while Android's main looper quits is answered
  `cancelled`. A main thread that stays busy delays the answer without a timeout, as on every
  platform: documented on `PluginRuntime`.

### Bridge helpers

- `frus::platform::windows`: `windows`, `windows_core`, `windows_future` re-exported; `hwnd()`;
  `winrt(IAsyncOperation<T>)`, a future completed through `SetCompleted` and the channel.
- `frus::platform::apple`: `objc2`, `objc2_foundation` re-exported; `is_main_thread`,
  `run_on_main_thread` (GCD's main queue); `key_window()` (macOS), `root_view_controller()`
  (iOS, through what it presents); `view()`; a delegate written with `objc2::define_class!`
  in the rustdoc.
- `frus::platform::linux`: `display()`, the X11 or Wayland display and window.
- The shell keeps the window it makes (`platform::window_made`) for these.

## Alternatives weighed

- **JSON text on the wire.** Every runtime has a parser, but it is slower, larger (a float as
  text), has no bytes, and loses the integer/float distinction the reference's codec keeps.
  Rejected, as the issue asked.
- **One codec on the web too.** The page has one heap: encoding to bytes to decode them in
  JavaScript is pure cost. Values convert directly.
- **Java values through JNI field by field** instead of bytes. Many JNI calls per value, each a
  local reference; one `byte[]` each way is cheaper and the same in every language.
- **A prebuilt dex for the Android runtime.** The plugins' classes extend it, so it must be on
  the compiler's class path anyway; compiling ~10 KB of Java once per changed build is free,
  and the runtime always matches the frus that builds the app.
- **Linking Swift symbols directly** (`extern "C"` from Rust to `@_cdecl` Swift). A program
  without the library would not link. The Objective-C runtime lookup plus function addresses
  avoids any link-time dependency.
- **Handlers registered from Rust code on every platform** (the plugin naming its Java class
  in Rust). It would make `handler` redundant; keeping the names in the table lets the build
  check them (a Swift registry that does not compile, a manifest entry the runtime reads) and
  `frus plugins` list them.
- **A macro generating both sides** from one declaration. Left for J864 (below): the runtime
  had to exist first, and the declaration's shape is clearer once real plugins use it.

## Tests

- `plugin::codec`: every value round-trips; the bytes are pinned; a newer version is refused
  by name; broken messages (truncated, lying lengths, unknown tags, 1000 nested lists, a varint
  past 64 bits, trailing bytes) are errors, not panics; errors round-trip.
- `plugin::serde_value`: structs, enums of each shape, options, tuples, maps, bytes through
  `Value` and the wire; what other languages send (integral floats, hand-made maps); what does
  not fit is a `codec` error.
- `plugin::tests`: typed answers, from the calling thread and from another; errors with their
  details; a dropped reply answers `cancelled`, a panic `exception`; no side is `unavailable`
  naming the plugin; `with_handler` made once and overridden by `register`; 8 threads × 50
  calls each get their own answer; events in order with an error then the end; listen at the
  first subscriber, cancel after the last, fan-out to two, restart after; a missing side or
  event ends the stream with the reason; an event from a system thread wakes a task of the
  interface's thread through the frame wake; a C side through the wire format (calls, an
  error, events from another thread, the end); a library that is not there; a byte side's
  answer reaches its call once.
- `frus-cli`: `plugins::web` (tags, addresses escaped, the handler map, files placed, scripts
  outside the crate or missing refused), `plugins::desktop` (placed by name, clashes named,
  missing files), `plugins::swift` (registry, Swift targets, the swiftc / clang / libtool
  plan, link arguments; the real compile on a Mac), `plugins::android` (handler meta-data),
  `create` (the plugin template: every side, its tables, no build script).
- The template's own tests: `plugin_test.rs` with a stand-in phone; `this_computer_test.rs`
  asking this computer's side.

## Device evidence

A plugin and an application made outside the repository with the CLI of this branch, no change
to frus between them: `frus create battery_plugin --template plugin --org dev.example`, then
`frus create battery_app`, whose `Cargo.toml` gained one line, `battery_plugin = { path =
"../battery_plugin" }`, and whose screen calls `battery_plugin::battery()` and shows
`battery_plugin::battery_changes()`, logging each as `BATTERY-PLUGIN`.

- **Windows** (`frus build desktop`, the program started): the window shows
  `invoke("battery"): 80 % (Charging)` and the first event; the log has
  `BATTERY-PLUGIN invoke: 80 % (Charging)` and `BATTERY-PLUGIN event: 80 % (Charging)`
  (`GetSystemPowerStatus`, the Rust side).
- **Android** (`frus build apk --profile`, installed with `adb install -r` on the Huawei
  STK-L21, Android 10, unlocked this time): "Compiling the plugins' Android code
  (battery_plugin)…", `classes2.dex` of 15 KB (the runtime and the plugin's class), and in the
  manifest `<meta-data android:name="dev.frus.plugin.battery_plugin"
  android:value="dev.example.battery_plugin.BatteryPluginPlugin"/>`. Launched: logcat
  `BATTERY-PLUGIN invoke: 100 % (Full)` and `BATTERY-PLUGIN event: 100 % (Full)` (the sticky
  `ACTION_BATTERY_CHANGED` through the Java receiver), and the screen shows both. The whole
  path ran: Rust → JNI → `PluginRuntime` → main thread → the plugin's Java → `nativeReply` /
  `nativeEvent` → the interface's thread.
- **The web** (`frus build web --profile`, the site served on localhost, headless Edge): the
  page carries `<script src="./frus-plugins/battery_plugin/web/battery_plugin.js">` and the
  handler map; the console has `BATTERY-PLUGIN invoke: 93 % (Charging)` and
  `BATTERY-PLUGIN event: 93 % (Charging)` (`navigator.getBattery`).
- **iOS and macOS**: `cargo check -p frus-shell --target aarch64-apple-ios` and
  `--target aarch64-apple-darwin` pass. CI's macOS job (Test, macos-latest, on the PR's
  first push) ran `plugins::swift::tests::on_a_mac_the_runtime_and_the_battery_plugin_compile`:
  swiftc compiled the runtime, the registry and the template's battery plugin (IOKit) into
  `libFrusPlugins-<hash>.a`, and the test passed in 9.3 s. The library has not been linked
  into a running program yet. In the same job, a program with no Swift runtime linked
  answered `unavailable`, as it should; the message now names the plugin.
- **Linux**: the Rust side reads `/sys/class/power_supply`; compiled by CI's Linux job, not run
  on a Linux machine with a battery.

## What is left (J864)

- **The macro**: one Rust declaration (`trait Battery { async fn battery() -> Battery; event
  changed: Battery; }`) generating the Rust client and stubs for Kotlin, Swift and TypeScript,
  so names and types cannot drift. The runtime is what it would generate calls to.
- **Swift on a Mac**: compiled only by CI's macOS job; never run. The macOS link line
  (`-force_load`, Swift's library folders) is untested against a real program; iOS has no frus
  build yet (#19), so its side is compiled by nothing but that test.
- **Hot reload with a plugin's native side**: on Android the engine's Gradle project does not
  take the plugins' code or manifest (`--no-hot`); on the desktops a run with plugin files or
  Swift restarts to reload instead of patching. Teaching the engine's builds to take them in
  is left.
- The guide "write, test and publish a plugin", the crates.io dry run, and a fresh
  application adding the published plugin with one `cargo add`.

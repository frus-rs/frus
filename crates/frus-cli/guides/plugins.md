# Plugins: write, test and publish one

A capability frus does not wrap (a sensor, a vendor's SDK, a system service) comes from a
**plugin**: a crate the application adds as one dependency, with a side in each platform's own
language. The application calls it in Rust, by name, with typed arguments and answers; the
plugin's Java, Kotlin, Swift, JavaScript or Rust answers. `frus build` and `frus run` take the
plugin's native code, manifest entries and scripts in from the dependency graph: nothing is
copied into the application.

This page makes one from start to end: the battery plugin `frus create` writes.

## Making one

```sh
frus create battery_plugin --template plugin --org com.example
```

```text
battery_plugin/
  Cargo.toml                 the tables naming each platform's side
  src/lib.rs                 the types and the declaration
  src/windows.rs, linux.rs   the desktops' sides, in Rust
  src/desktop.rs             what those two share
  android/java/com/example/battery_plugin/
    BatteryPluginApi.java      written from the declaration (frus plugins stubs)
    BatteryPluginAndroid.java  the Android side
  apple/
    BatteryPluginApi.swift     written from the declaration
    BatteryPluginApple.swift   the iOS and macOS side
  web/
    BatteryPluginApi.d.ts      written from the declaration
    battery_plugin.js          the web side
  tests/                     the Rust, tested on this computer
  examples/demo.rs           what this computer answers
```

An application adds it with one line, and nothing else:

```sh
cargo add --path ../battery_plugin
```

## Declaring the calls and events

A plugin's calls and events are written **once**, as a Rust trait under `#[frus::plugin]`:

```rust
use serde::{Deserialize, Serialize};

/// The battery, as every platform reports it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Battery {
    /// From 0.0 (empty) to 1.0 (full).
    pub level: f64,
    pub state: BatteryState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatteryState {
    Charging,
    Discharging,
    Full,
    Unknown,
}

/// The device's battery.
#[frus::plugin]
pub trait BatteryApi {
    /// The battery, now.
    async fn battery() -> Battery;

    /// Asks the system to save power, for `minutes`.
    async fn save_power(minutes: u32, reason: Option<String>);

    /// The battery each time it changes.
    #[event]
    fn battery_changes() -> Battery;
}
# fn main() {}
```

- A **call** is an `async fn` without `self`. Its name is the method's name on the wire, its
  parameters travel as a map keyed by their names, and it answers its return type (nothing
  when it has none). Every call can also answer an error, a `PluginError`: declare `-> T`, not
  `-> Result<T, _>`.
- An **event** is an `#[event] fn` without parameters, returning the type of its values.
- The application gets a function per call and per event, `PLUGIN` (the plugin, named after
  its package), and the trait itself becomes the contract of a side written in Rust:

```rust
# use serde::{Deserialize, Serialize};
# #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
# pub struct Battery { pub level: f64 }
# #[frus::plugin]
# pub trait BatteryApi {
#     async fn battery() -> Battery;
#     async fn save_power(minutes: u32, reason: Option<String>);
#     #[event]
#     fn battery_changes() -> Battery;
# }
async fn show() -> Result<(), frus::plugin::PluginError> {
    let now: Battery = battery().await?; // an `Invoke<Battery>`, awaited
    save_power(30, Some("the trip home".into())).await?;
    let mut changes = battery_changes(); // an `Events<Battery>`, a stream
    while let Some(next) = changes.next().await {
        println!("{:?}", next?);
    }
    # let _ = now;
    Ok(())
}
# fn main() {}
```

The types are `serde` types, and each has one shape on every side:

| Rust | Java | Swift | TypeScript |
| --- | --- | --- | --- |
| `bool` | `boolean` | `Bool` | `boolean` |
| `i8` … `i32`, `u8` … `u32` | `long` | `Int` | `number` |
| `i64`, `u64`, `isize`, `usize` | `long` | `Int` | `number \| bigint` (a `BigInt` past 2^53) |
| `f32`, `f64` | `double` | `Double` | `number` |
| `String`, `char` | `String` | `String` | `string` |
| `serde_bytes::ByteBuf`, or `Vec<u8>` with `#[serde(with = "serde_bytes")]` | `byte[]` | `Data` | `Uint8Array` |
| `Option<T>` | `T`, null | `T?` | `T \| null` |
| `Vec<T>`, `VecDeque<T>`, `[T; N]`, sets | `List<T>` | `[T]` | `Array<T>` |
| `HashMap<String, T>`, `BTreeMap<String, T>` | `Map<String, T>` | `[String: T]` | `Record<string, T>` |
| a struct with named fields | a nested class | a nested struct | an interface |
| an enum of plain variants | a nested enum | a `String` enum | a union of strings |
| an enum whose variants carry data | an abstract class, a nested class per variant | an enum with associated values | a union of the variants' forms |
| a field with `#[serde(flatten)]` | a field of the struct's type (or a map) | the same | `extends` the struct (or any key) |
| `()` | `Void` | `Void` | `null` |

`#[serde(rename)]`, `rename_all` and `rename_all_fields` are followed: a field's name on the
wire is what the other sides read. An enum's variants may carry data (`Circle(f64)`,
`Pair(i32, String)`, `Rect { w: u16, h: u16 }`), tagged as `serde` tags them: by default
`{"Circle": 2.5}` (a plain variant is its name, `"Point"`); with `#[serde(tag = "kind")]`
`{"kind": "Rect", "w": 3, "h": 4}`; with `tag` and `content` `{"t": "Circle", "c": 2.5}`;
`#[serde(untagged)]` writes the data alone (`2.5`, `null` for a plain variant), and every side
reads it as `serde` does: the first variant, in the order declared, whose shape takes the value.
In Java each variant is a class nested in the enum's (`Shape.Circle`, its value in `value`, a
tuple's in `value0`, `value1`...), in Swift a case with associated values (`.rect(w:h:)`).
A `#[serde(flatten)]` field lends its struct's entries to the outer map, or (a map of text keys)
takes the entries no other field does; a flattened enum lends its tag, or by default its one
entry (`{"name": "a", "Level": 3}`). What has no shape on the other side is an error naming
it, at compile time (a tuple, `i128`, a reference, a `Result`, a generic type) or when the
stubs are written (a tuple struct, a tuple variant under `tag` alone, a flattened untagged enum,
which has no key of its own, two flattened enums in one map, a flattened enum beside a
flattened map). The plugin's own types must be declared in its `src/`. An untagged enum's
variants are told apart by their shape only: the other sides do not check an integer's width
(`u8` against `300`) as Rust does. A field the Rust side may leave out
(`#[serde(default)]`, `skip_serializing_if`, `skip_serializing`) reads as its type's default on
the other sides (null, zero, empty), and is optional in TypeScript.

Names are free: a parameter may be called `answer` or `call`, a raw identifier (`r#type`) is
its plain name on the wire and in every language. Two names another language spells alike
(`level_2` and `level2`, both `level2` in Java and Swift) are refused, naming both. A declared
function takes `///` comments and nothing else: a `#[cfg]` or `#[deprecated]` would hold for
the Rust side only while the other sides kept the function, so it is an error; a platform
without the capability answers `unsupported` from its side.

## Writing the native sides' base

```sh
cd battery_plugin
frus plugins stubs
```

reads the declaration and writes, where the tables of `Cargo.toml` say each side lives (the
examples below take a declaration `BatteryApi` with handlers `BatteryAndroid`, `BatteryApple`
and `BatteryWeb`; the template names them after the crate, `BatteryPluginApi` and so on):

| Side | File | What it is |
| --- | --- | --- |
| Android | `<java folder>/<handler's package>/BatteryApi.java` | an abstract class extending `dev.frus.plugin.FrusPlugin`: it decodes each call's arguments and calls an abstract method per call, `battery(Answer<Battery>)`, `savePower(long minutes, String reason, Answer<Void>)`, and per event, `listenBatteryChanges(Emitter<Battery>)` (and `cancelBatteryChanges()`, which does nothing unless written). The types are classes and enums nested in it. |
| iOS, macOS | `<swift folder>/BatteryApi.swift` (in `apple`'s first folder, or in `ios`'s and `macos`'s when `apple` has none) | a protocol of the same methods, the types nested in the handler class, and that class's conformance to `FrusPluginHandler` and to the protocol |
| The web | `<script's folder>/BatteryApi.d.ts` | the handler object's type, `BatteryApi.Handler`, and the types |

The handler (the class or object the table's `handler` names) extends or conforms to it, so a
method the declaration has and the side lacks **does not compile**, and neither does one the
declaration lost. The files say at the top that they are generated, and are committed and
published with the plugin.

You rarely run it by hand: `frus build` and `frus run` write the stubs again themselves when
the declaration changed, for every plugin whose sources are yours (the application, a member of
its workspace, a `path` dependency), and say which files they wrote. During `frus run` with hot
reload a declaration saved is followed at once: the stubs are written again within a second,
and when the side the application runs on (Java on Android, Swift on a Mac) is among them,
`R` starts the application with the new one, since a patch carries Rust only. On the web the
stub is a TypeScript declaration, which no page runs: the run says when the plugin's script does
not mention a method or an event the declaration now has.

A plugin downloaded from a registry or git cannot be written to: `frus build` and `frus run`
warn when its stubs are not what its declaration gives, and also when a plugin's web script
does not mention a declared method or event (a script is not compiled). `frus plugins stubs
--check` writes nothing and fails when a file is not what the declaration gives (for a CI job).

## The tables in `Cargo.toml`

Beside its Rust, a plugin declares in its own `Cargo.toml` what each platform's package needs:

```toml
[package.metadata.frus.plugin.android]
permissions = ["android.permission.BLUETOOTH_CONNECT"]
manifest = ['<uses-feature android:name="android.hardware.bluetooth" android:required="false"/>']
application = ['<receiver android:name="com.acme.ping.PingReceiver" android:exported="false"/>']
java = ["android/java"]
handler = "com.example.battery_plugin.BatteryAndroid"

[package.metadata.frus.plugin.apple]
info_plist = { NSBluetoothAlwaysUsageDescription = "Finds your tags." }
swift = ["apple"]
handler = "BatteryApple"

[package.metadata.frus.plugin.macos]
frameworks = ["IOKit"]

[package.metadata.frus.plugin.web]
scripts = ["web/battery_plugin.js"]
handler = "BatteryWeb"

[package.metadata.frus.plugin.windows]
handler = "battery_plugin::windows::handler"
```

| Table | Keys |
| --- | --- |
| `android` | `permissions`; `manifest` (elements under `<manifest>`); `application` (elements under `<application>`; `${applicationId}` is the application's id); `java`, `kotlin` (source folders); `dex`, `jars` (compiled code, `.jar` or `.aar`); `maven` (libraries fetched by their coordinates), `repositories`; `handler` |
| `apple`, `ios`, `macos` | `info_plist`, `entitlements` (tables of values); `swift`, `objc` (source folders); `frameworks`; `handler` |
| `web` | `scripts` (loaded by the page); `files` (served beside them and not loaded, such as a service worker); `handler` |
| `windows`, `linux` | `files`; `handler` |

A part an application may not want, such as a vendor's library, goes under a Cargo feature of the
plugin. The same platform tables, under `features.<name>`, are added when the feature is on:

```toml
[features]
default = ["vendor"]
vendor = []

[package.metadata.frus.plugin.features.vendor.android]
java = ["android/vendor"]
maven = ["com.acme:sdk:1.0"]
```

The rest of the plugin's Java cannot name that code, which may not be there: it finds it with
`Class.forName`, behind an interface.

`apple` holds what iOS and macOS share, `ios` and `macos` what is theirs. Paths are relative
to the plugin's `Cargo.toml` and inside it. Every key is checked: a misspelt one is an error
naming the crate.

- **Android**: the Java and Kotlin are compiled into the package when the application is
  built, with the JDK frus installs if the machine has none (Kotlin's compiler is fetched the
  first time a plugin needs it): nobody needs Gradle or Android Studio. The manifest entries
  are merged into the application's. An Android library in `jars` (an `.aar`) is taken whole:
  its code (`classes.jar` and its `libs/*.jar`), its resources, under the application's, with
  the `R` class its code reads made for them, its manifest's entries (its activities, services,
  receivers, providers and permissions, their class names made whole; what the plugin or the
  application declares of the same element wins), its assets and its native libraries for the
  processors packaged. What a file in `jars` depends on is not fetched: ship it too, or name
  the library in `maven` (below). Under hot
  reload the library goes to the hot-reload build's Gradle whole, which makes its `R` class from
  the `R.txt` it carries: every library a Gradle build makes has one, one made by hand needs it.
- **iOS and macOS**: the Swift, Objective-C and frameworks are compiled on a Mac, with Xcode's
  command-line tools, into one library linked into the program; the `Info.plist` keys and the
  entitlements are merged into the bundle's. frus builds macOS programs today; the iOS build
  itself is still to come.
- **The web**: each script (an `https://` address, or a file of the plugin, served under
  `frus-plugins/<plugin>/`) is added to the end of the page's `<head>`.
- **Windows and Linux**: `files` are placed beside the program and carried by the installers
  (a Linux package puts them in `/usr/lib/<program>/`).

Two plugins that declare one thing differently stop the build, naming both; the application
chooses by declaring it in its own table, which it can also use for native code of its own.
`frus plugins` (or `frus plugins ios`, `web`…) lists every plugin of the application and what
the build adds from it.

## Each platform's side

### Android: Java or Kotlin

```java
package com.example.battery_plugin;

import android.content.Intent;
import android.content.IntentFilter;
import android.os.BatteryManager;
import dev.frus.plugin.Answer;
import dev.frus.plugin.Emitter;

public final class BatteryAndroid extends BatteryApi {
    @Override
    public void battery(Answer<Battery> answer) {
        Intent status = getContext().registerReceiver(
                null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (status == null) {
            answer.error("no_battery", "this device reports no battery", null);
            return;
        }
        int level = status.getIntExtra(BatteryManager.EXTRA_LEVEL, 0);
        answer.success(new Battery(level / 100.0, BatteryState.UNKNOWN));
    }

    @Override
    public void savePower(long minutes, String reason, Answer<Void> answer) {
        // `reason` is null when Rust passed None.
        answer.success(null);
    }

    @Override
    public void listenBatteryChanges(Emitter<Battery> events) {
        // Register a receiver; events.success(...) from it until cancelBatteryChanges().
    }
}
```

`getContext()` is the application's context, `getActivity()` the activity, and `onAttach()`
runs once before the first call.

In Kotlin, the class extends the same Java base, which `frus plugins stubs` keeps in the `java`
folder, beside the `kotlin` one, and names the nested types through it (`BatteryApi.Battery`);
the table declares both folders, and the handler is the Kotlin class:

```toml
[package.metadata.frus.plugin.android]
java = ["android/java"]
kotlin = ["android/kotlin"]
handler = "com.example.battery_plugin.BatteryKotlin"
```

```kotlin
package com.example.battery_plugin

import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import dev.frus.plugin.Answer
import dev.frus.plugin.Emitter

class BatteryKotlin : BatteryApi() {
    override fun battery(answer: Answer<BatteryApi.Battery>) {
        val status = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        if (status == null) {
            answer.error("no_battery", "this device reports no battery", null)
            return
        }
        val level = status.getIntExtra(BatteryManager.EXTRA_LEVEL, 0)
        answer.success(BatteryApi.Battery(level / 100.0, BatteryApi.BatteryState.UNKNOWN))
    }

    override fun savePower(minutes: Long, reason: String?, answer: Answer<Void>) {
        answer.success(null)
    }

    override fun listenBatteryChanges(events: Emitter<BatteryApi.Battery>) {
        // Register a receiver; events.success(...) from it until cancelBatteryChanges().
    }
}
```

`getContext()` reads as `context`. Kotlin's compiler is fetched the first time a plugin needs
it, and its standard library is packaged with the code that uses it; under hot reload the
hot-reload build's own Kotlin compiles it.

#### A vendor's library

A plugin names the library its Java or Kotlin uses by its Maven coordinates, as the vendor's
instructions for Gradle write them:

```toml
[package.metadata.frus.plugin.android]
java = ["android/java"]
maven = ["com.google.firebase:firebase-messaging:24.1.2"]
# Only for a library that is neither in Google's repository nor in Maven Central:
# repositories = ["https://maven.acme.com/releases"]
```

frus fetches it with everything it depends on, once, into `~/.frus/android/m2`, and keeps the
newest version of a library asked for twice, as Gradle does. The version must be a settled one:
`+`, `latest.release` and `-SNAPSHOT` are refused. The library's manifest, resources, assets and
native code join the package, and its code is cut to what the plugins reach, under the rules its
makers wrote for that. If your plugin reaches a class of the library by reflection only, mention
it in your code (`Thing.class`), so that it is kept.

#### Running Rust while the application is closed

A service or a receiver of the plugin's, which the system may start with no window, reaches the
application's Rust through its headless entry points:

```java
int outcome = dev.frus.plugin.Headless.run(getApplicationContext(), "push", input);
```

It loads the application, runs `frus::main!(app(), headless: { "push" => on_push })`'s function with
`input`, and waits: call it from a thread, never from the main one. It answers `DONE`, `RETRY` when
the function failed, or `NO_ENTRY` when the application declares none of that name.

#### `google-services.json`

Firebase's libraries read which project they belong to from the application's resources. With a
plugin that names one of them, put the `google-services.json` Firebase's console gives beside
the application's `Cargo.toml`: frus takes from it what concerns the application's id. A flavor
may have its own, `google-services.<flavor>.json`. Without the file the build warns, and
Firebase does not start.

### iOS and macOS: Swift

```swift
final class BatteryApple: NSObject {
    func battery(answer: FrusAnswer<Battery>) {
        answer.success(Battery(level: 0.8, state: .charging))
    }

    func savePower(minutes: Int, reason: String?, answer: FrusAnswer<Void>) {
        answer.success(())
    }

    func listenBatteryChanges(events: FrusEmitter<Battery>) {
        // Observe the system; events.success(...) until cancelBatteryChanges().
    }
}
```

The class is an `NSObject` with an `init()`; `BatteryApi.swift` makes it the plugin's
handler. `frus::platform::apple` gives a Rust side the main thread, the key window and the view
controller to present from.

### The web: JavaScript

```js
/// <reference path="./BatteryApi.d.ts" />
// @ts-check
globalThis.BatteryWeb = {
  async battery() {
    const battery = await navigator.getBattery();
    return { level: battery.level, state: battery.charging ? "charging" : "discharging" };
  },
  save_power({ minutes, reason }) {
    // The arguments arrive as one object keyed by the parameters' names.
    return null;
  },
  listen(event, sink) {
    // sink.success(value), sink.error(code, message, details), sink.end();
    // return the function that stops it.
    return () => {};
  },
};
```

A method gets the call's arguments as one object (`null` without any) and returns the answer
or a promise of it; a thrown `{code, message, details}` is the error. With `// @ts-check`, an
editor or `tsc --checkJs` checks the object against `BatteryApi.Handler`.

### Windows and Linux: Rust

The side implements the declaration's trait, and the attribute gives it to `PLUGIN` on the
platforms it names:

```rust
use frus::plugin::{Answer, Emitter, Handler};
# use serde::{Deserialize, Serialize};
# #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
# pub struct Battery { pub level: f64 }

#[frus::plugin(windows = desktop::handler, linux = desktop::handler)]
pub trait BatteryApi {
    async fn battery() -> Battery;
    async fn save_power(minutes: u32, reason: Option<String>);
    #[event]
    fn battery_changes() -> Battery;
}

mod desktop {
    use super::*;

    struct Desktop;

    impl BatteryApi for Desktop {
        fn battery(&self, answer: Answer<Battery>) {
            answer.ok(&Battery { level: 0.8 });
        }

        fn save_power(&self, minutes: u32, reason: Option<String>, answer: Answer<()>) {
            # let _ = (minutes, reason);
            answer.ok(&());
        }

        fn listen_battery_changes(&self, events: Emitter<Battery>) {
            // Keep `events` (it is `Clone` and `Send`); emit from any thread.
            events.emit(&Battery { level: 0.8 });
        }
    }

    /// What `PLUGIN` is given on Windows and Linux.
    pub fn handler() -> Box<dyn Handler> {
        Box::new(Desktop.into_handler())
    }
}
# fn main() {}
```

A side in C, C++ or C# (Native AOT) answers through `frus::plugin::CHandler`, from a library the
plugin ships in `files`, in the same wire format as Java and Swift.

## Threads and errors

- A side's methods run on Android's main thread, on the main thread on Apple systems, on the
  page's one thread in a browser, and on the thread that made the call for a Rust side (the
  interface's, usually): they must not block. Long work goes to a thread of its own and
  answers from there: an answer may be given from any thread, **once**.
- An answer that is never given ends the call with the code `cancelled` (Java's `Answer`,
  Swift's `FrusAnswer` and Rust's `Answer` say so when they are collected), so a caller never
  waits forever. A side that throws or panics answers `exception`.
- Events are delivered on the interface's thread, in order. The side is told to start at the
  first subscriber and to stop after the last one leaves; every subscriber gets every value.
- An error has a **code**, a **message** and **details**. frus's own codes: `unavailable` (no
  side for this platform, or the runtime is not in the build), `unimplemented` (no such method
  or event), `codec` (an argument or an answer that did not convert, named), `exception`,
  `cancelled`, `unsupported`. Export the plugin's own codes as constants
  (`pub const NO_BATTERY: &str = "no_battery";`).

## Testing a plugin

**Its Rust, on any computer.** `frus::plugin::register` stands a side in for the platform. A
stand-in implementing the declaration's trait tests every function the application calls,
with the answers a phone would give:

```rust
use frus::plugin::{register, Answer, Emitter};
# use serde::{Deserialize, Serialize};
# #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
# pub struct Battery { pub level: f64 }
# #[frus::plugin]
# pub trait BatteryApi {
#     async fn battery() -> Battery;
#     async fn save_power(minutes: u32, reason: Option<String>);
#     #[event]
#     fn battery_changes() -> Battery;
# }

struct Phone;

impl BatteryApi for Phone {
    fn battery(&self, answer: Answer<Battery>) {
        answer.ok(&Battery { level: 0.8 });
    }
    fn save_power(&self, _minutes: u32, _reason: Option<String>, answer: Answer<()>) {
        answer.ok(&());
    }
    fn listen_battery_changes(&self, events: Emitter<Battery>) {
        events.emit(&Battery { level: 0.81 });
        events.end();
    }
}

// `block_on`: the template's own, in `tests/plugin_test.rs`.
# fn block_on<F: std::future::Future>(f: F) -> F::Output { let mut f = std::pin::pin!(f); loop { if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) { return v; } } }
# fn main() {
register(PLUGIN.name(), Phone.into_handler());
assert_eq!(block_on(battery()).unwrap().level, 0.8);
# }
```

`frus test` (or `cargo test`) runs the template's `tests/`, which do this, and ask this
computer's own side. The Java side's dispatch can be tested the same way on a JDK; frus's own
tests compile the base it writes with a handler and run calls through it.

**The platform's side, on a device.** Make an application beside the plugin, add it, call it
from a screen and log the answer:

```sh
frus create battery_app
cd battery_app
cargo add --path ../battery_plugin
frus run -d web            # or -d windows, -d linux, -d macos
frus run -d <phone>
```

The build compiles the plugin's Java into the package, adds its script to the page, places its
files; the log shows the answers. Under hot reload (the default for a debug run) the plugin's
native side is built in when the run starts: its Java and Kotlin, and its manifest entries, go
into the hot-reload build's Android package; its files are placed beside the program; its
Swift is linked into it on a Mac. Saving the application's Rust, or a Rust side of the plugin,
patches the running application, which keeps answering. A patch carries Rust only: when the
Java, the Swift or a file changes, `frus run` says so, and `R` starts the application again
with the new one; `R` also reads the plugins' tables in `Cargo.toml` again (a permission, a
file, a plugin added). Compiled Android code a plugin ships (`jars`, `dex`) enters the
hot-reload build too: a library is compiled against and packaged, a dex file packaged beside the
application's code, through a small Gradle plugin `frus run` writes into that build. On the
web a plugin's script saved during the run is served at once in its new form, and the run says
so: `R` reloads the page, which runs it.

## Versioning

A plugin is versioned like any crate, and its declaration is its interface:

- Adding a call or an event, or an `Option` field the other sides may leave out
  (`#[serde(default)]`), is a minor version.
- Renaming or removing one, changing a parameter's or an answer's type, or adding a field a side
  must send, is a major version: an older native side would answer `unimplemented` or `codec`.
- Depend on frus with a range that matches the frus the plugin was tested with (`frus = "0.9"`);
  the wire format carries a version byte, and a newer one is refused by name, never misread.

## Publishing

A published crate holds only the files `include` names. The native sides must be among them,
and the stubs too, since they are what the handlers compile against:

```toml
[package]
include = ["/Cargo.toml", "/README.md", "/src/**", "/android/**", "/apple/**", "/web/**", "/tests/**", "/examples/**"]
```

```sh
cargo package --list       # what goes: android/, apple/, web/ beside src/
cargo publish --dry-run    # packs it and builds it as crates.io will
cargo publish
```

An application then adds it with `cargo add battery_plugin`, and `frus build` finds its sides
in the registry's copy, exactly as from a folder.

A README for a plugin says what it does, on which platforms, what it needs from the
application, and its calls:

```markdown
# battery_plugin

The device's battery: its charge and whether it charges, now and as it changes.

| Android | iOS | macOS | Windows | Linux | Web |
| --- | --- | --- | --- | --- | --- |
| ✓ | ✓ (from iOS 13) | ✓ | ✓ | ✓ | Chromium browsers |

## Using it

    cargo add battery_plugin

Nothing to add to the application's manifest: frus takes the plugin's in.

    let battery = battery_plugin::battery().await?;
    let mut changes = battery_plugin::battery_changes();

## Errors

- `no_battery`: a computer without one.
- `unsupported`: a browser without the Battery Status API.

## Permissions

None.
```

## Direct calls

The connector costs an encoding and a hop to the native side's thread. For a call made
thousands of times a second, the direct ways in stay: `frus::platform::android` (`with_env`,
`app_class`, `JavaProxy`), `frus::platform::apple` (`objc2`, the main thread),
`frus::platform::windows` (the `windows` crate at 0.101, with `windows_core` and
`windows_future` beside it, the window's `HWND`, WinRT operations as futures),
`frus::platform::linux` (the display and the window) and `frus::platform::web` (`web_sys`). A
plugin can mix both: the declaration for its calls, a direct path for one hot loop. A plugin
that names the `windows` crates in its own manifest takes the same version as frus, or uses
the ones re-exported here: a WinRT type of one version is not the other's.

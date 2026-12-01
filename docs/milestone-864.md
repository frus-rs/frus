# Milestone 864 — Plugins: declared once, a guide, and the proof on devices

Part of #216. The last of three steps (J862 the convention, J863 the connector, J864 the
declaration, the guide and the proof).

## Objective

After J863 a plugin's calls were strings on four sides: `PLUGIN.invoke("battery", &())` in
Rust, `case "battery":` in Java and Swift, a method named `battery` on a JavaScript object, a
`match` arm on the desktops. Nothing checked that the four agreed, nor that the shapes of the
values did: a renamed method or a field spelt differently was found on a device, as
`unimplemented` or `codec`. This milestone makes the declaration the one place a plugin's calls,
events and types are written, and generates every side's typed surface from it.

## Design

### The declaration: a trait under `#[frus::plugin]`

```rust
#[frus::plugin(windows = windows::handler, linux = linux::handler)]
pub trait BatteryApi {
    /// The battery, now.
    async fn battery() -> Battery;
    async fn save_power(minutes: u32, reason: Option<String>);
    #[event]
    fn battery_changes() -> Battery;
}
```

- A **call** is an `async fn` without `self`: the function's name is the method's name on the
  wire, the parameters travel as a map keyed by their names (null without any), the return
  type is the answer (`()` when absent). An **event** is an `#[event] fn` without parameters,
  returning the type of its values. Every call can also fail with a `PluginError`, so
  `-> Result<..>` is refused with that explanation.
- Why a trait: it is valid Rust before the macro runs (an editor reads it, rustfmt formats it,
  docs attach to each function), `async fn` says "awaited" and `#[event]` says "stream" without
  a new syntax, and a trait is exactly the shape the Rust side then implements.
- What the macro writes (`frus-macros/src/plugin.rs`):
  - `PLUGIN: frus::plugin::Plugin`, named after the package (`env!("CARGO_PKG_NAME")`), given
    the Rust side of each platform in the attribute (`windows`, `linux`, `macos`, `ios`,
    `android`, `web`, each a `cfg`): `#[cfg(windows)] let plugin = plugin.with_handler(..)`
    inside the static's initialiser, so the platforms without one fall through to the runtime.
  - One function per call, `pub fn battery() -> Invoke<Battery>`, and per event,
    `pub fn battery_changes() -> Events<Battery>`, the docs carried over. Arguments are
    converted one by one (`frus::plugin::args`); one that does not convert is the call's
    `codec` error naming it, sent through `Plugin::invoke_with`, before any side sees it.
  - The trait again, as the contract of a side written in Rust: `fn battery(&self, answer:
    Answer<Battery>)`, `fn save_power(&self, minutes: u32, reason: Option<String>, answer:
    Answer<()>)`, `fn listen_battery_changes(&self, events: Emitter<Battery>)`, `fn
    cancel_battery_changes(&self) {}`, and `into_handler(self) -> impl Handler`, which
    dispatches by name and decodes each argument (`Call::arg`, a missing one read as null so an
    `Option` may be left out). The desktops' sides and the tests' stand-ins implement it, so
    they are checked by the compiler like the other languages.
- New in `frus_shell::plugin`: `Answer<T>` and `Emitter<T>` (typed faces of `Reply` and
  `EventSink`), `Call::arg`, `Plugin::invoke_with`, `args`. `frus` re-exports the attribute
  as `frus::plugin` beside the module of that name (different namespaces).

### Reading it twice, the same way

The macro and the CLI read the declaration with one file, `plugin_declaration.rs`, copied as
`frus-cli/src/plugins/declare/model.rs` (a published crate carries only its own folder, like
the guides); a test of frus-cli fails when the copies differ. Both use `syn`; frus-cli gains
`syn` and `proc-macro2` (`span-locations`, so an error names `src/lib.rs:12:5`).

`Shape` is what every language has: `Unit`, `Bool`, `Int` (every integer up to 64 bits),
`Float`, `Text` (`String`, `char`), `Bytes` (`ByteBuf`, or `Vec<u8>` with `serde_bytes`),
`Optional`, `List` (`Vec`, `VecDeque`, arrays, sets), `Map` (keyed by `String`), `Named`.
Refused with the reason: tuples, `i128`/`u128`, references, `Result`, generic types, maps
keyed by anything but text; and, when the stubs are written, enums whose variants carry data,
tuple and unit structs, generic structs, and the `serde` attributes that change the shape on
the wire (`flatten`, `tag`, `content`, `untagged`, `transparent`, `from`/`into`,
`serialize_with`...). `rename` and `rename_all` are followed with `serde`'s own rules for
fields and for variants, so the name a Java field writes is the one Rust reads.

### `frus plugins stubs [--check]`

Run in the plugin's folder: finds the crate (`cargo metadata --no-deps`), its tables
(J862's parser), the one `#[frus::plugin]` trait in `src/**/*.rs` (inline modules included),
and the plugin's structs and enums it reaches, transitively through fields. It writes, where
the tables say each side lives:

| Side | File | Shape |
| --- | --- | --- |
| Android | `<first java folder>/<handler's package>/<Trait>.java` | `public abstract class BatteryApi extends FrusPlugin`: final `onCall` / `onListen` / `onCancel` that decode the arguments (`dev.frus.plugin.PluginValues`, naming the argument and the path inside it on a mismatch) and call an abstract method per call and per event; the types as nested classes (fields, two constructors, `toString`) and enums (`wire` names); encoders and decoders per shape. The handler extends it. |
| iOS, macOS | `<first swift folder>/<Trait>.swift` | `protocol BatteryApi: AnyObject` (with `cancel…` defaulted), the types nested in the handler class (`extension BatteryApple { struct Battery … enum BatteryState: String … }`), `extension BatteryApple: FrusPluginHandler` (the dispatch) and `extension BatteryApple: BatteryApi {}`: the conformance makes the compiler check every method is there. |
| The web | `<script's folder>/<Trait>.d.ts` | `declare namespace BatteryApi { interface Battery …; type BatteryState = "charging" | …; interface Handler … }` and `declare var BatteryWeb: BatteryApi.Handler`, so `globalThis.BatteryWeb = {…}` in a `// @ts-check` script is checked. |

The runtimes gained the typed pieces the stubs use: `dev.frus.plugin.{Answer, Emitter,
Encoder, PluginValues}` (compiled and kept like the rest of the Java runtime) and
`FrusAnswer`, `FrusEmitter`, `FrusPluginValues`, `FrusPluginMismatch` in
`FrusPluginRuntime.swift`. Names follow each language (`save_power` → `savePower`, a keyword
escaped); the wire keeps Rust's names. Kotlin extends the Java base (in a `java` folder beside
its `kotlin` one).

The files start with "Generated by `frus plugins stubs` from the declaration `X`
(src/lib.rs). Do not edit it", carry no frus version (a new frus would otherwise make every
published plugin's stubs stale), and are committed and published: they are what the handlers
compile against. `--check` writes nothing and fails on a stale file. Every `frus build` and
`frus run` (through `plugins::load`) warns, once per message, about a plugin whose stubs are
not what its declaration gives, and about a web script that does not mention a declared method
or event (a script is not compiled; the check looks for `name(`, `name:` or the quoted name).
Warnings, not errors: a plugin from crates.io cannot be written to, and the compilers judge the
Java and Swift anyway.

### The template

`frus create --template plugin` is rewritten onto it: `src/lib.rs` holds the types and
`trait <Class>Api`; the handlers are renamed by platform (`<Class>Android`, `<Class>Apple`,
`<Class>Web`; `<Class>Plugin` was ambiguous once the base exists) and implement the typed
methods; the generated `<Class>Api.java`, `.swift` and `.d.ts` ship in the template; the
desktops' `Desktop` implements the trait; `tests/plugin_test.rs` checks the wire shape a phone
sends and then a stand-in implementing the trait. A test creates a plugin from the template and
checks its stubs are exactly what its declaration gives, so the template cannot drift from the
generator.

### The guide

`docs/guide/plugins.md`, "Plugins: write, test and publish one": making one, the declaration and
its type table, the stubs, the tables of `Cargo.toml` (moved from `platform.md`, which keeps a
pointer), each platform's side, threads and errors, testing on the desktop and on a device,
versioning, publishing (`include`, `cargo package --list`, `--dry-run`) and a README template.
Its Rust examples are compiled and run as doctests of `frus` (`GuidePlugins`).

### Review fixes (#532)

- **No reserved names.** The generated code's own names cannot meet a parameter's: Rust's
  dispatch uses `__frus_call`, `__frus_reply`; Java's `frus$call`, `frus$result`, `frus$error`
  (`$` never comes from a Rust name); Swift's `frus_call`, `frus_result` (a parameter's name is
  spelt in lowerCamelCase there, so it has no `_`). The answer's own parameter is `answer`, or
  `frus_answer_1`, `frus_answer_2`... when a parameter has the name (`answer_param`, shared).
- **Fields Rust leaves out** (`#[serde(default)]`, `skip_serializing_if`, `skip_serializing`)
  read as their type's default in Java and Swift (null, `false`, zero, `""`, empty bytes, list
  or map, a struct decoded from an empty map), instead of failing with `codec`.
- **Raw identifiers** are unprefixed (`IdentExt::unraw`) for the wire and every language;
  Rust keeps the raw token.
- **Javadoc** escapes backslashes (`&#92;`): `\u` in a comment is a unicode escape to `javac`.
- **Swift stubs** go where each platform compiles them: `apple`'s first `swift` folder when it
  has one (both compile it), otherwise `ios`'s and `macos`'s, once per folder, each for that
  platform's handler.
- **Attributes** other than `///` (and `#[event]`) are refused on the trait and its functions:
  forwarding `#[cfg]` would gate the Rust side only while the native sides kept the method, and
  the CLI would have to evaluate `cfg` for six targets. A platform without the capability
  answers `unsupported` from its side.
- **Names one language spells alike** are refused, naming both: methods and `listen…`/`cancel…`
  in lowerCamelCase, each call's parameters, a struct's fields (and their names on the wire),
  an enum's Java constants, Swift cases and wire names.
- **TypeScript integers**: `i64`, `u64`, `isize`, `usize` are `Shape::Long`, typed `number |
  bigint` (the browser hands a `BigInt` past 2^53); 32-bit ones stay `number`.
- **The guide**'s examples now follow its declaration (`BatteryApi` with `save_power`, handlers
  `BatteryAndroid`, `BatteryApple`, `BatteryWeb`, every side implementing `save_power`).

Each has a test: `plugin_declaration_names.rs` (frus: `answer`/`reply`/`call` parameters, raw
identifiers, the wire's plain names), `declare::tests` (attributes and collisions refused, raw
names, `number | bigint`, Swift folders per platform, a Java stub with every former local's name,
absent fields and backslashed docs compiled with `javac` and run; the same in Swift on a Mac),
`types::tests` (`skip_serializing` may be absent).

## Alternatives weighed

- **A proc macro writing the Java and Swift files.** A macro that writes outside the build's
  output is invisible to cargo (no rebuild when deleted), runs in every `cargo check` and in
  rust-analyzer, and cannot write into a crate from the registry. A command that writes files
  once, checked by the build, keeps generated code reviewable in the plugin's repository.
- **The declaration in a separate file** (an IDL, TOML, JSON). One more language to learn, no
  editor support, and the Rust side would still need generating. The trait is Rust.
- **Generating at build time into the target directory** instead of committing stubs. The
  Java/Swift a plugin author edits must see the base in their IDE before any build, and the
  published crate must carry them for the registry copy to compile.
- **A compile-time check only in Rust** (the macro emitting the list of methods, the runtime
  checking the native object on the first call). It finds drift on a device, not on the
  author's machine; abstract methods and protocol conformance find it when the side compiles.
- **Data enums, tuples, `flatten`.** Possible to map, at the cost of a tagged shape in every
  language; refused for now with the reason, since a struct always works.
- **The Swift types at the top level** of the module. Every plugin compiles into one module
  (`FrusPlugins`): two plugins' `Battery` would collide. Nested in the handler class they cannot,
  and the handler reads them unqualified.

## Tests

- `frus` (`tests/plugin_declaration.rs`): a declaration with a struct, an enum, an optional,
  a list, a text-keyed map and an event; a Rust side implementing the trait registered; every
  function answers typed; an event stream with a value, an error and its end; an undeclared
  method answers `unimplemented`; a wrong argument is `codec`, naming it. The guide's examples
  (doctests).
- `frus-shell` (`plugin::tests::named_arguments_and_typed_answers`): `Call::arg`, a missing
  argument as null, `args` naming the argument that failed, `Answer`, `Emitter`.
- `frus-cli` (`plugins::declare`): the model read from a crate's files (types reached through
  an inline module and through fields); nine mistakes named with their place; every stub at its
  path with its content; stale detection ignoring line endings; the build's warnings; the
  script check; the reader's copies identical; serde's rename rules; refused shapes. **The Java
  stub compiled with the runtime and a handler and run** (when a JDK is present, as on this
  machine and CI's runners): six calls decoded and answered (an argument of the wrong type, an
  unknown enum value inside a list, an undeclared method), an event; then a handler whose
  method name drifted fails `javac` naming `listenChanges`. On a Mac (CI's macOS job), the
  Swift stub type-checks with the runtime and a handler, and the template's two Swift files
  compile into the plugin library (`on_a_mac_the_runtime_and_the_battery_plugin_compile`).
  `create`: the template's stubs are current. `main`: `plugins stubs [--check]` parsed.
- By hand: the template's script checked with `tsc --checkJs --strict` against its `.d.ts`
  (clean); a copy with `batery` and `"ful"` fails with "'batery' does not exist in type
  'Handler'" and "'"ful"' is not assignable to type 'BatteryState'".

## Device evidence

A plugin and an application made outside the repository with the CLI of this branch (both
`--frus-path` to this checkout, since crates.io's frus 0.6.0 has no `#[frus::plugin]` yet):
`frus create battery_plugin --template plugin --org dev.example`, then `frus create
battery_app`, then in the application **`cargo add --path ../battery_plugin` and nothing else**
in its manifest. Its screen calls `battery_plugin::battery()` and shows
`battery_plugin::battery_changes()`, logging each as `BATTERY-PLUGIN`.

- **The package.** `frus plugins stubs --check` in the fresh plugin: "the stubs are what the
  declaration `BatteryPluginApi` gives". `cargo package --list` lists 17 files, among them
  `android/java/dev/example/battery_plugin/BatteryPluginAndroid.java` and
  `BatteryPluginApi.java`, `apple/BatteryPluginApi.swift` and `BatteryPluginApple.swift`,
  `web/BatteryPluginApi.d.ts` and `web/battery_plugin.js`. `cargo publish --dry-run` refuses the
  path dependency, as it must ("dependency `frus` does not specify a version"); with `frus =
  "0.6"` (and a `[patch.crates-io]` to this checkout) it packs the 17 files (150.6 KiB, 39.8 KiB
  compressed), and its verification step builds the tarball against crates.io's frus 0.6.0,
  which lacks the macro (cargo does not apply the patch there), so it fails until frus is
  released with J864; `--dry-run --no-verify` goes through to "Uploading battery_plugin
  v0.1.0" and stops there.
- **The build warning, seen for real.** The first desktop build used a plugin created by an
  earlier build of this branch's CLI, whose Swift and TypeScript stubs predated a change to the
  generator: `warning: battery_plugin 0.1.0: apple/BatteryPluginApi.swift,
  web/BatteryPluginApi.d.ts are not what the declaration `BatteryPluginApi` gives: run `frus
  plugins stubs` in …`. With the plugin made again, no warning.
- **Windows** (`frus build desktop`, the program started): the window shows `battery(): 22 %
  (Charging)` and `battery_changes(): 22 % (Charging)`; the log has `BATTERY-PLUGIN invoke: 22 %
  (Charging)` and `BATTERY-PLUGIN event: 22 % (Charging)` (the Rust side, `Desktop`
  implementing the trait, `GetSystemPowerStatus`).
- **The web** (`frus build web`, the site served on localhost, headless Edge over CDP): the page
  carries `<script src="./frus-plugins/battery_plugin/web/battery_plugin.js">` and
  `{"battery_plugin":"BatteryPluginWeb"}`; the console has `BATTERY-PLUGIN invoke: 31 %
  (Charging)`, `BATTERY-PLUGIN event: 31 % (Charging)` and, as the laptop charged, `BATTERY-PLUGIN
  event: 32 % (Charging)`; the screenshot shows both lines.
- **Android** (`frus build apk --profile`: optimised, signed with the debug key, since `--release`
  asks for the application's own key; installed with `adb install -r` on the Huawei STK-L21,
  Android 10): "Compiling the plugins' Android code (battery_plugin)…", `classes2.dex` of 21 KB
  (the runtime, the generated `BatteryPluginApi` and the handler). Launched: logcat
  `battery_app::battery_screen: BATTERY-PLUGIN invoke: 100 % (Full)` and `BATTERY-PLUGIN event:
  100 % (Full)`, and the screen shows both. The generated base decoded nothing here (no
  arguments) but encoded the `Battery` the handler built with `new Battery(level, state)` and
  the `FULL` enum constant as `"full"`, which Rust read as `BatteryState::Full`.
- **iOS and macOS**: the Swift stub and the template's handler are compiled only by CI's macOS
  job (two tests); not run.
- **Linux**: compiled by CI's Linux job (the template's tests); not run on a machine with a
  battery.

## What is left

- **iOS**: frus does not build for iOS yet (#19); the Swift stub is type-checked by CI's macOS
  job, never run in an iOS program. The macOS link of a plugin library into a running program
  is still unproven (J863's note).
- **Hot reload with a plugin's native side**: Android's hot-reload build does not take the
  plugins' code and manifest (`--no-hot`); a desktop plugin with files or Swift restarts
  instead of patching. A declaration change needs `frus plugins stubs` and a full build.
- **Kotlin** extending the Java base is the documented path but was not built on a device here.
- Data-carrying enums and `flatten` are refused rather than mapped.

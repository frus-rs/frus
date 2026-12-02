# {{project-name}}

A [frus](https://github.com/frus-rs/frus) plugin: the device's battery, its charge and whether
it charges, now and as it changes, on Android, iOS, macOS, Windows, Linux and the web.

```rust
let battery = {{crate_name}}::battery().await?;          // Battery { level: 0.8, state: Charging }
let mut changes = {{crate_name}}::battery_changes();     // a stream, on the interface's thread
while let Some(Ok(battery)) = changes.next().await { /* … */ }
```

## Using it

An application adds one dependency, and nothing else: `frus build` and `frus run` find the
plugin's native sides through the tables in its `Cargo.toml`.

```sh
cargo add {{project-name}}                       # once published
cargo add --path ../{{project-name}}             # from a folder
```

## How it is made

The plugin's calls and events are declared once, in `src/lib.rs`:

```rust
#[frus::plugin(windows = windows::handler, linux = linux::handler)]
pub trait {{ClassName}}Api {
    async fn battery() -> Battery;
    #[event]
    fn battery_changes() -> Battery;
}
```

`#[frus::plugin]` writes the Rust an application calls (`battery()`, `battery_changes()`), and
`frus plugins stubs` writes each native side's typed base from the same declaration. Each
platform answers in its own language, through the class or object the `handler` key of its
table names:

| platform | side | typed by |
|---|---|---|
| Android | `android/java/…/{{ClassName}}Android.java` | extends `{{ClassName}}Api.java` |
| iOS, macOS | `apple/{{ClassName}}Apple.swift` | `apple/{{ClassName}}Api.swift` makes it the handler |
| the web | `web/{{crate_name}}.js`, the object `{{ClassName}}Web` | `web/{{ClassName}}Api.d.ts` |
| Windows, Linux | `src/windows.rs`, `src/linux.rs`, Rust | implements the trait `{{ClassName}}Api` |

A new method is a new function in the trait: `frus run` and `frus build` write the stubs again
(`frus plugins stubs` does it by hand), then the Java and Swift compilers say which side lacks
it, and `frus build` warns when the web script does not name it. A failure is an error with a code (`answer.error("no_battery",
…)`, `throw {code, message}`), which Rust receives as `PluginError`. A method that needs a
permission declares it in the table (`[package.metadata.frus.plugin.android] permissions =
[...]`).

## Testing

`frus test` runs `tests/` on this computer: `plugin_test.rs` stands a Rust implementation of
the trait in for the platform (`frus::plugin::register`), so the typed API is tested anywhere;
`this_computer_test.rs` asks this computer's own side. `cargo run --example demo` prints what
this computer answers. On a phone or in a browser, add the plugin to an application and
`frus run -d <device>`.

## Publishing

`include` in `Cargo.toml` keeps `android/`, `apple/` and `web/` in the published crate:
`cargo package --list` shows what goes, `cargo publish --dry-run` checks it builds.

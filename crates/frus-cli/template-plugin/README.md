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

```toml
[dependencies]
{{project-name}} = { path = "../{{project-name}}" }
```

## How it is made

The Rust API (`src/lib.rs`) calls the platform **by name** through frus's plugin connector,
`frus::plugin`: `PLUGIN.invoke("battery", &())` and `PLUGIN.events("changed")`, with `serde`
types. Each platform answers in its own language, through the class or object the `handler` key
of its table names:

| platform | side | how frus takes it in |
|---|---|---|
| Android | `android/java/…/{{ClassName}}Plugin.java`, extends `dev.frus.plugin.FrusPlugin` | compiled into the application's package |
| iOS, macOS | `apple/{{ClassName}}Plugin.swift`, conforms to `FrusPluginHandler` | compiled and linked on a Mac |
| the web | `web/{{crate_name}}.js`, the object `{{ClassName}}Plugin` | the script added to the page |
| Windows, Linux | `src/windows.rs`, `src/linux.rs`, Rust | given to `Plugin::with_handler` |

A new method is a new name: a `case` in the Java and Swift `switch`, a method of the JavaScript
object, a `match` arm in Rust, and a function in `src/lib.rs` that invokes it. A failure is an
error with a code (`result.error("no_battery", …)`, `throw {code, message}`), which Rust
receives as `PluginError`. A method that needs a permission declares it in the table
(`[package.metadata.frus.plugin.android] permissions = [...]`).

## Testing

`frus test` runs `tests/` on this computer: `plugin_test.rs` stands a Rust handler in for the
platform (`frus::plugin::register`), so the typed API is tested anywhere;
`this_computer_test.rs` asks this computer's own side. `cargo run --example demo` prints what
this computer answers. On a phone or in a browser, add the plugin to an application and
`frus run -d <device>`.

## Publishing

`include` in `Cargo.toml` keeps `android/`, `apple/` and `web/` in the published crate:
`cargo publish --dry-run` lists what goes.

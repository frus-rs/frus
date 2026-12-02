# Milestone 882 — A plugin's stubs follow its declaration by themselves

Part of #216. Since J864 a plugin declares its calls and events once (`#[frus::plugin]`) and
`frus plugins stubs` writes each native side's typed base from it: the Java class the Android
handler extends, the Swift protocol and dispatch, the TypeScript declaration. After every
change to the declaration the developer had to run that command, then build again; `frus
build` and `frus run` only warned that a stub was out of date. During a hot-reload run the
warning came at the next start, after a build that failed or ran the old native side.

## Objective

A declaration saved is followed: the stubs of every plugin whose sources are the developer's
are written again by `frus build` and `frus run` before they build, and during a hot-reload run
within a second of the save, with a line saying what was written and whether `R` is needed.

## Design

### Whose stubs frus writes

`cargo metadata` gives a `source` for a package that came from a registry or git, none for one
on this machine (the application, a workspace member, a `path` dependency). `Plugin::local` is
read from it. A local plugin's sources are the developer's: frus writes into them. A downloaded
one is the registry's copy, shared by every project that uses it, and stays read-only: its stale
stubs are warned about as before.

### Before a build

`plugins::load` (every build and run reads the plugins through it) calls `declare::follow`,
which replaces `declare::warnings`: for a local plugin it writes the stubs that are missing or
differ (`declare::write_stale`) and says so once,

> battery_plugin 0.1.0: wrote android/java/dev/example/battery_plugin/BatteryPluginApi.java
> (Android) from its declaration `BatteryPluginApi`.

and for the others it warns as J864 did. A web script missing a declared name is still a
warning (a script is not compiled), and a stub that cannot be written is a warning naming it.
`frus plugins stubs` and its `--check` (for CI) are unchanged.

### During a hot-reload run

`plugins::hot::DeclarationWatch` keeps the size and time of every `src/**/*.rs` of each local
plugin. Once a second, beside the native watch of J867, a plugin whose sources changed has its
declaration read again; when the stubs it gives differ, they are written. A source that does
not parse (an edit under way) or a declaration with a mistake is left to the compiler and read
again at the next change, so typing never prints a stream of errors.

What is said depends on the side the application runs on. A patch carries Rust, never Java or
Swift: when the stub of that side was written (Android's Java on a phone, the Swift on a Mac),

> The declaration `BatteryPluginApi` of battery_plugin changed: frus wrote BatteryPluginApi.java
> (Android) again. A patch carries the application's Rust, not a plugin's native code, so the
> running application still has the old one. `R` starts it again with the new one.

and the native watch counts that plugin as told, so the stub's own change is not reported a
second time. On Windows and Linux a plugin's side is Rust, which the patch carries: the stubs
written for the other platforms are only said. `R` reads the plugins again, and the watch
starts over.

The header of every stub says it now: "Do not edit it: change the declaration; `frus build`,
`frus run` or `frus plugins stubs` writes it again." The plugin template's stubs and its
declaration's comment say the same.

## Alternatives weighed

- **Writing the stubs from the macro, at compile time.** A proc macro that writes into the
  source tree runs on every `cargo check` of every machine, rust-analyzer's included, and into
  a registry crate's read-only folder; the build would also depend on the order cargo compiles
  in. The CLI writes them where it builds, and only into the developer's own sources.
- **Writing a downloaded plugin's stubs into the build's own folder.** Its handler, compiled
  from its folder, extends the stub in its folder: a copy elsewhere would not be what it
  compiles against. A published plugin ships its stubs, and `--check` in its CI keeps them
  right.
- **Restarting the application by itself when the running side's stub changed.** The handler
  usually has to change too (a new abstract method), and a restart with code that does not
  compile would end the run. The developer saves the handler, then presses `R`.

## Tests

`frus-cli`:

- `plugins::declare::tests::every_side_gets_its_stub_where_its_table_says`: a downloaded
  plugin's stale stub is warned about and left as it is; the same plugin local has it written
  and said (`meter 0.1.0: wrote apple/MeterApi.swift (iOS and macOS) from its declaration
  `MeterApi`.`), nothing more on the next build, and a stub that cannot be written is a warning.
- `plugins::hot::tests::a_changed_declaration_writes_its_stubs_again`: a downloaded plugin is
  not watched; nothing changed, nothing written; a call added to the declaration writes the
  Java stub with the new abstract method, and the message asks for `R` on Android, not where the
  side is Rust; a save that leaves the declaration as it was, or that does not parse, writes
  nothing; a new file in `src/` counts; the native watch takes the plugin as told.
- `create`: the plugin template's stubs are what its declaration gives (the new header).

## Evidence

`frus run -d windows` (hot reload, the default) of J867's `battery_app` with `battery_plugin`
beside it as a `path` dependency, built from the top of this stack (J880, J882, J881). The
plugin's stubs were J867's, with the old header.

- As the run started, before the build: "battery_plugin 0.1.0: wrote
  android/java/dev/example/battery_plugin/BatteryPluginApi.java (Android),
  apple/BatteryPluginApi.swift (iOS and macOS), web/BatteryPluginApi.d.ts (the web) from its
  declaration `BatteryPluginApi`." The three files carry the new header.
- The application ran (`PLUGIN-CHECK … pid=18448 count=0 battery=99 % (Charging) ping=pong
  from ping_side.dll v1`). The comment of `battery()` in the declaration was edited and saved at
  15:19:56; at 15:20:01 the run said "The declaration `BatteryPluginApi` of battery_plugin
  changed: frus wrote BatteryPluginApi.java (Android), BatteryPluginApi.swift (iOS and macOS),
  BatteryPluginApi.d.ts (the web) again." with no `R` (on Windows the plugin's side is Rust),
  and the new comment was in all three files. The application went on in the same process.
- Then the application's label was saved: "Patched src\counter.rs in 9.6 s.", `PLUGIN-CHECK
  v4 J882 stack pid=18448 count=280 …`: hot reload works as before with the watch running.
- **Android** (the Huawei STK-L21, the same app running with hot reload): the declaration's
  comment edited again and saved; the run said "The declaration `BatteryPluginApi` of
  battery_plugin changed: frus wrote BatteryPluginApi.java (Android), BatteryPluginApi.swift
  (iOS and macOS), BatteryPluginApi.d.ts (the web) again. A patch carries the application's
  Rust, not a plugin's native code, so the running application still has the old one. `R`
  starts it again with the new one." The native watch did not report `BatteryPluginApi.java`
  changing a second time.

## What is left

- The web hot run does not watch the declarations: its stub is a TypeScript declaration that
  only an editor reads, and `R` or the next build writes it.

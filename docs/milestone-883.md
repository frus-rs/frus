# Milestone 883 — A plugin's Android side in Kotlin, proven on a phone

Part of #216. Since J862 a plugin's table takes `kotlin` source folders beside `java`, and the
guide says a Kotlin handler extends the Java base `frus plugins stubs` writes. Nobody had built
one on a device: the Kotlin path had unit tests for the command line, not a phone running it.
J864's notes and J867's left it open.

## Objective

A plugin whose handler is a Kotlin class, using Kotlin's standard library, answers on a phone in
both ways an application is run: `frus run --no-hot` (frus compiles the Kotlin itself, with the
compiler it fetches, and shrinks the standard library with R8) and `frus run` with hot reload
(the hot-reload engine's Gradle build compiles it with its own Kotlin plugin, J867), and a patch
keeps it answering in the same process.

## What was run

J867's `battery_plugin` with its Java handler replaced by a Kotlin one,
`android/kotlin/dev/example/battery_plugin/BatteryPluginKotlin.kt`, extending the Java base
`BatteryPluginApi` (in `android/java`), and the table

```toml
[package.metadata.frus.plugin.android]
java = ["android/java"]
kotlin = ["android/kotlin"]
handler = "dev.example.battery_plugin.BatteryPluginKotlin"
```

The class reads the battery as the Java one did (`context.registerReceiver`, a `when` over the
status, `BatteryPluginApi.Battery(charge, state)`), listens with an `object : BroadcastReceiver`,
and logs `"$parts answers (sum=${(1..4).sum()})"` where `parts` is
`listOf("kotlin", "handler").map { it.uppercase() }.joinToString("-")`: Kotlin's standard library
is reached, so it must be in the package.

Both runs on the Huawei STK-L21 (Android 10), from this branch's CLI:

- **`frus run --no-hot`**: "Compiling the plugins' Android code (battery_plugin)…", the package
  installed, then `FRUS-883: KOTLIN-HANDLER answers (sum=10)` from process 27791, and the
  application's own log `PLUGIN-CHECK k1 kotlin pid=27791 count=0 battery=100 % (Full)`: the
  battery the Kotlin side answered, decoded in Rust.
- **`frus run`** (hot reload): the engine's Gradle build compiled the Kotlin beside the Java base;
  `FRUS-883: KOTLIN-HANDLER answers (sum=10)` from process 4485 and `PLUGIN-CHECK k1 kotlin
  pid=4485 … battery=100 % (Full)`. The label was saved: "Patched src\counter.rs in 17.2 s.",
  `PLUGIN-CHECK k2 kotlin patched pid=4485 count=35 …`, the Kotlin side still logging from 4485,
  and `pidof` 4485.

Nothing in frus had to change for it.

## What changes

The guide's Android section now shows the Kotlin form whole: the table with both folders and the
Kotlin handler, a class answering the battery and saving power, how `getContext()` reads
(`context`), and where its compiler comes from in each kind of run.

## What is left

Nothing for Kotlin on Android. A Kotlin-only plugin still needs the Java base the stubs write
(Java is what the stubs are written in, and Kotlin calls it).

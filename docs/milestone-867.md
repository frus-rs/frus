# Milestone 867 — Hot reload with plugins that have a native side

Part of #216. Follows J863 (the connector) and J864 (the declaration), whose notes left this
open: a plugin's native side was not hot reloaded.

## Objective

`frus run` patches a debug build by default: the saved Rust is compiled into a patch and applied
to the running application, which keeps its process, its window and its state. The engine that
does it (a forked `dx`) builds the program itself, and its builds left the plugins' native sides
out:

- **Windows and Linux**: a plugin's `files` (a library `CHandler::load` opens, its data) were not
  placed beside the program the engine builds. `frus run` restarted to reload instead, and
  `--hot` was an error.
- **macOS**: the plugins' Swift and Objective-C were not compiled nor linked; the same restart.
- **Android**: the engine builds the package through a Gradle project of its own, which took
  neither the plugins' Java and Kotlin nor their manifest entries: a plugin answered
  `unavailable`, and the guide said `--no-hot`.

A restart is not hot reload. After this milestone an application with the template's battery
plugin is patched live on Windows and on an Android phone, the plugin answering before and after
the patch, in the same process.

## Design

All of it is in `frus-cli`: the engine is not changed (its revision stays), and nothing changes
in an application or a plugin.

### Android: the plugins' sources in the engine's Gradle project

The engine writes its Gradle project into the run's target folder
(`dx/<program>/<debug|release>/android/app/`) and builds it with `app/src/main/java` and
`app/src/main/kotlin` as sources. It creates `java` and never writes into it nor empties it
(it empties only the folder of the native libraries). So `frus run`, each time it starts the
engine (the first time, and at `R`):

- empties that `java` folder and writes into it frus's plugin runtime (`dev/frus/plugin/*.java`,
  the sources `frus build apk` compiles with `javac`) and every plugin's Java and Kotlin, each
  under its path below the folder its plugin declares (`plugins::hot::android_sources`). The
  engine's Gradle, with its Kotlin plugin, compiles them into the package's `classes.dex`,
  beside its own activity. Two plugins with a source at the same path stop the run, naming both.
- writes the manifest the engine is given (frus has written it since milestone 763) with the
  plugins' merged entries applied (`plugins::android::merge` and `apply`, as for `frus build
  apk`): their permissions, their `<manifest>` and `<application>` elements, and the meta-data
  naming each handler, which `PluginRuntime` reads. A permission the engine's manifest has
  already is taken once.
- writes the application's SDK levels into the engine's `Dioxus.toml` (`[android] min_sdk`,
  `target_sdk`, `compile_sdk`), so the plugins' Java compiles against the platform `frus build
  apk` compiles it against, not the engine's defaults (24 and 34).
- writes keep rules (`frus-plugins.pro`, named by `[android] proguard_rules`, which the engine
  copies beside its build script, where every `.pro` goes to R8): `dev.frus.plugin.**`, each
  plugin's handler, and every class of the packages of the plugins' sources
  (`plugins::hot::android_keep_rules`). They are reached through JNI and the manifest's
  meta-data, which R8 does not follow. Today's engine shrinks only a release build that has a
  signing configuration (`assembleRelease`), which the `Dioxus.toml` frus writes does not have,
  so `--hot --release` builds `assembleDebug` and nothing is shrunk; the rules are there for the
  day it does.

The classes are in the package, so the activity's class loader finds them, and the system can
make a service or receiver a plugin declares, exactly as in a package `frus build apk` makes.

What the Gradle project cannot take is code a plugin ships compiled: `jars` (or an `.aar`) and
`dex`. Its build script is the engine's template, which declares dependencies by coordinates
only. With such a plugin, a hot run on Android restarts to reload instead, says so and names the
plugin; `--hot` asked for is an error saying why (`plugins::hot::android_compiled`).

### Windows and Linux: the files kept beside the program

The engine builds the program into `dx/<program>/<debug|release>/<windows|linux>/app/`, which
it empties once, when its process starts its first build (before cargo runs; `prepare_build_dir`
runs once per process), then links the program there and starts it. A patch never empties it.
`frus run` keeps the plugins' files in that folder (`plugins::hot::ProgramFiles`): every tenth of
a second its loop puts back a file that is missing or is not the plugin's, so the files are
there again within 100 ms of the engine emptying the folder, and the program is linked and
started seconds later. A copy is given its source's time, and a file counts as the plugin's when
its size and time are the source's: a copy cut short, or an old library that outlived the last
run (Windows lets go of a killed program's files a moment after `taskkill` returns, and the
engine ignores a folder it could not empty), is replaced. One that cannot be replaced (the
running program holds it) is left; if the program starts with a file missing or old, that is
said, naming the file and the copy's error. `R` starts the engine again, which empties the
folder again, and the files are placed as they are then.

### macOS: Swift linked through the engine's `cargo rustc`

The engine builds the program with `cargo rustc`, and passes `--rustc-args` to it. `frus run`
compiles the plugins' Swift and Objective-C into a library as without hot reload
(`swift::for_desktop`), and hands its link arguments (`-force_load` of the library, Swift's
library folders, the frameworks) to the engine as `--rustc-args='-Clink-arg=…' …`, each
argument single-quoted since the engine splits the string as a POSIX shell does
(`plugins::hot::rustc_args`). The engine keeps the program's own link arguments for its fat link;
a patch is linked against the running program, which has the Swift already. The engine's rule
for a patch's link keeps `-framework`, `-l…` and a separate `-L <folder>`, but not the joined
`-L/folder` frus passes nor the `-force_load`: the library is not linked twice, and the Swift
library folders a patch does not need are left out, which does no harm.

### A plugin's native code changes during the run

A patch carries the application's Rust, never Java, Swift or a library. `frus run` watches the
plugins' native files (`plugins::hot::NativeWatch`: Java and Kotlin on Android, the `files` on
Windows and Linux, the Swift and Objective-C on a Mac). Once a second it lists the declared
folders again, so a source added or removed counts as well as one changed, and the first time
one of a plugin's changes it says so once:

> BatteryAndroid.java of battery_plugin changed: a patch carries the application's Rust, not a
> plugin's native code, so the running application still has the old one. `R` starts it again
> with the new one.

`R` reads the plugins again (their tables included: a plugin added, a permission or a file
declared), writes the engine's manifest, keep rules and Java folder again, lists the files
again, and starts the engine, and the watch starts over. On Android a mistake found then ends
the run, and the device log it follows with it. Plugins are read once at the start of a run
(`cargo metadata`), and again only at `R`.

### The web

Unchanged since J863: the hot web run serves the plugins' scripts like the plain one
(`run::plugin_scripts`).

## Alternatives weighed

- **Changing the engine** (a `Dioxus.toml` key for extra Java folders, jars or manifest
  fragments). It would take jars too, but every machine would reinstall the engine (twenty
  minutes), and the fork would drift further from upstream, which frus means to return to once
  DioxusLabs/dioxus#5967 and #5977 are merged. The engine's existing folders and options carry
  everything but compiled Android code.
- **Loading the plugins' dex at run time** (a `DexClassLoader` over the dex `frus build apk`
  makes, pushed to the device). It would take jars and dex as well, but the system cannot make a
  service, receiver or activity from a class loader of the application's own, so a plugin
  declaring one would fail only under hot reload. Compiling the sources into the package keeps
  the hot package the same as the plain one.
- **An environment variable telling `CHandler::load` where the files are.** It would serve a
  library the plugin opens through frus, but not a data file the plugin's own code looks for
  beside the program. The files go where the program is, as everywhere else.
- **Placing the files once, after the engine's build.** The engine starts the program as soon
  as it is linked: there is no moment between the two for `frus run` to use. Keeping the folder
  filled from the moment the engine empties it needs no such moment.

## Tests

`frus-cli`:

- `plugins::hot`: the link arguments quoted for the engine (spaces, a quote inside); the files
  placed once the engine makes the folder, left alone when they are the plugin's, placed again
  after the folder is emptied, a copy cut short or older than its source replaced, one that
  cannot be replaced said with why; a changed, added or removed native file said once per
  plugin; the keep rules (runtime, handler, packages, each once); the Gradle project's sources
  (the runtime, Java and Kotlin of two plugins at their package paths, other files skipped, a
  source left by an earlier run removed, no runtime without plugin sources, a clash between two
  plugins and a missing folder are errors); the plugins with compiled Android code named; the
  desktop's native files grouped by plugin for each platform.
- `hot::the_engine_s_android_project_declares_the_configuration_changes`: the engine's manifest
  now carries a plugin's new permission, its receiver and its handler's meta-data, and a
  permission it shares with the engine's own once; its `Dioxus.toml` has the application's SDK
  levels and names the keep rules, which are written beside it.

## Device evidence

A plugin and an application made outside the repository with this branch's CLI:
`frus create battery_plugin --template plugin --org dev.example`, `frus create battery_app`, the
application depending on the plugin by path. To try a `files` side on Windows, the plugin's
`[package.metadata.frus.plugin.windows]` also ships `native/ping_side.dll`, a 20-line C-ABI
library (`ping_call` answers `"pong from ping_side.dll v1"`), which the application opens with
`CHandler::load("ping_side.dll", "ping")`. The counter's state counts by itself every second. At
each multiple of five its `build` asks both plugins and logs
`PLUGIN-CHECK <label> pid=<process> count=<n> battery=… ping=…`. `<label>` is a constant that is
edited during the run. Plain `frus run` each time, with no `--hot` or `--no-hot`.

- **Windows** (`-d windows`). Logged: "Beside the program, from the plugins: ping_side.dll."
  (placed after the engine emptied `dx/battery_app/debug/windows/app/`, where the program ran),
  then `PLUGIN-CHECK v1 pid=22740 count=20 battery=53 % (Discharging) ping=pong from
  ping_side.dll v1 (ping)`. The label was saved as `v2 patched`: "Patched src\counter.rs in
  5.1 s.", then `PLUGIN-CHECK v2 patched pid=22740 count=25 battery=53 % (Discharging)
  ping=pong from ping_side.dll v1 (ping)`. The process (`battery_app-d5bee281.exe`, 22740 in
  `tasklist`) is the same, the count went on from 20, and both sides answered: the Rust one and
  the DLL's. Touching `ping_side.dll` printed the "changed … `R` starts it again" line once.
- **Android** (the Huawei STK-L21, Android 10, `-d XMJNW19B23011768`). The engine's Gradle
  project held `dev/frus/plugin/*.java`, `BatteryPluginAndroid.java` and `BatteryPluginApi.java`,
  and its manifest held `<meta-data android:name="dev.frus.plugin.battery_plugin"
  android:value="dev.example.battery_plugin.BatteryPluginAndroid"/>`. Logcat, through `frus
  run`: `PLUGIN-CHECK v1 pid=13807 count=25 battery=100 % (Full)`, then the label was saved:
  "Patched src\counter.rs in 15.6 s.", `PLUGIN-CHECK v2 patched pid=13807 count=30
  battery=100 % (Full)`, and `pidof` still gave 13807. The answer comes from the Java side
  (the sticky `ACTION_BATTERY_CHANGED`). A screenshot after the patch shows the counter at 41,
  still counting. Touching `BatteryPluginAndroid.java` printed the notice.
- **Android, after the review fixes** (same phone). The engine's `Dioxus.toml` had `[android]
  min_sdk = 24`, `target_sdk = 34`, `compile_sdk = 34` (the application's) and `proguard_rules
  = ["frus-plugins.pro"]`, copied to `app/frus-plugins.pro` beside the build script. The plugin
  answered (`PLUGIN-CHECK v1 pid=20717 … battery=100 % (Full)`). With
  `permissions = ["android.permission.BLUETOOTH"]` added to the plugin's table, `R` gave
  "Restarted in 40.4 s.", `PLUGIN-CHECK v1 pid=21728 …`, and `dumpsys package` listed
  `android.permission.BLUETOOTH: granted=true`. A new `Extra.java` in the plugin's folder was
  reported ("Extra.java of battery_plugin changed …"). Then a save: "Patched src\counter.rs in
  9.4 s.", `PLUGIN-CHECK v3 after R pid=21728 count=20 battery=100 % (Full)`, the same process.
- **The web**: not run again in this milestone (its code did not change).
- **macOS**: the command line is unit-tested only (see What is left).

## What is left

- **Compiled Android code under hot reload** (`jars`, `aar`, `dex`): the engine's Gradle project
  declares dependencies by coordinates only. Such a plugin restarts to reload on Android.
- **Swift under hot reload on a Mac** is built and linked as described, its command line is
  unit-tested, and CI's macOS job compiles it; it has not been run on a Mac. The macOS hot
  program is the engine's bundle, whose `Info.plist` does not carry the usage strings a plugin
  declares (as before this milestone, for the application's own).

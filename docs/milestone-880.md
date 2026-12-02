# Milestone 880 — Hot reload takes in the compiled Android code a plugin ships

Part of #216. J867 brought a plugin's native side into the hot-reload engine's builds: its Java
and Kotlin, its manifest entries, its desktop files, its Swift. It left one case out, named in
its notes: a plugin whose Android table ships compiled code (`jars`, which may be `.aar`s, and
`dex`). The engine's Gradle project declares its dependencies by Maven coordinates only, so
such a run restarted to reload instead of patching, said so, and `--hot` was an error.

## Objective

`frus run` patches an application whose plugins ship compiled Android code, the same as one
whose plugins ship sources: the libraries are on the compile path of the plugins' Java and
Kotlin, and their classes, with the dex files', are in the package the engine installs.

## Design

All of it is in `frus-cli`; the engine is not changed (its revision stays, as J867 chose).

### A Gradle plugin in the project's `buildSrc`

The engine writes its Gradle project into the run's target folder and builds it with the
Gradle it pins. Two things of it are open to frus. Gradle compiles a `buildSrc` folder at the
root of a project before configuring it, and puts what it builds on the build scripts' class
path; the engine never writes or empties that folder. And the engine applies to its
application module every plugin id `Dioxus.toml` lists under `[android] gradle_plugins`.

So `frus run` writes, at each start of the engine (`plugins::hot::android_compiled`):

- `buildSrc/build.gradle`, applying Groovy's plugin for precompiled scripts, which Gradle
  carries: nothing is downloaded, offline builds work;
- `buildSrc/src/main/groovy/frus-plugins.gradle`, the plugin (id `frus-plugins`), a constant
  text, so `buildSrc` is compiled once and not again at each run;
- `frus-plugins/jars.txt`, a library per line: a `.jar` as the plugin ships it, an `.aar`'s
  `classes.jar` unpacked, as `frus build apk` takes an `.aar`'s code;
- `frus-plugins/dex/`, each dex file under a name of its own (two plugins may each ship a
  `classes.dex`);
- `frus-plugins/keep.pro`, a rule per package of the libraries' classes;

and `Dioxus.toml` gains `gradle_plugins = ["frus-plugins"]`. The plugin, once the Android
application plugin is applied:

- adds each library to `implementation`: the plugins' sources compile against it, and the
  Android Gradle plugin dexes and packages it like any other dependency;
- adds `keep.pro` to every build type's ProGuard files: a release build that shrinks the code
  keeps the classes reached through JNI and the manifest, as J867's rules do for the sources;
- adds the `dex` folder to the dex folders of every packaging task
  (`PackageAndroidArtifact.dexFolders`). The packager names every dex file it is given in turn
  (`classes.dex`, `classes2.dex`, ...), so a plugin's dex joins the package's without a name
  clash, and Android (minimum SDK 21 and up) loads them all. `buildSrc` does not see the
  Android Gradle plugin's classes (they are on the root project's build script class path), so
  the task type is found by name through that plugin's class loader.

A run without compiled code writes no `gradle_plugins` and takes `buildSrc` away if frus wrote
it (its first line says so); a `buildSrc` someone else wrote is left alone.

frus's plugin runtime (`dev/frus/plugin/*.java`) is now written into the project's Java folder
when a plugin has compiled code and no sources too: a handler in a library extends it.

### Watched like the sources

The libraries and dex files are among the plugin's native files that J867's watch follows: a
new build of one is said once, and `R` takes it in.

### What goes away

The restart fallback for Android and its `--hot` error: there is no Android plugin hot reload
cannot take now.

## Alternatives weighed

- **Changing the engine** (a `Dioxus.toml` key for local libraries). Its template renders
  `gradle_dependencies` as `implementation("…")` with Handlebars' HTML escaping, so no file
  path can be written there without a change in the fork, and every machine would reinstall the
  engine (twenty minutes). `buildSrc` and `gradle_plugins` are both already there.
- **A Gradle init script.** Gradle reads them from the user's Gradle home (every build of every
  project on the machine) or from `-I`, which the engine does not pass.
- **Dexing the libraries with D8 in frus, and giving Gradle only dex.** The plugins' sources,
  compiled by Gradle, need the libraries' classes on their compile path anyway
  (`compileOnly`), and a release build would not shrink them. Gradle dexes a jar the way it
  dexes every other dependency.
- **Loading the dex at run time** (`DexClassLoader`): rejected in J867 for the same reason; a
  service, receiver or activity in it could not be made by the system.

## Tests

`frus-cli`:

- `plugins::hot::tests::compiled_android_code_is_laid_out_for_the_gradle_project`: a plugin
  with a jar and a dex and another with a dex: the libraries' list, the dex files under names of
  their own, a keep rule per package (each once, none for `META-INF`), the Gradle plugin and the
  build compiling it; the runtime written for a plugin with only compiled code; the watch
  listing the libraries and dex files; a declared file missing is an error naming it; a run
  without compiled code leaves nothing, and a `buildSrc` frus did not write stays.
- `hot::tests::the_engine_s_android_project_declares_the_configuration_changes`: the engine's
  `Dioxus.toml` names the Gradle plugin when a plugin ships compiled code, and not otherwise.

## Evidence

- **The engine's own Gradle build.** J867's run left the engine's Gradle project of
  `battery_app` on disk (`target/frus-hot/target/dx/battery_app/debug/android/app`, Gradle
  9.1.0, Android Gradle plugin 8.7.0). The files above were laid out in it from this branch's
  source (the Groovy script taken from `plugins/hot.rs` as it is), `id("frus-plugins")` added
  where the engine renders `gradle_plugins`, and the plugin given a jar (`helper.jar`,
  `dev.example.helper.Helper`, which its Java handler calls) and a dex (`extra.dex`,
  `dev.example.dexonly.DexOnly`, which the handler reaches by name). `gradlew assembleDebug
  --offline`: `:buildSrc:compileGroovyPlugins` and the rest of `buildSrc` built with nothing
  downloaded, `BUILD SUCCESSFUL`. The package's dex files, read with `dexdump`: `classes.dex`
  holds `Ldev/example/helper/Helper;` (the library, dexed by Gradle), `classes6.dex` the
  plugin's classes (compiled against the library), `classes8.dex` `Ldev/example/dexonly/
  DexOnly;` (the plugin's dex, numbered after the others by the packager).
- **On the Huawei STK-L21** (Android 10), `frus run -d XMJNW19B23011768` with hot reload (the
  default), built from the top of the stack (J880, J882, J881), the plugin declaring
  `jars = ["android/libs/helper.jar"]` and `dex = ["android/dex/extra.dex"]`. The run said
  "Into the package, from the plugins' compiled code: helper.jar, extra.dex." and did not
  restart to reload. The plugin's handler, at each battery call, logs what the library and the
  dex answer: `FRUS-880: jar=helper.jar v1 dex=extra.dex v1` in process 20788, beside
  `PLUGIN-CHECK v4 J882 stack pid=20788 count=0 battery=94 % (Charging)`. The application's
  label was then saved: "Patched src\counter.rs in 12.6 s.", `PLUGIN-CHECK v5 J880 phone
  pid=20788 count=30 …`, `FRUS-880: jar=helper.jar v1 dex=extra.dex v1` still logged by 20788,
  and `pidof` gave 20788: patched in place, both kinds of compiled code still answering.

## What is left

- An `.aar`'s resources and manifest are not merged, under hot reload as in `frus build apk`
  (its code only).

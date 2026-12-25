# Milestone 1017: the first start compiles less, and earlier

Since milestone 1016 the applications of a machine share their compiled dependencies, and the
second one starts in about a minute. The first still compiled for thirteen minutes on a desktop
and seventeen on the web, while somebody waited.

## Objective

- The dependencies take much less time to compile, with frames as fluid as before.
- They are compiled while nobody waits, where that is possible.

## Decisions

- **A level of optimisation for each dependency.** The manifest `frus create` writes optimises
  every dependency fully in development. A hot-reload build now does that for what each frame
  runs and what decodes pictures, lightly for the rest, and not at all for what only runs while
  building (procedural macros, code generators) or once in a while (the operating system's
  bindings, the console). None carries debug information: a debugger still steps through the
  application's own code, and shows the functions of a dependency by name, without their lines.
- **In the package made for hot reload, not in the template.** Applications that already exist
  gain it too, and the list follows frus. Only the profile as `frus create` wrote it is
  replaced: another level, or one for a crate by its name, is the developer's and wins.
  `cargo build` and `frus run --no-hot` build with the manifest as it is.
- **`frus create` compiles in the background**, at a low priority, once the dependencies and the
  engine are downloaded. A first `frus run` started before the end waits for it, and says so.
  `--no-fetch` does not start it.
- **`frus precache` compiles at installation.** It makes a new application in `~/.frus`,
  compiles its dependencies and deletes it. `frus precache web` does it for the web, which
  `frus create` does not compile for: it would double the work for whoever never opens a browser.
- **An empty program, built by the engine.** What is compiled ahead is a program without a line
  of the application's, with its dependencies and the flags of a run. Compiling the application
  itself would hold its folders, and would fail on code being written.
- **Compiled once.** What was compiled last is noted beside it, by a hash of the manifest and the
  lockfile without the application's name: `frus create` starts nothing for a second application
  with the same dependencies.

## Measures

Windows, 12 cores, an empty `~/.frus/build/`.

| | before | now |
|---|---|---|
| the dependencies, for the desktop | 13 min 25 s with the first start | 6 min 27 s, `frus precache` |
| the first start after that | | 50 s |
| the first start on the web, after `frus precache web` | about 17 min | 26 s |
| a new frame of 120 changed lines | 20.3 ms | 19.3 ms |
| decoding a JPEG of 1600 × 1200 | 9.4 ms | 10.1 ms |
| decoding a PNG of 1600 × 1200 | 16.6 ms | 18.3 ms |

The last three are the same program built with each profile, run five times in turn: the medians,
with 3 to 5 ms between the runs of one program. On a computer busy with
other builds the background one gives way to them, and takes much longer.

## Found on the way

`frus run -d web` ended as Edge opened, on a computer where Windows applies it a compatibility
layer: Edge starts itself again, and the process the run follows ends. The run took it for a
closed window and stopped serving a page that was still loading. Edge is now asked not to.

## Alternatives

- **No optimisation outside the renderer.** Somewhat quicker to compile, but the application's
  other dependencies (a parser, a database) would run at their slowest with nobody told.
- **Ready-made dependencies to download.** They fit one version of Rust, one set of features and
  one lockfile. Every update of a crate would make them useless.
- **A shared cache of compilations such as sccache.** Another program to install, and it changes
  nothing for the first application.

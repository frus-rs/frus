# Milestone 1015: a first run that only compiles

The first `frus run` of a new application waited for everything at once: the crates, the
hot-reload engine, then the build. Measured on Windows with an empty cargo cache and
`frus = "0.8"`:

| step | time | how often |
|---|---|---|
| downloading the crates (563 MB) | 1 min 18 s | once per machine |
| compiling frus and its dependencies, unoptimised | 4 min 37 s | once per application |
| installing the engine (`cargo install`) | about 20 min (the tool's own estimate) | once per machine |

## Objective

- No download left for the first run on this computer.
- The engine downloaded, not compiled.

## Decisions

- **The engine built ahead.** `.github/workflows/engine.yml` builds `dx` at the pinned revision
  for five systems; the archives are the files of the release `dx-<commit>` of the fork, `KalybosPro/dioxus`. Their SHA-256 are
  in `hot.rs`, not beside the archives, so a file replaced in the release is refused. The
  program must also answer `--version` before it is put in place: a Linux older than the one it
  was built on compiles it instead, as does a system with no archive.
- **`frus create` downloads, never compiles.** It takes the engine only ready-made, and a
  failure is a warning: the application is written, and the run fetches what is missing.
- **`cargo tree`, not `cargo fetch`.** `cargo fetch` takes no features, and left out the crates
  that only `frus/hot-reload` brings. `cargo tree --features frus/hot-reload` downloads them,
  and writes `Cargo.lock`.
- **The engine's package too, for every platform.** With the application's crates for this
  computer alone, a run with cargo offline stopped at once: the engine starts with
  `cargo metadata`, which needs the crates of every target, in the package made for it, whose
  `wasm-bindgen` is pinned. So that package is made at `frus create`, and its crates fetched.
- **This computer only.** A new application is made for every platform by default; fetching the
  Android SDK, the NDK and a JDK for each would cost gigabytes to someone writing a desktop
  application. The first command that builds for a platform still fetches its part.
- **`frus precache` and two install scripts.** `cargo install` runs nothing after itself, so the
  engine cannot come with it: the scripts run one, then the other.

## Alternatives

- **Compiling at `frus create`, in the background.** It would take the compile out of the wait too,
  but only with exactly the flags of the run, and a run started meanwhile would wait on it. Left
  for later.
- **The digest in a file beside the archive.** It says the download is whole, not that it is the
  file that was built.

## Result

On Windows, with empty cargo and frus caches: `frus create` takes about a minute and a half, the engine
(34 MB) and every crate (868 MB of cargo cache) included. `frus run` then starts the application
with hot reload while cargo is offline (`CARGO_NET_OFFLINE=true`).

What is left is the compile, and it is long: 14 min 20 s for that first run. The template builds
its dependencies at `opt-level = 3` in development too, which the 4 min 37 s above, measured on a
bare package, did not. Every new application pays it again. Sharing the compiled dependencies
between applications is the next step.

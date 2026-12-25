# Milestone 1016: applications share their compiled dependencies

After milestone 1015 the first `frus run` of an application only compiles, and that took a
quarter of an hour: some three hundred crates, optimised in development too. Every new
application compiled the same crates again, into its own `target/`.

## Objective

- The second application of a machine starts without compiling the dependencies again.
- Nothing to configure, and a setting of the developer's own is respected.

## Decisions

- **Cargo's `build-dir`.** Stable since cargo 1.91, it separates what cargo compiles on the way
  from what it makes of it. Hot-reload runs put the first in `~/.frus/build/<rust version>/`,
  common to every application, and keep the second in the application's
  `target/frus-hot/build/`. Cargo itself tells builds apart by version, features and flags. With
  an older cargo, or a `build-dir` already configured, a run builds in `target/` as before.
- **A link for the engine.** `dx` works from the linker's command, and has the program linked at
  each start by deleting its fingerprint in `<target>/<triple>/<profile>/.fingerprint`. With the
  fingerprints elsewhere, the second start of an unchanged application failed ("Missing linker
  args for fat link"). That folder is now a link to the shared one, a junction on Windows.
- **A feature of its own for each application.** Cargo identifies a package at its workspace's
  root by name, version and features, not by where it is: two applications called `my_app`, or
  one running on two simulated devices, would write the same files. The package made for hot
  reload declares an empty feature named after the application's path and the run's session.
- **What it takes on the disk.** About 2.8 GB of dependencies for a computer's own target, once,
  and 1.3 GB for each application (it was in `target/` before). `frus clean` deletes the
  application's part. Each run deletes that of applications no longer on the disk, and the
  folder of a Rust version unused for a month. `frus clean --shared` deletes everything.

## Alternatives

- **One `CARGO_TARGET_DIR` for every application.** The programs, the engine's files and their
  locks would be common too.
- **Copying a finished build into each new application.** Gigabytes for each, and stale at the
  first update of a crate.
- **`build-dir` in the template's `.cargo/config.toml`.** It would serve plain `cargo` and
  editors too, but it is a file committed with the application that decides for every machine
  that builds it.

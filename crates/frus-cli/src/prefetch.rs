// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What the first `frus run` needs, downloaded before it (milestone 1015).
//!
//! `frus create` ends by downloading the new application's dependencies and the hot-reload
//! engine, side by side: the first run then compiles, and waits for no download. Only for this
//! computer: the tools Android and the web take are fetched by the first command that builds for
//! them. A failure here fails nothing, as the run fetches whatever is still missing.
//!
//! `frus precache` fetches the engine alone, right after the tool is installed.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::project::Project;
use crate::report::{say, warn};

/// Downloads what the application in `dir` needs to run on this computer.
pub(crate) fn application(dir: &Path) {
    say(
        "Downloading the dependencies and the hot-reload engine, for the first run to start \
         sooner (`--no-fetch` leaves them to it)…",
    );
    let (dependencies, engine) = std::thread::scope(|scope| {
        let engine = scope.spawn(crate::hot::prefetch_engine);
        let dependencies = dependencies(dir);
        (
            dependencies,
            engine
                .join()
                .unwrap_or_else(|_| Err("the download stopped".into())),
        )
    });
    if let Err(error) = dependencies {
        warn(&format!(
            "the dependencies are not all downloaded ({error}): the first run fetches the rest"
        ));
    }
    match engine {
        Ok(true) => {}
        Ok(false) => say(
            "The hot-reload engine is not built ahead for this system: the first `frus run`, or \
             `frus precache`, compiles it (about twenty minutes, once).",
        ),
        Err(error) => warn(&format!(
            "the hot-reload engine is not downloaded ({error}): the first run installs it"
        )),
    }
}

/// Downloads the crates of the application in `dir`, and writes its `Cargo.lock`.
///
/// Twice, as the run reads them: the application's, for this computer; then those of the package
/// the hot-reload engine builds in its place (`hot::shadow`), whose `wasm-bindgen` is pinned.
/// That one is for every platform: the engine starts with `cargo metadata`, which needs them
/// all. A library has no such package.
fn dependencies(dir: &Path) -> Result<(), String> {
    crate::cargo::run(&mut download(dir, &[]))?;
    match Project::find(dir) {
        Ok(project) => {
            let shadow = crate::hot::shadow(&project)?;
            crate::cargo::run(&mut download(&shadow, &["--target", "all"]))
        }
        Err(_) => Ok(()),
    }
}

/// The command that downloads what the package in `dir` depends on. `cargo tree` rather than
/// `cargo fetch`, which takes no features and so leaves out the crates only `frus/hot-reload`
/// brings.
fn download(dir: &Path, more: &[&str]) -> Command {
    let mut command = Command::new("cargo");
    command
        .args(["tree", "--features", "frus/hot-reload"])
        .args(more)
        .current_dir(dir)
        .stdout(Stdio::null());
    command
}

/// `frus precache`: the hot-reload engine, downloaded, or compiled where it is not built ahead.
pub(crate) fn precache() -> Result<(), String> {
    let engine = crate::hot::engine()?;
    say(&format!(
        "The hot-reload engine is ready: {}",
        engine.display()
    ));
    Ok(())
}

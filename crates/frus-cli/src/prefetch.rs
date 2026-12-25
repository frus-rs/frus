// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What the first `frus run` needs, downloaded before it (milestone 1014).
//!
//! `frus create` ends by downloading the new application's dependencies and the hot-reload
//! engine, side by side: the first run then compiles, and waits for no download. Only for this
//! computer: what Android and the web take is fetched by the first command that builds for
//! them. A failure here fails nothing, as the run fetches whatever is still missing.
//!
//! `frus precache` fetches the engine alone, right after the tool is installed.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::report::{say, warn};

/// Downloads what the application in `dir` needs to run on this computer.
pub(crate) fn application(dir: &Path) {
    say(
        "Downloading the dependencies and the hot-reload engine, for the first run to start \
         sooner (`--no-fetch` leaves them to it)…",
    );
    let (dependencies, engine) = std::thread::scope(|scope| {
        let engine = scope.spawn(crate::hot::prefetch_engine);
        let dependencies = crate::cargo::run(&mut dependencies(dir));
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

/// The command that downloads the crates a hot-reload run on this computer builds, and writes
/// `Cargo.lock`. `cargo tree` rather than `cargo fetch`, which takes no features and so leaves
/// out the crates only `frus/hot-reload` brings.
fn dependencies(dir: &Path) -> Command {
    let mut command = Command::new("cargo");
    command
        .args(["tree", "--features", "frus/hot-reload"])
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

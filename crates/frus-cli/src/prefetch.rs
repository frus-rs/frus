// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What the first `frus run` needs, downloaded before it (milestone 1015).
//!
//! `frus create` ends by downloading the new application's dependencies and the hot-reload
//! engine, side by side: the first run then compiles, and waits for no download. Only for this
//! computer: the tools Android and the web take are fetched by the first command that builds for
//! them. A failure here fails nothing, as the run fetches whatever is still missing.
//!
//! `frus precache` fetches the engine right after the tool is installed, and compiles what every
//! application shares.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::project::Project;
use crate::report::{say, warn};
use crate::warm::For;

/// Downloads what the application in `dir` needs to run on this computer.
pub(crate) fn application(dir: &Path) {
    // As every later command sees it: the package made for hot reload is written from this path.
    let dir = &std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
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
    // Compiled in the background too, when all it takes is there (milestone 1017).
    let ready = dependencies.is_ok() && matches!(engine, Ok(true));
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
    let project = Project::find(dir).ok().filter(|_| ready);
    if project.is_some_and(|project| !crate::warm::is_done(&project)) {
        match crate::warm::in_background(dir) {
            Ok(()) => say(
                "Compiling the dependencies in the background, once for every application: a \
                 first run started before the end waits for it.",
            ),
            Err(error) => warn(&format!(
                "the dependencies are not compiled ahead ({error}): the first run does it"
            )),
        }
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

/// `frus precache`: the hot-reload engine, downloaded, or compiled where it is not built ahead;
/// then the dependencies of a new application, compiled for this computer, or for the web.
pub(crate) fn precache(platform: For) -> Result<(), String> {
    crate::hot::engine()?;
    // A new application, made to be compiled and deleted.
    let home = crate::setup::frus_home().join("precache");
    let dir = home.join(std::process::id().to_string());
    let made = crate::create::create(&crate::create::Options {
        dir: dir.clone(),
        name: Some("precache".into()),
        org: crate::create::DEFAULT_ORG.into(),
        frus_path: None,
        git: false,
        fetch: false,
        platforms: None,
        deeplink: None,
        description: None,
        template: crate::create::Template::App,
    });
    let done = made.and_then(|_| {
        say("Compiling the dependencies every application shares (several minutes, once)…");
        dependencies(&dir)?;
        crate::warm::dependencies(&Project::find(&dir)?, platform)
    });
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir(&home);
    say(if done? {
        "Ready: the first `frus run` compiles the application alone."
    } else {
        "The hot-reload engine is ready. The dependencies are compiled in each application: \
         sharing them takes cargo 1.91, and no `build-dir` of your own."
    });
    Ok(())
}

/// `frus precache --application <dir>`: what `frus create` starts in the background.
pub(crate) fn precache_application(dir: &Path) -> Result<(), String> {
    crate::warm::dependencies(&Project::find(dir)?, For::Desktop).map(|_| ())
}

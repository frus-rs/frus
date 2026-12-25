// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus run` (the default since milestone 754, `--hot` before): **true hot reload** on the desktop (milestone 670), the web (milestone 679)
//! and Android (milestone 680). The application keeps
//! running; each saved change is compiled into a patch and applied to it in place, with every
//! state where it was.
//!
//! The patching is subsecond's, driven by Dioxus's CLI (`dx serve --hot-patch`). Three things make
//! it work for a frus application without changing it:
//!
//! - **The engine** is `dx` 0.7.10 with frus's changes — the fix for its Windows stubs
//!   (DioxusLabs/dioxus#5966), the linker command files that lost clang's paths on Windows, and
//!   `android_res`, which gives its Android project the application's own icons (milestone
//!   680) — installed once into `~/.frus/tools` until a release has them.
//! - **A shadow package** in `target/frus-hot/`: a patch replaces the program's own crate, and a
//!   frus application keeps its code in its library. The shadow is a package whose program *is*
//!   `src/lib.rs`. Its `src` is a copy of the application's, kept in step while the run lasts
//!   ([`Mirror`]): `dx` watches it as its own, which it does not do through a link. The other
//!   folders are linked. The application's manifest is never touched.
//! - **The `hot-reload` feature** of frus (milestone 669), turned on for that build only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::SystemTime;

use crate::project::Project;

/// Where the fixed `dx` comes from: the fix on top of the 0.7.10 release, which matches the
/// patch protocol of frus's `hot-reload` feature.
///
/// On Linux this revision builds OpenSSL from its sources (milestone 843): with the system's
/// OpenSSL, installing the engine needed `libssl-dev`, which takes the administrator's password,
/// and a machine without it ran with restarts.
const ENGINE_REPO: &str = "https://github.com/KalybosPro/dioxus";
const ENGINE_REV: &str = "b1cd923bb0c93b2e12f046b34f5c1eb105c77e79";

/// The engine built ahead for each system (milestone 1015), as the `engine.yml` workflow made it:
/// the system and the processor, as `std::env::consts` spells them, and the archive's SHA-256.
/// They are the files of the release `dx-<commit>` of [`ENGINE_REPO`], and change with [`ENGINE_REV`].
const ENGINE_BUILDS: &[(&str, &str, &str)] = &[
    (
        "linux",
        "aarch64",
        "9746f1cbbcbbe4b538553064745c886c30f84594f84d0482af111934a1b6bc4e",
    ),
    (
        "linux",
        "x86_64",
        "a82606815deabb9d2b49fe8c7a22acef7a3935eff58bddbfb7dd6dd52ddbd640",
    ),
    (
        "macos",
        "aarch64",
        "4edf2940ee943030c5efb9afe34d4425c833c6bfb4dacbc67212d7ba36e08c40",
    ),
    (
        "macos",
        "x86_64",
        "8d8a07c377f3bc919ad7662fd630318946e99cb12d5ab6d8587d67dd7c0ce1b6",
    ),
    (
        "windows",
        "x86_64",
        "9b4b63e76c1beb28c338d29e62050bb60bd43e008247eec829a4062832859c79",
    ),
];

/// The Perl modules OpenSSL's build script loads: Debian's `perl` has them all, while Fedora
/// splits them into packages of their own that a minimal installation leaves out.
const OPENSSL_BUILD_PERL_MODULES: [&str; 5] = [
    "FindBin",
    "IPC::Cmd",
    "File::Compare",
    "File::Copy",
    "Time::Local",
];

/// What building the engine needs and this machine lacks, as what to do about it. On Linux the
/// engine builds OpenSSL from its sources, which takes Perl and `make` besides the C compiler
/// Rust already links with; a package manager installs them, which frus cannot do without the
/// administrator's password.
pub(crate) fn missing_build_requirement() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let perl = Command::new("perl")
        .args(OPENSSL_BUILD_PERL_MODULES.map(|module| format!("-M{module}")))
        .args(["-e", "1"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let make = Command::new("make")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    build_requirement(perl, make)
}

/// What to install, given whether Perl (with the modules OpenSSL's build loads) and `make` are
/// there.
fn build_requirement(perl: bool, make: bool) -> Option<String> {
    let missing = match (perl, make) {
        (true, true) => return None,
        (false, true) => "Perl",
        (true, false) => "make",
        (false, false) => "Perl and make",
    };
    Some(format!(
        "building the hot-reload engine needs {missing}: `sudo apt install perl make` \
         (Fedora: `sudo dnf install perl make`), then run again"
    ))
}

/// Where the patch engine is installed: `~/.frus/tools/dx-<commit>/`.
fn engine_root() -> PathBuf {
    crate::setup::frus_home()
        .join("tools")
        .join(format!("dx-{}", &ENGINE_REV[..7]))
}

/// The patch engine's program, installed or not.
pub(crate) fn engine_path() -> PathBuf {
    engine_root()
        .join("bin")
        .join(if cfg!(windows) { "dx.exe" } else { "dx" })
}

/// The engine's command, its compiles incremental whatever the environment says: a patch
/// recompiles the application's crate, and with `CARGO_INCREMENTAL=0` inherited from a shell
/// that took 20 s instead of 2 (milestone 816).
pub(crate) fn engine_command(engine: &Path) -> Command {
    let mut command = Command::new(engine);
    command.env("CARGO_INCREMENTAL", "1");
    command
}

/// Where the engine built for `os` and `arch` is downloaded, and the SHA-256 of the archive.
/// `None` for a system it is not built for.
fn engine_build(
    builds: &[(&str, &str, &'static str)],
    os: &str,
    arch: &str,
) -> Option<(String, &'static str)> {
    let (_, _, sha256) = builds.iter().find(|(o, a, _)| *o == os && *a == arch)?;
    let rev = &ENGINE_REV[..7];
    Some((
        format!(
            "https://github.com/KalybosPro/dioxus/releases/download/dx-{rev}/dx-{rev}-{os}-{arch}.tar.gz"
        ),
        sha256,
    ))
}

/// The engine downloaded ready-made (milestone 1015): `Ok(false)` when it is not built for this
/// system. The archive is checked before it is unpacked, and the program must run here before
/// it is put in its place: an older Linux may lack the C library it was linked with.
///
/// Nothing locks: each process unpacks in a folder of its own, and the last step is a rename.
fn download_engine() -> Result<bool, String> {
    let Some((url, sha256)) =
        engine_build(ENGINE_BUILDS, std::env::consts::OS, std::env::consts::ARCH)
    else {
        return Ok(false);
    };
    crate::report::say("Downloading the hot-reload engine (once)…");
    let exe = engine_path();
    let part = engine_root().join(format!("part-{}", std::process::id()));
    let fetched = fetch_engine(&url, sha256, &part, &exe);
    let _ = std::fs::remove_dir_all(&part);
    // Another process may have put it there meanwhile, and may be running it.
    if fetched.is_err() && exe.is_file() {
        return Ok(true);
    }
    fetched.map(|()| true)
}

fn fetch_engine(url: &str, sha256: &str, part: &Path, exe: &Path) -> Result<(), String> {
    use crate::setup;
    let archive = part.join("dx.tar.gz");
    setup::download_quietly(url, &archive)?;
    let bytes = std::fs::read(&archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let digest = setup::hex(&setup::sha256(&bytes));
    if digest != sha256 {
        return Err(format!(
            "{url} is not the file frus expects (its SHA-256 is {digest}, not {sha256})"
        ));
    }
    setup::extract(&archive, part)?;
    let program = part.join(exe.file_name().unwrap_or_default());
    let runs = Command::new(&program)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !runs {
        return Err("the engine built ahead does not run on this system".into());
    }
    if let Some(dir) = exe.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::rename(&program, exe).map_err(|e| format!("{}: {e}", exe.display()))
}

/// The engine, if it can be had without compiling it: what `frus create` fetches. `Ok(false)`
/// when this system has none ready-made.
pub(crate) fn prefetch_engine() -> Result<bool, String> {
    if engine_path().is_file() {
        return Ok(true);
    }
    download_engine()
}

/// The patch engine, installed first if it is missing: downloaded ready-made (milestone 1015),
/// compiled here when it cannot be.
pub(crate) fn engine() -> Result<PathBuf, String> {
    let root = engine_root();
    let exe = engine_path();
    if exe.is_file() {
        return Ok(exe);
    }
    match download_engine() {
        Ok(true) => return Ok(exe),
        Ok(false) => {}
        Err(error) => crate::report::warn(&format!("{error}; compiling the engine instead")),
    }
    if let Some(missing) = missing_build_requirement() {
        return Err(missing);
    }
    crate::report::say(
        "Installing the hot-reload engine (dx 0.7.10 with fixes; cargo install, about twenty \
         minutes, once; `frus run --no-hot` runs without it)…",
    );
    crate::cargo::run(
        Command::new("cargo")
            .args([
                "install",
                "--locked",
                "--git",
                ENGINE_REPO,
                "--rev",
                ENGINE_REV,
            ])
            .arg("--root")
            .arg(&root)
            .arg("dioxus-cli")
            // Through the `git` program: the repository is large, and cargo's own client gives
            // up on a connection that drops for a moment.
            .env("CARGO_NET_GIT_FETCH_WITH_CLI", "true"),
    )?;
    if exe.is_file() {
        Ok(exe)
    } else {
        Err(format!(
            "the hot-reload engine was installed but {} is not there",
            exe.display()
        ))
    }
}

/// The folder of the shadow package the application's launcher icons are copied to, for the
/// engine's Android project (`android_res`).
const ANDROID_ICONS: &str = "frus-android-res";

/// The manifest of the engine's Android project, written by frus (see [`android_manifest`]).
const ANDROID_MANIFEST: &str = "AndroidManifest.xml";

/// The keep rules frus writes for the engine's Android project, which copies them beside its
/// build script (`[android] proguard_rules`).
const ANDROID_KEEP_RULES: &str = "frus-plugins.pro";

/// What the shadow package does not link: the manifest and lock it has its own versions of, the
/// files of the engine's Android project it writes (see `android_project_files`), the build
/// output, and the version-control and editor folders.
fn is_kept_out(name: &str) -> bool {
    matches!(
        name,
        "Cargo.toml"
            | "Cargo.lock"
            | "Dioxus.toml"
            | "MainActivity.kt"
            | ANDROID_MANIFEST
            | ANDROID_KEEP_RULES
            | "target"
            | ANDROID_ICONS
    ) || name.starts_with('.')
}

/// Where a hot-reload run keeps the shadow package and its build: `target/frus-hot/`, or a
/// directory of its own below it when the run is one of several (milestone 791, see `sessions`).
pub(crate) fn session_root(project: &Project) -> Result<PathBuf, String> {
    Ok(crate::sessions::session_dir(
        project.target_dir()?.join("frus-hot"),
    ))
}

/// The folder the engine builds a platform's output in, below the run's `target`:
/// `dx/<program>/<debug|release>/<platform>` (`platform` is `windows`, `linux`, `macos`,
/// `android`, `web`).
pub(crate) fn engine_output(
    target: &Path,
    program: &str,
    release: bool,
    platform: &str,
) -> PathBuf {
    target
        .join("dx")
        .join(program)
        .join(if release { "release" } else { "debug" })
        .join(platform)
}

/// Where the engine puts the desktop program on Windows and Linux, which it empties at the start
/// of each of its builds: the plugins' `files` go there (milestone 867).
pub(crate) fn engine_program_dir(target: &Path, program: &str, release: bool) -> PathBuf {
    let platform = if cfg!(windows) { "windows" } else { "linux" };
    engine_output(target, program, release, platform).join("app")
}

/// The root of the engine's Gradle project (the folder of its `settings.gradle`), where the
/// plugins' compiled code and the Gradle plugin taking it in are laid out (milestone 880).
pub(crate) fn engine_android_root(target: &Path, program: &str, release: bool) -> PathBuf {
    engine_output(target, program, release, "android").join("app")
}

/// The Java source folder of the engine's Gradle project, which the engine creates but never
/// writes nor empties: the plugins' Java and Kotlin go there (milestone 867).
pub(crate) fn engine_android_java(target: &Path, program: &str, release: bool) -> PathBuf {
    engine_android_root(target, program, release)
        .join("app")
        .join("src")
        .join("main")
        .join("java")
}

/// Makes the shadow package for `project` and gives its directory.
pub(crate) fn shadow(project: &Project) -> Result<PathBuf, String> {
    let dir = session_root(project)?.join(&project.package);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let entries =
        std::fs::read_dir(&project.root).map_err(|e| format!("{}: {e}", project.root.display()))?;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_kept_out(&name) {
            continue;
        }
        let link = dir.join(&name);
        // The sources are copied, not linked (see `Mirror`). A link left by an earlier version
        // is taken away — the link alone, never what it points to.
        if name == "src" {
            if link
                .symlink_metadata()
                .is_ok_and(|meta| meta.file_type().is_symlink() || is_junction(&link))
            {
                std::fs::remove_dir(&link)
                    .map_err(|e| format!("could not unlink {}: {e}", link.display()))?;
            }
            continue;
        }
        if link.exists() || link.symlink_metadata().is_ok() {
            continue;
        }
        let made = if entry.path().is_dir() {
            link_dir(&entry.path(), &link)
        } else {
            // A file: hard-linked where it can be, so an edit is seen; copied otherwise.
            std::fs::hard_link(entry.path(), &link)
                .or_else(|_| std::fs::copy(entry.path(), &link).map(|_| ()))
        };
        made.map_err(|e| format!("could not link {}: {e}", link.display()))?;
    }
    let manifest = std::fs::read_to_string(project.root.join("Cargo.toml"))
        .map_err(|e| format!("Cargo.toml: {e}"))?;
    let lock = std::fs::read_to_string(project.root.join("Cargo.lock")).ok();
    // Each dependency optimised as much as it is worth in development (milestone 1017).
    let manifest = crate::dev_profile::lighten(&manifest, lock.as_deref());
    write_if_changed(
        &dir.join("Cargo.toml"),
        &with_feature(
            &shadow_manifest(&manifest, &project.root, &project.lib),
            &own_feature(project),
        ),
    )?;
    if let Some(lock) = lock {
        let _ = std::fs::write(dir.join("Cargo.lock"), lock);
    }
    Ok(dir)
}

/// Whether `path` is a directory junction (Windows): a link `is_symlink` does not always report.
fn is_junction(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        path.symlink_metadata()
            .is_ok_and(|meta| meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// The application's sources, copied into the shadow package and kept in step: each file whose
/// size or time changed is copied again, each one gone is removed. `dx` sees the copy change as
/// the developer saves, and patches.
pub(crate) struct Mirror {
    from: PathBuf,
    to: PathBuf,
    /// What each source file was when it was last copied.
    copied: HashMap<PathBuf, (u64, Option<SystemTime>)>,
}

impl Mirror {
    pub(crate) fn new(from: PathBuf, to: PathBuf) -> Self {
        Self {
            from,
            to,
            copied: HashMap::new(),
        }
    }

    /// Writes again, unchanged, every copied file changed since `since`: the engine starts watching
    /// a moment after the application is up, and an edit saved in that moment would otherwise
    /// never reach it. Returns how many it wrote.
    pub(crate) fn retouch_since(&self, since: SystemTime) -> std::io::Result<usize> {
        let mut held = HashMap::new();
        if self.to.is_dir() {
            list(&self.to, Path::new(""), &mut held)?;
        }
        let mut touched = 0;
        for (relative, (_, modified)) in held {
            if modified.is_some_and(|m| m > since) {
                let copy = self.to.join(&relative);
                let bytes = std::fs::read(&copy)?;
                std::fs::write(&copy, bytes)?;
                touched += 1;
            }
        }
        Ok(touched)
    }

    /// Brings the copy in step. Returns how many files it changed.
    pub(crate) fn sync(&mut self) -> std::io::Result<usize> {
        let mut found = HashMap::new();
        list(&self.from, Path::new(""), &mut found)?;
        let mut changed = 0;
        for (relative, stamp) in &found {
            if self.copied.get(relative) == Some(stamp) {
                continue;
            }
            let source = self.from.join(relative);
            let copy = self.to.join(relative);
            // The first time, a copy with the same bytes is kept: no change for `dx` to see.
            let same = std::fs::read(&copy).ok() == Some(std::fs::read(&source)?);
            if !same {
                if let Some(parent) = copy.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(&source, &copy)?;
                changed += 1;
            }
        }
        // Files the copy has and the sources no longer do.
        let mut held = HashMap::new();
        if self.to.is_dir() {
            list(&self.to, Path::new(""), &mut held)?;
        }
        for relative in held.keys().filter(|r| !found.contains_key(*r)) {
            std::fs::remove_file(self.to.join(relative))?;
            changed += 1;
        }
        self.copied = found;
        Ok(changed)
    }
}

/// Every file under `dir`, by its path relative to the starting directory, with its size and
/// time.
fn list(
    dir: &Path,
    relative: &Path,
    out: &mut HashMap<PathBuf, (u64, Option<SystemTime>)>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir.join(relative))?.filter_map(Result::ok) {
        let path = relative.join(entry.file_name());
        let meta = entry.metadata()?;
        if meta.is_dir() {
            list(dir, &path, out)?;
        } else {
            out.insert(path, (meta.len(), meta.modified().ok()));
        }
    }
    Ok(())
}

fn write_if_changed(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// A link to the directory `target` at `link`: a junction on Windows, which needs no privilege,
/// a symbolic link elsewhere.
pub(crate) fn link_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        // `cmd` reads `D:/a/src` as `D:` and an option `/src`: backslashes only.
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(backslashed(link))
            .arg(backslashed(target))
            .stdout(std::process::Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other("mklink /J failed"))
        }
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link)
    }
}

/// `path` with every `/` a `\`, for the Windows commands that take `/` for an option.
#[cfg_attr(not(windows), allow(dead_code))]
fn backslashed(path: &Path) -> String {
    path.display().to_string().replace('/', "\\")
}

/// What the plugins bring to the engine's Android project (milestone 867).
#[derive(Default)]
pub(crate) struct AndroidPlugins {
    /// Their manifest declarations, merged.
    pub merged: crate::plugins::android::Merged,
    /// The keep rules for a release build that shrinks the code
    /// (`plugins::hot::android_keep_rules`).
    pub keep_rules: String,
    /// Whether a plugin ships compiled code (`jars`, `dex`), which the Gradle plugin frus
    /// writes into the project takes in (milestone 880): the engine is told to apply it.
    pub compiled: bool,
}

/// The SDK levels the engine's Android project is built with: the application's.
#[derive(Clone, Copy)]
pub(crate) struct AndroidSdk {
    /// The oldest Android it runs on (`min_sdk_version`).
    pub min: u32,
    /// The Android it targets and is compiled against (`target_sdk_version`).
    pub target: u32,
}

/// The engine's Android project starts the program through its own activity: the files that
/// make it a plain native activity, as frus's Android shell expects (milestone 680), give the
/// package the application's identifier, and declare the configuration changes the activity
/// follows in place, as the application's own manifest does (milestone 763: `config_changes`).
/// The manifest carries what the plugins declare (`plugins`, merged: their permissions, their
/// entries and their handlers' meta-data, milestone 867), as the package built without the
/// engine does; the project is built against the application's SDK levels (`sdk`), as that
/// package is, and keeps what the plugins' code needs if a release build shrinks it.
pub(crate) fn android_project_files(
    shadow: &Path,
    package: &str,
    resources: &Path,
    config_changes: &str,
    deeplink: Option<&crate::platforms::Deeplink>,
    plugins: &AndroidPlugins,
    sdk: AndroidSdk,
) -> Result<(), String> {
    // The application's launcher icons (`res/mipmap-*`), and nothing else of its resources: the
    // engine's project has its own theme and strings, which the application's would replace.
    let icons = shadow.join(ANDROID_ICONS);
    let _ = std::fs::remove_dir_all(&icons);
    let mut has_icons = false;
    for dir in std::fs::read_dir(resources).into_iter().flatten().flatten() {
        let name = dir.file_name().to_string_lossy().into_owned();
        if !name.starts_with("mipmap-") || !dir.path().is_dir() {
            continue;
        }
        std::fs::create_dir_all(icons.join(&name))
            .map_err(|e| format!("{}: {e}", icons.display()))?;
        for file in std::fs::read_dir(dir.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if file.path().is_file() {
                std::fs::copy(file.path(), icons.join(&name).join(file.file_name()))
                    .map_err(|e| format!("{}: {e}", file.path().display()))?;
                has_icons = true;
            }
        }
    }
    let android_res = if has_icons {
        format!("android_res = \"{ANDROID_ICONS}\"\n")
    } else {
        String::new()
    };
    // The Gradle plugin that takes in the plugins' compiled code, from the project's
    // `buildSrc` (`plugins::hot::android_compiled`): applied only when there is some, so a run
    // without it compiles no `buildSrc`.
    let gradle_plugins = if plugins.compiled {
        format!(
            "gradle_plugins = [\"{}\"]\n",
            crate::plugins::hot::GRADLE_PLUGIN
        )
    } else {
        String::new()
    };
    write_if_changed(
        &shadow.join("Dioxus.toml"),
        &format!(
            "# Written by `frus run --hot` for the hot-reload engine's Android build.\n\
             [application]\nandroid_main_activity = \"MainActivity.kt\"\n\
             android_manifest = \"{ANDROID_MANIFEST}\"\n{android_res}\n\
             [bundle]\nidentifier = \"{package}\"\n\n\
             [android]\nmin_sdk = {}\ntarget_sdk = {}\ncompile_sdk = {}\n\
             proguard_rules = [\"{ANDROID_KEEP_RULES}\"]\n{gradle_plugins}",
            sdk.min, sdk.target, sdk.target
        ),
    )?;
    write_if_changed(&shadow.join(ANDROID_KEEP_RULES), &plugins.keep_rules)?;
    let manifest = crate::plugins::android::apply(
        &android_manifest(config_changes, deeplink),
        &plugins.merged,
    )?;
    write_if_changed(&shadow.join(ANDROID_MANIFEST), &manifest)?;
    write_if_changed(&shadow.join("MainActivity.kt"), MAIN_ACTIVITY)
}

/// The engine's activity: the native activity, handing a new intent to the running application
/// as frus's own activity does (milestone 801, `android_activity`).
const MAIN_ACTIVITY: &str = r#"package dev.dioxus.main

import android.content.Intent

// Written by `frus run --hot`: frus's Android shell runs in a native activity, which hands the
// intents that open the application again to the running one (milestone 801).
class MainActivity : android.app.NativeActivity() {
    private external fun nativeNewIntent(intent: Intent)

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        try {
            nativeNewIntent(intent)
        } catch (notYet: UnsatisfiedLinkError) {
            // The native side has not started: it reads the activity's intent when it does.
        }
    }
}
"#;

/// The engine's Android manifest, as the engine writes it (its pinned release's template, with
/// nothing from `Dioxus.toml` but the library's name, `main`), except for the activity's
/// configuration changes: the engine declares four, and Android recreates the activity for any
/// other — a font size, the night setting, a language — which a frus application cannot
/// survive in its process (milestones 755 and 763).
fn android_manifest(config_changes: &str, deeplink: Option<&crate::platforms::Deeplink>) -> String {
    let links = deeplink
        .map(|link| link.android_filter_xml())
        .unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Written by `frus run` for the hot-reload engine's Android build (milestone 763). -->
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.INTERNET" />
    <uses-permission android:name="android.permission.VIBRATE" />
    <uses-permission android:name="android.permission.ACCESS_NETWORK_STATE" />
    <application android:hasCode="true" android:icon="@mipmap/ic_launcher"
        android:extractNativeLibs="true"
        android:allowNativeHeapPointerTagging="false"
        android:label="@string/app_name"
        android:supportsRtl="true"
        android:theme="@style/AppTheme"
        android:networkSecurityConfig="@xml/network_security_config">
        <activity android:configChanges="{config_changes}" android:exported="true"
            android:launchMode="singleTop"
            android:label="@string/app_name" android:name="dev.dioxus.main.MainActivity">
            <meta-data android:name="android.app.lib_name" android:value="main" />
            <meta-data android:name="android.app.func_name" android:value="ANativeActivity_onCreate" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
{links}        </activity>
    </application>
</manifest>
"#
    )
}

/// The empty feature that tells the shadow package from any other of the same name, on in every
/// hot-reload build (milestone 1016).
///
/// Cargo names what it compiles after the package's name, version and features, and after its
/// path **from its workspace's root**: the same for every shadow package. In the folder the
/// applications share (`shared_build`), two called `my_app`, or one running on two simulated
/// devices, would write the same files. The feature carries the path, and the run's session.
pub(crate) fn own_feature(project: &Project) -> String {
    let session = std::env::var(crate::sessions::SESSION_ENV).unwrap_or_default();
    let place = format!("{}\n{session}", project.root.display());
    let digest = crate::setup::hex(&crate::setup::sha256(place.as_bytes()));
    format!("frus-app-{}", &digest[..12])
}

/// `manifest` with the empty feature `name` declared.
fn with_feature(manifest: &str, name: &str) -> String {
    let is_table = |line: &str| line.trim_start().starts_with("[features]");
    if !manifest.lines().any(is_table) {
        return format!("{manifest}\n[features]\n{name} = []\n");
    }
    let mut out = String::with_capacity(manifest.len() + name.len() + 8);
    for line in manifest.lines() {
        out.push_str(line);
        out.push('\n');
        if is_table(line) {
            out.push_str(&format!("{name} = []\n"));
        }
    }
    out
}

/// The shadow package's manifest, from the application's: its `[lib]` and binaries replaced by one
/// program built from `src/lib.rs`, and its relative paths made absolute from `root`.
/// The program is named after the library (`my_app`, not `my-app`): on the web the engine names
/// the page's module after it, and the page loads `pkg/<library>.js`.
/// The wasm-bindgen the hot-reload engine reads the output of, with the crates that must match
/// it: the engine parses the module wasm-bindgen writes, and the output of 0.2.130 (the newest
/// when milestone 791 was written) imports an exception tag its parser refuses ("exceptions
/// proposal not enabled"), so a new application's first hot web build failed. The shadow package
/// pins them; the application's own builds keep what its lockfile says.
const ENGINE_WASM_CRATES: [(&str, &str); 4] = [
    ("wasm-bindgen", "0.2.127"),
    ("js-sys", "0.3.104"),
    ("web-sys", "0.3.104"),
    ("wasm-bindgen-futures", "0.4.77"),
];

pub(crate) fn shadow_manifest(manifest: &str, root: &Path, bin: &str) -> String {
    let mut out = String::from(
        "# Written by `frus run --hot` (milestone 670) from the application's own manifest:\n\
         # its library compiled as the program a hot-reload patch replaces.\n",
    );
    let mut skipping = false;
    let mut has_workspace = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            skipping = trimmed == "[lib]" || trimmed == "[[bin]]";
            has_workspace |= trimmed == "[workspace]";
        }
        if skipping {
            continue;
        }
        // The template's `wasm-bindgen = "0.2"`: the versions the engine reads, instead of the
        // newest. A version the application asks for itself is left as it is.
        if trimmed == "wasm-bindgen = \"0.2\"" {
            out.push_str(
                "# Pinned by `frus run --hot`: the wasm-bindgen whose output the hot-reload engine reads.\n",
            );
            for (name, version) in ENGINE_WASM_CRATES {
                out.push_str(&format!("{name} = \"={version}\"\n"));
            }
            continue;
        }
        out.push_str(&absolute_paths(line, root));
        out.push('\n');
    }
    if !has_workspace {
        out.push_str("\n[workspace]\n");
    }
    out.push_str(&format!(
        "\n[[bin]]\nname = \"{bin}\"\npath = \"src/lib.rs\"\n"
    ));
    out
}

/// `line` with each relative `path = "…"` made absolute from `root`.
fn absolute_paths(line: &str, root: &Path) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find("path") {
        let (before, after) = rest.split_at(at);
        out.push_str(before);
        let after_key = &after[4..];
        let value = after_key.trim_start();
        let Some(value) = value.strip_prefix('=') else {
            out.push_str("path");
            rest = after_key;
            continue;
        };
        let value = value.trim_start();
        let Some(quoted) = value.strip_prefix('"') else {
            out.push_str("path");
            rest = after_key;
            continue;
        };
        let Some(end) = quoted.find('"') else {
            out.push_str("path");
            rest = after_key;
            continue;
        };
        let path = &quoted[..end];
        let absolute = if Path::new(path).is_absolute() {
            path.to_string()
        } else {
            root.join(path).display().to_string().replace('\\', "/")
        };
        out.push_str(&format!("path = \"{absolute}\""));
        rest = &quoted[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Removes the archives `dx` links the program's dependencies into (`libdeps-*.a`), wherever
/// they are under `target`. One being written when `dx` was stopped is left half-written, and the
/// next build fails on it ("unknown file type"); `dx` writes it again in seconds.
pub(crate) fn clear_dependency_archives(target: &Path) {
    fn walk(dir: &Path, depth: u32) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if depth < 3 {
                    walk(&path, depth + 1);
                }
            } else if name.starts_with("libdeps-") && name.ends_with(".a") {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    walk(target, 0);
}

/// One located diagnostic of `cargo check --message-format=short`, with its path made the
/// application's: `src/x.rs:40:28: error[E0425]: …` → `<root>/src/x.rs:40:28: error[E0425]: …`.
/// `None` for any other line, and for warnings.
pub(crate) fn located_error(line: &str, shadow: &Path, root: &Path) -> Option<String> {
    let at = line.find(": error")?;
    let (place, rest) = line.split_at(at);
    // `path:line:column`, the path possibly with a drive's colon in it.
    let mut parts = place.rsplitn(3, ':');
    let column = parts.next()?;
    let row = parts.next()?;
    let path = parts.next()?;
    if column.parse::<u32>().is_err() || row.parse::<u32>().is_err() {
        return None;
    }
    let path = Path::new(path);
    let in_app = match path.strip_prefix(shadow) {
        Ok(relative) => root.join(relative),
        Err(_) if path.is_relative() => root.join(path),
        Err(_) => path.to_path_buf(),
    };
    Some(format!("{}:{row}:{column}{rest}", in_app.display()))
}

/// What one line of `dx`'s output says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DxLine {
    /// A line of the application's own log, and whether it is an error.
    App(String, bool),
    /// The application was built and is starting.
    Launched,
    /// A patch was built for `file`, in that many milliseconds.
    Patched { file: String, millis: u64 },
    /// The application is gone; with what the engine said when it did not end well
    /// (`Application [windows] exited with error: exit code: 0xc000041d`).
    Exited(Option<String>),
    /// Something failed: the build, a patch.
    Failed(String),
    /// Nothing the developer needs.
    Noise,
}

/// `line` without the terminal's colour codes.
pub(crate) fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Reads one line of `dx serve`'s output. It prints its own messages and the application's
/// output, each behind the time since it started and a level: the application's standard error
/// as `ERROR` whatever it says, which is where a frus application's log goes.
pub(crate) fn dx_line(line: &str) -> DxLine {
    let line = plain(line);
    let text = line.trim();
    // `  63.23s ERROR <the application's line>`, `302.18s  INFO <dx's message>`.
    let body = text
        .split_once("s ")
        .filter(|(time, _)| time.parse::<f32>().is_ok())
        .map(|(_, rest)| rest.trim_start())
        .unwrap_or(text);
    if let Some(app) = body.strip_prefix("ERROR ") {
        if app.starts_with("Application [") && app.contains("exited") {
            return DxLine::Exited(app.contains("with error").then(|| app.to_string()));
        }
        if app.starts_with("Build failed") || app.starts_with("Hot-patching failed") {
            return DxLine::Failed(app.to_string());
        }
        let error = app.contains(" ERROR ") || app.contains(" WARN ") || app.contains("panicked");
        return DxLine::App(app.to_string(), error);
    }
    if let Some(info) = body.strip_prefix("INFO ") {
        if info.contains("launching app") {
            return DxLine::Launched;
        }
        if let Some(rest) = info.strip_prefix("Hot-patching: ") {
            let (file, took) = rest.split_once(" took ").unwrap_or((rest, ""));
            let millis = took.trim_end_matches("ms").trim().parse().unwrap_or(0);
            return DxLine::Patched {
                file: file.trim().to_string(),
                millis,
            };
        }
        if info.starts_with("Application [") && info.contains("exited") {
            return DxLine::Exited(info.contains("with error").then(|| info.to_string()));
        }
    }
    // The engine's own end: `Error: …` (its error, as it exits) or a panic of its own; read
    // as noise, they left `the hot-reload engine stopped` without its reason.
    if body.contains("Build failed")
        || body.starts_with("error")
        || body.starts_with("Error:")
        || (body.starts_with("thread '") && body.contains("panicked"))
    {
        return DxLine::Failed(body.to_string());
    }
    DxLine::Noise
}

/// Where the engine wrote the page's module for the web: the folder of `<library>.js`, under
/// `<target>/dx/<package>/<debug|release>/web/public/wasm`. The newest when there are several.
pub(crate) fn web_build_dir(target: &Path, library: &str) -> Option<PathBuf> {
    let glue = format!("{library}.js");
    let mut found: Option<(std::time::SystemTime, PathBuf)> = None;
    for package in std::fs::read_dir(target.join("dx"))
        .ok()?
        .filter_map(Result::ok)
    {
        for mode in ["debug", "release"] {
            let dir = package
                .path()
                .join(mode)
                .join("web")
                .join("public")
                .join("wasm");
            let Ok(modified) = dir.join(&glue).metadata().and_then(|m| m.modified()) else {
                continue;
            };
            if found.as_ref().is_none_or(|(newest, _)| modified > *newest) {
                found = Some((modified, dir));
            }
        }
    }
    found.map(|(_, dir)| dir)
}

/// Stops `dx` and the application it started.
pub(crate) fn stop(dx: &mut Child) {
    // Elsewhere `dx` leads a process group of its own (see `run_hot`): the group goes, the
    // application with it. The `--` matters: procps-ng's `kill -TERM -1234` returns 0 and
    // signals nothing, so `q` and `R` ended `dx` and left the application running on Linux.
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-s", "TERM", "--", &format!("-{}", dx.id())])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &dx.id().to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    let _ = dx.kill();
    let _ = dx.wait();
}

/// The platform flag `dx serve` takes for this computer.
pub(crate) fn platform_flag() -> &'static str {
    if cfg!(windows) {
        "--windows"
    } else if cfg!(target_os = "macos") {
        "--macos"
    } else {
        "--linux"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_is_downloaded_for_the_systems_it_is_built_for() {
        let builds = [("linux", "x86_64", "abc")];
        let (url, sha256) = engine_build(&builds, "linux", "x86_64").unwrap();
        let rev = &ENGINE_REV[..7];
        assert!(
            url.ends_with(&format!("/dx-{rev}/dx-{rev}-linux-x86_64.tar.gz")),
            "{url}"
        );
        assert_eq!(sha256, "abc");
        assert_eq!(engine_build(&builds, "linux", "riscv64"), None);
    }

    #[test]
    fn every_engine_build_has_a_whole_digest() {
        for (os, arch, sha256) in ENGINE_BUILDS {
            assert!(
                sha256.len() == 64
                    && sha256
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "{os}-{arch}: {sha256}"
            );
        }
    }

    /// An archive that is not the one pinned is refused, and nothing is installed.
    #[test]
    fn an_engine_with_another_digest_is_refused() {
        let dir = std::env::temp_dir().join(format!("frus-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("served.tar.gz");
        std::fs::write(&archive, b"something else").unwrap();
        let path = archive.display().to_string().replace('\\', "/");
        let url = format!("file:///{}", path.trim_start_matches('/'));
        let exe = dir.join("bin").join("dx");
        let error = fetch_engine(&url, &"0".repeat(64), &dir.join("part"), &exe).unwrap_err();
        assert!(error.contains("not the file frus expects"), "{error}");
        assert!(!exe.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Milestone 843: stopping `dx` stops what it started, as the application is `dx`'s child,
    /// in its process group.
    #[cfg(unix)]
    #[test]
    fn stopping_the_engine_stops_its_process_group() {
        use std::io::BufRead;
        use std::os::unix::process::CommandExt;
        let mut leader = Command::new("sh")
            .args(["-c", "sleep 60 & echo $!; wait"])
            .stdout(std::process::Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(leader.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let child = line.trim().to_string();
        let alive = |pid: &str| {
            Command::new("kill")
                .args(["-0", pid])
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        };
        assert!(alive(&child));
        stop(&mut leader);
        let gone = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            !alive(&child)
        });
        assert!(gone, "the child {child} outlived its group's leader");
    }

    #[test]
    fn the_engine_needs_no_system_openssl() {
        // Perl and make are what OpenSSL's own build takes; the headers of the system's OpenSSL
        // (`libssl-dev`) are never asked for.
        assert_eq!(build_requirement(true, true), None);
        for (perl, make, named) in [
            (false, true, "needs Perl:"),
            (true, false, "needs make:"),
            (false, false, "needs Perl and make:"),
        ] {
            let said = build_requirement(perl, make).unwrap();
            assert!(said.contains(named), "{said}");
            assert!(said.contains("sudo apt install perl make"), "{said}");
            assert!(
                !said.contains("libssl") && !said.contains("openssl"),
                "{said}"
            );
        }
    }

    #[test]
    fn a_link_is_made_with_backslashes() {
        assert_eq!(
            backslashed(Path::new(r"D:/src/app/target\frus-hot")),
            r"D:\src\app\target\frus-hot"
        );
    }

    #[test]
    fn the_shadow_manifest_builds_the_library_as_the_program() {
        let manifest = r#"[package]
name = "shop"
version = "0.1.0"

[workspace]

[lib]
crate-type = ["rlib", "cdylib"]

[[bin]]
name = "shop"
path = "src/bin/shop.rs"

[dependencies]
frus = { path = "../../crates/frus", default-features = false }
helper = { path = "/abs/helper" }
serde = "1"

[package.metadata.android]
resources = "res"
"#;
        let out = shadow_manifest(manifest, Path::new("/apps/shop"), "shop");
        assert!(!out.contains("[lib]"), "{out}");
        assert!(!out.contains("src/bin/shop.rs"), "{out}");
        assert!(!out.contains("crate-type"), "{out}");
        assert!(
            out.contains("[[bin]]\nname = \"shop\"\npath = \"src/lib.rs\"\n"),
            "{out}"
        );
        assert!(
            out.contains(
                r#"frus = { path = "/apps/shop/../../crates/frus", default-features = false }"#
            ),
            "{out}"
        );
        assert!(
            out.contains(r#"helper = { path = "/abs/helper" }"#),
            "{out}"
        );
        assert!(out.contains("serde = \"1\""), "{out}");
        assert!(out.contains("resources = \"res\""), "{out}");
        assert_eq!(out.matches("[workspace]").count(), 1, "{out}");
    }

    #[test]
    fn the_mirror_follows_the_sources() {
        let base = std::env::temp_dir().join(format!("frus-hot-mirror-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (from, to) = (base.join("src"), base.join("copy"));
        std::fs::create_dir_all(from.join("features")).unwrap();
        std::fs::write(from.join("lib.rs"), "mod features;").unwrap();
        std::fs::write(from.join("features").join("a.rs"), "// a").unwrap();
        let mut mirror = Mirror::new(from.clone(), to.clone());
        assert_eq!(mirror.sync().unwrap(), 2);
        assert_eq!(mirror.sync().unwrap(), 0, "nothing changed");
        assert_eq!(
            std::fs::read_to_string(to.join("features").join("a.rs")).unwrap(),
            "// a"
        );

        std::fs::write(from.join("features").join("a.rs"), "// a, changed").unwrap();
        std::fs::write(from.join("features").join("b.rs"), "// b").unwrap();
        std::fs::remove_file(from.join("lib.rs")).unwrap();
        assert_eq!(mirror.sync().unwrap(), 3);
        assert_eq!(
            std::fs::read_to_string(to.join("features").join("a.rs")).unwrap(),
            "// a, changed"
        );
        assert!(to.join("features").join("b.rs").is_file());
        assert!(!to.join("lib.rs").exists());

        // A fresh run over a copy already in step changes nothing.
        let mut again = Mirror::new(from, to);
        assert_eq!(again.sync().unwrap(), 0);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn errors_point_at_the_applications_files() {
        let shadow = Path::new("/apps/shop/target/frus-hot/shop");
        let root = Path::new("/apps/shop");
        assert_eq!(
            located_error(
                "src/features/a.rs:40:28: error[E0425]: cannot find value `x` in this scope",
                shadow,
                root
            )
            .as_deref(),
            Some(
                format!(
                    "{}:40:28: error[E0425]: cannot find value `x` in this scope",
                    root.join("src/features/a.rs").display()
                )
                .as_str()
            )
        );
        assert_eq!(
            located_error(
                "/apps/shop/target/frus-hot/shop/src/lib.rs:3:1: error: expected item",
                shadow,
                root
            )
            .as_deref(),
            Some(
                format!(
                    "{}:3:1: error: expected item",
                    root.join("src/lib.rs").display()
                )
                .as_str()
            )
        );
        // A path outside the shadow is left as it is: an absolute one, on each system.
        let elsewhere = if cfg!(windows) {
            r"C:\a\src\lib.rs"
        } else {
            "/elsewhere/src/lib.rs"
        };
        assert_eq!(
            located_error(&format!("{elsewhere}:3:1: error: x"), shadow, root),
            Some(format!("{elsewhere}:3:1: error: x"))
        );
        assert_eq!(
            located_error("src/a.rs:1:2: warning: unused", shadow, root),
            None
        );
        assert_eq!(
            located_error("error: could not compile `shop`", shadow, root),
            None
        );
    }

    #[test]
    fn an_edit_in_the_engines_blind_moment_is_written_again() {
        let base = std::env::temp_dir().join(format!("frus-hot-retouch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (from, to) = (base.join("src"), base.join("copy"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("a.rs"), "// a").unwrap();
        std::fs::write(from.join("b.rs"), "// b").unwrap();
        let mut mirror = Mirror::new(from.clone(), to.clone());
        mirror.sync().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let launched = SystemTime::now();
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(from.join("a.rs"), "// a, edited").unwrap();
        mirror.sync().unwrap();
        assert_eq!(mirror.retouch_since(launched).unwrap(), 1);
        assert_eq!(
            std::fs::read_to_string(to.join("a.rs")).unwrap(),
            "// a, edited"
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn half_written_archives_are_cleared() {
        let target = std::env::temp_dir().join(format!("frus-hot-archives-{}", std::process::id()));
        let dev = target.join("x86_64-pc-windows-msvc").join("desktop-dev");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::write(dev.join("libdeps-064f36d8.a"), b"half").unwrap();
        std::fs::write(dev.join("counter.exe"), b"keep").unwrap();
        clear_dependency_archives(&target);
        assert!(!dev.join("libdeps-064f36d8.a").exists());
        assert!(dev.join("counter.exe").exists());
        std::fs::remove_dir_all(&target).unwrap();
    }

    /// The engine's Android project declares the application's configuration changes, not the
    /// engine's four (milestone 763), through a manifest `Dioxus.toml` names.
    #[test]
    fn the_engine_s_android_project_declares_the_configuration_changes() {
        let shadow = std::env::temp_dir().join(format!("frus-hot-android-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&shadow);
        std::fs::create_dir_all(&shadow).unwrap();
        let changes = crate::config_changes::wanted(34);
        let link = crate::platforms::Deeplink::Https {
            host: "tides.example".into(),
        };
        // A plugin's entries (milestone 867): a permission the engine's manifest has already,
        // one it has not, an element of the application, and the handler's meta-data.
        let plugin = crate::plugins::Plugin {
            name: "battery_plugin".into(),
            version: "0.1.0".into(),
            android: crate::plugins::Android {
                permissions: vec![
                    "android.permission.INTERNET".into(),
                    "android.permission.BLUETOOTH_CONNECT".into(),
                ],
                application: vec![
                    r#"<receiver android:name="com.acme.Wake" android:exported="false"/>"#.into(),
                ],
                java: vec!["android/java".into()],
                handler: Some("com.acme.BatteryAndroid".into()),
                ..crate::plugins::Android::default()
            },
            ..crate::plugins::Plugin::default()
        };
        let merged = crate::plugins::android::merge(&[plugin], "com.acme.tides").unwrap();
        android_project_files(
            &shadow,
            "com.acme.tides",
            &shadow.join("res"),
            &changes,
            Some(&link),
            &AndroidPlugins {
                merged,
                keep_rules: "-keep class dev.frus.plugin.** { *; }\n".into(),
                compiled: false,
            },
            AndroidSdk {
                min: 26,
                target: 35,
            },
        )
        .unwrap();
        let dioxus = std::fs::read_to_string(shadow.join("Dioxus.toml")).unwrap();
        assert!(
            dioxus.contains("android_manifest = \"AndroidManifest.xml\"\n"),
            "{dioxus}"
        );
        // The application's SDK levels, not the engine's 24 and 34, and the plugins' keep
        // rules (milestone 867).
        assert!(
            dioxus.contains(
                "[android]\nmin_sdk = 26\ntarget_sdk = 35\ncompile_sdk = 35\n\
                 proguard_rules = [\"frus-plugins.pro\"]\n"
            ),
            "{dioxus}"
        );
        assert_eq!(
            std::fs::read_to_string(shadow.join(ANDROID_KEEP_RULES)).unwrap(),
            "-keep class dev.frus.plugin.** { *; }\n"
        );
        assert!(is_kept_out(ANDROID_KEEP_RULES));
        assert!(
            dioxus.contains("identifier = \"com.acme.tides\""),
            "{dioxus}"
        );
        let manifest = std::fs::read_to_string(shadow.join(ANDROID_MANIFEST)).unwrap();
        assert!(
            manifest.contains(&format!("android:configChanges=\"{changes}\"")),
            "{manifest}"
        );
        assert!(manifest.contains("uiMode|mcc"), "{manifest}");
        assert_eq!(
            manifest.matches("android.permission.INTERNET").count(),
            1,
            "taken once: {manifest}"
        );
        // What the engine's own manifest gives the activity, kept.
        for kept in [
            "android:name=\"dev.dioxus.main.MainActivity\"",
            "android:name=\"android.app.lib_name\" android:value=\"main\"",
            "android.intent.category.LAUNCHER",
            "android.permission.INTERNET",
            // What frus itself uses (milestone 777).
            "android.permission.VIBRATE",
            "android.permission.ACCESS_NETWORK_STATE",
            // The application's links (milestone 791), checked by Android against the host.
            "<intent-filter android:autoVerify=\"true\">",
            "android:host=\"tides.example\"",
            // The plugin's.
            "android.permission.BLUETOOTH_CONNECT",
            "<receiver android:exported=\"false\" android:name=\"com.acme.Wake\"/>",
            "android:name=\"dev.frus.plugin.battery_plugin\" android:value=\"com.acme.BatteryAndroid\"",
        ] {
            assert!(manifest.contains(kept), "{kept}: {manifest}");
        }
        // The running activity takes the intents that open the application again (milestone
        // 801): one instance, and the activity's class forwards them.
        assert!(
            manifest.contains("android:launchMode=\"singleTop\""),
            "{manifest}"
        );
        let activity = std::fs::read_to_string(shadow.join("MainActivity.kt")).unwrap();
        assert!(activity.contains("external fun nativeNewIntent(intent: Intent)"));
        assert!(activity.contains("override fun onNewIntent(intent: Intent)"));
        // The application's own files of these names are never linked over the written ones.
        assert!(is_kept_out(ANDROID_MANIFEST));
        // No plugin ships compiled code: the engine is asked for no Gradle plugin.
        assert!(!dioxus.contains("gradle_plugins"), "{dioxus}");
        // One does (milestone 880): the engine applies frus's, which takes it in.
        android_project_files(
            &shadow,
            "com.acme.tides",
            &shadow.join("res"),
            &changes,
            None,
            &AndroidPlugins {
                compiled: true,
                ..AndroidPlugins::default()
            },
            AndroidSdk {
                min: 26,
                target: 35,
            },
        )
        .unwrap();
        let dioxus = std::fs::read_to_string(shadow.join("Dioxus.toml")).unwrap();
        assert!(
            dioxus.ends_with(
                "proguard_rules = [\"frus-plugins.pro\"]\ngradle_plugins = [\"frus-plugins\"]\n"
            ),
            "{dioxus}"
        );
        std::fs::remove_dir_all(&shadow).unwrap();
    }

    /// **A new application's hot web build** (milestone 791): its `wasm-bindgen = "0.2"` resolves
    /// to the newest, whose output the engine cannot read; the shadow pins the engine's.
    #[test]
    fn the_shadow_declares_its_own_feature() {
        assert_eq!(
            with_feature("[package]\nname = \"a\"\n", "frus-app-1"),
            "[package]\nname = \"a\"\n\n[features]\nfrus-app-1 = []\n"
        );
        assert_eq!(
            with_feature("[features] # ours\npro = []\n[workspace]\n", "frus-app-1"),
            "[features] # ours\nfrus-app-1 = []\npro = []\n[workspace]\n"
        );
    }

    #[test]
    fn the_shadow_pins_the_wasm_bindgen_the_engine_reads() {
        let manifest = "[package]\nname = \"a\"\n\n[target.'cfg(target_arch = \"wasm32\")'.dependencies]\nwasm-bindgen = \"0.2\"\n";
        let out = shadow_manifest(manifest, Path::new("/apps/a"), "a");
        assert!(out.contains("wasm-bindgen = \"=0.2.127\"\n"), "{out}");
        assert!(out.contains("js-sys = \"=0.3.104\"\n"));
        assert!(!out.contains("wasm-bindgen = \"0.2\"\n"));
        // The application's own choice stays.
        let own = manifest.replace("\"0.2\"", "\"0.2.130\"");
        assert!(
            shadow_manifest(&own, Path::new("/apps/a"), "a").contains("wasm-bindgen = \"0.2.130\"")
        );
    }

    #[test]
    fn a_manifest_without_a_workspace_gets_one() {
        let out = shadow_manifest(
            "[package]\nname = \"a\"\n\n[dependencies]\n",
            Path::new("/a"),
            "a",
        );
        assert!(out.contains("[workspace]"), "{out}");
    }

    #[test]
    fn dx_says_what_happens() {
        assert_eq!(
            dx_line("\u{1b}[0m 302.18s  INFO Build completed successfully in \u{1b}[33m285.20s\u{1b}[0m, launching app! 💫"),
            DxLine::Launched
        );
        assert_eq!(
            dx_line(" 39.18s  INFO Hot-patching: \u{1b}[32msrc\\features\\counter\\widgets\\count_display.rs\u{1b}[0m took \u{1b}[33m2325ms\u{1b}[0m"),
            DxLine::Patched {
                file: r"src\features\counter\widgets\count_display.rs".into(),
                millis: 2325
            }
        );
        assert_eq!(
            dx_line(" 39.51s ERROR [2026-10-18T06:12:00Z INFO  frus_shell::hot] hot reload: patch applied"),
            DxLine::App(
                "[2026-10-18T06:12:00Z INFO  frus_shell::hot] hot reload: patch applied".into(),
                false
            )
        );
        assert_eq!(
            dx_line(" 39.52s ERROR thread 'main' (12040) panicked at src/lib.rs:3:5:"),
            DxLine::App(
                "thread 'main' (12040) panicked at src/lib.rs:3:5:".into(),
                true
            )
        );
        assert_eq!(
            dx_line(" 39.97s ERROR Application [windows] exited with error: exit code: 0xc000041d"),
            DxLine::Exited(Some(
                "Application [windows] exited with error: exit code: 0xc000041d".into()
            ))
        );
        assert_eq!(
            dx_line(" 52.10s  INFO Application [windows] exited gracefully"),
            DxLine::Exited(None)
        );
        // The engine's own end, with its reason: not noise.
        assert_eq!(
            dx_line("Error: Failed to bind to 127.0.0.1:8080"),
            DxLine::Failed("Error: Failed to bind to 127.0.0.1:8080".into())
        );
        assert!(matches!(
            dx_line("thread 'main' panicked at packages/cli/src/serve/mod.rs:12:5:"),
            DxLine::Failed(_)
        ));
        assert!(matches!(
            dx_line("106.20s ERROR \u{1b}[31mBuild failed\u{1b}[0m: os error 1224"),
            DxLine::Failed(_)
        ));
        assert_eq!(
            dx_line("\u{1b}[33mwarning\u{1b}[0m: (Try 3) Taking a while..."),
            DxLine::Noise
        );
    }
}

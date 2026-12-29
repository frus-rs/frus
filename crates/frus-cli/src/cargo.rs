// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Building an application, for each platform, with the tools it already uses: cargo,
//! cargo-apk and wasm-bindgen. Their own output is shown as it comes.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Set by `q` (or an editor's `app.stop`) while something is being built: the build is stopped
/// rather than waited for (milestone 791).
static CANCEL: AtomicBool = AtomicBool::new(false);

/// What a build stopped by `q` returns: `frus run` ends there, as asked, and not as a failure.
pub(crate) const CANCELLED: &str = "stopped while building (q)";

/// Asks the build under way, and every one after it, to stop.
pub(crate) fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Whether `q` was pressed.
pub(crate) fn cancelled() -> bool {
    CANCEL.load(Ordering::SeqCst)
}

/// The rebuild `r` or `R` asked for while the application runs, as an editor may abandon it
/// (milestone 859): `frus mcp` does when the agent cancels its `hot_reload`.
struct Rebuild {
    /// A restart was asked for and its rebuild has not begun yet.
    pending: bool,
    /// A rebuild is under way ([`rebuilding`]).
    under_way: bool,
    /// The rebuild asked for, or under way, is abandoned.
    abandoned: bool,
}

static REBUILD: Mutex<Rebuild> = Mutex::new(Rebuild {
    pending: false,
    under_way: false,
    abandoned: false,
});

fn rebuild() -> std::sync::MutexGuard<'static, Rebuild> {
    REBUILD.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a rebuild abandoned by `app.abandon` returns: the running application is left as it was.
pub(crate) const ABANDONED: &str = "the rebuild was abandoned";

/// A restart was asked for (`app.restart`): an `app.abandon` that arrives before its rebuild
/// begins abandons it too.
pub(crate) fn restart_asked() {
    rebuild().pending = true;
}

/// A restart was handled without a rebuild to abandon (under hot reload: `r` has nothing to
/// build, `R` starts the engine again, whose build is the new run): an `app.abandon` that
/// arrives now answers that there was nothing to abandon.
pub(crate) fn restart_handled() {
    let mut rebuild = rebuild();
    if !rebuild.under_way {
        rebuild.pending = false;
        rebuild.abandoned = false;
    }
}

/// Abandons the rebuild a restart asked for, under way or about to begin: whether there was one.
/// A rebuild that begins later is not affected.
pub(crate) fn abandon() -> bool {
    let mut rebuild = rebuild();
    if rebuild.pending || rebuild.under_way {
        rebuild.abandoned = true;
        return true;
    }
    false
}

/// Runs `build`, the rebuild of a restart: the builds it waits for stop when it is abandoned
/// ([`abandon`]), and it returns [`ABANDONED`] then.
pub(crate) fn rebuilding<T>(build: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let abandoned_already = {
        let mut rebuild = rebuild();
        rebuild.pending = false;
        rebuild.under_way = true;
        rebuild.abandoned
    };
    let result = if abandoned_already {
        Err(ABANDONED.to_string())
    } else {
        build()
    };
    let mut rebuild = rebuild();
    let abandoned = rebuild.abandoned;
    rebuild.under_way = false;
    rebuild.abandoned = false;
    if abandoned {
        return Err(ABANDONED.to_string());
    }
    result
}

/// The build of the rebuild under way is over, and what follows (an install, a restart) is
/// not abandoned any more: [`ABANDONED`] if it was abandoned before now, so that nothing
/// follows. Nothing, outside a rebuild.
pub(crate) fn rebuilt() -> Result<(), String> {
    let mut rebuild = rebuild();
    if !rebuild.under_way {
        return Ok(());
    }
    if rebuild.abandoned {
        return Err(ABANDONED.to_string());
    }
    rebuild.under_way = false;
    Ok(())
}

/// Whether the rebuild under way was abandoned.
fn abandoned() -> bool {
    let rebuild = rebuild();
    rebuild.under_way && rebuild.abandoned
}

/// Waits for `child`, or stops it — and the compilers it started — once `q` is pressed, or the
/// rebuild it is part of is abandoned.
pub(crate) fn wait_or_cancel(child: &mut Child) -> Result<ExitStatus, String> {
    wait_until(child, || CANCEL.load(Ordering::SeqCst) || abandoned()).map_err(|error| {
        if abandoned() {
            ABANDONED.to_string()
        } else {
            error
        }
    })
}

/// Waits for `child`, or stops it — and what it started — once `stop` is set or `q` pressed.
pub(crate) fn wait_or_stopped(child: &mut Child, stop: &AtomicBool) -> Result<ExitStatus, String> {
    wait_until(child, || stop.load(Ordering::SeqCst) || cancelled())
}

/// Waits for `child`, or stops it once `cancel` is set.
#[cfg(test)]
fn wait_or(child: &mut Child, cancel: &AtomicBool) -> Result<ExitStatus, String> {
    wait_until(child, || cancel.load(Ordering::SeqCst))
}

/// Waits for `child`, or stops it once `stop` says so.
fn wait_until(child: &mut Child, stop: impl Fn() -> bool) -> Result<ExitStatus, String> {
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status);
        }
        if stop() {
            stop_tree(child);
            return Err(CANCELLED.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Ends a build: cargo and every process it runs, its compilers and build scripts.
///
/// Interrupting cargo alone (`SIGINT`, as before milestone 859) is not what a Ctrl+C does: the
/// terminal sends that to the whole foreground group, and cargo, told alone, exits and leaves
/// its build scripts running, which reparent and go on for as long as they take. The stdio test
/// of an abandoned reload caught it under Linux. So the tree is ended as `frus mcp` ends a run
/// ([`crate::process::kill_tree`]): `taskkill /T` on Windows, frozen and killed elsewhere.
fn stop_tree(child: &mut Child) {
    let pid = child.id();
    crate::process::kill_tree(child, pid);
}

use crate::project::{json_string, Project};
use crate::setup;

/// Debug, profile or release (milestone 790).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Debug,
    /// Optimised as a release is, the symbols kept and the frames timed: cargo's `profile`
    /// profile, which `frus create` declares (and the environment gives an older project).
    Profile,
    Release,
}

impl Mode {
    /// The flag's word: `debug`, `profile`, `release`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Mode::Debug => "debug",
            Mode::Profile => "profile",
            Mode::Release => "release",
        }
    }

    /// The cargo profile: `dev`, `profile`, `release`.
    pub(crate) fn cargo_profile(self) -> &'static str {
        match self {
            Mode::Debug => "dev",
            Mode::Profile => "profile",
            Mode::Release => "release",
        }
    }

    /// The directory cargo writes this mode's build to.
    pub(crate) fn dir(self) -> &'static str {
        match self {
            Mode::Debug => "debug",
            Mode::Profile => "profile",
            Mode::Release => "release",
        }
    }

    /// What cargo is told for this mode: nothing, `--profile profile`, `--release`.
    pub(crate) fn cargo_args(self) -> &'static [&'static str] {
        match self {
            Mode::Debug => &[],
            Mode::Profile => &["--profile", "profile"],
            Mode::Release => &["--release"],
        }
    }
}

/// The desktop program, built: the path of the executable.
pub(crate) fn build_desktop(project: &Project, mode: Mode) -> Result<PathBuf, String> {
    // A declaration macOS would end the application over is said before anything is built.
    project.permissions()?;
    // On a Mac, the plugins' Swift, compiled into a library the program is linked with
    // (milestone 863): the program is built with `cargo rustc`, which takes link arguments for
    // it alone, so nothing else is compiled again.
    let link_args = if cfg!(target_os = "macos") {
        crate::plugins::swift::for_desktop(project)?
    } else {
        Vec::new()
    };
    let mut command = Command::new("cargo");
    if link_args.is_empty() {
        command.args(["build", "--message-format=json-render-diagnostics"]);
    } else {
        command.args([
            "rustc",
            "--bin",
            &project.package,
            "--message-format=json-render-diagnostics",
        ]);
    }
    command
        .current_dir(&project.root)
        .args(mode.cargo_args())
        .args(project.feature_args());
    if !link_args.is_empty() {
        command.arg("--");
        for arg in &link_args {
            command.arg("-C").arg(format!("link-arg={arg}"));
        }
    }
    // The messages are JSON on stdout; cargo's progress and the compiler's diagnostics,
    // rendered for people, go to stderr and straight through.
    let mut child = command
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run cargo: {e}"))?;
    // Read on a thread of its own, so that `q` is heard while cargo works.
    let reader = child.stdout.take().map(|stdout| {
        std::thread::spawn(move || {
            let mut executable = None;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(path) = executable_of(&line) {
                    executable = Some(PathBuf::from(path));
                }
            }
            executable
        })
    });
    let status = wait_or_cancel(&mut child)?;
    let executable = reader.and_then(|r| r.join().ok()).flatten();
    if !status.success() {
        return Err("the build failed".into());
    }
    executable.ok_or_else(|| {
        format!(
            "{} has no binary to run on the desktop: add `src/bin/{}.rs` (see `frus create`)",
            project.package, project.package
        )
    })
}

/// The executable a `compiler-artifact` message names, if it names one.
pub(crate) fn executable_of(message: &str) -> Option<String> {
    if !message.contains("\"reason\":\"compiler-artifact\"") {
        return None;
    }
    json_string(message, "executable")
}

/// The web build: the library compiled to wasm, and wasm-bindgen's JavaScript written into
/// `web/pkg/`. Returns the directory to serve.
pub(crate) fn build_web(project: &Project, mode: Mode) -> Result<PathBuf, String> {
    project.permissions()?;
    let web = project.web_dir();
    if !web.join("index.html").is_file() {
        return Err(format!(
            "{} has no web/index.html: the page the application runs in (`frus create` writes one)",
            project.package
        ));
    }
    // A page that loads another name's glue — a crate renamed, a page copied from another
    // project — fails in the browser with a bare "failed to fetch": say it here instead.
    let glue = format!("pkg/{}.js", project.lib);
    if let Ok(page) = std::fs::read_to_string(web.join("index.html")) {
        if !page.contains(&glue) {
            crate::report::warn(&format!(
                "web/index.html does not load {glue}, which is what this build writes: the page \
                 will not find the application"
            ));
        }
    }
    if !project.has_lib {
        return Err(format!(
            "{} has no library to compile for the web",
            project.package
        ));
    }
    // What the web build needs, installed if it is missing: the target, and (below) the
    // wasm-bindgen program at exactly the version the lockfile holds.
    setup::rust_target("wasm32-unknown-unknown")?;

    // Release builds use the size-first profile `frus create` declares, when there is one.
    let profile = match mode {
        Mode::Debug => "dev",
        Mode::Profile => "profile",
        Mode::Release if project.has_web_release => "web-release",
        Mode::Release => "release",
    };
    let profile_dir = match profile {
        "dev" => "debug",
        other => other,
    };
    run(Command::new("cargo")
        .args([
            "build",
            "--lib",
            "--target",
            "wasm32-unknown-unknown",
            "--profile",
            profile,
        ])
        .args(project.feature_args())
        .current_dir(&project.root))?;

    let wasm = project
        .target_dir()?
        .join("wasm32-unknown-unknown")
        .join(profile_dir)
        .join(format!("{}.wasm", project.lib));
    // Asked for once the build is done: a new application has no lockfile before its first
    // build, and the program on the PATH, of whatever version, was taken for it — a module of
    // 0.2.130 handed to a wasm-bindgen 0.2.129, which refuses it (milestone 791).
    let wasm_bindgen = setup::cargo_tool(
        "wasm-bindgen",
        "--version",
        "wasm-bindgen-cli",
        project.locked_wasm_bindgen().as_deref(),
    )?;
    run(Command::new(wasm_bindgen)
        .args(["--target", "web", "--no-typescript", "--out-dir"])
        .arg(web.join("pkg"))
        .arg(&wasm))?;
    Ok(web)
}

/// The Android package, built with cargo-apk and, for a flavor or a version, packaged again
/// with them: the path of the `.apk`. `device_target`, the Rust target of the device the package is for (`frus run`): when the
/// manifest's `build_targets` do not have it, the package is built for that one alone — an
/// x86_64 emulator runs an arm64 library only through Android's translation, which some
/// system images lack and some drivers crash under.
pub(crate) fn build_apk(
    project: &Project,
    mode: Mode,
    device_target: Option<&str>,
) -> Result<PathBuf, String> {
    let apk = cargo_apk(project, mode, device_target)?;
    // Another id, label, version or resources (a flavor, `--build-name`): packaged again with
    // them (milestone 790).
    if project.android_overrides() {
        let targets = match only_target(project, device_target) {
            Some(target) => vec![target.to_string()],
            None => project.android_targets.clone(),
        };
        return crate::android_pack::repackage(
            project,
            mode,
            &apk,
            &targets,
            device_target.is_some(),
        );
    }
    Ok(apk)
}

/// The device's target, when the manifest's `build_targets` do not have it: the one target the
/// package is built for.
fn only_target<'a>(project: &Project, device_target: Option<&'a str>) -> Option<&'a str> {
    device_target.filter(|target| !project.android_targets.iter().any(|t| t == target))
}

/// The APK exactly as cargo-apk writes it, its manifest and libraries left beside it: what the
/// split APKs and the App Bundle are packaged from (`android_pack`).
pub(crate) fn cargo_apk(
    project: &Project,
    mode: Mode,
    device_target: Option<&str>,
) -> Result<PathBuf, String> {
    if !project.has_lib {
        return Err(format!(
            "{} has no library: Android loads the application's library (`[lib]` with \
             crate-type \"cdylib\")",
            project.package
        ));
    }
    // What building for Android needs, installed if it is missing: an SDK with its NDK, the
    // Rust targets the manifest lists, and cargo-apk.
    setup::android_sdk(project.android_target_sdk)?;
    let only = only_target(project, device_target);
    match only {
        Some(target) => setup::rust_target(target)?,
        None => {
            for target in &project.android_targets {
                setup::rust_target(target)?;
            }
        }
    }
    setup::cargo_tool("cargo-apk", "--help", "cargo-apk", None)?;
    // The permissions declared once, in the tables cargo-apk writes the manifest from.
    crate::permissions::write_android(&project.root, &project.permissions()?)?;
    // Every configuration change the activity can follow in place, declared: an application
    // made before the line existed gets it (milestone 763).
    crate::config_changes::ensure(&project.root, project.android_target_sdk)?;
    // The plugins in the application's graph for every processor built (milestone 862), read
    // before the long build: a mistake in a plugin's table stops it now. What two plugins
    // declare differently is judged once the manifest is written, which may settle it.
    let targets: Vec<&str> = match only {
        Some(target) => vec![target],
        None if project.android_targets.is_empty() => {
            vec![crate::plugins::Platform::Android.default_target()]
        }
        None => project.android_targets.iter().map(String::as_str).collect(),
    };
    let plugins = crate::plugins::load_all(project, &targets)?;
    // The libraries they name by their coordinates, fetched now for the same reason
    // (milestone 1031).
    let plugins = crate::maven::with_libraries(&plugins, &[])?;
    crate::plugins::android::merge(&plugins, &project.android_package)?;

    let started = SystemTime::now();
    let mut command = Command::new("cargo");
    // `--lib`: the package has a library (Android's) and a binary (the desktop's), and asked
    // for both cargo-apk stops with a panic after writing the APK.
    command
        .args(["apk", "build", "--lib"])
        .current_dir(&project.root);
    if let Some(target) = only {
        command.args(["--target", target]);
    }
    command.args(mode.cargo_args()).args(project.feature_args());
    match mode {
        // The key, found here as cargo-apk would (`android_pack::signing_key`) and handed to it:
        // `frus run --release` runs the package, it does not publish it, so without a release
        // key it is signed with the debug key, as a debug build is; a profile build is too.
        // `frus build apk` still asks for a real one.
        Mode::Release | Mode::Profile => {
            let key = crate::android_pack::signing_key(project, mode, device_target.is_some())?;
            let variable = format!("CARGO_APK_{}_KEYSTORE", mode.name().to_uppercase());
            command
                .env(&variable, &key.path)
                .env(format!("{variable}_PASSWORD"), &key.password);
        }
        // A debug `.so` is mostly debug information nobody reads on a phone: 267 MB of APK for a
        // hello world, against 56 MB without it. Every run and every reload sends the APK over
        // the cable, so it is left out; the symbols stay, and with them a panic's backtrace.
        Mode::Debug => {
            command.env("CARGO_PROFILE_DEV_STRIP", "debuginfo");
        }
    }
    run(&mut command)?;
    // Only an APK written by this build: a failed one must never install yesterday's.
    let apk = newest_apk(&project.target_dir()?.join(mode.dir()).join("apk"), started).ok_or_else(
        || "cargo-apk finished but wrote no new .apk in the target directory".to_string(),
    )?;
    // What cargo-apk cannot write: frus's own activity, which hands the running application the
    // intents that open it again (milestone 801), and `autoVerify` on the filters of `https`
    // links (milestone 791). Without the activity a sign-in's redirect would end the
    // application, so a failure here fails the build.
    crate::app_links::finish_package(project, &plugins, &apk, mode, device_target.is_some())
        .map_err(|error| format!("the package could not be finished: {error}"))?;
    Ok(apk)
}

/// The `.apk` in `dir` written after `since`, the newest if several.
fn newest_apk(dir: &Path, since: SystemTime) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "apk"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .filter(|(modified, _)| *modified >= since)
        .max()
        .map(|(_, path)| path)
}

/// Runs a command with its output shown, and fails if it does.
pub(crate) fn run(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    // An editor reads standard output as JSON: what the tools print goes to standard error.
    if crate::report::is_machine() {
        command.stdout(std::io::stderr());
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("could not run {program}: {e}"))?;
    let status = wait_or_cancel(&mut child)?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} failed ({status})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **What an abandon reaches** (milestone 859), in one test since the state is the
    /// process's: a restart about to rebuild, and its build; not what follows the build (an
    /// install), nor a restart handled without a rebuild (hot reload).
    #[test]
    fn an_abandon_reaches_the_build_and_nothing_after_it() {
        // Asked before the rebuild begins: the rebuild returns at once.
        restart_asked();
        assert!(abandon());
        let ran = std::cell::Cell::new(false);
        let result = rebuilding(|| {
            ran.set(true);
            Ok(())
        });
        assert_eq!(result, Err(ABANDONED.to_string()));
        assert!(!ran.get(), "nothing was built");

        // During the build: what would follow it does not run.
        restart_asked();
        let result = rebuilding(|| {
            assert!(abandon());
            rebuilt()?;
            panic!("the install ran after an abandon");
        });
        assert_eq!(result, Err::<(), _>(ABANDONED.to_string()));

        // Once the build is over, there is nothing to abandon: the install goes on, and the
        // rebuild says what it did.
        restart_asked();
        let result = rebuilding(|| {
            rebuilt()?;
            assert!(!abandon(), "an install is not abandoned");
            Ok(7)
        });
        assert_eq!(result, Ok(7));

        // A restart handled without a rebuild leaves nothing to abandon, now or later.
        restart_asked();
        restart_handled();
        assert!(!abandon());
        assert_eq!(rebuilding(|| Ok(1)), Ok(1));

        // Outside a rebuild, `rebuilt` is nothing.
        assert_eq!(rebuilt(), Ok(()));
    }

    /// **`q` stops a build** (milestone 791): a process that would run for a minute is ended
    /// within a moment of the flag, and the wait says it was stopped; one left alone ends as it
    /// does.
    #[test]
    fn a_build_is_stopped_when_asked() {
        let long = || {
            let mut command = if cfg!(windows) {
                let mut c = Command::new("ping");
                c.args(["-n", "60", "127.0.0.1"]);
                c
            } else {
                let mut c = Command::new("sleep");
                c.arg("60");
                c
            };
            command.stdout(Stdio::null()).spawn().unwrap()
        };
        let flag = std::sync::Arc::new(AtomicBool::new(false));
        let mut child = long();
        let setter = flag.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            setter.store(true, Ordering::SeqCst);
        });
        let started = std::time::Instant::now();
        assert_eq!(wait_or(&mut child, &flag), Err(CANCELLED.to_string()));
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
        assert!(child.try_wait().unwrap().is_some(), "the process is gone");

        let quick = if cfg!(windows) {
            Command::new("cmd").args(["/C", "exit 0"]).spawn()
        } else {
            Command::new("true").spawn()
        };
        let status = wait_or(&mut quick.unwrap(), &AtomicBool::new(false)).unwrap();
        assert!(status.success());
    }

    #[test]
    fn the_executable_comes_from_the_artifact_message() {
        let bin = r#"{"reason":"compiler-artifact","package_id":"x","target":{"kind":["bin"]},"executable":"D:\\app\\target\\debug\\app.exe","fresh":false}"#;
        let lib = r#"{"reason":"compiler-artifact","package_id":"x","target":{"kind":["lib"]},"executable":null,"fresh":true}"#;
        let other = r#"{"reason":"build-finished","success":true}"#;
        assert_eq!(
            executable_of(bin).as_deref(),
            Some(r"D:\app\target\debug\app.exe")
        );
        assert_eq!(executable_of(lib), None);
        assert_eq!(executable_of(other), None);
    }

    #[test]
    fn only_a_fresh_apk_counts() {
        let dir = std::env::temp_dir().join(format!("frus-apk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.apk"), b"x").unwrap();
        let after_old = SystemTime::now() + std::time::Duration::from_secs(3600);
        assert_eq!(newest_apk(&dir, after_old), None);
        assert_eq!(
            newest_apk(&dir, SystemTime::UNIX_EPOCH),
            Some(dir.join("old.apk"))
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

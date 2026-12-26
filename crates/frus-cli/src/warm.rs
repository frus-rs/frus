// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The dependencies compiled before anybody waits for them (milestone 1017).
//!
//! The applications of a machine share their compiled dependencies (`shared_build`), so they need
//! not be compiled by the run that shows the first application: `frus create` starts it in the
//! background, at a low priority, and `frus precache` does it when the tool is installed.
//!
//! What is built is an empty program with the application's dependencies, by the engine itself,
//! with the flags of a run: cargo then finds them done. It has folders of its own, deleted
//! afterwards, so a run started meanwhile shares nothing with it but the dependencies; cargo has
//! that run wait for the ones being compiled.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::project::Project;
use crate::shared_build::BuildDirs;

/// The empty program's name.
const PROGRAM: &str = "frus_warm";
/// The file in the shared folder that says a build is under way.
const UNDER_WAY: &str = "frus-warming";
/// The file in the shared folder that says what was compiled last, followed by the platform's name.
const DONE: &str = "frus-warmed";
/// The empty program. On the web it has one function of the page's: wasm-bindgen refuses a module
/// that has nothing for it.
const SOURCE: &str = "\
#[cfg(target_arch = \"wasm32\")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn kept(value: &wasm_bindgen::JsValue) -> wasm_bindgen::JsValue {
    value.clone()
}

pub fn main() {}
";
/// How old that file may be: one older was left by a build that was killed.
const LONGEST: Duration = Duration::from_secs(60 * 60);

/// What the dependencies are compiled for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum For {
    /// This computer.
    Desktop,
    /// A browser.
    Web,
}

impl For {
    fn name(self) -> &'static str {
        match self {
            For::Desktop => "desktop",
            For::Web => "web",
        }
    }
}

/// The note that a build is under way, gone with it.
struct Note(PathBuf);

impl Drop for Note {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Compiles the dependencies of `project` into the shared folder. `Ok(false)` when this machine
/// shares none, as there would be nothing to keep.
pub(crate) fn dependencies(project: &Project, platform: For) -> Result<bool, String> {
    let engine = crate::hot::engine()?;
    let shadow = crate::hot::shadow(project)?;
    let root = crate::hot::session_root(project)?.join("warm");
    let (flag, profile, triples): (_, _, &[&str]) = match platform {
        For::Desktop => (crate::hot::platform_flag(), "desktop", &[]),
        For::Web => {
            crate::setup::rust_target("wasm32-unknown-unknown")?;
            ("--web", "wasm", &["wasm32-unknown-unknown"])
        }
    };
    let profile = crate::locate::engine_profile(profile, false);
    let build = BuildDirs::prepare_in(&root, project, &profile, triples);
    let Some(shared) = build.shared.clone() else {
        return Ok(false);
    };
    let wanted = key(project, &shadow)?;
    let done = shared.join(format!("{DONE}-{}", platform.name()));
    if std::fs::read_to_string(&done).is_ok_and(|last| last == wanted) {
        return Ok(true);
    }
    let note = Note(shared.join(UNDER_WAY));
    let _ = std::fs::write(&note.0, "");
    let built = build_empty(project, &engine, &shadow, &root, &build, flag);
    crate::shared_build::forget_named(&shared, &["frus-warm", PROGRAM]);
    let _ = std::fs::remove_dir_all(&root);
    built?;
    let _ = std::fs::write(&done, wanted);
    Ok(true)
}

/// Whether the dependencies of `project` are compiled for this computer already, by another
/// application with the same ones.
pub(crate) fn is_done(project: &Project) -> bool {
    let known = || -> Result<bool, String> {
        let wanted = key(project, &crate::hot::shadow(project)?)?;
        let done = crate::shared_build::shared_folder(project)
            .map(|shared| shared.join(format!("{DONE}-{}", For::Desktop.name())));
        Ok(done
            .and_then(|done| std::fs::read_to_string(done).ok())
            .is_some_and(|last| last == wanted))
    };
    known().unwrap_or(false)
}

/// What the dependencies of `project` are, as a hash: its manifest and its lockfile without what
/// names the application. Two new applications have the same.
fn key(project: &Project, shadow: &Path) -> Result<String, String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let manifest = std::fs::read_to_string(shadow.join("Cargo.toml"))
        .map_err(|e| format!("{}: {e}", shadow.display()))?;
    let lock = std::fs::read_to_string(project.root.join("Cargo.lock")).unwrap_or_default();
    let mut hasher = DefaultHasher::new();
    let own = crate::hot::own_feature(project);
    dependencies_of(&manifest, &own, &lock, &project.package).hash(&mut hasher);
    Ok(format!("{:016x}", hasher.finish()))
}

/// The manifest without the application's description (`[package]` and its metadata, which name it
/// again), its own feature and the comments; the lockfile without the application's own entry.
fn dependencies_of(manifest: &str, own_feature: &str, lock: &str, package: &str) -> String {
    let mut out = String::new();
    let mut kept = true;
    for line in empty_program_of(manifest).lines() {
        if line.starts_with('[') {
            kept = !line.starts_with("[package");
        }
        if kept && !line.starts_with('#') && !line.starts_with(own_feature) {
            out.push_str(line);
            out.push('\n');
        }
    }
    let lock = lock.replace("\r\n", "\n");
    let own = format!("\nname = \"{package}\"\n");
    for entry in lock.split("[[package]]") {
        if !entry.starts_with(&own) {
            out.push_str(entry);
        }
    }
    out
}

fn build_empty(
    project: &Project,
    engine: &Path,
    shadow: &Path,
    root: &Path,
    build: &BuildDirs,
    flag: &str,
) -> Result<(), String> {
    let package = root.join("package");
    let write = |path: &Path, text: &str| {
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    };
    std::fs::create_dir_all(package.join("src")).map_err(|e| e.to_string())?;
    let manifest = std::fs::read_to_string(shadow.join("Cargo.toml"))
        .map_err(|e| format!("{}: {e}", shadow.display()))?;
    write(&package.join("Cargo.toml"), &empty_manifest(&manifest))?;
    write(&package.join("src").join("lib.rs"), SOURCE)?;
    let _ = std::fs::copy(shadow.join("Cargo.lock"), package.join("Cargo.lock"));
    let mut command = crate::hot::engine_command(engine);
    command
        .args(["build", flag, "--fat-binary", "--bin", PROGRAM])
        .args(["--features", &crate::run::hot_features(project)])
        .current_dir(&package);
    build.set(&mut command);
    crate::cargo::run(&mut command)
}

/// The shadow package's manifest as the empty program's: another package, another program.
fn empty_manifest(shadow: &str) -> String {
    let named = crate::platforms::set_key(shadow, "package", "name", "\"frus-warm\"")
        .unwrap_or_else(|| shadow.to_string());
    empty_program_of(&named)
}

/// `manifest` with its one program, the shadow package's, named after the empty one.
fn empty_program_of(manifest: &str) -> String {
    const NAMED: &str = "[[bin]]\nname = \"";
    let renamed = manifest.split_once(NAMED).and_then(|(before, rest)| {
        let (_, after) = rest.split_once('"')?;
        Some(format!("{before}{NAMED}{PROGRAM}\"{after}"))
    });
    renamed.unwrap_or_else(|| manifest.to_string())
}

/// Whether the dependencies are being compiled ahead in the shared folder of `build`.
pub(crate) fn is_under_way(build: &BuildDirs) -> bool {
    build
        .shared
        .as_ref()
        .and_then(|shared| std::fs::metadata(shared.join(UNDER_WAY)).ok())
        .and_then(|note| note.modified().ok())
        .is_some_and(|since| since.elapsed().is_ok_and(|age| age < LONGEST))
}

/// Starts compiling the dependencies of the application in `dir` for this computer, in the
/// background: it outlives this program and the terminal.
pub(crate) fn in_background(dir: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        keep_our_output();
        let mut command = Command::new(exe);
        command.creation_flags(
            CREATE_NEW_PROCESS_GROUP | BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW,
        );
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        use std::os::unix::process::CommandExt;
        let mut command = Command::new("nohup");
        command.args(["nice", "-n", "10"]).arg(exe).process_group(0);
        command
    };
    command
        .args(["precache", "--application"])
        .arg(std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Windows hands a new process every handle marked inheritable, our own output among them, even
/// to one that writes elsewhere. An editor that reads `frus create` until its output closes
/// would wait for the whole build: the mark is taken off.
#[cfg(windows)]
fn keep_our_output() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
        fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
    }
    const HANDLE_FLAG_INHERIT: u32 = 1;
    // Standard input, output and error: -10, -11 and -12.
    for which in [-10i32, -11, -12] {
        // SAFETY: both take any handle, and answer an error for one that is not valid.
        unsafe {
            SetHandleInformation(GetStdHandle(which as u32), HANDLE_FLAG_INHERIT, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_empty_program_keeps_the_dependencies_alone() {
        let shadow = "[package]\nname = \"my-app\"\nversion = \"1.0.0\"\n\n[dependencies]\n\
                      frus = \"0.8\"\n\n[workspace]\n\n[[bin]]\nname = \"my_app\"\npath = \"src/lib.rs\"\n\
                      \n[features]\nfrus-app-1 = []\n";
        let empty = empty_manifest(shadow);
        assert!(empty.contains("name = \"frus-warm\""), "{empty}");
        assert!(empty.contains("[[bin]]\nname = \"frus_warm\""), "{empty}");
        assert!(empty.contains("frus = \"0.8\""), "{empty}");
        assert!(empty.contains("frus-app-1 = []"), "{empty}");
        assert!(!empty.contains("my"), "{empty}");
    }

    #[test]
    fn new_applications_have_the_same_dependencies() {
        let of = |name: &str, frus: &str| {
            let manifest = format!(
                "[package]\nname = \"{name}\"\n\n[dependencies]\nfrus = \"{frus}\"\n\n\
                 [package.metadata.android]\npackage = \"com.example.{name}\"\n\
                 # app_name = \"{name}\"\n\n[features]\n\
                 frus-app-{name} = []\n\n[[bin]]\nname = \"{name}\"\npath = \"src/lib.rs\"\n"
            );
            let lock = format!(
                "version = 4\n\n[[package]]\nname = \"frus\"\nversion = \"{frus}\"\n\n\
                 [[package]]\nname = \"{name}\"\nversion = \"1.0.0\"\n"
            );
            dependencies_of(&manifest, &format!("frus-app-{name}"), &lock, name)
        };
        assert_eq!(of("one", "0.8.0"), of("two", "0.8.0"));
        assert_ne!(of("one", "0.8.0"), of("one", "0.9.0"));
    }

    #[test]
    fn a_build_under_way_is_known_by_its_note() {
        let dir = std::env::temp_dir().join(format!("frus-warm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let build = BuildDirs {
            target: dir.clone(),
            shared: Some(dir.clone()),
        };
        assert!(!is_under_way(&build));
        let note = Note(dir.join(UNDER_WAY));
        std::fs::write(&note.0, "").unwrap();
        assert!(is_under_way(&build));
        drop(note);
        assert!(!is_under_way(&build));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

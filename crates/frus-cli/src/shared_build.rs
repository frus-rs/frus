// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The compiled dependencies, shared by the applications of this machine (milestone 1016).
//!
//! A hot-reload build compiles some three hundred crates, optimised, before the application's
//! own: a quarter of an hour, which every new application paid again for the same crates. Cargo
//! can keep what it compiles on the way in one folder and what it makes of it in another
//! (`build.build-dir`, stable since 1.91), and tells one build from another by its versions,
//! features and flags. So the first folder is common, `~/.frus/build/<rust version>/`, and the
//! second stays the application's.
//!
//! - **One folder a toolchain**: nothing compiled by one serves another. One that no run has
//!   used for a month is deleted.
//! - **An application's own crate is there too**, over a gigabyte with what makes its rebuilds
//!   quick. `frus clean` deletes it; that of an application no longer on the disk is deleted by
//!   the next run of another.
//! - **The developer's own setting wins**: with a `build-dir` configured, or a cargo that has
//!   none, a run builds in the application's `target/` as before.
//! - **The engine reads the fingerprints.** To have the program linked again at each start, `dx`
//!   deletes its fingerprint where cargo keeps it by default, `<target>/<triple>/<profile>/`.
//!   That folder is a link to the shared one, or cargo would find the program up to date, link
//!   nothing, and leave `dx` without the link it works from.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use crate::json::Value;
use crate::project::Project;

/// The file touched in a shared folder by each run that uses it.
const USED: &str = "frus-used";
/// The folder, in a shared folder, that notes the applications built there: a file each, with its
/// root, its package's name and its library's.
const APPS: &str = "frus-apps";
/// How long a toolchain's folder is kept after its last use.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Where a hot-reload run builds.
#[derive(Clone)]
pub(crate) struct BuildDirs {
    /// The application's own: the program, the engine's files.
    pub target: PathBuf,
    /// The machine's: the dependencies. `None` when they are built in `target` too.
    pub shared: Option<PathBuf>,
}

impl BuildDirs {
    /// The folders for a run of `project` that the engine builds with `profile` for one of
    /// `triples` (this computer's when empty), made ready.
    pub(crate) fn prepare(
        project: &Project,
        profile: &str,
        triples: &[&str],
    ) -> Result<BuildDirs, String> {
        let root = crate::hot::session_root(project)?;
        Ok(Self::prepare_in(&root, project, profile, triples))
    }

    /// [`prepare`](Self::prepare), with the application's own folder below `root`.
    pub(crate) fn prepare_in(
        root: &Path,
        project: &Project,
        profile: &str,
        triples: &[&str],
    ) -> BuildDirs {
        // Folders of their own for each way of building: links left in a `target` that cargo
        // then builds everything in would mix the two.
        let target = root.join("build");
        let shared = shared_dir(project).filter(|shared| {
            let host = [shared.host.as_str()];
            let triples = if triples.is_empty() { &host } else { triples };
            triples.iter().all(|triple| {
                let link = target.join(triple).join(profile).join(".fingerprint");
                let to = shared.dir.join(triple).join(profile).join(".fingerprint");
                link_to(&to, &link).is_ok()
            })
        });
        match shared {
            Some(shared) => BuildDirs {
                target,
                shared: Some(shared.dir),
            },
            None => BuildDirs {
                target: root.join("target"),
                shared: None,
            },
        }
    }

    /// Has `command`, cargo or what runs it, build there.
    pub(crate) fn set(&self, command: &mut Command) {
        command.env("CARGO_TARGET_DIR", &self.target);
        if let Some(shared) = &self.shared {
            command.env("CARGO_BUILD_BUILD_DIR", shared);
        }
    }
}

/// The toolchain's shared folder, and the computer's own target.
struct Shared {
    dir: PathBuf,
    host: String,
}

/// `~/.frus/build/`.
pub(crate) fn root() -> PathBuf {
    crate::setup::frus_home().join("build")
}

/// The folder the applications share for the toolchain `project` builds with, if there is one.
pub(crate) fn shared_folder(project: &Project) -> Option<PathBuf> {
    shared_dir(project).map(|shared| shared.dir)
}

/// The shared folder of the toolchain `project` builds with, made and marked as used. `None`
/// when cargo has no such setting, when the developer has set it, or when it cannot be made.
fn shared_dir(project: &Project) -> Option<Shared> {
    let output = |program: &str, args: &[&str]| {
        let output = Command::new(program)
            .args(args)
            .current_dir(&project.root)
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let metadata = output("cargo", &["metadata", "--format-version", "1", "--no-deps"])?;
    if !is_free(&metadata) {
        return None;
    }
    let version = output("rustc", &["-vV"])?;
    let host = version
        .lines()
        .find_map(|l| l.strip_prefix("host: "))?
        .to_string();
    let dir = root().join(toolchain_name(&version)?);
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(dir.join(USED), "").ok()?;
    let apps = dir.join(APPS);
    std::fs::create_dir_all(&apps).ok()?;
    let note = format!(
        "{}\n{}\n{}\n",
        project.root.display(),
        project.package,
        project.lib
    );
    std::fs::write(apps.join(crate::hot::own_feature(project)), note).ok()?;
    let keep = dir.clone();
    // Beside the run: a folder of several gigabytes takes a while to delete.
    std::thread::spawn(move || {
        prune(&root(), &keep, SystemTime::now());
        forget_gone(&keep);
    });
    Some(Shared { dir, host })
}

/// Whether cargo knows the setting and nobody has used it: `cargo metadata` then gives the same
/// folder for both.
fn is_free(metadata: &str) -> bool {
    let Ok(metadata) = crate::json::parse(metadata) else {
        return false;
    };
    let folder = |key: &str| {
        metadata
            .get(key)
            .and_then(Value::as_str)
            .map(|path| path.replace('\\', "/"))
    };
    folder("build_directory").is_some_and(|build| Some(build) == folder("target_directory"))
}

/// The folder's name for what `rustc -vV` says: its release, then a digest of the whole.
fn toolchain_name(version: &str) -> Option<String> {
    let release = version.lines().find_map(|l| l.strip_prefix("release: "))?;
    let digest = crate::setup::hex(&crate::setup::sha256(version.as_bytes()));
    Some(format!("{release}-{}", &digest[..8]))
}

/// Makes `link` a link to the folder `to`, made if it is not there.
fn link_to(to: &Path, link: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    if link.symlink_metadata().is_ok() {
        if link.canonicalize().ok() == to.canonicalize().ok() {
            return Ok(());
        }
        // The link alone, to another toolchain's folder: never what it points to. A real folder
        // is refused, as it is not empty.
        std::fs::remove_dir(link).or_else(|_| std::fs::remove_file(link))?;
    }
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::hot::link_dir(to, link)
}

/// Deletes the folders below `root` that no run has used for a month, except `keep`.
fn prune(root: &Path, keep: &Path, now: SystemTime) {
    for entry in std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
    {
        let dir = entry.path();
        let stale = std::fs::metadata(dir.join(USED))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|used| now.duration_since(used).ok())
            .is_some_and(|age| age > KEPT);
        if stale && dir != keep {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// Deletes what the shared folder `toolchain` holds of the applications no longer on the disk.
/// Files are told apart by name, so nothing goes while another application of that name is there.
fn forget_gone(toolchain: &Path) {
    let mut gone = Vec::new();
    let mut there = Vec::new();
    for note in folder(&toolchain.join(APPS)) {
        let Ok(text) = std::fs::read_to_string(&note) else {
            continue;
        };
        let mut lines = text.lines().map(str::to_string);
        let (Some(root), Some(package), Some(lib)) = (lines.next(), lines.next(), lines.next())
        else {
            continue;
        };
        if Path::new(&root).join("Cargo.toml").is_file() {
            there.extend([package, lib]);
        } else {
            gone.push((note, [package, lib]));
        }
    }
    for (note, names) in gone {
        if !names.iter().any(|name| there.contains(name)) {
            forget_named(toolchain, &[names[0].as_str(), names[1].as_str()]);
        }
        let _ = std::fs::remove_file(note);
    }
}

/// Deletes what the shared folders hold of `project` itself, for `frus clean`: its own crate,
/// not its dependencies, which serve the others.
pub(crate) fn forget(project: &Project) {
    for toolchain in folder(&root()) {
        forget_named(
            &toolchain,
            &[project.package.as_str(), project.lib.as_str()],
        );
    }
}

/// What is in `dir`.
fn folder(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect()
}

/// Deletes what the shared folder `toolchain` holds of the crates called `names`.
pub(crate) fn forget_named(toolchain: &Path, names: &[&str]) {
    // `<profile>/`, and `<triple>/<profile>/`.
    for first in folder(toolchain) {
        for profile in folder(&first).into_iter().chain([first]) {
            for kind in ["deps", ".fingerprint", "incremental", "build"] {
                forget_in(&profile.join(kind), names);
            }
        }
    }
}

fn forget_in(dir: &Path, names: &[&str]) {
    for entry in std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
    {
        if names
            .iter()
            .any(|name| is_of(&entry.file_name().to_string_lossy(), name))
        {
            let path = entry.path();
            let _ = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
        }
    }
}

/// Whether cargo or the compiler made `file` for the crate `name`: `<name>-<hash>`, `<name>.…`,
/// either after `lib`. `shop-cart-<hash>` is another crate's than `shop`.
fn is_of(file: &str, name: &str) -> bool {
    [Some(file), file.strip_prefix("lib")]
        .into_iter()
        .flatten()
        .filter_map(|file| file.strip_prefix(name))
        .any(|rest| match rest.strip_prefix('-') {
            Some(rest) => {
                let hash = rest.split('.').next().unwrap_or_default();
                hash.len() >= 13 && hash.bytes().all(|b| b.is_ascii_alphanumeric())
            }
            None => rest.starts_with('.'),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("frus-shared-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_developers_own_build_dir_is_left_alone() {
        assert!(is_free(
            r#"{"target_directory":"C:\\a\\target","build_directory":"C:/a/target"}"#
        ));
        assert!(!is_free(
            r#"{"target_directory":"/a/target","build_directory":"/cache"}"#
        ));
        // Before cargo 1.91.
        assert!(!is_free(r#"{"target_directory":"/a/target"}"#));
    }

    #[test]
    fn a_toolchain_has_its_own_folder() {
        let one = toolchain_name("rustc 1.96.1\nrelease: 1.96.1\nhost: x\n").unwrap();
        let other = toolchain_name("rustc 1.96.1\nrelease: 1.96.1\nhost: y\n").unwrap();
        assert!(one.starts_with("1.96.1-"), "{one}");
        assert_ne!(one, other);
        assert_eq!(toolchain_name("nothing"), None);
    }

    /// What the engine deletes through the link is gone from the shared folder; a link to
    /// another toolchain's folder is moved, that folder kept.
    #[test]
    fn the_link_reaches_the_shared_fingerprints() {
        let base = temporary("link");
        let (old, new) = (base.join("old"), base.join("new"));
        let link = base.join("app").join("dev").join(".fingerprint");
        link_to(&old, &link).unwrap();
        std::fs::create_dir(old.join("app-1")).unwrap();
        std::fs::remove_dir_all(link.join("app-1")).unwrap();
        assert!(!old.join("app-1").exists());
        std::fs::create_dir(old.join("serde-1")).unwrap();
        link_to(&new, &link).unwrap();
        link_to(&new, &link).unwrap();
        std::fs::create_dir(link.join("app-2")).unwrap();
        assert!(new.join("app-2").exists());
        assert!(old.join("serde-1").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_toolchain_unused_for_a_month_is_deleted() {
        let base = temporary("prune");
        for name in ["now", "other"] {
            std::fs::create_dir(base.join(name)).unwrap();
            std::fs::write(base.join(name).join(USED), "").unwrap();
        }
        let keep = base.join("now");
        prune(&base, &keep, SystemTime::now());
        assert!(base.join("other").exists(), "used just now");
        prune(&base, &keep, SystemTime::now() + KEPT + KEPT);
        assert!(!base.join("other").exists());
        assert!(keep.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn an_application_gone_from_the_disk_is_forgotten() {
        let base = temporary("gone");
        let deps = base.join("x86_64").join("dev").join("deps");
        std::fs::create_dir_all(&deps).unwrap();
        std::fs::create_dir_all(base.join(APPS)).unwrap();
        let live = base.join("live");
        std::fs::create_dir(&live).unwrap();
        std::fs::write(live.join("Cargo.toml"), "").unwrap();
        let note = |file: &str, root: &Path, name: &str| {
            let text = format!("{}\n{name}\n{name}\n", root.display());
            std::fs::write(base.join(APPS).join(file), text).unwrap();
        };
        note("1", &live, "shop");
        note("2", &base.join("deleted"), "shop");
        note("3", &base.join("deleted"), "old");
        for name in ["shop", "old", "serde"] {
            std::fs::write(deps.join(format!("lib{name}-0848dbca84e8c596.rlib")), "").unwrap();
        }
        forget_gone(&base);
        let left = |name: &str| {
            deps.join(format!("lib{name}-0848dbca84e8c596.rlib"))
                .exists()
        };
        assert!(left("shop"), "another application of that name is there");
        assert!(left("serde"));
        assert!(!left("old"));
        assert_eq!(folder(&base.join(APPS)), [base.join(APPS).join("1")]);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn only_the_applications_own_files_are_forgotten() {
        for file in [
            "shop-0848dbca84e8c596",
            "libshop-0848dbca84e8c596.rlib",
            "shop.02uul0z45f.rcgu.o",
            "shop-1a2b3c4d5e6f7",
        ] {
            assert!(is_of(file, "shop"), "{file}");
        }
        for file in [
            "shop-cart-0848dbca84e8c596",
            "shopping-0848dbca84e8c596",
            "libshop_cart-0848dbca84e8c596.rlib",
            "serde-0848dbca84e8c596",
        ] {
            assert!(!is_of(file, "shop"), "{file}");
        }
    }
}

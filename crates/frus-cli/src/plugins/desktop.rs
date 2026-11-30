// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The desktop side of plugins (milestone 863): the `files` of `[package.metadata.frus.plugin.windows]`
//! and `.linux` (a library a plugin loads, its data), placed beside the program by `frus build
//! desktop` and `frus run`, and carried by the installers.
//!
//! Each file is placed under its own name: two plugins shipping files of one name stop the
//! build, naming both, since one would overwrite the other.

use std::path::{Path, PathBuf};

use super::{Platform, Plugin};
use crate::project::Project;

/// A file a plugin ships, and the name it takes beside the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct File {
    pub source: PathBuf,
    pub name: String,
    /// Who ships it: `name version`.
    pub from: String,
}

/// The files the plugins of `project` ship on this desktop (Windows or Linux; macOS has none).
pub(crate) fn files(project: &Project) -> Result<Vec<File>, String> {
    let platform = if cfg!(windows) {
        Platform::Windows
    } else if cfg!(target_os = "macos") {
        return Ok(Vec::new());
    } else {
        Platform::Linux
    };
    let plugins = super::load(project, platform.default_target())?;
    files_of(&plugins, platform)
}

/// The files `plugins` ship for `platform`, checked: each is there, and no two share a name.
pub(crate) fn files_of(plugins: &[Plugin], platform: Platform) -> Result<Vec<File>, String> {
    let mut found: Vec<File> = Vec::new();
    for plugin in plugins {
        let table = match platform {
            Platform::Windows => &plugin.windows,
            Platform::Linux => &plugin.linux,
            _ => continue,
        };
        let from = format!("{} {}", plugin.name, plugin.version);
        for relative in &table.files {
            let source = plugin.root.join(relative);
            if !source.is_file() {
                return Err(format!(
                    "{from} declares the file {}, which is not there",
                    source.display()
                ));
            }
            let name = source
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Some(other) = found.iter().find(|f| f.name.eq_ignore_ascii_case(&name)) {
                if other.source != source {
                    return Err(format!(
                        "two plugins ship a file named {name} beside the program:\n  {}: {}\n  {from}: {}",
                        other.from,
                        other.source.display(),
                        source.display()
                    ));
                }
                continue;
            }
            found.push(File {
                source,
                name,
                from: from.clone(),
            });
        }
    }
    Ok(found)
}

/// Copies `files` into `dir` (beside the program); the paths placed, in order.
pub(crate) fn place(files: &[File], dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut placed = Vec::new();
    for file in files {
        let to = dir.join(&file.name);
        std::fs::copy(&file.source, &to)
            .map_err(|e| format!("could not place {}: {e}", file.source.display()))?;
        placed.push(to);
    }
    Ok(placed)
}

/// The plugins' files of `project`, placed beside `exe`, with a line saying so: what `frus
/// build desktop` and `frus run` do after the build. The paths placed.
pub(crate) fn place_beside(project: &Project, exe: &Path) -> Result<Vec<PathBuf>, String> {
    let files = files(project)?;
    let Some(dir) = exe.parent() else {
        return Ok(Vec::new());
    };
    let placed = place(&files, dir)?;
    if !placed.is_empty() {
        crate::report::say(&format!(
            "Beside the program, from the plugins: {}.",
            files
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(placed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::Desktop;

    fn plugin(root: &Path, name: &str, files: &[&str]) -> Plugin {
        Plugin {
            name: name.into(),
            version: "1.0.0".into(),
            root: root.to_path_buf(),
            windows: Desktop {
                files: files.iter().map(PathBuf::from).collect(),
                handler: None,
            },
            ..Plugin::default()
        }
    }

    #[test]
    fn files_are_placed_by_name_and_clashes_named() {
        let dir = std::env::temp_dir().join(format!("frus-desktop-files-{}", std::process::id()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(a.join("windows")).unwrap();
        std::fs::create_dir_all(b.join("bin")).unwrap();
        std::fs::write(a.join("windows").join("acme.dll"), "a").unwrap();
        std::fs::write(b.join("bin").join("ACME.dll"), "b").unwrap();
        std::fs::write(b.join("bin").join("other.dat"), "o").unwrap();
        let one = files_of(
            &[plugin(&a, "a-plugin", &["windows/acme.dll"])],
            Platform::Windows,
        )
        .unwrap();
        assert_eq!(one[0].name, "acme.dll");
        // Linux reads the other table.
        assert!(files_of(
            &[plugin(&a, "a-plugin", &["windows/acme.dll"])],
            Platform::Linux
        )
        .unwrap()
        .is_empty());
        let clash = files_of(
            &[
                plugin(&a, "a-plugin", &["windows/acme.dll"]),
                plugin(&b, "b-plugin", &["bin/ACME.dll"]),
            ],
            Platform::Windows,
        )
        .unwrap_err();
        assert!(
            clash.contains("a-plugin 1.0.0") && clash.contains("b-plugin 1.0.0"),
            "{clash}"
        );
        let missing = files_of(
            &[plugin(&b, "b-plugin", &["bin/gone.dll"])],
            Platform::Windows,
        )
        .unwrap_err();
        assert!(missing.contains("not there"), "{missing}");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let placed = place(
            &files_of(
                &[plugin(&b, "b-plugin", &["bin/other.dat"])],
                Platform::Windows,
            )
            .unwrap(),
            &out,
        )
        .unwrap();
        assert_eq!(placed, [out.join("other.dat")]);
        assert!(out.join("other.dat").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

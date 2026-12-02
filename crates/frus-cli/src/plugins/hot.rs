// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Plugins under hot reload** (milestone 867): what the hot-reload engine's builds take from
//! the plugins, which its own build steps would leave out.
//!
//! - **Windows and Linux**: each plugin's `files` are placed in the folder the engine builds the
//!   program into ([`ProgramFiles`]). The engine empties that folder when it starts a build, so
//!   they are placed again as soon as it has, well before the program is linked and started.
//! - **macOS**: the plugins' Swift and Objective-C are compiled into a library as for `frus run`
//!   without hot reload, and the engine is handed the link arguments for its `cargo rustc`
//!   ([`rustc_args`]). A patch is linked against the running program, which has them already.
//! - **Android**: the plugins' Java and Kotlin, and frus's plugin runtime, are written into the
//!   engine's Gradle project ([`android_sources`]), which compiles them into the package beside
//!   its own activity; the manifest frus writes for it carries the plugins' entries. Code a
//!   plugin ships compiled (`jars`, `dex`) has no way into that project: such a run restarts to
//!   reload ([`android_compiled`]).
//!
//! A patch carries the application's Rust, never a plugin's native code: a change to it is said
//! ([`NativeWatch`]), and `R` starts the application again with it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::desktop::File;
use super::Plugin;

/// What a file was: its size and time.
type Stamp = (u64, Option<SystemTime>);

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// The plugins' native files, watched while a hot-reload run lasts: a change to one is not in
/// the running application, whatever is patched, and the developer is told once per plugin.
pub(crate) struct NativeWatch {
    files: Vec<(String, PathBuf, Option<Stamp>)>,
    said: HashSet<String>,
}

impl NativeWatch {
    /// Watches `files`, given by plugin: `(plugin, its native files)`.
    pub(crate) fn new(files: Vec<(String, Vec<PathBuf>)>) -> Self {
        let files = files
            .into_iter()
            .flat_map(|(plugin, paths)| {
                paths.into_iter().map(move |path| {
                    let now = stamp(&path);
                    (plugin.clone(), path, now)
                })
            })
            .collect();
        NativeWatch {
            files,
            said: HashSet::new(),
        }
    }

    /// Whether anything is watched.
    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The plugins whose native files changed since the watch began, each with the first file
    /// found changed: once per plugin.
    pub(crate) fn changed(&mut self) -> Vec<(String, PathBuf)> {
        let mut found = Vec::new();
        for (plugin, path, was) in &self.files {
            if self.said.contains(plugin) || stamp(path) == *was {
                continue;
            }
            self.said.insert(plugin.clone());
            found.push((plugin.clone(), path.clone()));
        }
        found
    }
}

/// What the developer is told when a plugin's native file changed during a hot-reload run.
pub(crate) fn changed_message(plugin: &str, file: &Path) -> String {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.display().to_string());
    format!(
        "{name} of {plugin} changed: a patch carries the application's Rust, not a plugin's \
         native code, so the running application still has the old one. `R` starts it again \
         with the new one."
    )
}

/// The native files of each plugin with a desktop side on this computer: the `files` placed
/// beside the program (Windows, Linux), the Swift and Objective-C linked into it (macOS).
pub(crate) fn desktop_native(plugins: &[Plugin]) -> Result<Vec<(String, Vec<PathBuf>)>, String> {
    let mut out: Vec<(String, Vec<PathBuf>)> = Vec::new();
    if cfg!(target_os = "macos") {
        for plugin in plugins {
            let own = super::swift::sources(std::slice::from_ref(plugin), super::Platform::Macos)?;
            let files: Vec<PathBuf> = own.swift.into_iter().chain(own.objc).collect();
            if !files.is_empty() {
                out.push((plugin.name.clone(), files));
            }
        }
        return Ok(out);
    }
    let platform = if cfg!(windows) {
        super::Platform::Windows
    } else {
        super::Platform::Linux
    };
    for file in super::desktop::files_of(plugins, platform)? {
        let name = file.from.split(' ').next().unwrap_or_default().to_string();
        match out.iter_mut().find(|(plugin, _)| *plugin == name) {
            Some((_, files)) => files.push(file.source),
            None => out.push((name, vec![file.source])),
        }
    }
    Ok(out)
}

/// The plugins' `files`, kept in the folder the hot-reload engine builds the desktop program
/// into. The engine empties that folder at the start of each build (of the program, not of a
/// patch); [`ProgramFiles::keep`], called every tenth of a second, puts back what is missing
/// long before the build ends. A file that is there is left alone: the running program may
/// have it loaded.
pub(crate) struct ProgramFiles {
    files: Vec<File>,
    dir: PathBuf,
    /// Why each file could not be placed, the last time it was tried.
    failed: HashMap<String, String>,
}

impl ProgramFiles {
    pub(crate) fn new(files: Vec<File>, dir: PathBuf) -> Self {
        ProgramFiles {
            files,
            dir,
            failed: HashMap::new(),
        }
    }

    /// Places what is missing, once the engine has made the folder. Returns how many files it
    /// placed. A copy that fails (the engine emptying the folder at that moment) is tried again
    /// at the next call; [`ProgramFiles::missing`] says what is still not there.
    pub(crate) fn keep(&mut self) -> usize {
        if !self.dir.is_dir() {
            return 0;
        }
        let mut placed = 0;
        for file in &self.files {
            let to = self.dir.join(&file.name);
            if to.is_file() {
                continue;
            }
            match std::fs::copy(&file.source, &to) {
                Ok(_) => {
                    self.failed.remove(&file.name);
                    placed += 1;
                }
                Err(e) => {
                    self.failed.insert(file.name.clone(), e.to_string());
                }
            }
        }
        placed
    }

    /// The files not beside the program, each with why: said when the program starts without
    /// them.
    pub(crate) fn missing(&self) -> Vec<String> {
        self.files
            .iter()
            .filter(|f| !self.dir.join(&f.name).is_file())
            .map(|f| match self.failed.get(&f.name) {
                Some(why) => format!("{} ({why})", f.name),
                None => f.name.clone(),
            })
            .collect()
    }

    /// The names of the files, for the line that says they are placed.
    pub(crate) fn names(&self) -> Vec<&str> {
        self.files.iter().map(|f| f.name.as_str()).collect()
    }
}

/// The engine's `--rustc-args` for `link_args`, each as `-Clink-arg=…`: one string the engine
/// splits as a POSIX shell would, so each argument is single-quoted (a path may hold spaces).
pub(crate) fn rustc_args(link_args: &[String]) -> String {
    link_args
        .iter()
        .map(|arg| shell_quote(&format!("-Clink-arg={arg}")))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` single-quoted for a POSIX shell: a `'` inside is closed, escaped and reopened.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The plugins whose Android code is shipped compiled (`jars`, `dex`), which the engine's
/// Gradle project cannot take in: a hot-reload run on Android restarts to reload with them.
pub(crate) fn android_compiled(plugins: &[Plugin]) -> Vec<String> {
    plugins
        .iter()
        .filter(|p| !p.android.jars.is_empty() || !p.android.dex.is_empty())
        .map(|p| p.name.clone())
        .collect()
}

/// The Java and Kotlin sources of each plugin with Android code.
pub(crate) fn android_native(plugins: &[Plugin]) -> Result<Vec<(String, Vec<PathBuf>)>, String> {
    let mut out = Vec::new();
    for plugin in plugins {
        let mut files = Vec::new();
        for dir in plugin.android.java.iter().chain(&plugin.android.kotlin) {
            let dir = plugin.root.join(dir);
            if dir.is_dir() {
                files.extend(super::android::files_below(&dir, &["java", "kt"])?);
            }
        }
        if !files.is_empty() {
            out.push((plugin.name.clone(), files));
        }
    }
    Ok(out)
}

/// Writes frus's plugin runtime and every plugin's Java and Kotlin into `java`, the source
/// folder of the engine's Gradle project (`app/src/main/java`, which it compiles with its own
/// Kotlin plugin), after emptying it: a plugin taken out leaves nothing behind. Each source
/// keeps its path below the folder its plugin declares, which is where its package puts it.
/// Two plugins with a source at the same path stop the run, naming both. Returns how many
/// sources the plugins brought (the runtime's not counted): none, and the runtime is not
/// written either.
pub(crate) fn android_sources(plugins: &[Plugin], java: &Path) -> Result<usize, String> {
    let _ = std::fs::remove_dir_all(java);
    std::fs::create_dir_all(java).map_err(|e| format!("{}: {e}", java.display()))?;
    let mut written: HashMap<PathBuf, String> = HashMap::new();
    for plugin in plugins {
        for dir in plugin.android.java.iter().chain(&plugin.android.kotlin) {
            let dir = plugin.root.join(dir);
            if !dir.is_dir() {
                return Err(format!(
                    "{} declares the source folder {}, which is not there",
                    super::who(plugin),
                    dir.display()
                ));
            }
            for source in super::android::files_below(&dir, &["java", "kt"])? {
                let relative = source
                    .strip_prefix(&dir)
                    .map_err(|e| e.to_string())?
                    .to_path_buf();
                let who = super::who(plugin);
                if let Some(other) = written.get(&relative) {
                    if *other != who {
                        return Err(format!(
                            "two plugins have the Android source {}: {other} and {who}",
                            relative.display()
                        ));
                    }
                    continue;
                }
                let to = java.join(&relative);
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("{}: {e}", parent.display()))?;
                }
                std::fs::copy(&source, &to)
                    .map_err(|e| format!("could not copy {}: {e}", source.display()))?;
                written.insert(relative, who);
            }
        }
    }
    if written.is_empty() {
        return Ok(0);
    }
    let runtime = java.join("dev").join("frus").join("plugin");
    std::fs::create_dir_all(&runtime).map_err(|e| format!("{}: {e}", runtime.display()))?;
    for (name, text) in super::android::RUNTIME {
        let file = runtime.join(name);
        if written.contains_key(&Path::new("dev/frus/plugin").join(name)) {
            return Err(format!(
                "{} has a source named like frus's plugin runtime: dev/frus/plugin/{name}",
                written[&Path::new("dev/frus/plugin").join(name)]
            ));
        }
        std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(written.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::{Android, Desktop};

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let dir = std::env::temp_dir().join(format!("frus-hot-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn android_plugin(root: &Path, name: &str, android: Android) -> Plugin {
        Plugin {
            name: name.into(),
            version: "0.1.0".into(),
            root: root.to_path_buf(),
            android,
            ..Plugin::default()
        }
    }

    #[test]
    fn the_engine_is_handed_each_link_argument_quoted() {
        let args = rustc_args(&[
            "-Wl,-force_load,/Users/a b/libFrusPlugins-1.a".into(),
            "-L/xc/usr/lib/swift/macosx".into(),
            "-framework".into(),
            "IOKit".into(),
            "it's".into(),
        ]);
        assert_eq!(
            args,
            "'-Clink-arg=-Wl,-force_load,/Users/a b/libFrusPlugins-1.a' \
             '-Clink-arg=-L/xc/usr/lib/swift/macosx' '-Clink-arg=-framework' \
             '-Clink-arg=IOKit' '-Clink-arg=it'\\''s'"
        );
        assert_eq!(rustc_args(&[]), "");
    }

    #[test]
    fn files_come_back_after_the_engine_empties_the_folder() {
        let dir = Dir::new("files");
        let source = dir.0.join("plugin").join("acme.dll");
        write(&source, "library");
        let program = dir.0.join("dx").join("app");
        let mut files = ProgramFiles::new(
            vec![File {
                source: source.clone(),
                name: "acme.dll".into(),
                from: "acme 1.0.0".into(),
            }],
            program.clone(),
        );
        // The engine has not made the folder yet: nothing to do, and it is said missing.
        assert_eq!(files.keep(), 0);
        assert_eq!(files.missing(), ["acme.dll"]);
        std::fs::create_dir_all(&program).unwrap();
        assert_eq!(files.keep(), 1);
        assert_eq!(
            std::fs::read_to_string(program.join("acme.dll")).unwrap(),
            "library"
        );
        assert!(files.missing().is_empty());
        // Placed once: a file there is left alone (the program may have it loaded).
        assert_eq!(files.keep(), 0);
        // The engine empties the folder for a build: placed again.
        std::fs::remove_dir_all(&program).unwrap();
        std::fs::create_dir_all(&program).unwrap();
        assert_eq!(files.keep(), 1);
        assert!(program.join("acme.dll").is_file());
        assert_eq!(files.names(), ["acme.dll"]);
    }

    #[test]
    fn a_changed_native_file_is_said_once_per_plugin() {
        let dir = Dir::new("watch");
        let (a, b, c) = (
            dir.0.join("a.java"),
            dir.0.join("b.java"),
            dir.0.join("c.dll"),
        );
        write(&a, "class A {}");
        write(&b, "class B {}");
        write(&c, "c");
        let mut watch = NativeWatch::new(vec![
            ("one".into(), vec![a.clone(), b.clone()]),
            ("two".into(), vec![c.clone()]),
        ]);
        assert!(!watch.is_empty());
        assert!(watch.changed().is_empty());
        write(&b, "class B { int x; }");
        write(&a, "class A { int y; }");
        let changed = watch.changed();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].0, "one");
        assert!(watch.changed().is_empty(), "said once");
        std::fs::remove_file(&c).unwrap();
        assert_eq!(watch.changed(), [("two".to_string(), c.clone())]);
        let message = changed_message("two", &c);
        assert!(
            message.starts_with("c.dll of two changed") && message.contains("`R`"),
            "{message}"
        );
        assert!(NativeWatch::new(Vec::new()).is_empty());
    }

    #[test]
    fn the_gradle_project_gets_the_runtime_and_every_plugin_s_sources() {
        let dir = Dir::new("gradle");
        let one = dir.0.join("one");
        write(
            &one.join("android/java/dev/example/one/OneAndroid.java"),
            "package dev.example.one;",
        );
        write(
            &one.join("android/kotlin/dev/example/one/Extra.kt"),
            "package dev.example.one",
        );
        write(&one.join("android/java/README.txt"), "not a source");
        let two = dir.0.join("two");
        write(
            &two.join("java/dev/example/two/TwoAndroid.java"),
            "package dev.example.two;",
        );
        let plugins = [
            android_plugin(
                &one,
                "one",
                Android {
                    java: vec!["android/java".into()],
                    kotlin: vec!["android/kotlin".into()],
                    handler: Some("dev.example.one.OneAndroid".into()),
                    ..Android::default()
                },
            ),
            android_plugin(
                &two,
                "two",
                Android {
                    java: vec!["java".into()],
                    ..Android::default()
                },
            ),
            // No code: nothing from it.
            android_plugin(
                &dir.0,
                "manifest-only",
                Android {
                    permissions: vec!["android.permission.VIBRATE".into()],
                    ..Android::default()
                },
            ),
        ];
        let java = dir.0.join("dx/app/app/src/main/java");
        // Left by an earlier run, of a plugin since taken out.
        write(&java.join("dev/example/gone/Gone.java"), "package gone;");
        assert_eq!(android_sources(&plugins, &java).unwrap(), 3);
        assert!(java.join("dev/example/one/OneAndroid.java").is_file());
        assert!(java.join("dev/example/one/Extra.kt").is_file());
        assert!(java.join("dev/example/two/TwoAndroid.java").is_file());
        assert!(!java.join("README.txt").exists());
        assert!(!java.join("dev/example/gone").exists(), "emptied first");
        for (name, text) in crate::plugins::android::RUNTIME {
            assert_eq!(
                std::fs::read_to_string(java.join("dev/frus/plugin").join(name)).unwrap(),
                *text
            );
        }
        let native = android_native(&plugins).unwrap();
        assert_eq!(native.len(), 2);
        assert_eq!(native[0].0, "one");
        assert_eq!(native[0].1.len(), 2);
        assert!(android_compiled(&plugins).is_empty());

        // No plugin with sources: an empty folder, no runtime.
        assert_eq!(android_sources(&plugins[2..], &java).unwrap(), 0);
        assert_eq!(std::fs::read_dir(&java).unwrap().count(), 0);

        // The same source in two plugins.
        write(
            &two.join("java/dev/example/one/OneAndroid.java"),
            "package dev.example.one;",
        );
        let clash = android_sources(&plugins, &java).unwrap_err();
        assert!(
            clash.contains("dev") && clash.contains("one 0.1.0") && clash.contains("two 0.1.0"),
            "{clash}"
        );
        // A folder that is not there.
        let missing = android_sources(
            &[android_plugin(
                &dir.0,
                "lost",
                Android {
                    java: vec!["nowhere".into()],
                    ..Android::default()
                },
            )],
            &java,
        )
        .unwrap_err();
        assert!(missing.contains("not there"), "{missing}");
    }

    #[test]
    fn compiled_android_code_is_named() {
        let dir = Dir::new("compiled");
        let plugins = [
            android_plugin(
                &dir.0,
                "with-jar",
                Android {
                    jars: vec!["libs/helper.aar".into()],
                    ..Android::default()
                },
            ),
            android_plugin(
                &dir.0,
                "with-dex",
                Android {
                    dex: vec!["extra.dex".into()],
                    ..Android::default()
                },
            ),
            android_plugin(
                &dir.0,
                "sources",
                Android {
                    java: vec!["java".into()],
                    ..Android::default()
                },
            ),
        ];
        assert_eq!(android_compiled(&plugins), ["with-jar", "with-dex"]);
    }

    #[test]
    fn the_desktop_s_native_files_are_given_by_plugin() {
        let dir = Dir::new("desktop");
        write(&dir.0.join("a/acme.dll"), "a");
        write(&dir.0.join("a/acme.dat"), "d");
        write(&dir.0.join("a/libacme.so"), "s");
        let desktop = Desktop {
            files: vec!["acme.dll".into(), "acme.dat".into()],
            handler: None,
        };
        let plugin = Plugin {
            name: "acme".into(),
            version: "1.0.0".into(),
            root: dir.0.join("a"),
            windows: desktop,
            linux: Desktop {
                files: vec!["libacme.so".into()],
                handler: None,
            },
            ..Plugin::default()
        };
        let native = desktop_native(&[plugin]).unwrap();
        if cfg!(windows) {
            assert_eq!(
                native,
                [(
                    "acme".to_string(),
                    vec![dir.0.join("a/acme.dll"), dir.0.join("a/acme.dat")]
                )]
            );
        } else if cfg!(target_os = "linux") {
            assert_eq!(
                native,
                [("acme".to_string(), vec![dir.0.join("a/libacme.so")])]
            );
        } else {
            assert!(native.is_empty());
        }
    }
}

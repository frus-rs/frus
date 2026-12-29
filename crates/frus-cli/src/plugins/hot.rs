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
//!   its own activity; the manifest frus writes for it carries the plugins' entries. The code a
//!   plugin ships compiled (`jars`, `dex`, milestone 880) goes in through a Gradle plugin frus
//!   writes into the project's `buildSrc` ([`android_compiled`]): the jars are compiled against
//!   and packaged as the project's own libraries, the dex files packaged beside its code.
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
/// The declared folders are listed again at each check ([`NativeWatch::changed`]), so a source
/// added or removed counts as a change too.
pub(crate) struct NativeWatch {
    /// Each file seen when the watch began, with its plugin and what it was.
    files: HashMap<PathBuf, (String, Option<Stamp>)>,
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
                    (path, (plugin.clone(), now))
                })
            })
            .collect();
        NativeWatch {
            files,
            said: HashSet::new(),
        }
    }

    /// The plugins whose native files changed since the watch began, each with the first file
    /// found changed, added or removed, `now` being the files listed again: once per plugin.
    pub(crate) fn changed(&mut self, now: Vec<(String, Vec<PathBuf>)>) -> Vec<(String, PathBuf)> {
        let mut found = Vec::new();
        let mut listed: HashSet<PathBuf> = HashSet::new();
        for (plugin, paths) in now {
            for path in paths {
                listed.insert(path.clone());
                if self.said.contains(&plugin) {
                    continue;
                }
                let differs = match self.files.get(&path) {
                    None => true,
                    Some((_, was)) => stamp(&path) != *was,
                };
                if differs {
                    self.said.insert(plugin.clone());
                    found.push((plugin.clone(), path));
                }
            }
        }
        let mut gone: Vec<(&PathBuf, &String)> = self
            .files
            .iter()
            .filter(|(path, _)| !listed.contains(*path))
            .map(|(path, (plugin, _))| (path, plugin))
            .collect();
        gone.sort();
        for (path, plugin) in gone {
            if self.said.insert(plugin.clone()) {
                found.push((plugin.clone(), path.clone()));
            }
        }
        found
    }
}

impl NativeWatch {
    /// Counts `plugin` as said: what changed in it was told another way (its stubs written
    /// again from its declaration, milestone 882).
    pub(crate) fn said(&mut self, plugin: &str) {
        self.said.insert(plugin.to_string());
    }
}

/// The Rust sources of the plugins whose sources are the developer's, watched while a
/// hot-reload run lasts (milestone 882): when one changes, the plugin's declaration is read
/// again and the stubs it gives written where they differ, so the native sides follow it
/// without `frus plugins stubs`. A declaration that does not read (an edit under way) is left
/// to the compiler, and read again at the next change.
pub(crate) struct DeclarationWatch {
    plugins: Vec<(Plugin, HashMap<PathBuf, Option<Stamp>>)>,
}

/// Stubs written again during a run, from a plugin's declaration.
pub(crate) struct Rewritten {
    pub plugin: String,
    pub declaration: String,
    /// Each stub's path and side (`Android`, `iOS and macOS`, `the web`).
    pub stubs: Vec<(String, &'static str)>,
    /// The methods and events its web script does not mention now (milestone 886): a script is
    /// not compiled, so this is how a run tells the declaration moved ahead of it.
    pub missing_in_script: Vec<String>,
}

impl Rewritten {
    /// What the developer is told; `running` is the side the application runs on, whose native
    /// code no patch carries: when its stub was written, `R` takes it in.
    pub(crate) fn message(&self, running: &str) -> String {
        let files: Vec<String> = self
            .stubs
            .iter()
            .map(|(path, side)| format!("{} ({side})", file_name(Path::new(path))))
            .collect();
        let head = format!(
            "The declaration `{}` of {} changed: frus wrote {} again.",
            self.declaration,
            self.plugin,
            files.join(", ")
        );
        if self.stubs.iter().any(|(_, side)| *side == running) {
            format!(
                "{head} A patch carries the application's Rust, not a plugin's native code, so \
                 the running application still has the old one. `R` starts it again with the \
                 new one."
            )
        } else {
            head
        }
    }
}

fn rust_sources(root: &Path) -> HashMap<PathBuf, Option<Stamp>> {
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    files.into_iter().map(|f| (f.clone(), stamp(&f))).collect()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

impl DeclarationWatch {
    /// Watches the plugins of `plugins` whose sources are the developer's.
    pub(crate) fn new(plugins: &[Plugin]) -> Self {
        DeclarationWatch {
            plugins: plugins
                .iter()
                .filter(|p| p.local)
                .map(|p| (p.clone(), rust_sources(&p.root)))
                .collect(),
        }
    }

    /// The stubs written again since the last call, for each plugin whose sources changed and
    /// whose declaration now gives other stubs.
    pub(crate) fn check(&mut self) -> Vec<Rewritten> {
        let mut out = Vec::new();
        for (plugin, seen) in &mut self.plugins {
            let now = rust_sources(&plugin.root);
            if now == *seen {
                continue;
            }
            *seen = now;
            let Ok(Some(model)) = super::declare::read(&plugin.root) else {
                continue;
            };
            let Ok(stubs) = super::declare::stubs(plugin, &model) else {
                continue;
            };
            let Ok(written) = super::declare::write_stale(plugin, &stubs) else {
                continue;
            };
            if !written.is_empty() {
                let missing_in_script = if plugin.web.handler.is_some() {
                    super::declare::missing_in_scripts(plugin, &model)
                } else {
                    Vec::new()
                };
                out.push(Rewritten {
                    plugin: plugin.name.clone(),
                    declaration: model.name(),
                    stubs: written.iter().map(|s| (s.path.clone(), s.side)).collect(),
                    missing_in_script,
                });
            }
        }
        out
    }
}

/// The plugins' own web scripts, as a hot-reload web run serves them (milestone 886): copied
/// into the folder the page loads them from when the run starts, and copied again as soon as
/// one changes, so that the page, reloaded with `R`, runs the new one. A patch carries the
/// application's Rust; a script is the plugin's JavaScript, which only a reload of the page
/// runs again.
pub(crate) struct WebScripts {
    page: super::web::Page,
    root: PathBuf,
    seen: HashMap<PathBuf, Option<Stamp>>,
}

impl WebScripts {
    /// Places `page`'s files under `root`.
    pub(crate) fn place(page: super::web::Page, root: PathBuf) -> Result<Self, String> {
        let _ = std::fs::remove_dir_all(&root);
        super::web::place(&page, &root)?;
        let seen = page
            .files
            .iter()
            .map(|(f, _)| (f.clone(), stamp(f)))
            .collect();
        Ok(WebScripts { page, root, seen })
    }

    /// The scripts changed since the last call, copied again: each one's name and its
    /// plugin's (from the path the page asks for, `frus-plugins/<plugin>/…`).
    pub(crate) fn refresh(&mut self) -> Vec<(String, String)> {
        let mut changed = Vec::new();
        for (file, url) in &self.page.files {
            let now = stamp(file);
            if self.seen.get(file) == Some(&now) {
                continue;
            }
            let to = self.root.join(url);
            // A file being saved may be missing for a moment: tried again at the next call.
            if now.is_none() || std::fs::copy(file, &to).is_err() {
                continue;
            }
            self.seen.insert(file.clone(), now);
            let plugin = url.split('/').nth(1).unwrap_or_default().to_string();
            changed.push((file_name(file), plugin));
        }
        changed
    }
}

/// What the developer is told when a plugin's web script changed during a hot-reload web run.
pub(crate) fn web_script_message(script: &str, plugin: &str) -> String {
    format!(
        "{script} of {plugin} changed: the page is served the new one. A patch carries the \
         application's Rust, not a plugin's script: `R` reloads the page with it."
    )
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

/// The `files` `plugins` ship for this desktop, placed beside the program (Windows, Linux;
/// macOS has none).
pub(crate) fn desktop_files(plugins: &[Plugin]) -> Result<Vec<File>, String> {
    if cfg!(target_os = "macos") {
        return Ok(Vec::new());
    }
    let platform = if cfg!(windows) {
        super::Platform::Windows
    } else {
        super::Platform::Linux
    };
    super::desktop::files_of(plugins, platform)
}

/// The plugins' `files`, kept in the folder the hot-reload engine builds the desktop program
/// into. The engine empties that folder once, when it starts (its first build; a patch does not
/// empty it); [`ProgramFiles::keep`], called every tenth of a second, puts back what is missing
/// long before that build ends. A file is the plugin's when its size and time are the source's
/// (a copy is given the source's time); one that is not (a copy cut short, an old library that
/// outlived the last run because Windows had not let go of it yet) is replaced, and when it
/// cannot be, [`ProgramFiles::not_placed`] says so as the program starts.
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

    /// Places what is missing or not the plugin's, once the engine has made the folder. Returns
    /// how many files it placed. A copy that fails (the engine emptying the folder at that
    /// moment, the running program holding the old file) is tried again at the next call.
    pub(crate) fn keep(&mut self) -> usize {
        if !self.dir.is_dir() {
            return 0;
        }
        let mut placed = 0;
        for file in &self.files {
            let to = self.dir.join(&file.name);
            let wanted = stamp(&file.source);
            if wanted.is_some() && stamp(&to) == wanted {
                self.failed.remove(&file.name);
                continue;
            }
            match copy_with_time(&file.source, &to) {
                Ok(()) => {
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

    /// The files that are not beside the program as the plugins ship them, missing or old,
    /// each with why: said when the program starts without them.
    pub(crate) fn not_placed(&self) -> Vec<String> {
        self.files
            .iter()
            .filter_map(|f| {
                let to = self.dir.join(&f.name);
                let state = if !to.is_file() {
                    "missing"
                } else if stamp(&to) != stamp(&f.source) {
                    "an older copy"
                } else {
                    return None;
                };
                Some(match self.failed.get(&f.name) {
                    Some(why) => format!("{} ({state}: {why})", f.name),
                    None => format!("{} ({state})", f.name),
                })
            })
            .collect()
    }

    /// The names of the files, for the line that says they are placed.
    pub(crate) fn names(&self) -> Vec<&str> {
        self.files.iter().map(|f| f.name.as_str()).collect()
    }
}

/// Copies `from` to `to` and gives the copy the time of `from`, so that a later look can tell
/// the copy from another file by its size and time.
fn copy_with_time(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::copy(from, to)?;
    if let Ok(time) = std::fs::metadata(from).and_then(|m| m.modified()) {
        std::fs::OpenOptions::new()
            .write(true)
            .open(to)?
            .set_modified(time)?;
    }
    Ok(())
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

/// The id of the Gradle plugin frus writes into the engine's project for the plugins' compiled
/// code, which the engine applies to its application module (`gradle_plugins` in the
/// `Dioxus.toml` frus writes for it).
pub(crate) const GRADLE_PLUGIN: &str = "frus-plugins";

/// The folder, at the root of the engine's Gradle project, that holds the plugins' compiled
/// code as the Gradle plugin reads it: `jars.txt` (a library per line), `dex/`, `keep.pro`.
const COMPILED_DIR: &str = "frus-plugins";

/// The first line of every file frus writes into the engine's `buildSrc`: a folder without it
/// is not frus's, and is never taken away.
const BUILD_SRC_MARK: &str = "// Written by `frus run` (milestone 880)";

/// Whether any of `plugins` ships compiled Android code (`jars`, `dex`), or names some by its
/// Maven coordinates.
pub(crate) fn has_compiled(plugins: &[Plugin]) -> bool {
    plugins.iter().any(|p| {
        !p.android.jars.is_empty() || !p.android.dex.is_empty() || !p.android.maven.is_empty()
    })
}

/// The Gradle plugin, a precompiled Groovy script: Groovy's own plugin compiles it, with nothing
/// to download. It reads the folder frus fills ([`COMPILED_DIR`]) each time the project is
/// configured, so a run that changes the libraries changes no build script, and `buildSrc` is
/// compiled once. The packaging task's dex folders are the Android Gradle plugin's, reached by
/// its class name since `buildSrc` does not see that plugin's classes: its packager numbers
/// every dex file it is given (`classes.dex`, `classes2.dex`, ...), the plugins' among them.
const GRADLE_SCRIPT: &str = r#"// Written by `frus run` (milestone 880): the code the plugins ship compiled, in the
// hot-reload engine's Android build. `frus run` writes it again at each start; do not edit it.
def compiled = rootProject.file('frus-plugins')
pluginManager.withPlugin('com.android.application') {
    def libraries = new File(compiled, 'jars.txt')
    if (libraries.isFile()) {
        libraries.readLines('UTF-8').collect { it.trim() }.findAll { it }.each { path ->
            dependencies.add('implementation', files(path))
        }
    }
    // Libraries named by their Maven coordinates (milestone 1031): Gradle fetches them.
    def repositoriesFile = new File(compiled, 'repositories.txt')
    if (repositoriesFile.isFile()) {
        repositoriesFile.readLines('UTF-8').findAll { it }.each { address ->
            repositories.maven { url address }
        }
    }
    def named = new File(compiled, 'maven.txt')
    if (named.isFile()) {
        named.readLines('UTF-8').findAll { it }.each { dependencies.add('implementation', it) }
    }
    def keep = new File(compiled, 'keep.pro')
    if (keep.isFile()) {
        android.buildTypes.all { it.proguardFile(keep) }
    }
    def dex = new File(compiled, 'dex')
    def agp = plugins.findPlugin('com.android.application').getClass().classLoader
    def packaging = agp.loadClass('com.android.build.gradle.tasks.PackageAndroidArtifact')
    tasks.withType(packaging).configureEach { task -> task.dexFolders.from(dex) }
}
"#;

/// The build script of the engine's `buildSrc`: Groovy's plugin for precompiled scripts, which
/// Gradle carries.
const BUILD_SRC_SCRIPT: &str = "// Written by `frus run` (milestone 880): builds the Gradle \
plugin that takes the plugins' compiled code\n// into the hot-reload engine's Android build.\n\
plugins {\n    id 'groovy-gradle-plugin'\n}\n";

/// Lays out the code `plugins` ship compiled for the engine's Gradle project at `root` (the
/// folder of its `settings.gradle`), before the engine builds it: the Gradle plugin in
/// `buildSrc`, each library's code in `jars.txt` (an `.aar` is unpacked, its `classes.jar`
/// taken, as `frus build apk` takes it), each dex file copied into `dex/`, and the keep rules a
/// release build that shrinks the code needs for the libraries' classes (`keep.pro`). Returns
/// the files taken in, by name. With no compiled code, what an earlier run laid out is taken
/// away, so `buildSrc` costs nothing; a `buildSrc` frus did not write is left alone.
pub(crate) fn android_compiled(plugins: &[Plugin], root: &Path) -> Result<Vec<String>, String> {
    let dir = root.join(COMPILED_DIR);
    let build_src = root.join("buildSrc");
    let _ = std::fs::remove_dir_all(&dir);
    if !has_compiled(plugins) {
        let ours = std::fs::read_to_string(build_src.join("build.gradle"))
            .is_ok_and(|text| text.starts_with(BUILD_SRC_MARK));
        if ours {
            let _ = std::fs::remove_dir_all(&build_src);
        }
        return Ok(Vec::new());
    }
    let dex_dir = dir.join("dex");
    std::fs::create_dir_all(&dex_dir).map_err(|e| format!("{}: {e}", dex_dir.display()))?;
    let mut taken = Vec::new();
    let mut libraries = String::new();
    let mut rules: Vec<String> = Vec::new();
    for (index, plugin) in plugins.iter().enumerate() {
        for jar in &plugin.android.jars {
            let file = plugin.root.join(jar);
            if !file.is_file() {
                return Err(format!(
                    "{} declares {}, which is not there",
                    super::who(plugin),
                    file.display()
                ));
            }
            // An `.aar` goes to Gradle whole (milestone 884): the Android Gradle plugin merges its
            // resources, manifest, assets and native libraries, and makes its `R` class. The
            // keep rules come from its code.
            let mut classes = Vec::new();
            for code in super::android::code_jars(&file)? {
                classes.extend(crate::android_pack::zip::names(&code)?);
            }
            for class in classes {
                let Some(name) = class.strip_suffix(".class") else {
                    continue;
                };
                if name.starts_with("META-INF") || name.ends_with("module-info") {
                    continue;
                }
                let rule = match name.rsplit_once('/') {
                    Some((package, _)) => {
                        format!("-keep class {}.* {{ *; }}", package.replace('/', "."))
                    }
                    None => "-keep class * { *; }".to_string(),
                };
                if !rules.contains(&rule) {
                    rules.push(rule);
                }
            }
            libraries.push_str(&file.display().to_string());
            libraries.push('\n');
            taken.push(file_name(&file));
        }
        for (n, dex) in plugin.android.dex.iter().enumerate() {
            let file = plugin.root.join(dex);
            if !file.is_file() {
                return Err(format!(
                    "{} declares {}, which is not there",
                    super::who(plugin),
                    file.display()
                ));
            }
            // A name of its own: two plugins may each ship a `classes.dex`.
            let to = dex_dir.join(format!("{index}-{n}-{}.dex", plugin.name));
            std::fs::copy(&file, &to)
                .map_err(|e| format!("could not copy {}: {e}", file.display()))?;
            taken.push(file_name(&file));
        }
    }
    let write = |path: &Path, text: &str| -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        write_if_changed(path, text)
    };
    write(&dir.join("jars.txt"), &libraries)?;
    let (named, repositories) = crate::maven::declared(plugins)?;
    if !named.is_empty() {
        let lines = |all: Vec<String>| all.join("\n") + "\n";
        taken.extend(named.iter().map(ToString::to_string));
        write(
            &dir.join("maven.txt"),
            &lines(named.iter().map(ToString::to_string).collect()),
        )?;
        write(&dir.join("repositories.txt"), &lines(repositories))?;
    }
    let mut keep = String::from("# Written by `frus run` (milestone 880): the classes of the plugins' libraries, reached\n# through JNI and the manifest, which a shrinking release build must keep.\n");
    for rule in rules {
        keep.push_str(&rule);
        keep.push('\n');
    }
    write(&dir.join("keep.pro"), &keep)?;
    // Written only when they differ: Gradle compiles `buildSrc` again when they change.
    write(&build_src.join("build.gradle"), BUILD_SRC_SCRIPT)?;
    write(
        &build_src
            .join("src")
            .join("main")
            .join("groovy")
            .join(format!("{GRADLE_PLUGIN}.gradle")),
        GRADLE_SCRIPT,
    )?;
    Ok(taken)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Writes `text` to `path` unless it holds it already, so its time changes only with it.
fn write_if_changed(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The Android code of each plugin: its Java and Kotlin sources, and the libraries and dex
/// files it ships compiled.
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
        for file in plugin.android.jars.iter().chain(&plugin.android.dex) {
            files.push(plugin.root.join(file));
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
/// sources the plugins brought (the runtime's not counted). The runtime is written when a
/// plugin has Android code, compiled code too (a handler in a library extends it): with none,
/// the folder is left empty.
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
    if written.is_empty() && !has_compiled(plugins) {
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

/// The keep rules for the engine's Gradle project (written beside its build script, which
/// hands every `.pro` there to R8 when it shrinks a release package): frus's plugin runtime,
/// each plugin's handler, and every class in the packages of the plugins' sources. They are
/// reached through JNI and the manifest's meta-data, which R8 does not follow: renamed or
/// dropped, every call would answer `unavailable`. `frus build apk` keeps the same.
pub(crate) fn android_keep_rules(plugins: &[Plugin]) -> Result<String, String> {
    let mut rules = vec!["-keep class dev.frus.plugin.** { *; }".to_string()];
    for plugin in plugins {
        if let Some(handler) = &plugin.android.handler {
            rules.push(format!("-keep class {handler} {{ *; }}"));
        }
        for dir in plugin.android.java.iter().chain(&plugin.android.kotlin) {
            let dir = plugin.root.join(dir);
            if !dir.is_dir() {
                continue;
            }
            for source in super::android::files_below(&dir, &["java", "kt"])? {
                let Ok(relative) = source.strip_prefix(&dir) else {
                    continue;
                };
                let package = relative
                    .parent()
                    .map(|p| {
                        p.components()
                            .map(|c| c.as_os_str().to_string_lossy().into_owned())
                            .collect::<Vec<_>>()
                            .join(".")
                    })
                    .unwrap_or_default();
                let rule = if package.is_empty() {
                    "-keep class * { *; }".to_string()
                } else {
                    format!("-keep class {package}.* {{ *; }}")
                };
                if !rules.contains(&rule) {
                    rules.push(rule);
                }
            }
        }
    }
    let mut text = String::from(
        "# Written by `frus run` (milestone 867): what the plugins' code needs kept when the\n\
         # hot-reload engine shrinks a release package.\n",
    );
    for rule in rules {
        text.push_str(&rule);
        text.push('\n');
    }
    Ok(text)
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
        assert_eq!(files.not_placed(), ["acme.dll (missing)"]);
        std::fs::create_dir_all(&program).unwrap();
        assert_eq!(files.keep(), 1);
        assert_eq!(
            std::fs::read_to_string(program.join("acme.dll")).unwrap(),
            "library"
        );
        assert!(files.not_placed().is_empty());
        // The plugin's copy is left alone (the program may have it loaded).
        assert_eq!(files.keep(), 0);
        // The engine empties the folder: placed again.
        std::fs::remove_dir_all(&program).unwrap();
        std::fs::create_dir_all(&program).unwrap();
        assert_eq!(files.keep(), 1);
        assert!(program.join("acme.dll").is_file());
        assert_eq!(files.names(), ["acme.dll"]);
        // A copy cut short, or an old one that outlived the last run: replaced.
        write(&program.join("acme.dll"), "lib");
        assert_eq!(files.keep(), 1);
        assert_eq!(
            std::fs::read_to_string(program.join("acme.dll")).unwrap(),
            "library"
        );
        // The plugin's file changed: the copy is replaced too.
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(&source, "library, new");
        assert_eq!(files.keep(), 1);
        assert_eq!(files.keep(), 0);
        assert_eq!(
            std::fs::read_to_string(program.join("acme.dll")).unwrap(),
            "library, new"
        );
    }

    /// An old copy that cannot be replaced (the running program holds it) is said as the
    /// program starts.
    #[test]
    fn an_old_copy_that_cannot_be_replaced_is_said() {
        let dir = Dir::new("held");
        let source = dir.0.join("acme.dat");
        write(&source, "new data");
        let program = dir.0.join("app");
        // A directory where the file should be: no copy can replace it.
        std::fs::create_dir_all(program.join("acme.dat")).unwrap();
        let mut files = ProgramFiles::new(
            vec![File {
                source,
                name: "acme.dat".into(),
                from: "acme 1.0.0".into(),
            }],
            program,
        );
        assert_eq!(files.keep(), 0);
        let said = files.not_placed();
        assert_eq!(said.len(), 1);
        assert!(said[0].starts_with("acme.dat (missing: "), "{said:?}");
    }

    #[test]
    fn a_changed_added_or_removed_native_file_is_said_once_per_plugin() {
        let dir = Dir::new("watch");
        let (a, b, c) = (
            dir.0.join("a.java"),
            dir.0.join("b.java"),
            dir.0.join("c.dll"),
        );
        write(&a, "class A {}");
        write(&b, "class B {}");
        write(&c, "c");
        let listing = |paths: &[&PathBuf]| -> Vec<(String, Vec<PathBuf>)> {
            let one: Vec<PathBuf> = paths
                .iter()
                .filter(|p| p.extension().is_some_and(|e| e == "java"))
                .map(|p| (*p).clone())
                .collect();
            let two: Vec<PathBuf> = paths
                .iter()
                .filter(|p| p.extension().is_some_and(|e| e == "dll"))
                .map(|p| (*p).clone())
                .collect();
            vec![("one".into(), one), ("two".into(), two)]
        };
        let mut watch = NativeWatch::new(listing(&[&a, &b, &c]));
        assert!(watch.changed(listing(&[&a, &b, &c])).is_empty());
        write(&b, "class B { int x; }");
        write(&a, "class A { int y; }");
        let changed = watch.changed(listing(&[&a, &b, &c]));
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].0, "one");
        assert!(
            watch.changed(listing(&[&a, &b, &c])).is_empty(),
            "said once"
        );
        std::fs::remove_file(&c).unwrap();
        assert_eq!(
            watch.changed(listing(&[&a, &b])),
            [("two".to_string(), c.clone())]
        );
        let message = changed_message("two", &c);
        assert!(
            message.starts_with("c.dll of two changed") && message.contains("`R`"),
            "{message}"
        );
        // A source added after the watch began.
        let mut watch = NativeWatch::new(listing(&[&a, &b]));
        let d = dir.0.join("d.java");
        write(&d, "class D {}");
        assert_eq!(
            watch.changed(listing(&[&a, &b, &d])),
            [("one".to_string(), d.clone())]
        );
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
        assert!(!has_compiled(&plugins));
        // What a shrinking release build must keep: the runtime, the handler, every class of
        // the sources' packages.
        let rules = android_keep_rules(&plugins).unwrap();
        for rule in [
            "-keep class dev.frus.plugin.** { *; }\n",
            "-keep class dev.example.one.OneAndroid { *; }\n",
            "-keep class dev.example.one.* { *; }\n",
            "-keep class dev.example.two.* { *; }\n",
        ] {
            assert!(rules.contains(rule), "{rule}: {rules}");
        }
        assert_eq!(rules.matches("dev.example.one.*").count(), 1, "{rules}");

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

    /// Milestone 880: the libraries and dex files reach the engine's Gradle project through the
    /// Gradle plugin frus writes into its `buildSrc`, and a run without them leaves nothing.
    #[test]
    fn compiled_android_code_is_laid_out_for_the_gradle_project() {
        let dir = Dir::new("compiled");
        let one = dir.0.join("one");
        let jar = one.join("libs/helper.jar");
        std::fs::create_dir_all(jar.parent().unwrap()).unwrap();
        crate::android_pack::zip::write_stored(
            &jar,
            &[
                (
                    "META-INF/MANIFEST.MF".into(),
                    b"Manifest-Version: 1.0\n".to_vec(),
                ),
                ("dev/example/helper/Helper.class".into(), vec![0xca, 0xfe]),
                (
                    "dev/example/helper/inner/Deep.class".into(),
                    vec![0xca, 0xfe],
                ),
                ("dev/example/helper/Other.class".into(), vec![0xca, 0xfe]),
            ],
        )
        .unwrap();
        write(&one.join("extra/classes.dex"), "dex\n035");
        let two = dir.0.join("two");
        write(&two.join("classes.dex"), "dex\n035 two");
        let plugins = [
            android_plugin(
                &one,
                "one",
                Android {
                    jars: vec!["libs/helper.jar".into()],
                    dex: vec!["extra/classes.dex".into()],
                    handler: Some("dev.example.helper.Helper".into()),
                    ..Android::default()
                },
            ),
            android_plugin(
                &two,
                "two",
                Android {
                    dex: vec!["classes.dex".into()],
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
        assert!(has_compiled(&plugins));
        let root = dir.0.join("dx/app/debug/android/app");
        let taken = android_compiled(&plugins, &root).unwrap();
        assert_eq!(taken, ["helper.jar", "classes.dex", "classes.dex"]);
        // The libraries, one per line, as the Gradle plugin reads them.
        let jars = std::fs::read_to_string(root.join("frus-plugins/jars.txt")).unwrap();
        assert_eq!(jars, format!("{}\n", jar.display()));
        // Each dex file under a name of its own.
        let mut dex: Vec<String> = std::fs::read_dir(root.join("frus-plugins/dex"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        dex.sort();
        assert_eq!(dex, ["0-0-one.dex", "1-0-two.dex"]);
        // A shrinking release build keeps every package of the libraries.
        let keep = std::fs::read_to_string(root.join("frus-plugins/keep.pro")).unwrap();
        assert!(
            keep.contains("-keep class dev.example.helper.* { *; }\n"),
            "{keep}"
        );
        assert!(
            keep.contains("-keep class dev.example.helper.inner.* { *; }\n"),
            "{keep}"
        );
        assert_eq!(keep.matches("dev.example.helper.*").count(), 1, "{keep}");
        assert!(!keep.contains("META-INF"), "{keep}");
        // The Gradle plugin, and the build that compiles it with nothing to download.
        let script = root.join("buildSrc/src/main/groovy/frus-plugins.gradle");
        let text = std::fs::read_to_string(&script).unwrap();
        assert!(
            text.contains("dexFolders.from(dex)") && text.contains("jars.txt"),
            "{text}"
        );
        let build = std::fs::read_to_string(root.join("buildSrc/build.gradle")).unwrap();
        assert!(build.starts_with(BUILD_SRC_MARK) && build.contains("'groovy-gradle-plugin'"));
        // The runtime goes into the Java folder for a plugin with only compiled code: its
        // handler extends it.
        let java = root.join("app/src/main/java");
        assert_eq!(android_sources(&plugins[..2], &java).unwrap(), 0);
        assert!(java.join("dev/frus/plugin/FrusPlugin.java").is_file());
        // The watch sees the libraries and dex files too.
        let native = android_native(&plugins).unwrap();
        assert_eq!(
            native[0],
            (
                "one".to_string(),
                vec![jar.clone(), one.join("extra/classes.dex")]
            )
        );

        // A file declared and missing stops the run, naming it.
        let lost = android_plugin(
            &one,
            "lost",
            Android {
                dex: vec!["nowhere.dex".into()],
                ..Android::default()
            },
        );
        let error = android_compiled(&[lost], &root).unwrap_err();
        assert!(
            error.contains("nowhere.dex") && error.contains("not there"),
            "{error}"
        );

        // Libraries named by their coordinates (milestone 1031): Gradle is told them.
        let named = android_plugin(
            &one,
            "named",
            Android {
                maven: vec!["com.acme:sdk:1.2.0".into(), "com.acme:more:3".into()],
                repositories: vec!["https://maven.acme.com".into()],
                ..Android::default()
            },
        );
        assert!(has_compiled(std::slice::from_ref(&named)));
        let taken = android_compiled(&[named], &root).unwrap();
        assert_eq!(taken, ["com.acme:sdk:1.2.0", "com.acme:more:3"]);
        let read = |name: &str| std::fs::read_to_string(root.join("frus-plugins").join(name));
        assert_eq!(
            read("maven.txt").unwrap(),
            "com.acme:sdk:1.2.0\ncom.acme:more:3\n"
        );
        assert_eq!(
            read("repositories.txt").unwrap(),
            "https://maven.acme.com\n"
        );
        // Gone with the plugin that named them.
        android_compiled(&plugins, &root).unwrap();
        assert!(read("maven.txt").is_err() && read("repositories.txt").is_err());

        // Without compiled code, nothing is left behind.
        assert!(android_compiled(&plugins[2..], &root).unwrap().is_empty());
        assert!(!root.join("frus-plugins").exists());
        assert!(!root.join("buildSrc").exists());
        // A `buildSrc` frus did not write stays.
        write(&root.join("buildSrc/build.gradle"), "// the developer's");
        android_compiled(&plugins[2..], &root).unwrap();
        assert!(root.join("buildSrc/build.gradle").is_file());
    }

    /// Milestone 882: a declaration changed during a run has its stubs written again at once,
    /// and the developer is told whether `R` is needed for the side that runs.
    #[test]
    fn a_changed_declaration_writes_its_stubs_again() {
        let dir = Dir::new("declaration");
        let lib = dir.0.join("src/lib.rs");
        let declaration = |extra: &str| {
            format!(
                "#[frus::plugin]\npub trait PingApi {{\n    async fn ping() -> String;\n{extra}}}\n"
            )
        };
        write(&lib, &declaration(""));
        write(&dir.0.join("android/java/.keep"), "");
        let plugin = Plugin {
            name: "ping".into(),
            version: "0.1.0".into(),
            root: dir.0.clone(),
            local: true,
            android: Android {
                java: vec!["android/java".into()],
                handler: Some("dev.example.ping.PingAndroid".into()),
                ..Android::default()
            },
            ..Plugin::default()
        };
        let stub = dir.0.join("android/java/dev/example/ping/PingApi.java");
        // A downloaded plugin is not watched: its sources are not the developer's.
        let downloaded = Plugin {
            local: false,
            name: "other".into(),
            ..plugin.clone()
        };
        let mut watch = DeclarationWatch::new(&[plugin.clone(), downloaded]);
        assert_eq!(watch.plugins.len(), 1);
        assert!(watch.check().is_empty(), "nothing changed");
        assert!(!stub.exists());
        // The declaration gains a call: the Java stub is written.
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(&lib, &declaration("    async fn pong(times: u32);\n"));
        let rewritten = watch.check();
        assert_eq!(rewritten.len(), 1);
        assert_eq!(rewritten[0].declaration, "PingApi");
        assert_eq!(
            rewritten[0].stubs,
            [(
                "android/java/dev/example/ping/PingApi.java".to_string(),
                "Android"
            )]
        );
        let text = std::fs::read_to_string(&stub).unwrap();
        assert!(
            text.contains("public abstract void pong(long times"),
            "{text}"
        );
        let on_android = rewritten[0].message("Android");
        assert!(
            on_android.starts_with(
                "The declaration `PingApi` of ping changed: frus wrote PingApi.java (Android) again."
            ) && on_android.contains("`R` starts it again"),
            "{on_android}"
        );
        // On a desktop whose plugin sides are Rust, a patch carries the change: no `R`.
        assert!(!rewritten[0].message("none").contains("`R`"));
        // Saved again unchanged, or with an edit that does not touch the declaration: nothing.
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(
            &lib,
            &format!(
                "{}// a comment\n",
                declaration("    async fn pong(times: u32);\n")
            ),
        );
        assert!(watch.check().is_empty());
        // An edit under way that does not parse: left to the compiler.
        write(&lib, "#[frus::plugin] pub trait PingApi { async fn");
        assert!(watch.check().is_empty());
        // A new file in `src/` counts as a change too.
        write(&lib, &declaration(""));
        write(&dir.0.join("src/more.rs"), "pub fn more() {}");
        let rewritten = watch.check();
        assert_eq!(rewritten.len(), 1);
        assert!(!std::fs::read_to_string(&stub).unwrap().contains("pong"));
        // The native watch takes the stub's change as said.
        let mut native = NativeWatch::new(vec![("ping".into(), vec![stub.clone()])]);
        write(&stub, "edited");
        native.said("ping");
        assert!(native
            .changed(vec![("ping".into(), vec![stub.clone()])])
            .is_empty());
    }

    /// Milestone 886: during a hot-reload web run a plugin's script saved is served again, and
    /// a declaration that moved ahead of its script is told.
    #[test]
    fn a_web_run_serves_a_changed_script_and_tells_what_it_lacks() {
        let dir = Dir::new("web");
        let script = dir.0.join("web/ping.js");
        write(&script, "globalThis.PingWeb = { ping() { return 'v1'; } };");
        write(
            &dir.0.join("src/lib.rs"),
            "#[frus::plugin]\npub trait PingApi {\n    async fn ping() -> String;\n}\n",
        );
        let plugin = Plugin {
            name: "ping".into(),
            version: "0.1.0".into(),
            root: dir.0.clone(),
            local: true,
            web: crate::plugins::Web {
                scripts: vec!["web/ping.js".into()],
                handler: Some("PingWeb".into()),
                ..crate::plugins::Web::default()
            },
            ..Plugin::default()
        };
        let page = crate::plugins::web::page_of(std::slice::from_ref(&plugin)).unwrap();
        let root = dir.0.join("served");
        let mut scripts = WebScripts::place(page, root.clone()).unwrap();
        let served = root.join("frus-plugins/ping/web/ping.js");
        assert!(std::fs::read_to_string(&served).unwrap().contains("'v1'"));
        assert!(scripts.refresh().is_empty(), "nothing changed");
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(
            &script,
            "globalThis.PingWeb = { ping() { return 'v2, saved'; } };",
        );
        assert_eq!(
            scripts.refresh(),
            [("ping.js".to_string(), "ping".to_string())]
        );
        assert!(std::fs::read_to_string(&served)
            .unwrap()
            .contains("'v2, saved'"));
        // Each save is served and said, not only the first.
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(
            &script,
            "globalThis.PingWeb = { ping() { return 'v3, saved again'; } };",
        );
        assert_eq!(scripts.refresh().len(), 1);
        let message = web_script_message("ping.js", "ping");
        assert!(message.starts_with("ping.js of ping changed") && message.contains("`R` reloads"));

        // The declaration gains a call the script does not answer: its stub is written again,
        // and the call is named.
        let mut watch = DeclarationWatch::new(std::slice::from_ref(&plugin));
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(
            &dir.0.join("src/lib.rs"),
            "#[frus::plugin]\npub trait PingApi {\n    async fn ping() -> String;\n    async fn pong(times: u32);\n}\n",
        );
        let rewritten = watch.check();
        assert_eq!(rewritten.len(), 1);
        assert_eq!(
            rewritten[0].stubs,
            [("web/PingApi.d.ts".to_string(), "the web")]
        );
        assert_eq!(rewritten[0].missing_in_script, ["the method `pong`"]);
        // On the web no stub is code a page runs: no `R` asked for.
        assert!(!rewritten[0].message("none").contains("`R`"));
        let stub = std::fs::read_to_string(dir.0.join("web/PingApi.d.ts")).unwrap();
        assert!(stub.contains("pong(args: { times: number })"), "{stub}");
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

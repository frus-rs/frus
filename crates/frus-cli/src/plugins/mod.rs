// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Plugins** (milestone 862, #216): what a crate in the application's dependency graph
//! declares for each platform, and how a build takes it in.
//!
//! A plugin is an ordinary crate. What it needs from the platform's package, beside its Rust,
//! it declares in its own `Cargo.toml`:
//!
//! ```toml
//! [package.metadata.frus.plugin.android]
//! permissions = ["android.permission.BLUETOOTH_CONNECT"]
//! manifest = ['<uses-feature android:name="android.hardware.bluetooth" android:required="false"/>']
//! application = ['<receiver android:name="com.acme.ping.PingReceiver" android:exported="false"/>']
//! java = ["android/java"]
//! kotlin = ["android/kotlin"]
//! dex = ["android/prebuilt/extra.dex"]
//! jars = ["android/libs/helper.jar"]
//! maven = ["com.google.firebase:firebase-messaging:24.1.2"]
//!
//! [package.metadata.frus.plugin.ios]
//! info_plist = { NSBluetoothAlwaysUsageDescription = "Finds your ping tags." }
//! entitlements = { "com.apple.developer.nfc.readersession.formats" = ["TAG"] }
//! frameworks = ["CoreBluetooth"]
//! ```
//!
//! `apple` holds what iOS and macOS share, `ios` and `macos` what is theirs (the specific table
//! wins for a key in both). `web` scripts are added to the page ([`web`]), and `windows` and
//! `linux` files placed beside the program and in its installers ([`desktop`]). Each table's
//! `handler` names what answers the plugin's named calls (milestone 863, `frus::plugin`).
//!
//! `frus build` and `frus run` ask cargo for the application's dependency graph as it is built
//! for the target (`cargo metadata --filter-platform`, with the features the build uses), walk it
//! from the application along its normal dependencies, and take every package that has the
//! table — the application's own included, which is how an application carries native code and
//! manifest entries without a crate of its own. What they declare is merged ([`android`],
//! [`apple`]): the same thing declared twice is taken once, two plugins that declare one thing
//! differently stop the build with both texts and both crates named, and the application's own
//! declaration wins over any plugin's.

pub(crate) mod aar;
pub(crate) mod android;
pub(crate) mod apple;
pub(crate) mod declare;
pub(crate) mod desktop;
pub(crate) mod hot;
pub(crate) mod swift;
pub(crate) mod web;
pub(crate) mod xml;

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::json::Value;
use crate::project::Project;

/// A 64-bit FNV-1a hash of `text`, as hex: a fingerprint, not a checksum.
pub(crate) fn fnv(text: &str) -> String {
    fnv_bytes(text.as_bytes())
}

/// [`fnv`] of bytes.
pub(crate) fn fnv_bytes(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The table a plugin declares itself in.
pub(crate) const SECTION: &str = "package.metadata.frus.plugin";

/// One package's declarations.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Plugin {
    /// `[package] name`.
    pub name: String,
    /// `[package] version`.
    pub version: String,
    /// The directory of its `Cargo.toml`: what its paths are relative to.
    pub root: PathBuf,
    /// Whether this is the application itself, whose declarations win.
    pub is_app: bool,
    /// Whether its sources are the developer's (milestone 882): the application, a workspace
    /// member or a `path` dependency, not a crate a registry or git gave. Its stubs are written
    /// again when its declaration changes; a downloaded one's are only warned about.
    pub local: bool,
    pub android: Android,
    /// `apple`: shared by iOS and macOS.
    pub apple: Apple,
    pub ios: Apple,
    pub macos: Apple,
    pub web: Web,
    pub windows: Desktop,
    pub linux: Desktop,
}

/// `[package.metadata.frus.plugin.android]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Android {
    /// `<uses-permission>` names.
    pub permissions: Vec<String>,
    /// Elements under `<manifest>`: `<uses-feature>`, `<queries>`, `<permission>`, ...
    pub manifest: Vec<String>,
    /// Elements under `<application>`: `<activity>`, `<service>`, `<receiver>`, `<provider>`,
    /// `<meta-data>`, ...
    pub application: Vec<String>,
    /// Folders of `.java` sources.
    pub java: Vec<PathBuf>,
    /// Folders of `.kt` sources.
    pub kotlin: Vec<PathBuf>,
    /// Compiled `.dex` files.
    pub dex: Vec<PathBuf>,
    /// Compiled `.jar` or `.aar` libraries (an `.aar`'s code only).
    pub jars: Vec<PathBuf>,
    /// Libraries by their Maven coordinates (milestone 1031), fetched with what they need:
    /// `com.google.firebase:firebase-messaging:24.1.2`.
    pub maven: Vec<String>,
    /// Maven repositories to look in before Google's and Maven Central.
    pub repositories: Vec<String>,
    /// Whether `jars` are libraries to cut to what is reached, under their own keep rules: the
    /// ones `maven` named, never a file a plugin ships.
    pub shrunk: bool,
    /// Keep rules of its own, for `shrunk` libraries.
    pub keep: String,
    /// The class answering the plugin's named calls and events (milestone 863): a Java or
    /// Kotlin class of the plugin extending `dev.frus.plugin.FrusPlugin`,
    /// `com.acme.ping.PingPlugin`. Written into the manifest as the meta-data the plugin
    /// runtime reads.
    pub handler: Option<String>,
}

impl Android {
    /// Whether it brings code to the package.
    pub(crate) fn has_code(&self) -> bool {
        !(self.java.is_empty()
            && self.kotlin.is_empty()
            && self.dex.is_empty()
            && self.jars.is_empty()
            && self.handler.is_none())
    }
}

/// `[package.metadata.frus.plugin.apple]`, `.ios` or `.macos`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Apple {
    /// Keys for the bundle's `Info.plist`, in the order written.
    pub info_plist: Vec<(String, Value)>,
    /// Keys for the signature's entitlements.
    pub entitlements: Vec<(String, Value)>,
    /// Folders of `.swift` sources.
    pub swift: Vec<PathBuf>,
    /// Folders of `.m` sources.
    pub objc: Vec<PathBuf>,
    /// System frameworks to link: `CoreBluetooth`.
    pub frameworks: Vec<String>,
    /// The class answering the plugin's named calls and events (milestone 863): a Swift class
    /// (or an Objective-C one) conforming to `FrusPluginHandler`, `PingPlugin`. Written into
    /// the registry the Swift runtime is compiled with.
    pub handler: Option<String>,
}

/// `[package.metadata.frus.plugin.web]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Web {
    /// Scripts the page loads: an `https://` address, or a file of the plugin.
    pub scripts: Vec<String>,
    /// Files of the plugin served beside its scripts and not loaded by the page: a service
    /// worker, an image (milestone 1033).
    pub files: Vec<String>,
    /// The object answering the plugin's named calls and events (milestone 863): the global
    /// name a script of the plugin defines, `pingPlugin`. Recorded in the page's
    /// `globalThis.__frusPlugins`.
    pub handler: Option<String>,
}

/// `[package.metadata.frus.plugin.windows]` or `.linux`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Desktop {
    /// Files shipped beside the program: a library it loads.
    pub files: Vec<PathBuf>,
    /// What answers the plugin's named calls and events on the desktop (milestone 863): the
    /// Rust handler the plugin gives `Plugin::with_handler` (`ping_plugin::windows::handler`),
    /// or a C library's prefix. Listed for people; the plugin's Rust connects it.
    pub handler: Option<String>,
}

/// The platform a build makes: which tables it reads, and the target the graph is walked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Platform {
    Android,
    Ios,
    Macos,
    Web,
    Windows,
    Linux,
}

impl Platform {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Platform::Android => "android",
            Platform::Ios => "ios",
            Platform::Macos => "macos",
            Platform::Web => "web",
            Platform::Windows => "windows",
            Platform::Linux => "linux",
        }
    }

    pub(crate) fn parse(word: &str) -> Option<Platform> {
        [
            Platform::Android,
            Platform::Ios,
            Platform::Macos,
            Platform::Web,
            Platform::Windows,
            Platform::Linux,
        ]
        .into_iter()
        .find(|p| p.name() == word)
    }

    /// The Rust target cargo filters the graph for, when the build names none.
    pub(crate) fn default_target(self) -> &'static str {
        match self {
            Platform::Android => "aarch64-linux-android",
            Platform::Ios => "aarch64-apple-ios",
            Platform::Macos => {
                if cfg!(target_arch = "x86_64") {
                    "x86_64-apple-darwin"
                } else {
                    "aarch64-apple-darwin"
                }
            }
            Platform::Web => "wasm32-unknown-unknown",
            Platform::Windows => "x86_64-pc-windows-msvc",
            Platform::Linux => "x86_64-unknown-linux-gnu",
        }
    }
}

/// What the plugins declare for an Apple `platform`, merged: what its bundle takes in.
pub(crate) fn apple(project: &Project, platform: Platform) -> Result<apple::Merged, String> {
    let plugins = load(project, platform.default_target())?;
    apple::merge(&plugins, platform, &app_usage_keys(project)?)
}

/// The plugins of `project`, as built for this desktop (Windows, macOS or Linux).
pub(crate) fn this_desktop(project: &Project) -> Result<Vec<Plugin>, String> {
    let platform = if cfg!(windows) {
        Platform::Windows
    } else if cfg!(target_os = "macos") {
        Platform::Macos
    } else {
        Platform::Linux
    };
    load(project, platform.default_target())
}

/// The `Info.plist` keys the application's `[package.metadata.frus.permissions]` writes: its
/// own, which settle what plugins declare differently.
fn app_usage_keys(project: &Project) -> Result<Vec<&'static str>, String> {
    let declared = project.permissions()?;
    Ok(crate::permissions::usage_strings(&declared)
        .into_iter()
        .map(|(key, _)| key)
        .collect())
}

/// `frus plugins [<platform>]`: the plugins of the application here, and what the build for
/// `platform` takes from them.
pub(crate) fn report(platform: Platform) -> Result<std::process::ExitCode, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let project = Project::find(&here)?;
    let targets: Vec<&str> = match platform {
        Platform::Android if !project.android_targets.is_empty() => {
            project.android_targets.iter().map(String::as_str).collect()
        }
        _ => vec![platform.default_target()],
    };
    let plugins = load_all(&project, &targets)?;
    print!("{}", describe(&plugins, platform));
    match platform {
        Platform::Android => {
            let merged = android::merge(&plugins, &project.android_package)?;
            if !merged.entries.is_empty() {
                println!("\nThe manifest gains (where the application's own does not have them):");
                for entry in &merged.entries {
                    println!("  {}", entry.xml);
                }
            }
            if !merged.conflicts.is_empty() {
                let messages: Vec<String> = merged
                    .conflicts
                    .iter()
                    .map(android::Conflict::message)
                    .collect();
                return Err(format!(
                    "{}\n\nThe build stops here unless the manifest cargo-apk writes from \
                     [package.metadata.android] declares the element.",
                    messages.join("\n\n")
                ));
            }
        }
        Platform::Ios | Platform::Macos => {
            let merged = apple::merge(&plugins, platform, &app_usage_keys(&project)?)?;
            if !merged.info_plist.is_empty() {
                println!("\nThe Info.plist gains (where frus's own keys do not have them):");
                for key in &merged.info_plist {
                    println!(
                        "  <key>{}</key>{}",
                        crate::permissions::xml_escape(&key.name),
                        apple::plist_value(&key.value)
                    );
                }
            }
            if let Some(entitlements) = merged.entitlements_plist() {
                println!("\nThe entitlements the bundle is signed with:\n{entitlements}");
            }
            if platform == Platform::Ios {
                println!(
                    "frus does not build for iOS yet (#19): this is what its bundle will take in."
                );
            }
        }
        Platform::Web => {
            let page = web::page_of(&plugins)?;
            if !page.head.is_empty() {
                println!("\nThe page gains, at the end of its <head>:");
                for line in page.head.lines() {
                    println!("  {line}");
                }
            }
        }
        Platform::Windows | Platform::Linux => {
            let files = desktop::files_of(&plugins, platform)?;
            if !files.is_empty() {
                println!("\nBeside the program, and in its installers:");
                for file in &files {
                    println!("  {} (from {})", file.name, file.from);
                }
            }
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

/// The plugins of `project` when built for `target` (a Rust target triple): the packages of its
/// dependency graph that declare the table, plugins first by name, the application last.
pub(crate) fn load(project: &Project, target: &str) -> Result<Vec<Plugin>, String> {
    let built = built_packages(project, target)?;
    let output = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--filter-platform",
            target,
        ])
        .args(project.feature_args())
        .current_dir(&project.root)
        .output()
        .map_err(|e| format!("could not run cargo: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed, so the plugins could not be found:\n{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let metadata = crate::json::parse(&text)
        .map_err(|e| format!("cargo metadata wrote what is not JSON: {e}"))?;
    let plugins = walk(&metadata, &project.root.join("Cargo.toml"), Some(&built))?;
    follow_declarations(&plugins);
    Ok(plugins)
}

/// Keeps the plugins' native sides following their `#[frus::plugin]` declaration before a
/// build (milestones 864 and 882): the stubs of a plugin whose sources are the developer's are
/// written again where the declaration changed, and said; a downloaded plugin's stale stubs,
/// and a web script missing a declared name, are warned about once per run.
fn follow_declarations(plugins: &[Plugin]) {
    static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let followed = declare::follow(plugins);
    for line in followed.written {
        crate::report::say(&line);
    }
    for warning in followed.warnings {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if !said.contains(&warning) {
            crate::report::warn(&format!("warning: {warning}"));
            said.push(warning);
        }
    }
}

/// The plugins of `project` built for each of `targets` (an APK's processors), each once.
pub(crate) fn load_all(project: &Project, targets: &[&str]) -> Result<Vec<Plugin>, String> {
    let mut all: Vec<Plugin> = Vec::new();
    for target in targets {
        for plugin in load(project, target)? {
            if !all
                .iter()
                .any(|p| p.name == plugin.name && p.version == plugin.version)
            {
                all.push(plugin);
            }
        }
    }
    all.sort_by(|a, b| (a.is_app, &a.name).cmp(&(b.is_app, &b.name)));
    Ok(all)
}

/// The packages the application's build for `target` compiles, along normal dependencies, as
/// with their features: what `cargo tree -e normal` lists, which resolves features as that build
/// does. `cargo metadata`'s graph unifies them across the workspace and the dev-dependencies,
/// so an optional plugin turned on by a test helper or a sibling package would be taken in.
fn built_packages(project: &Project, target: &str) -> Result<Vec<Built>, String> {
    let output = Command::new("cargo")
        .args([
            "tree",
            "-e",
            "normal",
            "--target",
            target,
            "-p",
            &project.package,
        ])
        .args(["--prefix", "none", "-f", "{p}\t{f}"])
        .args(project.feature_args())
        .current_dir(&project.root)
        .output()
        .map_err(|e| format!("could not run cargo: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo tree failed, so the plugins could not be found:\n{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(tree_packages(&String::from_utf8_lossy(&output.stdout)))
}

/// A package the build compiles.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Built {
    pub name: String,
    pub version: String,
    /// The features it is compiled with.
    pub features: Vec<String>,
}

/// `name v1.2.3 (path)`, a tab and `feature,feature` lines, as `cargo tree --prefix none -f
/// {p}\t{f}` writes them, with ` (*)` after a package already listed.
fn tree_packages(text: &str) -> Vec<Built> {
    let mut found: Vec<Built> = Vec::new();
    for line in text.lines() {
        let (package, features) = line.split_once('\t').unwrap_or((line, ""));
        let mut words = package.split_whitespace();
        let (Some(name), Some(version)) = (words.next(), words.next()) else {
            continue;
        };
        let Some(version) = version.strip_prefix('v') else {
            continue;
        };
        let at = found
            .iter()
            .position(|p| p.name == name && p.version == version)
            .unwrap_or_else(|| {
                found.push(Built {
                    name: name.to_string(),
                    version: version.to_string(),
                    features: Vec::new(),
                });
                found.len() - 1
            });
        let features = features.trim_end().trim_end_matches("(*)").trim();
        for feature in features.split(',').filter(|f| !f.is_empty()) {
            if !found[at].features.iter().any(|f| f == feature) {
                found[at].features.push(feature.to_string());
            }
        }
    }
    found
}

/// The plugins in `metadata` (what `cargo metadata` wrote) reachable from the package whose
/// manifest is `app_manifest`, along normal dependencies: build and dev dependencies never end
/// up in the application.
///
/// `built`, when given, is what the build really compiles (`cargo tree`): a package of the
/// graph outside it is left out, and its features are the ones it says.
pub(crate) fn walk(
    metadata: &Value,
    app_manifest: &Path,
    built: Option<&[Built]>,
) -> Result<Vec<Plugin>, String> {
    let packages = metadata
        .get("packages")
        .and_then(Value::as_array)
        .ok_or("cargo metadata lists no packages")?;
    let id_of = |p: &Value| p.get("id").and_then(Value::as_str).map(str::to_string);
    let app = packages
        .iter()
        .find(|p| {
            p.get("manifest_path")
                .and_then(Value::as_str)
                .is_some_and(|m| same_path(Path::new(m), app_manifest))
        })
        .and_then(id_of)
        .ok_or_else(|| {
            format!(
                "cargo metadata does not list the application ({})",
                app_manifest.display()
            )
        })?;
    let nodes = metadata
        .get("resolve")
        .and_then(|r| r.get("nodes"))
        .and_then(Value::as_array)
        .ok_or("cargo metadata has no resolved graph")?;
    let mut reached = vec![app.clone()];
    let mut next = 0;
    while next < reached.len() {
        let id = reached[next].clone();
        next += 1;
        let Some(node) = nodes
            .iter()
            .find(|n| n.get("id").and_then(Value::as_str) == Some(&id))
        else {
            continue;
        };
        for dep in node.get("deps").and_then(Value::as_array).unwrap_or(&[]) {
            let normal = dep
                .get("dep_kinds")
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .any(|k| matches!(k.get("kind"), None | Some(Value::Null)));
            let Some(pkg) = dep.get("pkg").and_then(Value::as_str) else {
                continue;
            };
            if normal && !reached.iter().any(|r| r == pkg) {
                reached.push(pkg.to_string());
            }
        }
    }
    let mut plugins = Vec::new();
    for package in packages {
        let Some(id) = id_of(package) else { continue };
        if !reached.contains(&id) {
            continue;
        }
        // Which of its features are on: the build's word, or the graph's.
        let mut on: Vec<String> = nodes
            .iter()
            .find(|n| n.get("id").and_then(Value::as_str) == Some(&id))
            .and_then(|n| n.get("features")?.as_array())
            .unwrap_or(&[])
            .iter()
            .filter_map(|f| f.as_str().map(str::to_string))
            .collect();
        if let Some(built) = built {
            let name = package
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let version = package
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or_default();
            match built
                .iter()
                .find(|b| b.name == name && b.version == version)
            {
                Some(package) => on.clone_from(&package.features),
                None => continue,
            }
        }
        let Some(table) = package
            .get("metadata")
            .and_then(|m| m.get("frus"))
            .and_then(|f| f.get("plugin"))
        else {
            continue;
        };
        let text = |key: &str| {
            package
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let manifest = PathBuf::from(text("manifest_path"));
        let root = manifest.parent().map(Path::to_path_buf).unwrap_or_default();
        let name = text("name");
        if let Some(Value::Object(tables)) = table.get("features") {
            for (feature, _) in tables {
                if package
                    .get("features")
                    .and_then(|f| f.get(feature))
                    .is_none()
                {
                    return Err(format!(
                        "{name}: [{SECTION}.features.{feature}] names no feature of the crate"
                    ));
                }
            }
        }
        let on = |feature: &str| on.iter().any(|f| f == feature);
        let mut plugin = parse(&name, &text("version"), &root, id == app, table, &on)?;
        // cargo gives no `source` for a package on this machine's disk.
        plugin.local = matches!(package.get("source"), None | Some(Value::Null));
        plugins.push(plugin);
    }
    plugins.sort_by(|a, b| (a.is_app, &a.name).cmp(&(b.is_app, &b.name)));
    Ok(plugins)
}

/// Whether two paths name one file, as cargo and frus may spell it differently (`\\?\`, case
/// on Windows, a trailing `.`).
fn same_path(a: &Path, b: &Path) -> bool {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (a, b) = (canonical(a), canonical(b));
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

/// `name` as a person reads it in a message: `ping-plugin 0.1.0`, or `the application`.
pub(crate) fn who(plugin: &Plugin) -> String {
    if plugin.is_app {
        format!("the application ({})", plugin.name)
    } else if plugin.version.is_empty() {
        plugin.name.clone()
    } else {
        format!("{} {}", plugin.name, plugin.version)
    }
}

/// One package's table, read from the JSON cargo gives for `[package.metadata.frus.plugin]`.
///
/// `features` in it holds more platform tables, each under a Cargo feature of the package
/// (milestone 1034): those of a feature `on` says is on are added to the others.
pub(crate) fn parse(
    name: &str,
    version: &str,
    root: &Path,
    is_app: bool,
    table: &Value,
    on: &dyn Fn(&str) -> bool,
) -> Result<Plugin, String> {
    let mut plugin = Plugin {
        name: name.to_string(),
        version: version.to_string(),
        root: root.to_path_buf(),
        is_app,
        ..Plugin::default()
    };
    let at = |part: &str| format!("{name}: [{SECTION}.{part}]");
    for (platform, value) in members(table, &format!("{name}: [{SECTION}]"))? {
        let here = at(platform);
        if platform == "features" {
            continue;
        }
        let entries = members(value, &here)?;
        match platform.as_str() {
            "android" => {
                for (key, value) in entries {
                    let a = &mut plugin.android;
                    match key.as_str() {
                        "permissions" => a.permissions = strings(value, &here, key)?,
                        "manifest" => a.manifest = strings(value, &here, key)?,
                        "application" => a.application = strings(value, &here, key)?,
                        "java" => a.java = paths(value, &here, key)?,
                        "kotlin" => a.kotlin = paths(value, &here, key)?,
                        "dex" => a.dex = paths(value, &here, key)?,
                        "jars" => a.jars = paths(value, &here, key)?,
                        "maven" => a.maven = strings(value, &here, key)?,
                        "repositories" => a.repositories = strings(value, &here, key)?,
                        "handler" => a.handler = Some(handler(value, &here, true)?),
                        _ => return Err(unknown(&here, key, ANDROID_KEYS)),
                    }
                }
                for permission in &plugin.android.permissions {
                    if !is_class_name(permission) {
                        return Err(format!(
                            "{here} `permissions` has \"{permission}\", which is not a \
                             permission's name (android.permission.CAMERA)"
                        ));
                    }
                }
            }
            "apple" | "ios" | "macos" => {
                let mut apple = Apple::default();
                for (key, value) in entries {
                    match key.as_str() {
                        "info_plist" => apple.info_plist = plist_members(value, &here, key)?,
                        "entitlements" => apple.entitlements = plist_members(value, &here, key)?,
                        "swift" => apple.swift = paths(value, &here, key)?,
                        "objc" => apple.objc = paths(value, &here, key)?,
                        "frameworks" => apple.frameworks = strings(value, &here, key)?,
                        "handler" => apple.handler = Some(handler(value, &here, false)?),
                        _ => return Err(unknown(&here, key, APPLE_KEYS)),
                    }
                }
                match platform.as_str() {
                    "apple" => plugin.apple = apple,
                    "ios" => plugin.ios = apple,
                    _ => plugin.macos = apple,
                }
            }
            "web" => {
                for (key, value) in entries {
                    match key.as_str() {
                        "scripts" => plugin.web.scripts = strings(value, &here, key)?,
                        "files" => plugin.web.files = strings(value, &here, key)?,
                        "handler" => plugin.web.handler = Some(handler(value, &here, false)?),
                        _ => return Err(unknown(&here, key, &["scripts", "files", "handler"])),
                    }
                }
            }
            "windows" | "linux" => {
                let mut desktop = Desktop::default();
                for (key, value) in entries {
                    match key.as_str() {
                        "files" => desktop.files = paths(value, &here, key)?,
                        "handler" => desktop.handler = Some(handler(value, &here, false)?),
                        _ => return Err(unknown(&here, key, &["files", "handler"])),
                    }
                }
                if platform == "windows" {
                    plugin.windows = desktop;
                } else {
                    plugin.linux = desktop;
                }
            }
            other => {
                return Err(format!(
                    "{name}: [{SECTION}] has `{other}`, which is not a platform: it takes \
                     android, apple, ios, macos, web, windows and linux"
                ))
            }
        }
    }
    if let Some(features) = table.get("features") {
        for (feature, tables) in members(features, &at("features"))? {
            if tables.get("features").is_some() {
                return Err(format!(
                    "{}: a feature's tables hold no `features` of their own",
                    at(&format!("features.{feature}"))
                ));
            }
            // Read even when it is off, so that a mistake shows whatever is on.
            let more = parse(name, version, root, is_app, tables, on)?;
            if on(feature) {
                plugin.add(more);
            }
        }
    }
    Ok(plugin)
}

impl Plugin {
    /// Adds what `more` declares; its handlers win.
    fn add(&mut self, more: Plugin) {
        let a = more.android;
        self.android.permissions.extend(a.permissions);
        self.android.manifest.extend(a.manifest);
        self.android.application.extend(a.application);
        self.android.java.extend(a.java);
        self.android.kotlin.extend(a.kotlin);
        self.android.dex.extend(a.dex);
        self.android.jars.extend(a.jars);
        self.android.maven.extend(a.maven);
        self.android.repositories.extend(a.repositories);
        self.android.handler = a.handler.or(self.android.handler.take());
        for (to, from) in [
            (&mut self.apple, more.apple),
            (&mut self.ios, more.ios),
            (&mut self.macos, more.macos),
        ] {
            to.info_plist.extend(from.info_plist);
            to.entitlements.extend(from.entitlements);
            to.swift.extend(from.swift);
            to.objc.extend(from.objc);
            to.frameworks.extend(from.frameworks);
            to.handler = from.handler.or(to.handler.take());
        }
        self.web.scripts.extend(more.web.scripts);
        self.web.files.extend(more.web.files);
        self.web.handler = more.web.handler.or(self.web.handler.take());
        for (to, from) in [
            (&mut self.windows, more.windows),
            (&mut self.linux, more.linux),
        ] {
            to.files.extend(from.files);
            to.handler = from.handler.or(to.handler.take());
        }
    }
}

const ANDROID_KEYS: &[&str] = &[
    "permissions",
    "manifest",
    "application",
    "java",
    "kotlin",
    "dex",
    "jars",
    "maven",
    "repositories",
    "handler",
];
const APPLE_KEYS: &[&str] = &[
    "info_plist",
    "entitlements",
    "swift",
    "objc",
    "frameworks",
    "handler",
];

/// A `handler`: one name, made of identifiers joined by `.` or `::`; a Java class must be
/// qualified by its package (`dotted`).
fn handler(value: &Value, here: &str, dotted: bool) -> Result<String, String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{here} `handler` must be a string"))?;
    let parts: Vec<&str> = text.split("::").flat_map(|p| p.split('.')).collect();
    let identifiers = parts.iter().all(|part| {
        let mut chars = part.chars();
        chars
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
            && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
    });
    if !identifiers || (dotted && !is_class_name(text)) {
        return Err(format!(
            "{here} `handler` is \"{text}\", which is not {}",
            if dotted {
                "a class qualified by its package (com.acme.ping.PingPlugin)"
            } else {
                "a name (PingPlugin, pingPlugin, ping_plugin::handler)"
            }
        ));
    }
    Ok(text.to_string())
}

fn unknown(here: &str, key: &str, known: &[&str]) -> String {
    format!(
        "{here} has `{key}`, which frus does not know: it takes {}",
        known.join(", ")
    )
}

fn members<'a>(value: &'a Value, here: &str) -> Result<&'a [(String, Value)], String> {
    match value {
        Value::Object(members) => Ok(members),
        _ => Err(format!("{here} must be a table")),
    }
}

/// A string, or a list of strings.
fn strings(value: &Value, here: &str, key: &str) -> Result<Vec<String>, String> {
    match value {
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("{here} `{key}` must be a list of strings"))
            })
            .collect(),
        _ => Err(format!(
            "{here} `{key}` must be a string or a list of strings"
        )),
    }
}

/// Paths relative to the package, inside it: what a published crate carries.
fn paths(value: &Value, here: &str, key: &str) -> Result<Vec<PathBuf>, String> {
    strings(value, here, key)?
        .into_iter()
        .map(|text| {
            let path = PathBuf::from(&text);
            let escapes = path.components().any(|c| {
                !matches!(
                    c,
                    std::path::Component::Normal(_) | std::path::Component::CurDir
                )
            });
            if text.is_empty() || escapes {
                Err(format!(
                    "{here} `{key}` has \"{text}\": a path inside the package, relative to its \
                     Cargo.toml, is needed (a published crate carries only its own files)"
                ))
            } else {
                Ok(path)
            }
        })
        .collect()
}

/// A table of property-list values: text, numbers, booleans, lists and tables of them.
fn plist_members(value: &Value, here: &str, key: &str) -> Result<Vec<(String, Value)>, String> {
    let entries = members(value, &format!("{here} `{key}`"))?;
    for (name, value) in entries {
        if let Some(why) = apple::not_a_plist_value(value) {
            return Err(format!("{here} `{key}` `{name}`: {why}"));
        }
    }
    Ok(entries.to_vec())
}

/// `android.permission.CAMERA`, `com.acme.ping.PingReceiver`: dotted Java identifiers.
pub(crate) fn is_class_name(text: &str) -> bool {
    text.contains('.')
        && text.split('.').all(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
                && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
        })
}

/// What `frus plugins` prints: each plugin of the build for `platform`, and what it brings.
pub(crate) fn describe(plugins: &[Plugin], platform: Platform) -> String {
    let mut out = String::new();
    let mut any = false;
    for plugin in plugins {
        let mut lines: Vec<String> = Vec::new();
        let list = |what: &str, items: &[String]| -> Option<String> {
            (!items.is_empty()).then(|| format!("  {what}: {}", items.join(", ")))
        };
        let shown = |items: &[PathBuf]| -> Vec<String> {
            items.iter().map(|p| p.display().to_string()).collect()
        };
        match platform {
            Platform::Android => {
                let a = &plugin.android;
                lines.extend(list("permissions", &a.permissions));
                for xml in a.manifest.iter().chain(&a.application) {
                    lines.push(format!("  manifest: {}", collapse(xml)));
                }
                lines.extend(list("java", &shown(&a.java)));
                lines.extend(list("kotlin", &shown(&a.kotlin)));
                lines.extend(list("dex", &shown(&a.dex)));
                lines.extend(list("jars", &shown(&a.jars)));
                lines.extend(list("maven", &a.maven));
                lines.extend(list("repositories", &a.repositories));
                lines.extend(list("handler", a.handler.as_slice()));
            }
            Platform::Ios | Platform::Macos => {
                for apple in [
                    &plugin.apple,
                    if platform == Platform::Ios {
                        &plugin.ios
                    } else {
                        &plugin.macos
                    },
                ] {
                    let keys = |e: &[(String, Value)]| {
                        e.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
                    };
                    lines.extend(list("Info.plist", &keys(&apple.info_plist)));
                    lines.extend(list("entitlements", &keys(&apple.entitlements)));
                    lines.extend(list("swift", &shown(&apple.swift)));
                    lines.extend(list("objc", &shown(&apple.objc)));
                    lines.extend(list("frameworks", &apple.frameworks));
                    lines.extend(list("handler", apple.handler.as_slice()));
                }
            }
            Platform::Web => {
                lines.extend(list("scripts", &plugin.web.scripts));
                lines.extend(list("files", &plugin.web.files));
                lines.extend(list("handler", plugin.web.handler.as_slice()));
            }
            Platform::Windows | Platform::Linux => {
                let desktop = if platform == Platform::Windows {
                    &plugin.windows
                } else {
                    &plugin.linux
                };
                lines.extend(list("files", &shown(&desktop.files)));
                lines.extend(list("handler", desktop.handler.as_slice()));
            }
        }
        if lines.is_empty() {
            continue;
        }
        any = true;
        out.push_str(&format!("{} ({})\n", who(plugin), plugin.root.display()));
        for line in lines {
            out.push_str(&line);
            out.push('\n');
        }
    }
    if !any {
        out.push_str(&format!(
            "No package of this application declares anything for {} ([{SECTION}.{}]).\n",
            platform.name(),
            platform.name()
        ));
    }
    out
}

/// Whitespace runs made one space: how fragments are compared and shown.
pub(crate) fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse as json;

    pub(crate) fn table(text: &str) -> Value {
        json(text).unwrap()
    }

    #[test]
    fn a_table_is_read_for_every_platform() {
        let value = table(
            r#"{
              "android": {
                "permissions": ["android.permission.BLUETOOTH_CONNECT"],
                "manifest": "<uses-feature android:name=\"android.hardware.bluetooth\"/>",
                "application": ["<receiver android:name=\"com.acme.Ping\"/>"],
                "java": "android/java", "kotlin": ["android/kotlin"],
                "dex": ["android/x.dex"], "jars": ["android/libs/a.aar"],
                "maven": "com.acme:sdk:1.2.0", "repositories": ["https://maven.acme.com"],
                "handler": "com.acme.ping.PingPlugin"
              },
              "apple": {"info_plist": {"NSBluetoothAlwaysUsageDescription": "Finds tags."}},
              "ios": {"entitlements": {"com.apple.developer.nfc.readersession.formats": ["TAG"]},
                      "swift": ["ios/Sources"], "frameworks": ["CoreNFC"]},
              "macos": {"objc": "macos/src", "handler": "PingPlugin"},
              "web": {"scripts": ["https://cdn.example/sdk.js"], "files": ["web/w.js"], "handler": "pingPlugin"},
              "windows": {"files": ["windows/ping.dll"], "handler": "ping_plugin::windows::handler"},
              "linux": {"files": "linux/libping.so"}
            }"#,
        );
        let plugin = parse("ping", "0.1.0", Path::new("/p"), false, &value, &|_| true).unwrap();
        assert_eq!(
            plugin.android.permissions,
            ["android.permission.BLUETOOTH_CONNECT"]
        );
        assert_eq!(plugin.android.manifest.len(), 1);
        assert_eq!(plugin.android.java, [PathBuf::from("android/java")]);
        assert_eq!(plugin.android.kotlin, [PathBuf::from("android/kotlin")]);
        assert!(plugin.android.has_code());
        assert_eq!(plugin.apple.info_plist.len(), 1);
        assert_eq!(
            plugin.ios.entitlements[0].0,
            "com.apple.developer.nfc.readersession.formats"
        );
        assert_eq!(plugin.ios.frameworks, ["CoreNFC"]);
        assert_eq!(plugin.macos.objc, [PathBuf::from("macos/src")]);
        assert_eq!(plugin.web.scripts.len(), 1);
        assert_eq!(plugin.web.files, ["web/w.js"]);
        assert_eq!(plugin.windows.files, [PathBuf::from("windows/ping.dll")]);
        assert_eq!(plugin.linux.files, [PathBuf::from("linux/libping.so")]);
        assert_eq!(
            plugin.android.handler.as_deref(),
            Some("com.acme.ping.PingPlugin")
        );
        assert_eq!(plugin.macos.handler.as_deref(), Some("PingPlugin"));
        assert_eq!(plugin.web.handler.as_deref(), Some("pingPlugin"));
        assert_eq!(
            plugin.windows.handler.as_deref(),
            Some("ping_plugin::windows::handler")
        );
        assert_eq!(plugin.android.maven, ["com.acme:sdk:1.2.0"]);
        assert_eq!(plugin.android.repositories, ["https://maven.acme.com"]);
        let described = describe(std::slice::from_ref(&plugin), Platform::Android);
        for line in [
            "handler: com.acme.ping.PingPlugin",
            "maven: com.acme:sdk:1.2.0",
            "repositories: https://maven.acme.com",
        ] {
            assert!(described.contains(line), "{line} in {described}");
        }
        let described = describe(&[plugin], Platform::Ios);
        assert!(described.contains("ping 0.1.0"), "{described}");
        assert!(described.contains("Info.plist: NSBluetoothAlwaysUsageDescription"));
        assert!(described.contains("frameworks: CoreNFC"));
    }

    #[test]
    fn a_mistake_in_the_table_is_named() {
        let error = |text: &str| {
            parse(
                "ping",
                "0.1.0",
                Path::new("/p"),
                false,
                &table(text),
                &|_| true,
            )
            .unwrap_err()
        };
        assert!(error(r#"{"andriod": {}}"#).contains("`andriod`, which is not a platform"));
        assert!(error(r#"{"android": {"permission": []}}"#)
            .contains("`permission`, which frus does not know"));
        assert!(error(r#"{"android": {"java": ["../elsewhere"]}}"#)
            .contains("a path inside the package"));
        assert!(error(r#"{"android": {"java": ["/abs"]}}"#).contains("a path inside the package"));
        assert!(error(r#"{"android": {"permissions": ["CAMERA"]}}"#)
            .contains("not a permission's name"));
        assert!(error(r#"{"android": {"manifest": [3]}}"#).contains("a list of strings"));
        assert!(error(r#"{"ios": {"info_plist": {"X": null}}}"#).contains("`X`"));
        assert!(error(r#"{"web": "x"}"#).contains("must be a table"));
        assert!(error(r#"{"android": {"handler": "PingPlugin"}}"#)
            .contains("a class qualified by its package"));
        assert!(error(r#"{"ios": {"handler": "Ping Plugin"}}"#).contains("which is not a name"));
        assert!(error(r#"{"web": {"handler": ["a"]}}"#).contains("must be a string"));
    }

    /// What `cargo metadata` writes, cut to what the walk reads: the application depends on a
    /// plugin, which depends on another; a third is only a dev dependency, a fourth only a
    /// build dependency, and a fifth declares nothing.
    fn graph() -> Value {
        table(
            r#"{
              "packages": [
                {"id": "app", "name": "app", "version": "1.0.0", "manifest_path": "/w/app/Cargo.toml",
                 "metadata": {"frus": {"plugin": {"android": {"permissions": ["android.permission.NFC"]}}}}},
                {"id": "ping", "name": "ping", "version": "0.1.0", "manifest_path": "/w/ping/Cargo.toml",
                 "metadata": {"frus": {"plugin": {"android": {"permissions": ["android.permission.BLUETOOTH"]}}}}},
                {"id": "deep", "name": "deep", "version": "0.2.0", "manifest_path": "/w/deep/Cargo.toml",
                 "metadata": {"frus": {"plugin": {"android": {"java": "android/java"}}}}},
                {"id": "testing", "name": "testing", "version": "1.0.0", "manifest_path": "/w/t/Cargo.toml",
                 "metadata": {"frus": {"plugin": {"android": {"permissions": ["android.permission.DUMP"]}}}}},
                {"id": "builder", "name": "builder", "version": "1.0.0", "manifest_path": "/w/b/Cargo.toml",
                 "metadata": {"frus": {"plugin": {"android": {"permissions": ["android.permission.DUMP"]}}}}},
                {"id": "plain", "name": "plain", "version": "1.0.0", "manifest_path": "/w/plain/Cargo.toml",
                 "metadata": null}
              ],
              "resolve": {"root": null, "nodes": [
                {"id": "app", "deps": [
                  {"pkg": "ping", "dep_kinds": [{"kind": null, "target": null}]},
                  {"pkg": "testing", "dep_kinds": [{"kind": "dev", "target": null}]},
                  {"pkg": "builder", "dep_kinds": [{"kind": "build", "target": null}]},
                  {"pkg": "plain", "dep_kinds": [{"kind": null, "target": null}]}
                ]},
                {"id": "ping", "deps": [{"pkg": "deep", "dep_kinds": [{"kind": null, "target": null}]}]},
                {"id": "deep", "deps": []},
                {"id": "testing", "deps": []},
                {"id": "builder", "deps": []},
                {"id": "plain", "deps": []}
              ]}
            }"#,
        )
    }

    #[test]
    fn the_walk_follows_normal_dependencies_and_puts_the_application_last() {
        let plugins = walk(&graph(), Path::new("/w/app/Cargo.toml"), None).unwrap();
        let names: Vec<_> = plugins.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["deep", "ping", "app"]);
        assert!(plugins[2].is_app);
        assert!(!plugins[0].is_app);
        assert_eq!(plugins[1].root, PathBuf::from("/w/ping"));
        // From another package, its own graph.
        let from_ping = walk(&graph(), Path::new("/w/ping/Cargo.toml"), None).unwrap();
        let names: Vec<_> = from_ping.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["deep", "ping"]);
        assert!(walk(&graph(), Path::new("/w/none/Cargo.toml"), None)
            .unwrap_err()
            .contains("does not list the application"));
    }

    fn built_with(name: &str, version: &str, features: &[&str]) -> Built {
        Built {
            name: name.into(),
            version: version.into(),
            features: features.iter().map(|f| f.to_string()).collect(),
        }
    }

    /// Milestone 1034: a vendor's library in the package only with the crate's feature.
    #[test]
    fn a_feature_s_tables_are_added_when_it_is_on() {
        let metadata = |feature: &str, on: &str| {
            table(&format!(
                r#"{{"packages": [
                  {{"id": "push", "name": "push", "version": "1.0.0", "manifest_path": "/w/push/Cargo.toml",
                    "features": {{"default": ["vendor"], "vendor": []}},
                    "metadata": {{"frus": {{"plugin": {{
                      "android": {{"java": "android/java", "handler": "com.acme.Push"}},
                      "features": {{"{feature}": {{
                        "android": {{"java": "android/vendor", "maven": "com.acme:sdk:1.0"}},
                        "ios": {{"frameworks": "Vendor", "handler": "VendorPush"}},
                        "web": {{"files": "web/vendor.js"}}
                      }}}}
                    }}}}}}}}
                ], "resolve": {{"nodes": [{{"id": "push", "deps": [], "features": [{on}]}}]}}}}"#
            ))
        };
        let load = |on: &str, built: Option<&[Built]>| {
            walk(
                &metadata("vendor", on),
                Path::new("/w/push/Cargo.toml"),
                built,
            )
            .unwrap()[0]
                .clone()
        };
        let with = load(r#""default", "vendor""#, None);
        assert_eq!(
            with.android.java,
            [
                PathBuf::from("android/java"),
                PathBuf::from("android/vendor")
            ]
        );
        assert_eq!(with.android.maven, ["com.acme:sdk:1.0"]);
        assert_eq!(with.android.handler.as_deref(), Some("com.acme.Push"));
        assert_eq!(with.ios.frameworks, ["Vendor"]);
        assert_eq!(with.ios.handler.as_deref(), Some("VendorPush"));
        assert_eq!(with.web.files, ["web/vendor.js"]);
        let without = load("", None);
        assert_eq!(without.android.java, [PathBuf::from("android/java")]);
        assert!(without.android.maven.is_empty() && without.ios.handler.is_none());
        // The build's word wins over the graph's, which other packages widen.
        let built = [built_with("push", "1.0.0", &[])];
        assert_eq!(load(r#""vendor""#, Some(&built)), without);

        let error = walk(
            &metadata("vendro", ""),
            Path::new("/w/push/Cargo.toml"),
            None,
        )
        .unwrap_err();
        assert!(
            error.contains("features.vendro") && error.contains("no feature"),
            "{error}"
        );
        let nested = table(r#"{"features": {"a": {"features": {}}}}"#);
        let error = parse("p", "1", Path::new("/w"), false, &nested, &|_| true).unwrap_err();
        assert!(error.contains("no `features` of their own"), "{error}");
        // A mistake in a table that is off shows too.
        let wrong = table(r#"{"features": {"a": {"android": {"jva": "x"}}}}"#);
        assert!(parse("p", "1", Path::new("/w"), false, &wrong, &|_| false).is_err());
    }

    #[test]
    fn what_the_build_compiles_narrows_the_graph() {
        let tree = "app v1.0.0 (/w/app)\t\nping v0.1.0 (/w/ping)\tnfc\nserde v1.0.200\tdefault,std\nping v0.1.0 (/w/ping)\tnfc,sim (*)\n\n";
        let built = tree_packages(tree);
        assert_eq!(
            built,
            [
                built_with("app", "1.0.0", &[]),
                built_with("ping", "0.1.0", &["nfc", "sim"]),
                built_with("serde", "1.0.200", &["default", "std"])
            ]
        );
        // `deep` is in cargo metadata's graph, but not in what is built.
        let plugins = walk(&graph(), Path::new("/w/app/Cargo.toml"), Some(&built)).unwrap();
        let names: Vec<_> = plugins.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["ping", "app"]);
    }

    #[test]
    fn class_names_are_dotted_identifiers() {
        assert!(is_class_name("android.permission.CAMERA"));
        assert!(is_class_name("com.acme.Ping$Inner"));
        assert!(!is_class_name("CAMERA"));
        assert!(!is_class_name("com..acme"));
        assert!(!is_class_name("com.1acme"));
        assert!(!is_class_name("com.acme ping"));
    }
}

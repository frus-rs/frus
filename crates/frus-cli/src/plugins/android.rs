// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The plugins' Android side** (milestone 862): their manifest entries merged into the
//! package's manifest, and their Java, Kotlin, dex and jars compiled into the package's code.
//!
//! The manifest is merged by element. An element is known by its tag and its `android:name`:
//! the same element declared twice, as the same text, is taken once; two plugins declaring it
//! differently stop the build, naming both; the application's own declaration, in its
//! `Cargo.toml` table or in the manifest cargo-apk writes from it, wins. `${applicationId}` in
//! an entry is the application's id, for a provider's authority.
//!
//! The code is compiled at the application's build, with the JDK frus already runs the SDK's
//! tools on (and installs when there is none): `javac` for Java, the Kotlin compiler (fetched
//! into `~/.frus/tools` the first time a plugin has Kotlin) for Kotlin, then the SDK's `d8` turns
//! every class, jar and prebuilt dex into the package's dex files. With Kotlin, R8 does that
//! instead, keeping every class the plugins wrote or shipped and only what they reach of the
//! Kotlin standard library. The classes are in the package, so the system can make a plugin's
//! service or receiver, and Rust finds them through the activity's class loader
//! (`frus::platform::android::app_class`).

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{collapse, who, Plugin};

/// Where an entry goes in the manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    /// Under `<manifest>`, before `<application>`.
    Manifest,
    /// Under `<application>`.
    Application,
}

const MANIFEST_TAGS: &[&str] = &[
    "uses-permission",
    "uses-permission-sdk-23",
    "uses-feature",
    "queries",
    "permission",
    "permission-group",
    "permission-tree",
    "supports-screens",
    "compatible-screens",
    "supports-gl-texture",
];

const APPLICATION_TAGS: &[&str] = &[
    "activity",
    "activity-alias",
    "service",
    "receiver",
    "provider",
    "meta-data",
    "uses-library",
    "uses-native-library",
    "property",
    "profileable",
];

/// One manifest element a plugin declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub level: Level,
    pub tag: String,
    /// Its `android:name`, which makes two declarations the same element.
    pub name: Option<String>,
    /// The element, whitespace runs made one space, `${applicationId}` replaced.
    pub xml: String,
    /// Who declared it, for messages.
    pub from: String,
    pub from_app: bool,
}

/// What every plugin declares for the manifest, merged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Merged {
    /// `<uses-permission>` names, each once.
    pub permissions: Vec<String>,
    pub entries: Vec<Entry>,
}

/// Reads one entry: a single element, of a tag that belongs at `level`.
pub(crate) fn entry(raw: &str, level: Level, app_id: &str, from: &Plugin) -> Result<Entry, String> {
    let xml = collapse(&raw.replace("${applicationId}", app_id));
    let bad = |why: &str| {
        format!(
            "{} declares the manifest entry `{xml}`, which {why}",
            who(from)
        )
    };
    let body = xml
        .strip_prefix('<')
        .ok_or_else(|| bad("is not an element: it must start with `<`"))?;
    let tag: String = body
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != '/' && *c != '>')
        .collect();
    let known = match level {
        Level::Manifest => MANIFEST_TAGS,
        Level::Application => APPLICATION_TAGS,
    };
    if !known.contains(&tag.as_str()) {
        let (here, other, table) = match level {
            Level::Manifest => ("<manifest>", APPLICATION_TAGS, "application"),
            Level::Application => ("<application>", MANIFEST_TAGS, "manifest"),
        };
        let hint = if other.contains(&tag.as_str()) {
            format!("; it goes in `{table}`")
        } else {
            String::new()
        };
        return Err(bad(&format!(
            "is not an element of {here}: it takes {}{hint}",
            known.join(", ")
        )));
    }
    let closed = xml.ends_with("/>") && xml.matches('<').count() == 1;
    let paired = xml.ends_with(&format!("</{tag}>"));
    if !(closed || paired) {
        return Err(bad(&format!(
            "is not one whole element: it must end with `/>` or `</{tag}>`"
        )));
    }
    let open_end = xml.find('>').unwrap_or(xml.len());
    let name = attribute(&xml[..open_end], "android:name");
    Ok(Entry {
        level,
        tag,
        name,
        xml,
        from: who(from),
        from_app: from.is_app,
    })
}

/// The value of `attribute` in an opening tag.
fn attribute(tag: &str, attribute: &str) -> Option<String> {
    let at = tag.find(&format!("{attribute}=\""))? + attribute.len() + 2;
    let end = tag[at..].find('"')?;
    Some(tag[at..at + end].to_string())
}

/// Every plugin's manifest declarations, merged; an error names two plugins that declare one
/// element differently.
pub(crate) fn merge(plugins: &[Plugin], app_id: &str) -> Result<Merged, String> {
    let mut merged = Merged::default();
    for plugin in plugins {
        for permission in &plugin.android.permissions {
            if !merged.permissions.contains(permission) {
                merged.permissions.push(permission.clone());
            }
        }
        let declared = plugin
            .android
            .manifest
            .iter()
            .map(|raw| entry(raw, Level::Manifest, app_id, plugin))
            .chain(
                plugin
                    .android
                    .application
                    .iter()
                    .map(|raw| entry(raw, Level::Application, app_id, plugin)),
            );
        for new in declared {
            let new = new?;
            let same = merged.entries.iter().position(|old| {
                old.level == new.level
                    && old.tag == new.tag
                    && match (&old.name, &new.name) {
                        (Some(a), Some(b)) => a == b,
                        (None, None) => old.xml == new.xml,
                        _ => false,
                    }
            });
            match same {
                None => merged.entries.push(new),
                Some(at) if merged.entries[at].xml == new.xml => {}
                // The application's own declaration wins: plugins come before it.
                Some(at) if new.from_app => merged.entries[at] = new,
                Some(at) => {
                    let old = &merged.entries[at];
                    return Err(format!(
                        "two plugins declare <{} android:name=\"{}\"> differently:\n  \
                         {}: {}\n  {}: {}\nThe application chooses by declaring it in its own \
                         [{}.android] `{}`.",
                        new.tag,
                        new.name.as_deref().unwrap_or_default(),
                        old.from,
                        old.xml,
                        new.from,
                        new.xml,
                        super::SECTION,
                        match new.level {
                            Level::Manifest => "manifest",
                            Level::Application => "application",
                        }
                    ));
                }
            }
        }
    }
    // A permission also declared as an element (with `maxSdkVersion`, say) is the element's.
    merged.permissions.retain(|p| {
        !merged
            .entries
            .iter()
            .any(|e| e.tag == "uses-permission" && e.name.as_deref() == Some(p))
    });
    Ok(merged)
}

/// Whether `manifest` already has a `<tag>` named `name`.
fn has_element(manifest: &str, tag: &str, name: &str) -> bool {
    let open = format!("<{tag}");
    let wanted = format!("android:name=\"{name}\"");
    let mut rest = manifest;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        // `<service` must not match `<services`.
        if after.starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>') {
            let end = after.find('>').unwrap_or(after.len());
            if after[..end].contains(&wanted) {
                return true;
            }
        }
        rest = after;
    }
    false
}

/// `manifest` with the merged declarations added: permissions and manifest-level elements
/// before `<application`, the rest before `</application>`. What the manifest already has —
/// the application's own, written by cargo-apk — is left as it is.
pub(crate) fn apply(manifest: &str, merged: &Merged) -> Result<String, String> {
    let mut outside = String::new();
    for permission in &merged.permissions {
        if !has_element(manifest, "uses-permission", permission) {
            outside.push_str(&format!("<uses-permission android:name=\"{permission}\"/>"));
        }
    }
    let mut inside = String::new();
    for entry in &merged.entries {
        let present = match &entry.name {
            Some(name) => has_element(manifest, &entry.tag, name),
            None => collapse(manifest).contains(&entry.xml),
        };
        if present {
            continue;
        }
        match entry.level {
            Level::Manifest => outside.push_str(&entry.xml),
            Level::Application => inside.push_str(&entry.xml),
        }
    }
    let mut xml = manifest.to_string();
    if !outside.is_empty() {
        let at = xml
            .find("<application")
            .ok_or("the manifest has no <application>")?;
        xml.insert_str(at, &outside);
    }
    if !inside.is_empty() {
        let at = xml
            .rfind("</application>")
            .ok_or("the manifest's <application> has no closing tag")?;
        xml.insert_str(at, &inside);
    }
    Ok(xml)
}

// --- Code ---

/// What compiling the plugins' code needs from the machine.
pub(crate) struct Tools {
    /// The JDK's home (`setup::java`).
    pub java_home: PathBuf,
    /// The SDK's `d8.jar`, which holds D8 and R8.
    pub d8_jar: PathBuf,
    /// The `android.jar` the package is built against.
    pub android_jar: PathBuf,
    /// The oldest Android the code must run on.
    pub min_api: u32,
}

impl Tools {
    /// The machine's: the JDK, the SDK's newest build tools, the platform the package targets.
    pub(crate) fn find(target_sdk: u32) -> Result<Tools, String> {
        let sdk = crate::setup::existing_sdk().ok_or("no Android SDK")?;
        let build_tools = crate::setup::newest_version_dir(&sdk.join("build-tools"))
            .ok_or("the Android SDK has no build-tools")?;
        let tools = Tools {
            java_home: crate::setup::java()?,
            d8_jar: build_tools.join("lib").join("d8.jar"),
            android_jar: sdk
                .join("platforms")
                .join(format!("android-{target_sdk}"))
                .join("android.jar"),
            // cargo-apk's default `min_sdk_version`.
            min_api: 23,
        };
        for file in [&tools.d8_jar, &tools.android_jar] {
            if !file.is_file() {
                return Err(format!("the Android SDK lacks {}", file.display()));
            }
        }
        Ok(tools)
    }

    fn jdk(&self, name: &str) -> PathBuf {
        self.java_home.join("bin").join(if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        })
    }
}

/// The dex files the plugins' code makes, in order (`classes.dex`, `classes2.dex`, ... of their
/// own), built in `work` and kept there: built again only when an input changed.
pub(crate) fn code(plugins: &[Plugin], tools: &Tools, work: &Path) -> Result<Vec<Vec<u8>>, String> {
    let with_code: Vec<&Plugin> = plugins.iter().filter(|p| p.android.has_code()).collect();
    if with_code.is_empty() {
        return Ok(Vec::new());
    }
    let any_kotlin = with_code.iter().any(|p| !p.android.kotlin.is_empty());
    let kotlin = if any_kotlin {
        Some(crate::setup::kotlin_compiler()?)
    } else {
        None
    };
    let mut inputs: Vec<PathBuf> = Vec::new();
    for plugin in &with_code {
        let a = &plugin.android;
        for dir in a.java.iter().chain(&a.kotlin) {
            let dir = plugin.root.join(dir);
            if !dir.is_dir() {
                return Err(format!(
                    "{} declares the source folder {}, which is not there",
                    who(plugin),
                    dir.display()
                ));
            }
            inputs.extend(files_below(&dir, &["java", "kt"]));
        }
        for file in a.dex.iter().chain(&a.jars) {
            let file = plugin.root.join(file);
            if !file.is_file() {
                return Err(format!(
                    "{} declares {}, which is not there",
                    who(plugin),
                    file.display()
                ));
            }
            inputs.push(file);
        }
    }
    let fingerprint = fingerprint(&inputs, tools, kotlin.as_deref());
    let out = work.join("dex");
    if std::fs::read_to_string(work.join("fingerprint"))
        .ok()
        .as_deref()
        == Some(&fingerprint)
    {
        if let Ok(dex) = read_dex(&out) {
            if !dex.is_empty() {
                return Ok(dex);
            }
        }
    }
    crate::report::say(&format!(
        "Compiling the plugins' Android code ({})…",
        with_code
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;

    // Each plugin's sources, compiled against the platform and its own libraries.
    let mut programs: Vec<PathBuf> = Vec::new();
    let mut dex_inputs: Vec<PathBuf> = Vec::new();
    for (index, plugin) in with_code.iter().enumerate() {
        let a = &plugin.android;
        let mut classpath = vec![tools.android_jar.clone()];
        for jar in &a.jars {
            let jar = classes_jar(&plugin.root.join(jar), &work.join(format!("aar{index}")))?;
            classpath.push(jar.clone());
            programs.push(jar);
        }
        dex_inputs.extend(a.dex.iter().map(|d| plugin.root.join(d)));
        let java: Vec<PathBuf> = a
            .java
            .iter()
            .chain(&a.kotlin)
            .flat_map(|d| files_below(&plugin.root.join(d), &["java"]))
            .collect();
        let kt: Vec<PathBuf> = a
            .kotlin
            .iter()
            .chain(&a.java)
            .flat_map(|d| files_below(&plugin.root.join(d), &["kt"]))
            .collect();
        if java.is_empty() && kt.is_empty() {
            continue;
        }
        let classes = work.join(format!("classes{index}"));
        std::fs::create_dir_all(&classes).map_err(|e| e.to_string())?;
        if !kt.is_empty() {
            let kotlin = kotlin.as_deref().ok_or("no Kotlin compiler")?;
            classpath.push(kotlin.join("lib").join("kotlin-stdlib.jar"));
            let mut command = Command::new(tools.jdk("java"));
            command
                .arg("-cp")
                .arg(kotlin.join("lib").join("kotlin-compiler.jar"))
                .arg("org.jetbrains.kotlin.cli.jvm.K2JVMCompiler")
                .args(["-no-reflect", "-no-stdlib", "-jvm-target", "1.8", "-d"])
                .arg(&classes)
                .arg("-classpath")
                .arg(join_paths(&classpath))
                .args(&kt)
                // Java beside the Kotlin, which the Kotlin may call: read, not compiled.
                .args(&java);
            run(
                &mut command,
                &format!("the Kotlin compiler, for {}", who(plugin)),
            )?;
        }
        if !java.is_empty() {
            let mut command = Command::new(tools.jdk("javac"));
            command
                .args([
                    "--release",
                    "8",
                    "-Xlint:-options",
                    "-nowarn",
                    "-encoding",
                    "UTF-8",
                    "-d",
                ])
                .arg(&classes)
                .arg("-cp")
                .arg(join_paths(
                    &[classpath.clone(), vec![classes.clone()]].concat(),
                ))
                .args(&java);
            run(&mut command, &format!("javac, for {}", who(plugin)))?;
        }
        let jar = work.join(format!("plugin{index}.jar"));
        let mut command = Command::new(tools.jdk("jar"));
        command.arg("cf").arg(&jar).arg("-C").arg(&classes).arg(".");
        run(&mut command, "jar")?;
        programs.push(jar);
    }

    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut command = Command::new(tools.jdk("java"));
    command.arg("-cp").arg(&tools.d8_jar);
    let min_api = tools.min_api.to_string();
    match &kotlin {
        // R8: every class a plugin wrote or shipped kept whole, the Kotlin standard library
        // cut to what they reach.
        Some(kotlin) => {
            let mut rules =
                String::from("-dontobfuscate\n-dontoptimize\n-dontwarn **\n-ignorewarnings\n");
            for program in &programs {
                for class in crate::android_pack::zip::names(program)? {
                    if let Some(name) = class.strip_suffix(".class") {
                        if !name.starts_with("META-INF") && !name.ends_with("module-info") {
                            rules.push_str(&format!(
                                "-keep class {} {{ *; }}\n",
                                name.replace('/', ".")
                            ));
                        }
                    }
                }
            }
            let rules_file = work.join("keep.pro");
            std::fs::write(&rules_file, rules).map_err(|e| e.to_string())?;
            command
                .args([
                    "com.android.tools.r8.R8",
                    "--release",
                    "--min-api",
                    &min_api,
                    "--lib",
                ])
                .arg(&tools.android_jar)
                .arg("--pg-conf")
                .arg(&rules_file)
                .arg("--output")
                .arg(&out)
                .args(&programs)
                .arg(kotlin.join("lib").join("kotlin-stdlib.jar"));
            run(&mut command, "R8")?;
            if !dex_inputs.is_empty() {
                // The prebuilt dex files, merged with what R8 made.
                let shrunk = work.join("shrunk");
                std::fs::rename(&out, &shrunk).map_err(|e| e.to_string())?;
                std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                let mut merge = Command::new(tools.jdk("java"));
                merge
                    .arg("-cp")
                    .arg(&tools.d8_jar)
                    .args([
                        "com.android.tools.r8.D8",
                        "--release",
                        "--min-api",
                        &min_api,
                        "--lib",
                    ])
                    .arg(&tools.android_jar)
                    .arg("--output")
                    .arg(&out)
                    .args(read_dex_paths(&shrunk)?)
                    .args(&dex_inputs);
                run(&mut merge, "D8")?;
            }
        }
        None => {
            command
                .args([
                    "com.android.tools.r8.D8",
                    "--release",
                    "--min-api",
                    &min_api,
                    "--lib",
                ])
                .arg(&tools.android_jar)
                .arg("--output")
                .arg(&out)
                .args(&programs)
                .args(&dex_inputs);
            run(&mut command, "D8")?;
        }
    }
    let dex = read_dex(&out)?;
    std::fs::write(work.join("fingerprint"), fingerprint).map_err(|e| e.to_string())?;
    Ok(dex)
}

/// An `.aar`'s `classes.jar`, unpacked into `dir`; a `.jar` as it is.
fn classes_jar(file: &Path, dir: &Path) -> Result<PathBuf, String> {
    if file.extension().is_none_or(|e| e != "aar") {
        return Ok(file.to_path_buf());
    }
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let unpacked = dir.join(&stem);
    // The system's unpacker takes a zip by its extension.
    let copy = dir.join(format!("{stem}.zip"));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::copy(file, &copy).map_err(|e| format!("{}: {e}", file.display()))?;
    crate::setup::extract(&copy, &unpacked)?;
    let jar = unpacked.join("classes.jar");
    if jar.is_file() {
        Ok(jar)
    } else {
        Err(format!("{} has no classes.jar", file.display()))
    }
}

/// The dex files in `dir`, in the order the package numbers them.
fn read_dex_paths(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    for n in 1.. {
        let name = if n == 1 {
            "classes.dex".to_string()
        } else {
            format!("classes{n}.dex")
        };
        let path = dir.join(name);
        if !path.is_file() {
            break;
        }
        found.push(path);
    }
    if found.is_empty() {
        return Err(format!("{} holds no classes.dex", dir.display()));
    }
    Ok(found)
}

fn read_dex(dir: &Path) -> Result<Vec<Vec<u8>>, String> {
    read_dex_paths(dir)?
        .iter()
        .map(|p| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display())))
        .collect()
}

/// What the code is made from, as text: every input's path, size and time, and the tools.
fn fingerprint(inputs: &[PathBuf], tools: &Tools, kotlin: Option<&Path>) -> String {
    let mut text = format!(
        "{}\n{}\n{}\n{}\n{:?}\n",
        tools.java_home.display(),
        tools.d8_jar.display(),
        tools.android_jar.display(),
        tools.min_api,
        kotlin
    );
    for input in inputs {
        let meta = std::fs::metadata(input).ok();
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        text.push_str(&format!(
            "{} {} {modified}\n",
            input.display(),
            meta.map(|m| m.len()).unwrap_or(0)
        ));
    }
    text
}

/// The files below `dir` with one of `extensions`, sorted.
fn files_below(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path
                .extension()
                .is_some_and(|e| extensions.iter().any(|x| e == *x))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn join_paths(paths: &[PathBuf]) -> std::ffi::OsString {
    std::env::join_paths(paths).unwrap_or_default()
}

fn run(command: &mut Command, what: &str) -> Result<(), String> {
    let output = command
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("could not run {what}: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{what} failed:\n{}{}",
            String::from_utf8_lossy(&output.stderr).trim(),
            String::from_utf8_lossy(&output.stdout).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(name: &str, manifest: &[&str], application: &[&str], permissions: &[&str]) -> Plugin {
        let mut plugin = Plugin {
            name: name.into(),
            version: "0.1.0".into(),
            ..Plugin::default()
        };
        plugin.android.manifest = manifest.iter().map(|s| s.to_string()).collect();
        plugin.android.application = application.iter().map(|s| s.to_string()).collect();
        plugin.android.permissions = permissions.iter().map(|s| s.to_string()).collect();
        plugin
    }

    const WRITTEN: &str = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.acme.app"><uses-permission android:name="android.permission.INTERNET"/><application android:hasCode="true"><activity android:name="dev.frus.FrusActivity"></activity></application></manifest>"#;

    #[test]
    fn every_plugin_s_entries_reach_the_manifest_once() {
        let ping = plugin(
            "ping",
            &[
                r#"<uses-feature android:name="android.hardware.bluetooth" android:required="false"/>"#,
            ],
            &[
                r#"<receiver android:name="com.acme.ping.PingReceiver"
                           android:exported="false">
                   <intent-filter><action android:name="com.acme.PING"/></intent-filter>
                 </receiver>"#,
                r#"<provider android:name="com.acme.ping.Files" android:authorities="${applicationId}.ping"/>"#,
            ],
            &[
                "android.permission.BLUETOOTH_CONNECT",
                "android.permission.INTERNET",
            ],
        );
        let other = plugin(
            "other",
            &[],
            &[
                r#"<receiver android:name="com.acme.ping.PingReceiver" android:exported="false"> <intent-filter><action android:name="com.acme.PING"/></intent-filter> </receiver>"#,
            ],
            &["android.permission.BLUETOOTH_CONNECT"],
        );
        let merged = merge(&[other, ping], "com.acme.app").unwrap();
        assert_eq!(
            merged.permissions,
            [
                "android.permission.BLUETOOTH_CONNECT",
                "android.permission.INTERNET"
            ]
        );
        assert_eq!(
            merged.entries.len(),
            3,
            "the same receiver, written two ways, is one"
        );
        let patched = apply(WRITTEN, &merged).unwrap();
        assert_eq!(patched.matches("android.permission.INTERNET").count(), 1);
        assert_eq!(patched.matches("BLUETOOTH_CONNECT").count(), 1);
        let application = patched.find("<application").unwrap();
        assert!(patched.find("BLUETOOTH_CONNECT").unwrap() < application);
        assert!(patched.find("<uses-feature").unwrap() < application);
        let receiver = patched.find("<receiver").unwrap();
        assert!(receiver > patched.find("dev.frus.FrusActivity").unwrap());
        assert!(receiver < patched.find("</application>").unwrap());
        assert!(patched.contains(r#"<receiver android:name="com.acme.ping.PingReceiver" android:exported="false"> <intent-filter><action android:name="com.acme.PING"/></intent-filter> </receiver>"#), "{patched}");
        assert!(patched.contains(r#"android:authorities="com.acme.app.ping""#));
        // Applied again, nothing more.
        assert_eq!(apply(&patched, &merged).unwrap(), patched);
    }

    #[test]
    fn two_plugins_declaring_one_element_differently_stop_the_build() {
        let a = plugin(
            "a-plugin",
            &[],
            &[r#"<meta-data android:name="com.acme.key" android:value="1"/>"#],
            &[],
        );
        let b = plugin(
            "b-plugin",
            &[],
            &[r#"<meta-data android:name="com.acme.key" android:value="2"/>"#],
            &[],
        );
        let error = merge(&[a.clone(), b.clone()], "x").unwrap_err();
        assert!(
            error.contains(
                "two plugins declare <meta-data android:name=\"com.acme.key\"> differently"
            ),
            "{error}"
        );
        assert!(
            error.contains(
                "a-plugin 0.1.0: <meta-data android:name=\"com.acme.key\" android:value=\"1\"/>"
            ),
            "{error}"
        );
        assert!(
            error.contains(
                "b-plugin 0.1.0: <meta-data android:name=\"com.acme.key\" android:value=\"2\"/>"
            ),
            "{error}"
        );
        assert!(error.contains("`application`"), "{error}");
        // The application's own declaration chooses.
        let mut app = plugin(
            "app",
            &[],
            &[r#"<meta-data android:name="com.acme.key" android:value="3"/>"#],
            &[],
        );
        app.is_app = true;
        let merged = merge(&[a.clone(), app], "x").unwrap();
        assert_eq!(merged.entries.len(), 1);
        assert!(merged.entries[0].xml.contains("android:value=\"3\""));
        // And so does the manifest cargo-apk wrote from the application's own tables.
        let merged = merge(&[a], "x").unwrap();
        let written = WRITTEN.replace(
            "</application>",
            r#"<meta-data android:name="com.acme.key" android:value="0"/></application>"#,
        );
        assert_eq!(apply(&written, &merged).unwrap(), written);
    }

    #[test]
    fn a_permission_written_as_an_element_is_the_element_s() {
        let a = plugin(
            "a",
            &[
                r#"<uses-permission android:name="android.permission.BLUETOOTH" android:maxSdkVersion="30"/>"#,
            ],
            &[],
            &[],
        );
        let b = plugin("b", &[], &[], &["android.permission.BLUETOOTH"]);
        let merged = merge(&[a, b], "x").unwrap();
        assert!(merged.permissions.is_empty());
        let patched = apply(WRITTEN, &merged).unwrap();
        assert_eq!(patched.matches("android.permission.BLUETOOTH\"").count(), 1);
        assert!(patched.contains("android:maxSdkVersion=\"30\""));
    }

    #[test]
    fn an_entry_must_be_one_element_of_its_level() {
        let p = plugin("p", &[], &[], &[]);
        let error = |raw: &str, level| entry(raw, level, "x", &p).unwrap_err();
        assert!(error("service", Level::Application).contains("must start with `<`"));
        assert!(error("<service android:name=\"a.B\"/>", Level::Manifest)
            .contains("it goes in `application`"));
        assert!(
            error("<uses-feature android:name=\"a\"/>", Level::Application)
                .contains("it goes in `manifest`")
        );
        assert!(
            error("<application/>", Level::Application).contains("not an element of <application>")
        );
        assert!(error("<service android:name=\"a.B\">", Level::Application)
            .contains("one whole element"));
        assert!(error(
            "<service android:name=\"a.B\"/><service/>",
            Level::Application
        )
        .contains("one whole element"));
        let ok = entry(
            "<queries><package android:name=\"com.x\"/></queries>",
            Level::Manifest,
            "x",
            &p,
        )
        .unwrap();
        assert_eq!(ok.tag, "queries");
        assert_eq!(ok.name, None);
        // `<queries>` blocks have no name: each distinct one is kept.
        let q1 = plugin(
            "q1",
            &["<queries><package android:name=\"com.x\"/></queries>"],
            &[],
            &[],
        );
        let q2 = plugin(
            "q2",
            &["<queries><package android:name=\"com.y\"/></queries>"],
            &[],
            &[],
        );
        assert_eq!(merge(&[q1.clone(), q2, q1], "x").unwrap().entries.len(), 2);
    }

    #[test]
    fn an_element_is_found_by_its_tag_and_name() {
        let xml = r#"<services android:name="a.B"/><service android:exported="false" android:name="a.C"/>"#;
        assert!(!has_element(xml, "service", "a.B"));
        assert!(has_element(xml, "service", "a.C"));
        assert!(!has_element(xml, "receiver", "a.C"));
    }
}

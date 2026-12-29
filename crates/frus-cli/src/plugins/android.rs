// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The plugins' Android side** (milestone 862): their manifest entries merged into the
//! package's manifest, and their Java, Kotlin, dex and jars compiled into the package's code.
//!
//! The manifest is merged by element, read as XML: an element is known by its tag and its
//! `android:name`, and two declarations mean the same when they have the same attributes and
//! children, whatever their quotes, spacing or attribute order. The application's own
//! declarations are taken first and win: those of its `Cargo.toml` table, and those already in
//! the manifest cargo-apk writes from its `[package.metadata.android]`. The same element
//! declared twice is taken once. Two plugins declaring it differently stop the build, naming
//! both, unless the application declares it. A permission is the widest declared: one without
//! `maxSdkVersion` over one with, a higher one over a lower. `${applicationId}` in an entry is
//! the application's id, for a provider's authority.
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

use super::xml::{self, Element};
use super::{who, Plugin};

/// Where an entry goes in the manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    /// Under `<manifest>`, before `<application>`.
    Manifest,
    /// Under `<application>`.
    Application,
}

impl Level {
    fn key(self) -> &'static str {
        match self {
            Level::Manifest => "manifest",
            Level::Application => "application",
        }
    }
}

pub(crate) const MANIFEST_TAGS: &[&str] = &[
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

pub(crate) const APPLICATION_TAGS: &[&str] = &[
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

const PERMISSION: &str = "uses-permission";
const MAX_SDK: &str = "android:maxSdkVersion";

/// One manifest element a plugin declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub level: Level,
    pub tag: String,
    /// Its `android:name`, which makes two declarations the same element.
    pub name: Option<String>,
    /// The element as written into the manifest: [`Element::canonical`], `${applicationId}`
    /// replaced.
    pub xml: String,
    /// Who declared it, for messages.
    pub from: String,
    pub from_app: bool,
}

impl Entry {
    /// The API level a permission stops at; None when it does not stop.
    fn max_sdk(&self) -> Option<u32> {
        max_sdk_of(&xml::one(&self.xml).ok()?)
    }

    fn same_element(&self, other: &Entry) -> bool {
        self.level == other.level
            && self.tag == other.tag
            && match (&self.name, &other.name) {
                (Some(a), Some(b)) => a == b,
                (None, None) => self.xml == other.xml,
                _ => false,
            }
    }
}

fn max_sdk_of(element: &Element) -> Option<u32> {
    element.attribute(MAX_SDK)?.trim().parse().ok()
}

/// Whether permission `a` reaches further than `b`: no limit beats any, a higher one a lower.
fn wider(a: Option<u32>, b: Option<u32>) -> bool {
    match (a, b) {
        (None, Some(_)) => true,
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Two plugins that declare one element differently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Conflict {
    pub first: Entry,
    pub second: Entry,
}

impl Conflict {
    pub(crate) fn message(&self) -> String {
        let (first, second) = (&self.first, &self.second);
        format!(
            "two plugins declare <{} android:name=\"{}\"> differently:\n  {}: {}\n  {}: {}\n\
             The application chooses by declaring it in its own [{}.android] `{}`.",
            first.tag,
            first.name.as_deref().unwrap_or_default(),
            first.from,
            first.xml,
            second.from,
            second.xml,
            super::SECTION,
            first.level.key()
        )
    }
}

/// What every plugin declares for the manifest, merged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Merged {
    pub entries: Vec<Entry>,
    /// What two plugins declare differently: the build stops unless the manifest cargo-apk
    /// writes from the application's own tables declares the element ([`apply`]).
    pub conflicts: Vec<Conflict>,
}

/// Reads one entry: a single element, of a tag that belongs at `level`.
pub(crate) fn entry(raw: &str, level: Level, app_id: &str, from: &Plugin) -> Result<Entry, String> {
    let text = raw.replace("${applicationId}", app_id);
    let shown = super::collapse(&text);
    let bad = |why: &str| {
        format!(
            "{} declares the manifest entry `{shown}`, which {why}",
            who(from)
        )
    };
    let element = xml::one(&text).map_err(|why| bad(&format!("is not one element: {why}")))?;
    let tag = element.name.clone();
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
    Ok(Entry {
        level,
        name: element.attribute("android:name").map(str::to_string),
        tag,
        xml: element.canonical(),
        from: who(from),
        from_app: from.is_app,
    })
}

/// `ours`, with what `theirs` adds to it, as Android's manifest merger does for a library's
/// element: the attributes and children `ours` does not have. Firebase's libraries each declare
/// one service, with a `<meta-data>` of their own in it.
fn united(ours: &str, theirs: &str) -> Result<String, String> {
    let (mut ours, theirs) = (xml::one(ours)?, xml::one(theirs)?);
    fn add(ours: &mut Element, theirs: Element) {
        for (name, value) in theirs.attributes {
            if ours.attribute(&name).is_none() {
                ours.attributes.push((name, value));
            }
        }
        for child in theirs.children {
            let same = ours.children.iter_mut().find(|c| {
                c.name == child.name
                    && match (c.attribute("android:name"), child.attribute("android:name")) {
                        (Some(a), Some(b)) => a == b,
                        (None, None) => c.canonical() == child.canonical(),
                        _ => false,
                    }
            });
            match same {
                Some(same) => add(same, child),
                None => ours.children.push(child),
            }
        }
    }
    add(&mut ours, theirs);
    Ok(ours.canonical())
}

/// Every plugin's manifest declarations, merged: the application's first, then the plugins'.
/// A mistake in an entry is an error; what two plugins declare differently is kept in
/// [`Merged::conflicts`], for [`apply`] to judge against the application's manifest.
pub(crate) fn merge(plugins: &[Plugin], app_id: &str) -> Result<Merged, String> {
    let mut merged = Merged::default();
    let ordered = plugins
        .iter()
        .filter(|p| p.is_app)
        .chain(plugins.iter().filter(|p| !p.is_app));
    for plugin in ordered {
        let a = &plugin.android;
        let permissions = a
            .permissions
            .iter()
            .map(|p| format!("<{PERMISSION} android:name=\"{p}\"/>"));
        let declared = permissions
            .map(|raw| entry(&raw, Level::Manifest, app_id, plugin))
            .chain(
                a.manifest
                    .iter()
                    .map(|raw| entry(raw, Level::Manifest, app_id, plugin)),
            )
            .chain(
                a.application
                    .iter()
                    .map(|raw| entry(raw, Level::Application, app_id, plugin)),
            )
            // The class answering the plugin's named calls, for the runtime to find
            // (milestone 863).
            .chain(a.handler.iter().map(|handler| {
                entry(
                    &handler_meta_data(&plugin.name, handler),
                    Level::Application,
                    app_id,
                    plugin,
                )
            }));
        let mut declared: Vec<Result<Entry, String>> = declared.collect();
        // The manifests of the Android libraries it ships (milestone 884), after its own
        // declarations: what the plugin or the application declares of the same element wins.
        let first_library = declared.len();
        for jar in a.jars.iter().filter(|j| super::aar::is_aar(j)) {
            let library = super::aar::open(&plugin.root.join(jar))?;
            let (top, application) = library.declarations()?;
            declared.extend(
                top.iter()
                    .map(|raw| entry(raw, Level::Manifest, app_id, plugin)),
            );
            declared.extend(
                application
                    .iter()
                    .map(|raw| entry(raw, Level::Application, app_id, plugin)),
            );
        }
        for (index, new) in declared.into_iter().enumerate() {
            let new = new?;
            let Some(at) = merged.entries.iter().position(|old| old.same_element(&new)) else {
                merged.entries.push(new);
                continue;
            };
            let old = &merged.entries[at];
            if index >= first_library {
                // A library's word never contradicts a plugin's, nor another library's: it
                // adds to it, and of a permission the widest is taken.
                if new.tag != PERMISSION {
                    merged.entries[at].xml = united(&old.xml, &new.xml)?;
                } else if plugin.android.shrunk && wider(new.max_sdk(), old.max_sdk()) {
                    merged.entries[at] = new;
                }
                continue;
            }
            if old.xml == new.xml || old.from_app {
                continue;
            }
            if new.tag == PERMISSION {
                let (theirs, ours) = (old.max_sdk(), new.max_sdk());
                if wider(ours, theirs) {
                    merged.entries[at] = new;
                    continue;
                }
                if wider(theirs, ours) {
                    continue;
                }
            }
            merged.conflicts.push(Conflict {
                first: old.clone(),
                second: new,
            });
        }
    }
    Ok(merged)
}

/// The `<meta-data>` naming plugin `name`'s handler class, which the plugin runtime
/// (`dev.frus.plugin.PluginRuntime`) reads to make it.
pub(crate) fn handler_meta_data(name: &str, handler: &str) -> String {
    format!("<meta-data android:name=\"{RUNTIME_META_DATA}{name}\" android:value=\"{handler}\"/>")
}

/// The prefix of the meta-data naming each plugin's handler: `PluginRuntime.META_DATA`.
const RUNTIME_META_DATA: &str = "dev.frus.plugin.";

/// The plugin runtime's Java (milestone 863): what a plugin's handler extends and what Rust
/// calls. Compiled into every package with plugin code, beside the plugins'.
pub(crate) const RUNTIME: &[(&str, &str)] = &[
    (
        "Answer.java",
        include_str!("../../java/dev/frus/plugin/Answer.java"),
    ),
    (
        "Emitter.java",
        include_str!("../../java/dev/frus/plugin/Emitter.java"),
    ),
    (
        "Encoder.java",
        include_str!("../../java/dev/frus/plugin/Encoder.java"),
    ),
    (
        "FrusPlugin.java",
        include_str!("../../java/dev/frus/plugin/FrusPlugin.java"),
    ),
    (
        "Headless.java",
        include_str!("../../java/dev/frus/plugin/Headless.java"),
    ),
    (
        "PluginCall.java",
        include_str!("../../java/dev/frus/plugin/PluginCall.java"),
    ),
    (
        "PluginCodec.java",
        include_str!("../../java/dev/frus/plugin/PluginCodec.java"),
    ),
    (
        "PluginEventSink.java",
        include_str!("../../java/dev/frus/plugin/PluginEventSink.java"),
    ),
    (
        "PluginResult.java",
        include_str!("../../java/dev/frus/plugin/PluginResult.java"),
    ),
    (
        "PluginRuntime.java",
        include_str!("../../java/dev/frus/plugin/PluginRuntime.java"),
    ),
    (
        "PluginValues.java",
        include_str!("../../java/dev/frus/plugin/PluginValues.java"),
    ),
];

/// The manifest's root and its `<application>`.
fn manifest_parts(manifest: &str) -> Result<(Element, Element), String> {
    let root = xml::parse(manifest)
        .map_err(|why| format!("the manifest cannot be read: {why}"))?
        .into_iter()
        .find(|e| e.name == "manifest")
        .ok_or("the manifest has no <manifest>")?;
    let application = root
        .children
        .iter()
        .find(|e| e.name == "application")
        .cloned()
        .ok_or("the manifest has no <application>")?;
    Ok((root, application))
}

/// The element at `level` of the manifest (a direct child of `<manifest>` or of
/// `<application>`, never one nested deeper) that is the same element as `entry`.
fn existing<'a>(root: &'a Element, application: &'a Element, entry: &Entry) -> Option<&'a Element> {
    let children = match entry.level {
        Level::Manifest => &root.children,
        Level::Application => &application.children,
    };
    children.iter().find(|e| {
        e.name == entry.tag
            && match &entry.name {
                Some(name) => e.attribute("android:name") == Some(name),
                None => e.canonical() == entry.xml,
            }
    })
}

/// `manifest` with the merged declarations added: manifest-level elements before
/// `<application`, the rest before `</application>`. What the manifest already has (the
/// application's own, written by cargo-apk) is left as it is, except a permission a plugin
/// needs wider, which is widened. A conflict the manifest does not settle is an error.
pub(crate) fn apply(manifest: &str, merged: &Merged) -> Result<String, String> {
    let (root, application) = manifest_parts(manifest)?;
    let unsettled: Vec<String> = merged
        .conflicts
        .iter()
        .filter(|c| existing(&root, &application, &c.first).is_none())
        .map(Conflict::message)
        .collect();
    if !unsettled.is_empty() {
        return Err(unsettled.join("\n\n"));
    }
    // Edits as (start, end, text), applied from the last.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut outside = String::new();
    let mut inside = String::new();
    for entry in &merged.entries {
        match existing(&root, &application, entry) {
            Some(present) => {
                if entry.tag == PERMISSION && wider(entry.max_sdk(), max_sdk_of(present)) {
                    edits.push((present.start, present.end, entry.xml.clone()));
                }
            }
            None => match entry.level {
                Level::Manifest => outside.push_str(&entry.xml),
                Level::Application => inside.push_str(&entry.xml),
            },
        }
    }
    if !outside.is_empty() {
        edits.push((application.start, application.start, outside));
    }
    if !inside.is_empty() {
        let closing = "</application>";
        let text = &manifest[application.start..application.end];
        if !text.ends_with(closing) {
            return Err("the manifest's <application> has no closing tag".into());
        }
        let at = application.end - closing.len();
        edits.push((at, at, inside));
    }
    edits.sort_by_key(|(start, _, _)| std::cmp::Reverse(*start));
    let mut xml = manifest.to_string();
    for (start, end, text) in edits {
        xml.replace_range(start..end, &text);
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
    /// The machine's: the JDK, the SDK's newest build tools, the platform the package targets,
    /// and the oldest Android the application runs on (its `min_sdk_version`).
    pub(crate) fn find(target_sdk: u32, min_sdk: u32) -> Result<Tools, String> {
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
            min_api: min_sdk,
        };
        for file in [&tools.d8_jar, &tools.android_jar] {
            if !file.is_file() {
                return Err(format!("the Android SDK lacks {}", file.display()));
            }
        }
        Ok(tools)
    }

    pub(crate) fn jdk(&self, name: &str) -> PathBuf {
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
            inputs.extend(files_below(&dir, &["java", "kt"])?);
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
    let mut fingerprint = fingerprint(&inputs, tools, kotlin.as_deref());
    // What the shrinking depends on beside the files.
    for plugin in with_code.iter().filter(|p| p.android.shrunk) {
        fingerprint.push_str(&super::fnv(&format!("{KEEP}{}", plugin.android.keep)));
    }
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
            .filter(|p| !p.android.shrunk)
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;

    // The plugin runtime first: every plugin's code compiles against it.
    let runtime = runtime_classes(tools, work)?;
    let mut programs: Vec<PathBuf> = vec![runtime.jar];
    // Each plugin's sources, compiled against the platform, the runtime and its own libraries.
    let mut dex_inputs: Vec<PathBuf> = Vec::new();
    // The libraries named by their coordinates, which every plugin's code may use and which are
    // cut to what is reached (milestone 1031).
    let mut shrunk: Vec<PathBuf> = Vec::new();
    for plugin in with_code.iter().filter(|p| p.android.shrunk) {
        for jar in &plugin.android.jars {
            shrunk.extend(code_jars(&plugin.root.join(jar))?);
        }
    }
    let library_rules = library_rules(&with_code, &shrunk, tools, work)?;
    for (index, plugin) in with_code.iter().enumerate() {
        let a = &plugin.android;
        if a.shrunk {
            continue;
        }
        let mut classpath = vec![tools.android_jar.clone(), runtime.classes.clone()];
        classpath.extend(shrunk.iter().cloned());
        for jar in &a.jars {
            for jar in code_jars(&plugin.root.join(jar))? {
                classpath.push(jar.clone());
                programs.push(jar);
            }
        }
        dex_inputs.extend(a.dex.iter().map(|d| plugin.root.join(d)));
        let mut java: Vec<PathBuf> = Vec::new();
        let mut kt: Vec<PathBuf> = Vec::new();
        for dir in a.java.iter().chain(&a.kotlin) {
            java.extend(files_below(&plugin.root.join(dir), &["java"])?);
            kt.extend(files_below(&plugin.root.join(dir), &["kt"])?);
        }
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
                .arg(join_paths(&classpath)?)
                // The sources, and the Java beside them which the Kotlin may call (read, not
                // compiled), in a file: a long list passes Windows' 32 KB command line.
                .arg(argfile(
                    &work.join(format!("kotlin{index}.args")),
                    &[kt.clone(), java.clone()].concat(),
                )?);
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
                )?)
                .arg(argfile(&work.join(format!("javac{index}.args")), &java)?);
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
    match kotlin.is_some() || !shrunk.is_empty() {
        // R8: every class a plugin wrote or shipped kept whole, the libraries it named and the
        // Kotlin standard library cut to what they reach.
        true => {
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
            if !shrunk.is_empty() {
                rules.push_str(KEEP);
            }
            if let Some(kotlin) = &kotlin {
                // One standard library: the compiler's, unless a library asks for a newer one.
                let named = |jar: &PathBuf| {
                    let name = jar.file_stem()?.to_str()?;
                    let version = name.strip_prefix("kotlin-stdlib-")?;
                    version
                        .starts_with(|c: char| c.is_ascii_digit())
                        .then(|| version.to_string())
                };
                let newest = shrunk.iter().find_map(named);
                if !newest.is_some_and(|v| crate::maven::newer(&v, crate::setup::KOTLIN_VERSION)) {
                    shrunk.retain(|jar| named(jar).is_none());
                    shrunk.push(kotlin.join("lib").join("kotlin-stdlib.jar"));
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
                .arg(&rules_file);
            for file in &library_rules {
                command.arg("--pg-conf").arg(file);
            }
            // In a file, one a line: a vendor's library may bring a hundred others.
            let list: String = programs
                .iter()
                .chain(&shrunk)
                .map(|jar| format!("{}\n", jar.display()))
                .collect();
            let listed = work.join("r8.args");
            std::fs::write(&listed, list).map_err(|e| format!("{}: {e}", listed.display()))?;
            let mut from = std::ffi::OsString::from("@");
            from.push(&listed);
            command.arg("--output").arg(&out).arg(from);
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
        false => {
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

/// What every shrunk library needs kept, whatever its own rules say: what Android's build tools
/// keep of any application. The rules are R8's own (`proguard-android.txt`).
const KEEP: &str = "\
-keepattributes Signature,InnerClasses,EnclosingMethod,Exceptions,RuntimeVisibleAnnotations,RuntimeVisibleParameterAnnotations,AnnotationDefault
-keepclasseswithmembernames,includedescriptorclasses class * { native <methods>; }
-keepclassmembers enum * { public static **[] values(); public static ** valueOf(java.lang.String); }
-keepclassmembers class * implements android.os.Parcelable { public static final ** CREATOR; }
-keepclassmembers class * { @android.webkit.JavascriptInterface <methods>; }
-keep @androidx.annotation.Keep class * { *; }
-keepclassmembers class * { @androidx.annotation.Keep *; }
";

/// The keep rules of the libraries in `shrunk`, as files: each library's own, what the manifest
/// names of them, and what frus's own features call (`keep`).
fn library_rules(
    with_code: &[&Plugin],
    shrunk: &[PathBuf],
    tools: &Tools,
    work: &Path,
) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut named = String::new();
    for plugin in with_code.iter().filter(|p| p.android.shrunk) {
        named.push_str(&plugin.android.keep);
        for jar in plugin.android.jars.iter().filter(|j| super::aar::is_aar(j)) {
            let library = super::aar::open(&plugin.root.join(jar))?;
            files.extend(library.keep_rules());
            // The system makes these by name.
            for text in library.declarations()?.1 {
                let element = xml::one(&text)?;
                if matches!(
                    element.name.as_str(),
                    "activity" | "service" | "receiver" | "provider"
                ) {
                    if let Some(name) = element.attribute("android:name") {
                        named.push_str(&format!("-keep class {name} {{ <init>(); }}\n"));
                    }
                }
            }
        }
    }
    // A jar carries its rules inside.
    for (index, jar) in shrunk.iter().enumerate() {
        let names = crate::android_pack::zip::names(jar)?;
        let below = |folder: &str| -> Vec<String> {
            names
                .iter()
                .filter(|n| n.starts_with(folder) && !n.ends_with('/') && !n.contains("-upto-"))
                .cloned()
                .collect()
        };
        let mut rules = below("META-INF/com.android.tools/r8");
        if rules.is_empty() {
            rules = below("META-INF/proguard/");
        }
        if rules.is_empty() {
            continue;
        }
        let dir = work.join("rules").join(index.to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut command = Command::new(tools.jdk("jar"));
        command.arg("xf").arg(jar).args(&rules).current_dir(&dir);
        run(&mut command, "jar")?;
        files.extend(rules.iter().map(|r| dir.join(r)).filter(|f| f.is_file()));
    }
    if !named.is_empty() {
        let file = work.join("libraries.pro");
        std::fs::write(&file, named).map_err(|e| format!("{}: {e}", file.display()))?;
        files.push(file);
    }
    Ok(files)
}

/// The plugin runtime, compiled: its classes (for the plugins' class path) and its jar (for
/// the dex).
struct Runtime {
    classes: PathBuf,
    jar: PathBuf,
}

fn runtime_classes(tools: &Tools, work: &Path) -> Result<Runtime, String> {
    let sources = work
        .join("runtime-src")
        .join("dev")
        .join("frus")
        .join("plugin");
    std::fs::create_dir_all(&sources).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for (name, text) in RUNTIME {
        let file = sources.join(name);
        std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        files.push(file);
    }
    let classes = work.join("runtime-classes");
    std::fs::create_dir_all(&classes).map_err(|e| e.to_string())?;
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
        .arg(&tools.android_jar)
        .arg(argfile(&work.join("runtime.args"), &files)?);
    run(&mut command, "javac, for frus's plugin runtime")?;
    let jar = work.join("runtime.jar");
    let mut command = Command::new(tools.jdk("jar"));
    command.arg("cf").arg(&jar).arg("-C").arg(&classes).arg(".");
    run(&mut command, "jar")?;
    Ok(Runtime { classes, jar })
}

/// The code of a library a plugin ships: a `.jar` as it is; an `.aar`'s `classes.jar` and the
/// jars it carries in `libs/` (milestone 884).
pub(crate) fn code_jars(file: &Path) -> Result<Vec<PathBuf>, String> {
    if !super::aar::is_aar(file) {
        return Ok(vec![file.to_path_buf()]);
    }
    Ok(super::aar::open(file)?.jars())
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
    // The runtime frus ships: a new frus with a changed runtime compiles again.
    for (name, source) in RUNTIME {
        text.push_str(&format!("runtime {name} {}\n", crate::plugins::fnv(source)));
    }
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
pub(crate) fn files_below(dir: &Path, extensions: &[&str]) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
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
    Ok(found)
}

fn join_paths(paths: &[PathBuf]) -> Result<std::ffi::OsString, String> {
    std::env::join_paths(paths)
        .map_err(|e| format!("a class path cannot hold one of these paths ({e}): {paths:?}"))
}

/// `@file`, the file listing `paths` for javac or the Kotlin compiler: each quoted, with `/`
/// for separators (a `\` inside quotes is an escape to both).
fn argfile(file: &Path, paths: &[PathBuf]) -> Result<std::ffi::OsString, String> {
    let mut text = String::new();
    for path in paths {
        let path = path.to_string_lossy().replace('\\', "/");
        if path.contains('"') {
            return Err(format!("{path}: a source's path cannot hold a quote"));
        }
        text.push_str(&format!("\"{path}\"\n"));
    }
    std::fs::write(file, text).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut arg = std::ffi::OsString::from("@");
    arg.push(file);
    Ok(arg)
}

pub(crate) fn run(command: &mut Command, what: &str) -> Result<(), String> {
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

    fn app(manifest: &[&str], application: &[&str], permissions: &[&str]) -> Plugin {
        let mut app = plugin("app", manifest, application, permissions);
        app.is_app = true;
        app
    }

    /// Milestone 884: an Android library's manifest joins the plugin's declarations, its class
    /// names made whole, after what the plugin and the application declare themselves.
    #[test]
    fn a_library_s_manifest_is_merged_with_the_plugin_s() {
        let dir = std::env::temp_dir().join(format!("frus-aar-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        super::super::aar::tests::make(
            &dir.join("libs/scan.aar"),
            &[(
                "AndroidManifest.xml",
                super::super::aar::tests::MANIFEST.as_bytes(),
            )],
        );
        let mut scan = plugin(
            "scan",
            &[],
            // The plugin declares the provider itself: its own wins over the library's.
            &[
                r#"<provider android:name="com.acme.scan.Files" android:authorities="${applicationId}.files" android:exported="false"/>"#,
            ],
            &[],
        );
        scan.root = dir.clone();
        scan.android.jars = vec!["libs/scan.aar".into()];
        let merged = merge(&[scan], "com.acme.app").unwrap();
        let xml: Vec<&str> = merged.entries.iter().map(|e| e.xml.as_str()).collect();
        assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
        for wanted in [
            "android.permission.CAMERA",
            "android.hardware.camera",
            r#"android:name="com.acme.scan.ScanActivity""#,
            r#"android:name="com.acme.scan.Uploader""#,
            "com.acme.app.files",
        ] {
            assert!(xml.iter().any(|x| x.contains(wanted)), "{wanted}: {xml:#?}");
        }
        // The library's own provider, with its `${applicationId}.scan`, yielded to the plugin's.
        assert!(
            !xml.iter().any(|x| x.contains("com.acme.app.scan")),
            "{xml:#?}"
        );
        // `tools:node="remove"`: left out.
        assert!(!xml.iter().any(|x| x.contains("INTERNET")), "{xml:#?}");
        let applied = apply(WRITTEN, &merged).unwrap();
        assert!(applied.contains("com.acme.scan.ScanActivity"), "{applied}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Milestone 1031: the libraries a plugin names each add to one element, as Firebase's do to
    /// their service, without taking anything from it.
    #[test]
    fn libraries_add_to_the_element_they_share() {
        let joined = united(
            r#"<service android:name="a.S" android:exported="true"><meta-data android:name="one" android:value="1"/><intent-filter><action android:name="x"/></intent-filter></service>"#,
            r#"<service android:name="a.S" android:exported="false" android:directBootAware="true"><meta-data android:name="two" android:value="2"/><meta-data android:name="one" android:value="9"/><intent-filter><action android:name="x"/></intent-filter></service>"#,
        )
        .unwrap();
        let service = xml::one(&joined).unwrap();
        assert_eq!(service.attribute("android:exported"), Some("true"));
        assert_eq!(service.attribute("android:directBootAware"), Some("true"));
        assert_eq!(service.children.len(), 3, "{joined}");
        assert!(joined.contains(r#"android:name="two""#), "{joined}");
        assert!(!joined.contains(r#"android:value="9""#), "{joined}");

        let dir = std::env::temp_dir().join(format!("frus-aar-united-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let library = |name: &str, max: &str| {
            let manifest = format!(
                r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.acme.{name}">
<uses-permission android:name="android.permission.WAKE_LOCK"{max}/>
<application><service android:name="com.acme.Discovery"><meta-data android:name="{name}" android:value="r"/></service></application></manifest>"#
            );
            super::super::aar::tests::make(
                &dir.join(format!("{name}.aar")),
                &[("AndroidManifest.xml", manifest.as_bytes())],
            );
        };
        library("one", r#" android:maxSdkVersion="25""#);
        library("two", "");
        let mut carrier = plugin("libraries", &[], &[], &[]);
        carrier.root = dir.clone();
        carrier.android.jars = vec!["one.aar".into(), "two.aar".into()];
        carrier.android.shrunk = true;
        let merged = merge(&[carrier], "com.acme.app").unwrap();
        assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
        assert_eq!(merged.entries.len(), 2, "{:#?}", merged.entries);
        let xml: String = merged.entries.iter().map(|e| e.xml.as_str()).collect();
        assert!(!xml.contains("maxSdkVersion"), "the widest: {xml}");
        assert!(
            xml.contains(r#"android:name="one""#) && xml.contains(r#"android:name="two""#),
            "{xml}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    const WRITTEN: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.acme.app">
  <uses-permission android:name="android.permission.INTERNET"/>
  <application android:hasCode="true">
    <activity android:name="dev.frus.FrusActivity">
      <meta-data android:name="android.app.lib_name" android:value="app"/>
    </activity>
  </application>
</manifest>"#;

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
        // The same receiver, its attributes in another order and quoted otherwise.
        let other = plugin(
            "other",
            &[],
            &[
                r#"<receiver android:exported='false' android:name = "com.acme.ping.PingReceiver"><intent-filter><action android:name="com.acme.PING"/></intent-filter></receiver>"#,
            ],
            &["android.permission.BLUETOOTH_CONNECT"],
        );
        let merged = merge(&[other, ping], "com.acme.app").unwrap();
        assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
        assert_eq!(merged.entries.len(), 5, "{:#?}", merged.entries);
        let patched = apply(WRITTEN, &merged).unwrap();
        assert_eq!(patched.matches("android.permission.INTERNET").count(), 1);
        assert_eq!(patched.matches("BLUETOOTH_CONNECT").count(), 1);
        assert_eq!(patched.matches("<receiver").count(), 1);
        let application = patched.find("<application").unwrap();
        assert!(patched.find("BLUETOOTH_CONNECT").unwrap() < application);
        assert!(patched.find("<uses-feature").unwrap() < application);
        let receiver = patched.find("<receiver").unwrap();
        assert!(receiver > patched.find("</activity>").unwrap());
        assert!(receiver < patched.find("</application>").unwrap());
        assert!(patched.contains(r#"android:authorities="com.acme.app.ping""#));
        xml::parse(&patched).expect("the manifest stays well formed");
        // Applied again, nothing more.
        assert_eq!(apply(&patched, &merged).unwrap(), patched);
    }

    #[test]
    fn two_plugins_that_differ_stop_the_build_unless_the_application_chooses() {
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
        let merged = merge(&[a.clone(), b.clone()], "x").unwrap();
        assert_eq!(merged.conflicts.len(), 1);
        let error = apply(WRITTEN, &merged).unwrap_err();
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

        // A, B and the application, the application last as the walk orders them: its own
        // declaration settles it.
        let own = app(
            &[],
            &[r#"<meta-data android:name="com.acme.key" android:value="3"/>"#],
            &[],
        );
        let merged = merge(&[a.clone(), b.clone(), own], "x").unwrap();
        assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
        assert_eq!(merged.entries.len(), 1);
        assert!(merged.entries[0].xml.contains("android:value=\"3\""));
        assert!(apply(WRITTEN, &merged)
            .unwrap()
            .contains("android:value=\"3\""));

        // So does the manifest cargo-apk wrote from the application's own tables.
        let merged = merge(&[a, b], "x").unwrap();
        let written = WRITTEN.replace(
            "</application>",
            r#"<meta-data android:name="com.acme.key" android:value="0"/></application>"#,
        );
        assert_eq!(apply(&written, &merged).unwrap(), written);
    }

    #[test]
    fn the_widest_permission_wins() {
        let limited = |name: &str, max: u32| {
            plugin(
                name,
                &[&format!(
                    r#"<uses-permission android:name="android.permission.BLUETOOTH" android:maxSdkVersion="{max}"/>"#
                )],
                &[],
                &[],
            )
        };
        let open = plugin("open", &[], &[], &["android.permission.BLUETOOTH"]);
        for plugins in [
            vec![limited("a", 30), open.clone()],
            vec![open.clone(), limited("a", 30)],
        ] {
            let merged = merge(&plugins, "x").unwrap();
            assert!(merged.conflicts.is_empty());
            assert_eq!(merged.entries.len(), 1);
            assert_eq!(merged.entries[0].max_sdk(), None, "no limit beats any");
        }
        let merged = merge(&[limited("a", 28), limited("b", 30)], "x").unwrap();
        assert_eq!(merged.entries[0].max_sdk(), Some(30), "the higher limit");
        let merged = merge(&[limited("b", 30), limited("a", 28)], "x").unwrap();
        assert_eq!(merged.entries[0].max_sdk(), Some(30));

        // The manifest's own permission is widened when a plugin needs more of it.
        let written = WRITTEN.replace(
            r#"<uses-permission android:name="android.permission.INTERNET"/>"#,
            r#"<uses-permission android:name="android.permission.BLUETOOTH" android:maxSdkVersion="28"/>"#,
        );
        let patched = apply(&written, &merge(&[open], "x").unwrap()).unwrap();
        assert_eq!(
            patched.matches("android.permission.BLUETOOTH").count(),
            1,
            "{patched}"
        );
        assert!(!patched.contains("maxSdkVersion"), "{patched}");
        // And left alone when it already reaches as far.
        let patched = apply(&written, &merge(&[limited("a", 28)], "x").unwrap()).unwrap();
        assert_eq!(patched, written);
    }

    #[test]
    fn an_entry_must_be_one_element_of_its_level() {
        let p = plugin("p", &[], &[], &[]);
        let error = |raw: &str, level| entry(raw, level, "x", &p).unwrap_err();
        assert!(error("service", Level::Application).contains("is not one element"));
        assert!(error("<service android:name=\"a.B\"/>", Level::Manifest)
            .contains("it goes in `application`"));
        assert!(
            error("<uses-feature android:name=\"a\"/>", Level::Application)
                .contains("it goes in `manifest`")
        );
        assert!(
            error("<application/>", Level::Application).contains("not an element of <application>")
        );
        assert!(
            error("<service android:name=\"a.B\">", Level::Application).contains("never closed")
        );
        assert!(error(
            "<service android:name=\"a.B\"/><service/>",
            Level::Application
        )
        .contains("2 elements"));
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
    fn only_an_element_of_the_same_level_counts_as_present() {
        // The activity's own meta-data is not the application's.
        let p = plugin(
            "p",
            &[],
            &[r#"<meta-data android:name="android.app.lib_name" android:value="x"/>"#],
            &[],
        );
        let patched = apply(WRITTEN, &merge(&[p], "x").unwrap()).unwrap();
        assert_eq!(
            patched.matches("android.app.lib_name").count(),
            2,
            "{patched}"
        );
        let services = plugin("s", &[], &[r#"<service android:name="a.B"/>"#], &[]);
        let written = WRITTEN.replace(
            "</application>",
            r#"<services android:name="a.B"/></application>"#,
        );
        assert!(apply(&written, &merge(&[services], "x").unwrap())
            .unwrap()
            .contains("<service android:name=\"a.B\"/>"));
    }
}

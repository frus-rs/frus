// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Android libraries by their Maven coordinates** (milestone 1031): a plugin names the vendor's
//! library, `maven = ["com.google.firebase:firebase-messaging:24.1.2"]`, and the build fetches
//! it with everything it depends on, without Gradle.
//!
//! What the libraries ask for is resolved as Gradle does it, so a vendor's instructions hold:
//! each library's POM is read (its parents, properties and imported bills of materials), the
//! `compile` and `runtime` dependencies are followed, exclusions are honoured, and of two
//! versions of one library the newer is taken. Google's repository and Maven Central are looked
//! in, after those the plugin names (`repositories`).
//!
//! What is fetched is kept in `~/.frus/android/m2`, laid out as a repository, and never fetched
//! again: a published version never changes. The resolved libraries then go through the plugins'
//! build as one more plugin ([`with_libraries`]), whose code is cut to what is reached.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::plugins::xml::{self, Element};
use crate::plugins::{who, Plugin};

const GOOGLE: &str = "https://dl.google.com/dl/android/maven2";
const CENTRAL: &str = "https://repo.maven.apache.org/maven2";
/// The name of the plugin the resolved libraries are carried by.
pub(crate) const CARRIER: &str = "Maven libraries";

/// `group:name:version`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Coordinate {
    pub group: String,
    pub name: String,
    pub version: String,
}

impl std::fmt::Display for Coordinate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.group, self.name, self.version)
    }
}

impl Coordinate {
    pub(crate) fn new(group: &str, name: &str, version: &str) -> Self {
        Coordinate {
            group: group.into(),
            name: name.into(),
            version: version.into(),
        }
    }

    /// Reads `group:name:version`. A version that may change (`+`, `latest.release`, a
    /// `-SNAPSHOT`) is refused: two builds of one source would not hold the same code.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let parts: Vec<&str> = text.split(':').collect();
        let sound = |part: &str| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        };
        let [group, name, version] = parts[..] else {
            return Err("it is written group:name:version".into());
        };
        if version.contains('+') || version.starts_with("latest.") || version.ends_with("-SNAPSHOT")
        {
            return Err(format!(
                "its version, {version}, changes with time: name one that does not"
            ));
        }
        if ![group, name, version].into_iter().all(sound) || !starts_with_digit_or_letter(version) {
            return Err("it is written group:name:version".into());
        }
        Ok(Coordinate::new(group, name, version))
    }

    fn module(&self) -> Module {
        (self.group.clone(), self.name.clone())
    }

    /// The file `name-version.ext`, below a repository's root.
    fn path(&self, ext: &str) -> String {
        format!(
            "{}/{}/{v}/{}-{v}.{ext}",
            self.group.replace('.', "/"),
            self.name,
            self.name,
            v = self.version
        )
    }
}

fn starts_with_digit_or_letter(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphanumeric())
}

/// A library, whatever its version.
type Module = (String, String);

/// A dependency as a POM writes it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Dependency {
    group: String,
    name: String,
    version: Option<String>,
    scope: Option<String>,
    kind: Option<String>,
    classifier: Option<String>,
    optional: bool,
    excluded: BTreeSet<Module>,
}

/// A POM, its parents' part included.
#[derive(Clone, Debug, Default)]
struct Pom {
    packaging: String,
    properties: HashMap<String, String>,
    dependencies: Vec<Dependency>,
    /// The versions `dependencyManagement` gives, its imports' included.
    managed: BTreeMap<Module, Dependency>,
}

/// A library to put into the package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Library {
    pub coordinate: Coordinate,
    /// `aar`, `jar`, or `pom` for one that only names others.
    pub packaging: String,
}

/// The text of a POM, by its coordinate.
type Poms<'a> = &'a mut dyn FnMut(&Coordinate) -> Result<String, String>;

/// The text directly inside `element`, when it holds no element.
fn text_of(source: &str, element: &Element) -> String {
    let whole = &source[element.start..element.end];
    match (whole.find('>'), whole.rfind("</")) {
        (Some(open), Some(close)) if open < close => unescape(whole[open + 1..close].trim()),
        _ => String::new(),
    }
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn child<'a>(element: &'a Element, name: &str) -> Option<&'a Element> {
    element.children.iter().find(|c| c.name == name)
}

/// `text` with its `${...}` replaced, as deep as they go.
fn interpolate(text: &str, properties: &HashMap<String, String>) -> String {
    let mut out = text.to_string();
    for _ in 0..16 {
        let Some(start) = out.find("${") else { break };
        let Some(length) = out[start..].find('}') else {
            break;
        };
        let Some(value) = properties.get(&out[start + 2..start + length]) else {
            break;
        };
        out.replace_range(start..=start + length, value);
    }
    out
}

fn dependencies(source: &str, list: Option<&Element>) -> Vec<Dependency> {
    let Some(list) = list else { return Vec::new() };
    list.children
        .iter()
        .filter(|d| d.name == "dependency")
        .map(|d| {
            let text = |name: &str| child(d, name).map(|e| text_of(source, e));
            Dependency {
                group: text("groupId").unwrap_or_default(),
                name: text("artifactId").unwrap_or_default(),
                version: text("version").filter(|v| !v.is_empty()),
                scope: text("scope").filter(|v| !v.is_empty()),
                kind: text("type").filter(|v| !v.is_empty()),
                classifier: text("classifier").filter(|v| !v.is_empty()),
                optional: text("optional").is_some_and(|o| o == "true"),
                excluded: child(d, "exclusions")
                    .into_iter()
                    .flat_map(|e| &e.children)
                    .map(|e| {
                        let text = |name: &str| child(e, name).map(|c| text_of(source, c));
                        (
                            text("groupId").unwrap_or_else(|| "*".into()),
                            text("artifactId").unwrap_or_else(|| "*".into()),
                        )
                    })
                    .collect(),
            }
        })
        .collect()
}

/// The one version a POM's range allows that is surely published: `[1.2]` is 1.2, `[1.2,2.0)`
/// its lower end, `(,2.0]` its upper one.
fn settled(version: &str) -> String {
    let inner = version.trim_matches(|c| matches!(c, '[' | ']' | '(' | ')'));
    if inner == version {
        return version.to_string();
    }
    inner
        .split(',')
        .map(str::trim)
        .find(|end| !end.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// The POM of `coordinate`, with what its parents and the bills of materials it imports give.
fn read_pom(coordinate: &Coordinate, poms: Poms<'_>, depth: usize) -> Result<Pom, String> {
    if depth > 16 {
        return Err(format!("{coordinate}: its POM's parents never end"));
    }
    let source = poms(coordinate)?;
    let bad = |why: &str| format!("{coordinate}: its POM cannot be read: {why}");
    let source = source.trim_start_matches('\u{feff}').to_string();
    let project = xml::parse(&source)
        .map_err(|e| bad(&e))?
        .into_iter()
        .find(|e| e.name == "project")
        .ok_or_else(|| bad("it has no <project>"))?;
    let parent = match child(&project, "parent") {
        Some(parent) => {
            let text = |name: &str| child(parent, name).map(|e| text_of(&source, e));
            let of = Coordinate::new(
                &text("groupId").ok_or_else(|| bad("its parent has no groupId"))?,
                &text("artifactId").ok_or_else(|| bad("its parent has no artifactId"))?,
                &text("version").ok_or_else(|| bad("its parent has no version"))?,
            );
            let pom = read_pom(&of, poms, depth + 1)?;
            Some((of, pom))
        }
        None => None,
    };
    let mut pom = Pom {
        packaging: child(&project, "packaging")
            .map(|e| text_of(&source, e))
            .unwrap_or_else(|| "jar".into()),
        ..Pom::default()
    };
    let mut inherited = Vec::new();
    if let Some((of, parent)) = parent {
        pom.properties = parent.properties;
        pom.managed = parent.managed;
        inherited = parent.dependencies;
        for (key, value) in [
            ("groupId", &of.group),
            ("artifactId", &of.name),
            ("version", &of.version),
        ] {
            pom.properties
                .insert(format!("project.parent.{key}"), value.clone());
        }
    }
    for property in child(&project, "properties")
        .into_iter()
        .flat_map(|e| &e.children)
    {
        pom.properties
            .insert(property.name.clone(), text_of(&source, property));
    }
    for (key, value) in [
        ("groupId", &coordinate.group),
        ("artifactId", &coordinate.name),
        ("version", &coordinate.version),
    ] {
        for prefix in ["project", "pom"] {
            pom.properties
                .insert(format!("{prefix}.{key}"), value.clone());
        }
    }
    let written = |list: Option<&Element>, properties: &HashMap<String, String>| {
        let mut found = dependencies(&source, list);
        for d in &mut found {
            for text in [&mut d.group, &mut d.name] {
                *text = interpolate(text, properties);
            }
            for text in [&mut d.version, &mut d.scope, &mut d.kind, &mut d.classifier] {
                *text = text.as_deref().map(|t| interpolate(t, properties));
            }
        }
        found
    };
    let management = child(&project, "dependencyManagement").and_then(|e| child(e, "dependencies"));
    let mut imports = Vec::new();
    for d in written(management, &pom.properties) {
        if d.scope.as_deref() == Some("import") {
            imports.push(d);
        } else {
            pom.managed.insert((d.group.clone(), d.name.clone()), d);
        }
    }
    // What the POM and its parents say goes before what it imports.
    for d in imports {
        let Some(version) = &d.version else { continue };
        let of = Coordinate::new(&d.group, &d.name, &settled(version));
        for (module, given) in read_pom(&of, poms, depth + 1)?.managed {
            pom.managed.entry(module).or_insert(given);
        }
    }
    pom.dependencies = inherited;
    let own = written(child(&project, "dependencies"), &pom.properties);
    pom.dependencies.extend(own);
    Ok(pom)
}

/// Whether version `a` is newer than `b`, as Gradle orders them: part by part, a number after
/// a word, `1.0` after `1.0-rc1`, and `1.0.1` after `1.0`.
pub(crate) fn newer(a: &str, b: &str) -> bool {
    order(a, b) == std::cmp::Ordering::Greater
}

fn order(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    #[derive(PartialEq)]
    enum Part {
        Word(String),
        Number(u128),
    }
    fn parts(version: &str) -> Vec<Part> {
        let mut out = Vec::new();
        let mut current = String::new();
        let mut flush = |current: &mut String| {
            if current.is_empty() {
                return;
            }
            out.push(match current.parse() {
                Ok(number) => Part::Number(number),
                Err(_) => Part::Word(current.to_lowercase()),
            });
            current.clear();
        };
        for c in version.chars() {
            if matches!(c, '.' | '-' | '_' | '+') {
                flush(&mut current);
                continue;
            }
            let digit = current.ends_with(|l: char| l.is_ascii_digit());
            if !current.is_empty() && digit != c.is_ascii_digit() {
                flush(&mut current);
            }
            current.push(c);
        }
        flush(&mut current);
        out
    }
    /// How far along a word is: `dev` before any other, then `rc`, `snapshot`, `final`, `ga`,
    /// `release` and `sp`.
    fn rank(word: &str) -> usize {
        ["dev", "", "rc", "snapshot", "final", "ga", "release", "sp"]
            .iter()
            .position(|w| *w == word)
            .unwrap_or(1)
    }
    let (a, b) = (parts(a), parts(b));
    for index in 0..a.len().max(b.len()) {
        let ordering = match (a.get(index), b.get(index)) {
            (Some(Part::Number(x)), Some(Part::Number(y))) => x.cmp(y),
            (Some(Part::Word(x)), Some(Part::Word(y))) => {
                rank(x).cmp(&rank(y)).then_with(|| x.cmp(y))
            }
            (Some(Part::Number(_)), _) | (None, Some(Part::Word(_))) => Ordering::Greater,
            (_, Some(Part::Number(_))) | (Some(Part::Word(_)), None) => Ordering::Less,
            (None, None) => Ordering::Equal,
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}

fn is_excluded(module: &Module, excluded: &BTreeSet<Module>) -> bool {
    excluded.iter().any(|(group, name)| {
        (group == "*" || *group == module.0) && (name == "*" || *name == module.1)
    })
}

/// `roots` and all they need, one version of each, in the order they are met.
fn resolve(roots: &[Coordinate], poms: Poms<'_>) -> Result<Vec<Library>, String> {
    let mut read: HashMap<Coordinate, Pom> = HashMap::new();
    let mut taken: HashMap<Module, String> = HashMap::new();
    // Again from the roots each time a newer version was met: what an older one asked for may
    // no longer be needed. The versions only go up, so this ends.
    'again: loop {
        let mut met: Vec<Coordinate> = Vec::new();
        let mut seen: BTreeSet<(Module, BTreeSet<Module>)> = BTreeSet::new();
        let mut queue: std::collections::VecDeque<(Coordinate, BTreeSet<Module>)> = roots
            .iter()
            .map(|root| (root.clone(), BTreeSet::new()))
            .collect();
        while let Some((asked, excluded)) = queue.pop_front() {
            let module = asked.module();
            match taken.get(&module) {
                Some(version) if newer(&asked.version, version) => {
                    taken.insert(module, asked.version);
                    continue 'again;
                }
                Some(_) => {}
                None => {
                    taken.insert(module.clone(), asked.version.clone());
                }
            }
            if !seen.insert((module.clone(), excluded.clone())) {
                continue;
            }
            let coordinate = Coordinate {
                version: taken[&module].clone(),
                ..asked
            };
            if !met.contains(&coordinate) {
                met.push(coordinate.clone());
            }
            if !read.contains_key(&coordinate) {
                let pom = read_pom(&coordinate, poms, 0)?;
                read.insert(coordinate.clone(), pom);
            }
            let pom = &read[&coordinate];
            for d in &pom.dependencies {
                let of = (d.group.clone(), d.name.clone());
                let managed = pom.managed.get(&of);
                let scope = d
                    .scope
                    .as_deref()
                    .or(managed.and_then(|m| m.scope.as_deref()))
                    .unwrap_or("compile");
                if d.optional
                    || !matches!(scope, "compile" | "runtime")
                    || is_excluded(&of, &excluded)
                {
                    continue;
                }
                let version = d
                    .version
                    .as_deref()
                    .or(managed.and_then(|m| m.version.as_deref()))
                    .ok_or_else(|| {
                        format!("{coordinate} needs {}:{} and gives no version", of.0, of.1)
                    })?;
                let mut under = excluded.clone();
                under.extend(d.excluded.iter().cloned());
                if let Some(managed) = managed {
                    under.extend(managed.excluded.iter().cloned());
                }
                queue.push_back((Coordinate::new(&of.0, &of.1, &settled(version)), under));
            }
        }
        // Kotlin's `-jdk7` and `-jdk8` are inside its standard library since 1.8, and
        // `-common` holds no class.
        let whole = taken
            .get(&("org.jetbrains.kotlin".into(), "kotlin-stdlib".into()))
            .is_some_and(|version| !newer("1.8.0", version));
        return Ok(met
            .into_iter()
            .filter(|c| {
                c.group != "org.jetbrains.kotlin"
                    || match c.name.as_str() {
                        "kotlin-stdlib-common" => false,
                        "kotlin-stdlib-jdk7" | "kotlin-stdlib-jdk8" => !whole,
                        _ => true,
                    }
            })
            .map(|coordinate| Library {
                packaging: read[&coordinate].packaging.clone(),
                coordinate,
            })
            .collect());
    }
}

// --- The repositories ---

/// Where files are looked for, and where they are kept.
struct Repositories {
    named: Vec<String>,
    kept: PathBuf,
}

impl Repositories {
    fn new(named: Vec<String>) -> Self {
        Repositories {
            named,
            kept: crate::setup::frus_home().join("android").join("m2"),
        }
    }

    /// The addresses to try for `coordinate`, the likeliest first.
    fn addresses(&self, coordinate: &Coordinate) -> Vec<&str> {
        let google = ["com.google.", "androidx.", "com.android."]
            .iter()
            .any(|prefix| coordinate.group.starts_with(prefix));
        let public = if google {
            [GOOGLE, CENTRAL]
        } else {
            [CENTRAL, GOOGLE]
        };
        self.named
            .iter()
            .map(String::as_str)
            .chain(public)
            .collect()
    }

    /// `coordinate`'s file with extension `ext`, fetched once; `None` when no repository has it.
    fn file(&self, coordinate: &Coordinate, ext: &str) -> Result<Option<PathBuf>, String> {
        let below = coordinate.path(ext);
        let file = self.kept.join(&below);
        if file.is_file() {
            return Ok(Some(file));
        }
        let mut troubles = Vec::new();
        for address in self.addresses(coordinate) {
            match fetch(&format!("{}/{below}", address.trim_end_matches('/')), &file) {
                Ok(true) => return Ok(Some(file)),
                Ok(false) => {}
                Err(why) => troubles.push(why),
            }
        }
        if troubles.is_empty() {
            Ok(None)
        } else {
            Err(format!("{coordinate}: {}", troubles.join("; ")))
        }
    }

    fn pom(&self, coordinate: &Coordinate) -> Result<String, String> {
        let file = self.file(coordinate, "pom")?.ok_or_else(|| {
            format!(
                "{coordinate} is in none of the repositories looked in: {}",
                self.addresses(coordinate).join(", ")
            )
        })?;
        std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))
    }

    /// The library's own file; `None` for one that only names others.
    fn library(&self, library: &Library) -> Result<Option<PathBuf>, String> {
        let order: &[&str] = match library.packaging.as_str() {
            "aar" => &["aar", "jar"],
            _ => &["jar", "aar"],
        };
        for ext in order {
            if let Some(file) = self.file(&library.coordinate, ext)? {
                return Ok(Some(file));
            }
        }
        if library.packaging == "pom" {
            return Ok(None);
        }
        Err(format!(
            "{} has neither a jar nor an aar",
            library.coordinate
        ))
    }
}

/// Fetches `url` into `file`; false when the repository does not have it.
fn fetch(url: &str, file: &Path) -> Result<bool, String> {
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = file.parent().ok_or("no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // Under a name of its own until it is whole: another build may fetch it too.
    let partial = dir.join(format!(
        ".{}-{}.part",
        std::process::id(),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let output = Command::new("curl")
        .args(["--location", "--silent", "--show-error", "--retry", "2"])
        .args(["--connect-timeout", "30", "--write-out", "%{http_code}"])
        .arg("--output")
        .arg(&partial)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("could not run curl: {e}"))?;
    let code = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let answer = if !output.status.success() {
        Err(format!(
            "could not fetch {url}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    } else if code == "200" {
        std::fs::rename(&partial, file)
            .map(|()| true)
            .or_else(|e| match file.is_file() {
                true => Ok(true),
                false => Err(format!("{}: {e}", file.display())),
            })
    } else if code == "404" {
        Ok(false)
    } else {
        Err(format!("could not fetch {url}: the server answered {code}"))
    };
    let _ = std::fs::remove_file(&partial);
    answer
}

/// Every library's file, fetched six at a time.
fn fetch_all(repositories: &Repositories, libraries: &[Library]) -> Result<Vec<PathBuf>, String> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let files = std::sync::Mutex::new(vec![Ok(None); libraries.len()]);
    std::thread::scope(|scope| {
        for _ in 0..6.min(libraries.len()) {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(library) = libraries.get(at) else {
                    return;
                };
                let file = repositories.library(library);
                files.lock().unwrap_or_else(|e| e.into_inner())[at] = file;
            });
        }
    });
    let files = files.into_inner().unwrap_or_else(|e| e.into_inner());
    let files: Result<Vec<Option<PathBuf>>, String> = files.into_iter().collect();
    Ok(files?.into_iter().flatten().collect())
}

// --- The plugins ---

/// The coordinates `plugins` name, each once, and the repositories they name.
pub(crate) fn declared(plugins: &[Plugin]) -> Result<(Vec<Coordinate>, Vec<String>), String> {
    let mut roots: Vec<Coordinate> = Vec::new();
    let mut named: Vec<String> = Vec::new();
    for plugin in plugins {
        for text in &plugin.android.maven {
            let coordinate = Coordinate::parse(text)
                .map_err(|why| format!("{} declares `maven` \"{text}\": {why}", who(plugin)))?;
            if !roots.contains(&coordinate) {
                roots.push(coordinate);
            }
        }
        for address in &plugin.android.repositories {
            if !address.starts_with("https://") {
                return Err(format!(
                    "{} declares the repository \"{address}\", which is not an https:// address",
                    who(plugin)
                ));
            }
            if !named.contains(address) {
                named.push(address.clone());
            }
        }
    }
    Ok((roots, named))
}

/// `plugins`, and one more that carries the libraries they name by their coordinates, with
/// all those need; `plugins` as they are when none does. `google` is what frus's own features
/// need of Google's libraries: resolved with the others, so that a library both need is in the
/// package once.
pub(crate) fn with_libraries(
    plugins: &[Plugin],
    google: &[crate::android_google::Library],
) -> Result<Vec<Plugin>, String> {
    let mut plugins: Vec<Plugin> = plugins
        .iter()
        .filter(|p| !p.android.shrunk)
        .cloned()
        .collect();
    let (mut roots, named) = declared(&plugins)?;
    if roots.is_empty() {
        return Ok(plugins);
    }
    let mut keep = String::new();
    for library in google {
        keep.push_str(library.keep);
        for artifact in &library.artifacts {
            roots.push(Coordinate::new(
                &artifact.group.replace('/', "."),
                artifact.name,
                &artifact.version,
            ));
        }
    }
    let repositories = Repositories::new(named);
    if roots
        .iter()
        .any(|root| !repositories.kept.join(root.path("pom")).is_file())
    {
        crate::report::say("Fetching the Android libraries the plugins name (once)…");
    }
    let libraries = resolve(&roots, &mut |coordinate| repositories.pom(coordinate))?;
    let files = fetch_all(&repositories, &libraries)?;
    let mut carrier = Plugin {
        name: CARRIER.into(),
        ..Plugin::default()
    };
    carrier.android.jars = files;
    carrier.android.shrunk = true;
    carrier.android.keep = keep;
    // Before the application, which is the last.
    let at = plugins
        .iter()
        .position(|p| p.is_app)
        .unwrap_or(plugins.len());
    plugins.insert(at, carrier);
    Ok(plugins)
}

/// Whether [`with_libraries`] added the libraries to `plugins`.
pub(crate) fn has_libraries(plugins: &[Plugin]) -> bool {
    plugins.iter().any(|p| p.android.shrunk)
}

#[cfg(test)]
#[path = "maven_tests.rs"]
mod tests;

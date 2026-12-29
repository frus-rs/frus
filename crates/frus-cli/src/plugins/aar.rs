// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **An `.aar` taken whole** (milestone 884). A plugin's `jars` may name Android libraries
//! (`.aar`), which hold more than code: resources (`res/`), the manifest entries the library
//! needs (`AndroidManifest.xml`: its activities, services, receivers, providers, permissions),
//! assets, native libraries (`jni/<abi>/*.so`) and further jars (`libs/*.jar`). Until this
//! milestone frus took its `classes.jar` alone, and a library that showed a screen of its own,
//! or read one of its strings, failed at run time.
//!
//! An `.aar` is unpacked once into the system's temporary folder, under a name made from its
//! path, size and time ([`open`]); what each build step needs is read from there.

use std::path::{Path, PathBuf};

use super::xml::Element;
use super::Plugin;

/// An unpacked Android library.
#[derive(Debug, Clone)]
pub(crate) struct Aar {
    /// The `.aar` the plugin names.
    pub source: PathBuf,
    /// Where it is unpacked.
    pub dir: PathBuf,
    /// Its package (`<manifest package="…">`): the package of its `R` class, and what its
    /// manifest's relative class names (`.ScanActivity`) are relative to.
    pub package: String,
}

/// Whether `path` names an Android library rather than a jar.
pub(crate) fn is_aar(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("aar"))
}

/// The Android libraries `plugins` ship (the `.aar`s among their `jars`), unpacked, in order.
pub(crate) fn of(plugins: &[Plugin]) -> Result<Vec<(String, Aar)>, String> {
    let mut out = Vec::new();
    for plugin in plugins {
        for jar in plugin.android.jars.iter().filter(|j| is_aar(j)) {
            let file = plugin.root.join(jar);
            if !file.is_file() {
                return Err(format!(
                    "{} declares {}, which is not there",
                    super::who(plugin),
                    file.display()
                ));
            }
            out.push((super::who(plugin), open(&file)?));
        }
    }
    Ok(out)
}

/// Unpacks `aar` (once: a later call finds it unpacked while the file is the same).
pub(crate) fn open(aar: &Path) -> Result<Aar, String> {
    let meta = std::fs::metadata(aar).map_err(|e| format!("{}: {e}", aar.display()))?;
    let key = super::fnv(&format!(
        "{}|{}|{:?}",
        aar.display(),
        meta.len(),
        meta.modified().ok()
    ));
    let dir = std::env::temp_dir().join("frus-aar").join(key);
    let done = dir.join(".frus-unpacked");
    if !done.is_file() {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        // The system's unpacker takes a zip by its extension.
        let copy = dir.with_extension("zip");
        std::fs::copy(aar, &copy).map_err(|e| format!("{}: {e}", aar.display()))?;
        let unpacked = crate::setup::extract(&copy, &dir);
        let _ = std::fs::remove_file(&copy);
        unpacked?;
        std::fs::write(&done, "").map_err(|e| e.to_string())?;
    }
    let manifest = std::fs::read_to_string(dir.join("AndroidManifest.xml")).map_err(|_| {
        format!(
            "{} has no AndroidManifest.xml: it is not an Android library",
            aar.display()
        )
    })?;
    let package = root(&manifest)
        .ok()
        .and_then(|m| m.attribute("package").map(str::to_string))
        .filter(|p| !p.is_empty())
        .ok_or_else(|| format!("{}'s manifest names no package", aar.display()))?;
    Ok(Aar {
        source: aar.to_path_buf(),
        dir,
        package,
    })
}

/// The `<manifest>` element of `xml`.
fn root(xml: &str) -> Result<Element, String> {
    super::xml::parse(xml)?
        .into_iter()
        .find(|e| e.name == "manifest")
        .ok_or_else(|| "no <manifest> element".to_string())
}

fn has_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

impl Aar {
    fn manifest(&self) -> Result<String, String> {
        std::fs::read_to_string(self.dir.join("AndroidManifest.xml")).map_err(|e| e.to_string())
    }

    /// Its resources folder, when it has resources.
    pub(crate) fn res(&self) -> Option<PathBuf> {
        let res = self.dir.join("res");
        has_files(&res).then_some(res)
    }

    /// Its assets folder, when it has assets.
    pub(crate) fn assets(&self) -> Option<PathBuf> {
        let assets = self.dir.join("assets");
        has_files(&assets).then_some(assets)
    }

    /// Its native libraries for `abi` (`arm64-v8a`).
    pub(crate) fn native(&self, abi: &str) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = std::fs::read_dir(self.dir.join("jni").join(abi))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "so"))
            .collect();
        out.sort();
        out
    }

    /// Its code: `classes.jar`, and the jars it carries in `libs/`.
    pub(crate) fn jars(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let classes = self.dir.join("classes.jar");
        if classes.is_file() {
            out.push(classes);
        }
        let mut libs: Vec<PathBuf> = std::fs::read_dir(self.dir.join("libs"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "jar"))
            .collect();
        libs.sort();
        out.extend(libs);
        out
    }

    /// The keep rules its makers wrote for the application that shrinks it.
    pub(crate) fn keep_rules(&self) -> Option<PathBuf> {
        let rules = self.dir.join("proguard.txt");
        rules.is_file().then_some(rules)
    }

    /// Whether its code may read an `R` class: `R.txt` lists what one would hold. A library
    /// made by hand without that list may.
    pub(crate) fn reads_resources(&self) -> bool {
        std::fs::read_to_string(self.dir.join("R.txt")).map_or(true, |list| !list.trim().is_empty())
    }

    /// Its manifest's declarations, as a plugin's table writes them: the elements under
    /// `<manifest>` and those under `<application>`, each one line. A relative class name
    /// (`.ScanActivity`, `ScanActivity`) is made whole with the library's package, as Android's
    /// manifest merger does; `tools:` attributes are dropped, and an element marked
    /// `tools:node="remove"` left out.
    pub(crate) fn declarations(&self) -> Result<(Vec<String>, Vec<String>), String> {
        let manifest = root(&self.manifest()?)
            .map_err(|e| format!("{}'s manifest: {e}", self.source.display()))?;
        let mut top = Vec::new();
        let mut application = Vec::new();
        for child in &manifest.children {
            if removed(child) {
                continue;
            }
            if child.name == "application" {
                for item in &child.children {
                    if removed(item)
                        || !super::android::APPLICATION_TAGS.contains(&item.name.as_str())
                    {
                        continue;
                    }
                    application.push(self.whole(item).canonical());
                }
            } else if super::android::MANIFEST_TAGS.contains(&child.name.as_str()) {
                top.push(self.whole(child).canonical());
            }
        }
        Ok((top, application))
    }

    /// `element` with its class names whole and its `tools:` attributes gone, children too.
    fn whole(&self, element: &Element) -> Element {
        let classes = matches!(
            element.name.as_str(),
            "activity" | "activity-alias" | "service" | "receiver" | "provider"
        );
        let mut out = element.clone();
        out.attributes = element
            .attributes
            .iter()
            .filter(|(name, _)| !name.starts_with("tools:") && !name.starts_with("xmlns"))
            .map(|(name, value)| {
                let class = classes && (name == "android:name" || name == "android:targetActivity");
                (
                    name.clone(),
                    if class {
                        self.class(value)
                    } else {
                        value.clone()
                    },
                )
            })
            .collect();
        out.children = element
            .children
            .iter()
            .filter(|c| !removed(c))
            .map(|c| self.whole(c))
            .collect();
        out
    }

    /// A class name of the library's manifest, whole.
    fn class(&self, name: &str) -> String {
        if let Some(rest) = name.strip_prefix('.') {
            format!("{}.{rest}", self.package)
        } else if !name.contains('.') {
            format!("{}.{name}", self.package)
        } else {
            name.to_string()
        }
    }
}

/// The `R` classes of the libraries' `packages`, as the resource linker wrote them into `gen`
/// (`--extra-packages`, `-J` / `--java`), compiled to dex in `work`. A library's code was
/// compiled against an `R` whose fields are not constant, so it reads them at run time: the
/// classes made here, with the ids of the link that made the package, are the ones it reads.
pub(crate) fn r_dex(
    gen: &Path,
    packages: &[String],
    tools: &super::android::Tools,
    work: &Path,
) -> Result<Vec<u8>, String> {
    use std::process::Command;
    let _ = std::fs::remove_dir_all(work);
    let classes = work.join("classes");
    let out = work.join("dex");
    std::fs::create_dir_all(&classes).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut sources = Vec::new();
    for package in packages {
        let file = package
            .split('.')
            .fold(gen.to_path_buf(), |dir, part| dir.join(part))
            .join("R.java");
        if !file.is_file() {
            return Err(format!(
                "the resource linker wrote no R class for {package}"
            ));
        }
        sources.push(file);
    }
    let mut javac = Command::new(tools.jdk("javac"));
    javac
        .args(["--release", "8", "-nowarn", "-encoding", "UTF-8", "-d"])
        .arg(&classes)
        .args(&sources);
    super::android::run(&mut javac, "javac, for the libraries' R classes")?;
    let jar = work.join("r.jar");
    let mut pack = Command::new(tools.jdk("jar"));
    pack.arg("cf").arg(&jar).arg("-C").arg(&classes).arg(".");
    super::android::run(&mut pack, "jar")?;
    let mut d8 = Command::new(tools.jdk("java"));
    d8.arg("-cp")
        .arg(&tools.d8_jar)
        .args(["com.android.tools.r8.D8", "--release", "--min-api"])
        .arg(tools.min_api.to_string())
        .arg("--lib")
        .arg(&tools.android_jar)
        .arg("--output")
        .arg(&out)
        .arg(&jar);
    super::android::run(&mut d8, "D8, for the libraries' R classes")?;
    std::fs::read(out.join("classes.dex")).map_err(|e| format!("the R classes' dex: {e}"))
}

/// What the package `finish_package` made took from the libraries, left beside it for the
/// packages made again from it (`android_pack`: a flavor, a split per processor, the App Bundle),
/// which link the resources again and must make the `R` classes again with the new ids.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Taken {
    /// The dex the `R` classes are in.
    pub r_dex: Option<String>,
    /// The libraries' packages, whose `R` classes are made.
    pub packages: Vec<String>,
    /// The libraries' resource folders, in order.
    pub res: Vec<PathBuf>,
    /// The folder of their assets, as packaged.
    pub assets: Option<PathBuf>,
}

/// The file [`Taken`] is written to, beside the package.
pub(crate) const TAKEN: &str = "frus-libraries.txt";

impl Taken {
    pub(crate) fn write(&self, dir: &Path) -> Result<(), String> {
        let mut text = String::new();
        if let Some(dex) = &self.r_dex {
            text.push_str(&format!("r {dex}\n"));
        }
        for package in &self.packages {
            text.push_str(&format!("package {package}\n"));
        }
        for res in &self.res {
            text.push_str(&format!("res {}\n", res.display()));
        }
        if let Some(assets) = &self.assets {
            text.push_str(&format!("assets {}\n", assets.display()));
        }
        let path = dir.join(TAKEN);
        if text.is_empty() {
            let _ = std::fs::remove_file(&path);
            return Ok(());
        }
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// What is beside the package in `dir`; nothing when no library was taken.
    pub(crate) fn read(dir: &Path) -> Taken {
        let mut taken = Taken::default();
        let text = std::fs::read_to_string(dir.join(TAKEN)).unwrap_or_default();
        for line in text.lines() {
            match line.split_once(' ') {
                Some(("r", dex)) => taken.r_dex = Some(dex.to_string()),
                Some(("package", package)) => taken.packages.push(package.to_string()),
                Some(("res", res)) => taken.res.push(PathBuf::from(res)),
                Some(("assets", assets)) => taken.assets = Some(PathBuf::from(assets)),
                _ => {}
            }
        }
        taken
    }
}

fn removed(element: &Element) -> bool {
    matches!(
        element.attribute("tools:node"),
        Some("remove" | "removeAll")
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An `.aar` made in a test: a zip of `files`.
    pub(crate) fn make(path: &Path, files: &[(&str, &[u8])]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        crate::android_pack::zip::write_stored(
            path,
            &files
                .iter()
                .map(|(name, bytes)| (name.to_string(), bytes.to_vec()))
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }

    pub(crate) const MANIFEST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    xmlns:tools="http://schemas.android.com/tools"
    package="com.acme.scan">
    <uses-sdk android:minSdkVersion="21" />
    <uses-permission android:name="android.permission.CAMERA" />
    <uses-permission android:name="android.permission.INTERNET" tools:node="remove" />
    <uses-feature android:name="android.hardware.camera" android:required="false" />
    <application>
        <activity android:name=".ScanActivity" android:exported="false" tools:replace="android:exported">
            <intent-filter>
                <action android:name="com.acme.scan.SCAN" />
            </intent-filter>
        </activity>
        <service android:name="Uploader" />
        <provider android:name="com.acme.scan.Files" android:authorities="${applicationId}.scan" />
        <meta-data android:name="com.acme.scan.key" android:value="1" />
    </application>
</manifest>
"#;

    #[test]
    fn what_was_taken_is_read_back_beside_the_package() {
        let dir = std::env::temp_dir().join(format!("frus-aar-taken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Taken::read(&dir), Taken::default());
        let taken = Taken {
            r_dex: Some("classes4.dex".into()),
            packages: vec!["com.acme.scan".into(), "com.acme.ui".into()],
            res: vec![dir.join("a/res"), dir.join("b/res")],
            assets: Some(dir.join("frus-libraries-assets/assets")),
        };
        taken.write(&dir).unwrap();
        assert_eq!(Taken::read(&dir), taken);
        // Nothing taken: the file goes, so a later package does not make R classes for nothing.
        Taken::default().write(&dir).unwrap();
        assert!(!dir.join(TAKEN).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_library_s_manifest_becomes_declarations() {
        let dir = std::env::temp_dir().join(format!("frus-aar-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("scan.aar");
        make(
            &file,
            &[
                ("AndroidManifest.xml", MANIFEST.as_bytes()),
                ("classes.jar", b"PK"),
                ("libs/extra.jar", b"PK"),
                (
                    "res/values/values.xml",
                    b"<resources><string name=\"scan_title\">Scan</string></resources>",
                ),
                ("assets/model.bin", b"1"),
                ("jni/arm64-v8a/libscan.so", b"ELF"),
            ],
        );
        assert!(is_aar(&file) && !is_aar(Path::new("a.jar")));
        let aar = open(&file).unwrap();
        assert_eq!(aar.package, "com.acme.scan");
        // Opened again while the file is the same: the same folder, not unpacked again.
        assert_eq!(open(&file).unwrap().dir, aar.dir);
        assert!(aar.res().is_some() && aar.assets().is_some());
        assert_eq!(
            aar.native("arm64-v8a"),
            [aar.dir.join("jni/arm64-v8a/libscan.so")]
        );
        assert!(aar.native("x86_64").is_empty());
        assert_eq!(
            aar.jars(),
            [aar.dir.join("classes.jar"), aar.dir.join("libs/extra.jar")]
        );
        let (top, application) = aar.declarations().unwrap();
        assert_eq!(
            top,
            [
                r#"<uses-permission android:name="android.permission.CAMERA"/>"#,
                r#"<uses-feature android:name="android.hardware.camera" android:required="false"/>"#,
            ]
        );
        assert_eq!(application.len(), 4, "{application:?}");
        assert_eq!(
            application[0],
            r#"<activity android:exported="false" android:name="com.acme.scan.ScanActivity"><intent-filter><action android:name="com.acme.scan.SCAN"/></intent-filter></activity>"#
        );
        assert_eq!(
            application[1],
            r#"<service android:name="com.acme.scan.Uploader"/>"#
        );
        assert!(application[2].contains(r#"android:authorities="${applicationId}.scan""#));
        assert!(application[2].contains(r#"android:name="com.acme.scan.Files""#));
        assert!(application[3].starts_with("<meta-data"));

        // No `R.txt`: made by hand, and its code may read an `R` class. An empty one: it does not.
        assert!(aar.reads_resources() && aar.keep_rules().is_none());
        for (name, list, reads) in [
            ("none", "", false),
            ("some", "int string scan_title 0x0\n", true),
        ] {
            let file = dir.join(format!("{name}.aar"));
            make(
                &file,
                &[
                    ("AndroidManifest.xml", MANIFEST.as_bytes()),
                    ("R.txt", list.as_bytes()),
                    ("proguard.txt", b"-keep class com.acme.scan.Kept"),
                ],
            );
            let library = open(&file).unwrap();
            assert_eq!(library.reads_resources(), reads, "{name}");
            assert_eq!(library.keep_rules(), Some(library.dir.join("proguard.txt")));
        }

        // Not a library: named.
        let bad = dir.join("bad.aar");
        make(&bad, &[("classes.jar", b"PK")]);
        assert!(open(&bad).unwrap_err().contains("not an Android library"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Google's Android libraries in an application's package** (milestones 807 and 1022): the
//! Java code a frus feature talks to through a bridge of its own: Google Play Billing for
//! `purchases` (`android_billing`), Google Play services' SMS APIs for `sms-code`
//! (`android_sms`).
//!
//! cargo-apk packages no Java, so `frus build` does it, and only for an application whose
//! library uses the feature: frus-shell leaves a marker in the library, found among the
//! packaged libraries. The libraries are fetched from Google's Maven repository into
//! `~/.frus/android/maven`, once, and shrunk together with R8 (from the SDK's build tools) to
//! what their public API reaches, under their own keep rules; frus's activity is merged into
//! the same `classes.dex`. The result is kept per combination of libraries.

use std::path::{Path, PathBuf};
use std::process::Command;

const MAVEN: &str = "https://dl.google.com/dl/android/maven2";
/// The `androidx.core` both libraries call (`ContextCompat` and the like).
pub(crate) const ANDROIDX_CORE: &str = "1.13.1";

/// One file of Google's Maven repository: an Android library (`.aar`) or a jar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Artifact {
    /// Its group, as a path: `com/google/android/gms`.
    pub group: &'static str,
    /// Its name: `play-services-base`.
    pub name: &'static str,
    pub version: String,
    /// A jar rather than an Android library.
    pub jar: bool,
}

impl Artifact {
    pub(crate) fn aar(group: &'static str, name: &'static str, version: &str) -> Self {
        Artifact {
            group,
            name,
            version: version.to_string(),
            jar: false,
        }
    }

    pub(crate) fn jar(group: &'static str, name: &'static str, version: &str) -> Self {
        Artifact {
            jar: true,
            ..Artifact::aar(group, name, version)
        }
    }

    fn file_name(&self) -> String {
        let ext = if self.jar { "jar" } else { "aar" };
        format!("{}-{}.{ext}", self.name, self.version)
    }
}

/// A library a feature needs, with what goes with it.
#[derive(Clone, Debug)]
pub(crate) struct Library {
    /// What names it in the kept result's folder: `billing-8.3.0`.
    pub key: String,
    /// Its files, its dependencies included.
    pub artifacts: Vec<Artifact>,
    /// What R8 keeps: what frus's bridge calls by name, and what the manifest names.
    pub keep: &'static str,
    /// The artifacts (by name) whose own keep rules (`proguard.txt`) apply.
    pub rules_of: Vec<&'static str>,
    /// The artifacts (by name) whose resources the package needs: their code reads them.
    pub resources_of: Vec<&'static str>,
}

/// The folder the libraries are kept in.
fn maven_dir() -> PathBuf {
    crate::setup::frus_home().join("android").join("maven")
}

/// An artifact, fetched once into [`maven_dir`]. For an Android library, the `.aar` is kept
/// (the resources step opens it) and unpacked beside it; the answer is its `classes.jar` or
/// the jar itself.
fn fetch(artifact: &Artifact) -> Result<PathBuf, String> {
    let dir = maven_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file = dir.join(artifact.file_name());
    if !file.is_file() {
        let partial = dir.join(format!("{}.part", artifact.file_name()));
        crate::setup::download(
            &format!(
                "{MAVEN}/{}/{}/{}/{}",
                artifact.group,
                artifact.name,
                artifact.version,
                artifact.file_name()
            ),
            &partial,
        )?;
        std::fs::rename(&partial, &file).map_err(|e| e.to_string())?;
    }
    if artifact.jar {
        return Ok(file);
    }
    let unpacked = unpacked(artifact);
    if !unpacked.join("classes.jar").is_file() {
        // `.zip`, which every system's unpacker takes for one.
        let zip = dir.join(format!("{}.zip", artifact.file_name()));
        std::fs::copy(&file, &zip).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&unpacked);
        let extracted = crate::setup::extract(&zip, &unpacked);
        let _ = std::fs::remove_file(&zip);
        extracted?;
    }
    if unpacked.join("classes.jar").is_file() {
        Ok(unpacked.join("classes.jar"))
    } else {
        Err(format!("{} has no classes.jar", artifact.file_name()))
    }
}

fn unpacked(artifact: &Artifact) -> PathBuf {
    maven_dir().join(format!("{}-{}", artifact.name, artifact.version))
}

/// The `.aar` files whose resources the package must carry, fetched.
pub(crate) fn resource_aars(libraries: &[Library]) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for library in libraries {
        for artifact in &library.artifacts {
            if library.resources_of.contains(&artifact.name) && !artifact.jar {
                fetch(artifact)?;
                let file = maven_dir().join(artifact.file_name());
                if !out.contains(&file) {
                    out.push(file);
                }
            }
        }
    }
    Ok(out)
}

/// A value of an artifact's resources: `<integer name="google_play_services_version">`.
pub(crate) fn resource_value(artifact: &Artifact, kind: &str, name: &str) -> Option<String> {
    fetch(artifact).ok()?;
    let values = std::fs::read_to_string(unpacked(artifact).join("res/values/values.xml")).ok()?;
    let open = format!("<{kind} name=\"{name}\">");
    let at = values.find(&open)? + open.len();
    let end = values[at..].find('<')?;
    Some(values[at..at + end].trim().to_string())
}

/// The package's `classes.dex`: `libraries`, shrunk together, with frus's activity when the
/// package names it. Made once per combination and kept. `platform` is the `android.jar` the
/// package is built against.
pub(crate) fn dex(
    libraries: &[Library],
    with_activity: bool,
    platform: &Path,
) -> Result<Vec<u8>, String> {
    let key = libraries
        .iter()
        .map(|l| l.key.as_str())
        .collect::<Vec<_>>()
        .join("+");
    let dir = crate::setup::frus_home()
        .join("android")
        .join(format!("google-{key}"));
    let name = if with_activity {
        "classes-with-activity.dex"
    } else {
        "classes.dex"
    };
    if let Ok(bytes) = std::fs::read(dir.join(name)) {
        return Ok(bytes);
    }
    crate::report::say(&format!(
        "Adding Google's libraries ({key}) to the package (fetched and shrunk once)…"
    ));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut jars: Vec<PathBuf> = Vec::new();
    let mut rules: Vec<PathBuf> = Vec::new();
    let mut keep = String::from("-dontobfuscate\n-dontwarn **\n-ignorewarnings\n");
    for library in libraries {
        keep.push_str(library.keep);
        for artifact in &library.artifacts {
            let jar = fetch(artifact)?;
            if !jars.contains(&jar) {
                jars.push(jar);
            }
            if library.rules_of.contains(&artifact.name) {
                let file = unpacked(artifact).join("proguard.txt");
                if file.is_file() && !rules.contains(&file) {
                    rules.push(file);
                }
            }
        }
    }

    let sdk = crate::setup::existing_sdk().ok_or("no Android SDK")?;
    let build_tools = crate::setup::newest_version_dir(&sdk.join("build-tools"))
        .ok_or("the Android SDK has no build-tools")?;
    let d8 = build_tools.join("lib").join("d8.jar");
    if !d8.is_file() {
        return Err(format!("{} is not there", d8.display()));
    }
    let java =
        crate::setup::java()?
            .join("bin")
            .join(if cfg!(windows) { "java.exe" } else { "java" });

    let keep_file = dir.join("keep.pro");
    std::fs::write(&keep_file, keep).map_err(|e| e.to_string())?;
    let shrunk = dir.join("shrunk");
    let _ = std::fs::remove_dir_all(&shrunk);
    std::fs::create_dir_all(&shrunk).map_err(|e| e.to_string())?;
    let mut r8 = Command::new(&java);
    r8.arg("-cp")
        .arg(&d8)
        .args([
            "com.android.tools.r8.R8",
            "--release",
            "--min-api",
            "24",
            "--lib",
        ])
        .arg(platform)
        .arg("--pg-conf")
        .arg(&keep_file);
    for file in &rules {
        r8.arg("--pg-conf").arg(file);
    }
    r8.arg("--output").arg(&shrunk).args(&jars);
    run(&mut r8, "R8")?;
    let mut out = shrunk.join("classes.dex");
    if with_activity {
        let activity = dir.join("frus_activity.dex");
        std::fs::write(&activity, crate::android_activity::DEX).map_err(|e| e.to_string())?;
        let merged = dir.join("merged");
        let _ = std::fs::remove_dir_all(&merged);
        std::fs::create_dir_all(&merged).map_err(|e| e.to_string())?;
        run(
            Command::new(&java)
                .arg("-cp")
                .arg(&d8)
                .args([
                    "com.android.tools.r8.D8",
                    "--release",
                    "--min-api",
                    "24",
                    "--output",
                ])
                .arg(&merged)
                .arg(&activity)
                .arg(&out),
            "D8",
        )?;
        out = merged.join("classes.dex");
    }
    let bytes = std::fs::read(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    std::fs::write(dir.join(name), &bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// The text a marker (`frus-play-billing-library=`) is followed by up to its `;`, in any of
/// the application's libraries: a version, digits and dots.
pub(crate) fn marker_in(dir: &Path, libraries: &[String], marker: &[u8]) -> Option<String> {
    libraries.iter().find_map(|library| {
        let bytes = std::fs::read(dir.join(library)).ok()?;
        marker_in_bytes(&bytes, marker)
    })
}

pub(crate) fn marker_in_bytes(bytes: &[u8], marker: &[u8]) -> Option<String> {
    let at = bytes.windows(marker.len()).position(|w| w == marker)? + marker.len();
    let rest = &bytes[at..bytes.len().min(at + 32)];
    let end = rest.iter().position(|&b| b == b';')?;
    let version = std::str::from_utf8(&rest[..end]).ok()?;
    let valid = !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.');
    valid.then(|| version.to_string())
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
            "{what} failed: {}{}",
            String::from_utf8_lossy(&output.stderr).trim(),
            String::from_utf8_lossy(&output.stdout).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_names_the_version() {
        let marker = b"frus-play-billing-library=";
        let mut library = vec![0u8; 100];
        library.extend_from_slice(b"frus-play-billing-library=8.3.0;in-app purchases");
        library.extend_from_slice(&[0; 10]);
        assert_eq!(marker_in_bytes(&library, marker).as_deref(), Some("8.3.0"));
        assert_eq!(marker_in_bytes(b"no marker here", marker), None);
        // A marker cut short or holding something else is not one.
        assert_eq!(
            marker_in_bytes(b"frus-play-billing-library=8.3", marker),
            None
        );
        assert_eq!(
            marker_in_bytes(b"frus-play-billing-library=x;", marker),
            None
        );
    }

    #[test]
    fn artifacts_are_named_as_the_repository_names_them() {
        let aar = Artifact::aar("com/google/android/gms", "play-services-base", "18.5.0");
        assert_eq!(aar.file_name(), "play-services-base-18.5.0.aar");
        let jar = Artifact::jar("androidx/collection", "collection", "1.0.0");
        assert_eq!(jar.file_name(), "collection-1.0.0.jar");
    }
}

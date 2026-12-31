// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Verified links in the APK** (milestone 791): `android:autoVerify="true"` on the intent
//! filters of `https` links, which cargo-apk cannot write — and, made the same way, frus's own
//! activity (milestone 801, see `android_activity`).
//!
//! An application that opens `https://example.com/…` links (`frus create --deeplink
//! https://example.com`) declares an intent filter for them. Android opens such a link in the
//! application without asking only if the filter asks Android to check the host
//! (`autoVerify`) and the host vouches for the application (`/.well-known/assetlinks.json`).
//! cargo-apk 0.10 writes the manifest from `Cargo.toml` and has no field for `autoVerify`.
//!
//! So once cargo-apk has made the package, frus makes it again around the same manifest with the
//! attribute added, with the SDK's own tools, as cargo-apk does: `aapt package` (manifest and
//! resources), `aapt add` (the libraries cargo-apk left beside it), `zipalign`, `apksigner`, with
//! the key cargo-apk signed with. A package with no `https` filter is left exactly as cargo-apk
//! made it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::cargo::Mode;
use crate::project::Project;

const VERIFY: &str = "android:autoVerify=\"true\"";

/// The manifest with `autoVerify` on every intent filter that takes `https` links, or None when
/// none needs it.
pub(crate) fn add_auto_verify(manifest: &str) -> Option<String> {
    let mut out = String::with_capacity(manifest.len() + 64);
    let mut rest = manifest;
    let mut changed = false;
    while let Some(start) = rest.find("<intent-filter") {
        let (before, from) = rest.split_at(start);
        out.push_str(before);
        let end = from
            .find("</intent-filter>")
            .map_or(from.len(), |e| e + "</intent-filter>".len());
        let (filter, after) = from.split_at(end);
        let open_end = filter.find('>').unwrap_or(filter.len());
        let opening = &filter[..open_end];
        if filter.contains("android:scheme=\"https\"") && !opening.contains("autoVerify") {
            out.push_str("<intent-filter ");
            out.push_str(VERIFY);
            out.push_str(&filter["<intent-filter".len()..]);
            changed = true;
        } else {
            out.push_str(filter);
        }
        rest = after;
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// The value of `key = "…"` in the table `[table]` of a manifest written the way `frus create`
/// writes one, a key a line.
fn manifest_value(manifest: &str, table: &str, key: &str) -> Option<String> {
    let header = format!("[{table}]");
    let mut inside = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == header;
            continue;
        }
        if !inside {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                let v = v.trim();
                return v
                    .strip_prefix('"')
                    .and_then(|v| v.split('"').next())
                    .map(str::to_string);
            }
        }
    }
    None
}

/// A tool of the SDK's newest build-tools: `aapt`, `zipalign`, `apksigner`.
fn build_tool(sdk: &Path, name: &str) -> Result<PathBuf, String> {
    let dir = crate::setup::newest_version_dir(&sdk.join("build-tools"))
        .ok_or("the Android SDK has no build-tools")?;
    let exe = if cfg!(windows) {
        let bat = dir.join(format!("{name}.bat"));
        if bat.is_file() {
            bat
        } else {
            dir.join(format!("{name}.exe"))
        }
    } else {
        dir.join(name)
    };
    if exe.is_file() {
        Ok(exe)
    } else {
        Err(format!("{} is not there", exe.display()))
    }
}

fn tool(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not run {program}: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} failed: {}{}",
            String::from_utf8_lossy(&output.stderr).trim(),
            String::from_utf8_lossy(&output.stdout).trim()
        ))
    }
}

/// Makes `apk` again around a manifest cargo-apk could not write: `autoVerify` on its `https`
/// intent filters, when it has any, and frus's own activity with its code (milestone 801),
/// unless the application names an activity of its own, and the background job service when
/// its library declares headless entry points (milestone 828). True when the package was made
/// again.
///
/// The manifest beside the package is replaced by the one packaged, once the package is made,
/// and the activity's code is left beside it as `classes.dex`: the split packages and the
/// bundle are made from them (`android_pack`).
pub(crate) fn finish_package(
    project: &Project,
    plugins: &[crate::plugins::Plugin],
    apk: &Path,
    mode: Mode,
    for_device: bool,
) -> Result<bool, String> {
    let dir = apk.parent().ok_or("the package has no directory")?;
    let manifest_path = dir.join("AndroidManifest.xml");
    let Ok(manifest) = std::fs::read_to_string(&manifest_path) else {
        return Ok(false);
    };
    let verified = add_auto_verify(&manifest);
    // Bluetooth's permission attributes (milestone 941), which cargo-apk cannot write.
    let flagged = crate::permissions::android_flags(verified.as_deref().unwrap_or(&manifest));
    let verified = flagged.or(verified);
    let current = verified.as_deref().unwrap_or(&manifest);
    let activity = if project.android_activity.is_none() {
        crate::android_activity::use_frus_activity(current)
    } else {
        None
    };
    // Google Play Billing (milestone 807), when the application's library uses it.
    let libraries = crate::android_pack::packaged_libraries(apk)?;
    let billing = crate::android_billing::version_in(dir, &libraries);
    // Google Play services' SMS APIs (milestone 1022), when the application's library uses them.
    let sms = crate::android_sms::version_in(dir, &libraries);
    let google: Vec<crate::android_google::Library> = billing
        .iter()
        .map(|v| crate::android_billing::library(v))
        .chain(sms.iter().map(|v| crate::android_sms::library(v)))
        .collect();
    // When the plugins name Android libraries by their coordinates (milestone 1031), Google's
    // are resolved and cut with them: a library both need must be in the package once.
    let with_google;
    let (plugins, google) = if crate::maven::has_libraries(plugins) {
        with_google = crate::maven::with_libraries(plugins, &google)?;
        (with_google.as_slice(), Vec::new())
    } else {
        (plugins, google)
    };
    // Headless entry points (milestone 828), when the application's library declares them.
    let jobs = crate::android_jobs::library_in(dir, &libraries);
    let with_activity = activity.is_some();
    // What the plugins declare (milestone 862): their manifest entries, and their code.
    let merged = crate::plugins::android::merge(plugins, &project.android_package)?;
    let plugin_code = plugins.iter().any(|p| p.android.has_code());
    let from_plugins = !merged.entries.is_empty() || plugin_code;
    let with_code = with_activity || !google.is_empty();
    let unchanged =
        (!google.is_empty() || jobs.is_some() || from_plugins).then(|| current.to_string());
    let Some(mut patched) = activity.or(verified).or(unchanged) else {
        return Ok(false);
    };
    if let Some(version) = &billing {
        patched = crate::android_billing::add_to_manifest(&patched, version);
        patched =
            crate::android_pack::set_attribute(&patched, "<application", "android:hasCode", "true");
    }
    if sms.is_some() {
        let services = crate::android_sms::services_version()
            .map_err(|e| format!("Google Play services: {e}"))?;
        patched = crate::android_sms::add_to_manifest(&patched, &services);
        patched =
            crate::android_pack::set_attribute(&patched, "<application", "android:hasCode", "true");
    }
    // The buttons of its notifications, heard once it is closed (milestone 1060). The receiver's
    // code is the activity's.
    if with_activity && crate::android_activity::shows_notifications(dir, &libraries) {
        patched = crate::android_activity::with_notification_receiver(&patched);
    }
    if let Some(library) = &jobs {
        patched = crate::android_jobs::add_to_manifest(&patched, library);
    }
    patched = crate::plugins::android::apply(&patched, &merged)?;
    if plugin_code {
        patched =
            crate::android_pack::set_attribute(&patched, "<application", "android:hasCode", "true");
    }
    if patched.contains("android:autoVerify") && !manifest.contains("android:autoVerify") {
        crate::report::say("Asking Android to verify the https links (android:autoVerify)…");
    }
    let sdk = crate::setup::existing_sdk().ok_or("no Android SDK")?;
    let jar = sdk
        .join("platforms")
        .join(format!("android-{}", project.android_target_sdk))
        .join("android.jar");
    let cargo_toml = std::fs::read_to_string(project.root.join("Cargo.toml")).unwrap_or_default();
    // The key cargo-apk was handed (`cargo::cargo_apk`).
    let crate::android_pack::Key {
        path: key,
        password,
    } = crate::android_pack::signing_key(project, mode, for_device)?;
    let aapt = build_tool(&sdk, "aapt")?;
    let zipalign = build_tool(&sdk, "zipalign")?;
    let apksigner = build_tool(&sdk, "apksigner")?;

    // aapt reads a manifest only by its own name: the patched one goes in a folder of its own.
    let patched_dir = dir.join("frus-links");
    std::fs::create_dir_all(&patched_dir).map_err(|e| e.to_string())?;
    let patched_path = patched_dir.join("AndroidManifest.xml");
    std::fs::write(&patched_path, &patched).map_err(|e| e.to_string())?;
    let unaligned = dir.join("frus-relinked-unaligned.apk.tmp");
    let aligned = dir.join("frus-relinked.apk.tmp");
    let _ = std::fs::remove_file(&unaligned);
    let mut package = Command::new(&aapt);
    package
        .args(["package", "-f", "-F"])
        .arg(&unaligned)
        .arg("-M")
        .arg(&patched_path)
        .arg("-I")
        .arg(&jar);
    let android = "package.metadata.android";
    // The resources: the application's, then those of the Android libraries the plugins ship
    // (milestone 884), which the application's override (`aapt` takes the first of a name).
    let app_res =
        manifest_value(&cargo_toml, android, "resources").map(|res| project.root.join(res));
    let app_assets = manifest_value(&cargo_toml, android, "assets").map(|a| project.root.join(a));
    let mut libraries_aar = crate::plugins::aar::of(plugins)?;
    // And the resources Google's libraries read (milestone 1022), taken as an Android
    // library's are.
    for aar in crate::android_google::resource_aars(&google)? {
        libraries_aar.push((
            "Google Play services".into(),
            crate::plugins::aar::open(&aar)?,
        ));
    }
    let mut res_dirs: Vec<PathBuf> = app_res.iter().cloned().collect();
    let mut library_res: Vec<PathBuf> = libraries_aar.iter().filter_map(|(_, a)| a.res()).collect();
    // What Firebase's libraries read of the application's google-services.json.
    let services = dir.join("frus-google-services");
    if crate::google_services::write(project, &project.android_package, plugins, &services)? {
        library_res.push(services);
    }
    res_dirs.extend(library_res.iter().cloned());
    for res in &res_dirs {
        package.arg("-S").arg(res);
    }
    if !library_res.is_empty() {
        package.arg("--auto-add-overlay");
    }
    if let Some(assets) = &app_assets {
        package.arg("-A").arg(assets);
    }
    // The libraries, under the same paths cargo-apk put them at (`lib/<abi>/…`), from a folder
    // that holds only them; compressed as cargo-apk compresses them (milestone 801 measured it:
    // a release library stored whole doubled the download), and in a debug build nothing is
    // compressed, which is quicker to make, as cargo-apk does.
    // Only those cargo-apk put in this package: the folder beside it also keeps the libraries
    // of every other application built into the same target directory.
    let raw = patched_dir.join("raw");
    let _ = std::fs::remove_dir_all(&raw);
    for library in &libraries {
        let to = raw.join(library);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::copy(dir.join(library), &to).map_err(|e| format!("{library}: {e}"))?;
    }
    // The activity's code, Google's libraries' and the job service's, at the package's root.
    let primary = if google.is_empty() {
        with_code.then(|| crate::android_activity::DEX.to_vec())
    } else {
        Some(
            crate::android_google::dex(&google, with_activity, &jar)
                .map_err(|e| format!("Google's Android libraries: {e}"))?,
        )
    };
    let mut code = crate::android_jobs::dex_files(primary, jobs.is_some());
    // The plugins' code, numbered after frus's own.
    if plugin_code {
        let tools = crate::plugins::android::Tools::find(
            project.android_target_sdk,
            project.android_min_sdk,
        )?;
        let work = dir.join("frus-plugins").join(&project.package);
        for dex in crate::plugins::android::code(plugins, &tools, &work)? {
            code.push((dex_name(code.len() + 1), dex));
        }
    }
    // The Android libraries' own (milestone 884): their `R` classes, made from the ids this
    // link gives (a first pass of `aapt` writes them, with the same inputs); their native
    // libraries for the processors packaged; their assets, under the application's.
    let mut taken = crate::plugins::aar::Taken {
        res: library_res.clone(),
        ..Default::default()
    };
    if !library_res.is_empty() && libraries_aar.iter().any(|(_, a)| a.reads_resources()) {
        let gen = dir.join("frus-libraries-r");
        let _ = std::fs::remove_dir_all(&gen);
        std::fs::create_dir_all(&gen).map_err(|e| e.to_string())?;
        let mut packages: Vec<String> = Vec::new();
        for (_, library) in libraries_aar.iter().filter(|(_, a)| a.reads_resources()) {
            if !packages.contains(&library.package) {
                packages.push(library.package.clone());
            }
        }
        let mut r_pass = Command::new(&aapt);
        r_pass
            .args(["package", "-f", "-m", "-J"])
            .arg(&gen)
            .arg("-M")
            .arg(&patched_path)
            .arg("-I")
            .arg(&jar);
        for res in &res_dirs {
            r_pass.arg("-S").arg(res);
        }
        r_pass
            .arg("--auto-add-overlay")
            .arg("--extra-packages")
            .arg(packages.join(":"));
        tool(&mut r_pass)?;
        let tools = crate::plugins::android::Tools::find(
            project.android_target_sdk,
            project.android_min_sdk,
        )?;
        let dex = crate::plugins::aar::r_dex(&gen, &packages, &tools, &gen.join("build"))?;
        let name = dex_name(code.len() + 1);
        code.push((name.clone(), dex));
        taken.r_dex = Some(name);
        taken.packages = packages;
    }
    let abis: Vec<String> = libraries
        .iter()
        .filter_map(|l| {
            l.strip_prefix("lib/")?
                .split('/')
                .next()
                .map(str::to_string)
        })
        .fold(Vec::new(), |mut all, abi| {
            if !all.contains(&abi) {
                all.push(abi);
            }
            all
        });
    let library_assets = dir.join("frus-libraries-assets");
    let _ = std::fs::remove_dir_all(&library_assets);
    for (from, library) in &libraries_aar {
        for abi in &abis {
            for native in library.native(abi) {
                let name = native.file_name().unwrap_or_default().to_owned();
                if libraries
                    .iter()
                    .any(|l| l.ends_with(&format!("/{}", name.to_string_lossy())))
                {
                    return Err(format!(
                        "{from} ships {}, which the application's package already holds",
                        name.to_string_lossy()
                    ));
                }
                for base in [&raw, &dir.to_path_buf()] {
                    let to = base.join("lib").join(abi).join(&name);
                    std::fs::create_dir_all(to.parent().unwrap_or(base))
                        .map_err(|e| e.to_string())?;
                    std::fs::copy(&native, &to)
                        .map_err(|e| format!("{}: {e}", native.display()))?;
                }
            }
        }
        if let Some(assets) = library.assets() {
            copy_new(
                &assets,
                &library_assets.join("assets"),
                app_assets.as_deref(),
            )?;
        }
    }
    if library_assets.join("assets").is_dir() {
        copy_new(&library_assets.join("assets"), &raw.join("assets"), None)?;
        taken.assets = Some(library_assets.join("assets"));
    }
    taken.write(dir)?;
    for (name, bytes) in &code {
        std::fs::write(raw.join(name), bytes).map_err(|e| format!("{name}: {e}"))?;
    }
    if mode == Mode::Debug {
        package.args(["-0", ""]);
    }
    package.arg(&raw);
    tool(&mut package)?;
    tool(
        Command::new(&zipalign)
            .args(["-f", "-p", "4"])
            .arg(&unaligned)
            .arg(&aligned),
    )?;
    tool(
        Command::new(&apksigner)
            .args(["sign", "--ks"])
            .arg(&key)
            .args(["--ks-pass", &format!("pass:{password}")])
            .arg(&aligned),
    )?;
    std::fs::rename(&aligned, apk).map_err(|e| format!("{}: {e}", apk.display()))?;
    // What the package now holds, for the packages made again from it (`android_pack`).
    std::fs::write(&manifest_path, &patched).map_err(|e| e.to_string())?;
    // Dex files of an earlier build that this one does not make again.
    for n in 2..100 {
        let _ = std::fs::remove_file(dir.join(dex_name(n)));
    }
    for (name, bytes) in &code {
        std::fs::write(dir.join(name), bytes).map_err(|e| format!("{name}: {e}"))?;
    }
    let _ = std::fs::remove_file(&unaligned);
    let _ = std::fs::remove_dir_all(&patched_dir);
    let _ = std::fs::remove_file(dir.join("frus-relinked.apk.tmp.idsig"));
    Ok(true)
}

/// Copies the files below `from` into `to`, keeping their paths, except those `under` (the
/// application's assets) already has: the application's win.
fn copy_new(from: &Path, to: &Path, under: Option<&Path>) -> Result<(), String> {
    for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            copy_new(
                &path,
                &to.join(&name),
                under.map(|u| u.join(&name)).as_deref(),
            )?;
        } else if !under.is_some_and(|u| u.join(&name).exists()) && !to.join(&name).exists() {
            std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
            std::fs::copy(&path, to.join(&name)).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// The name of a package's `n`th dex file: `classes.dex`, `classes2.dex`, ...
pub(crate) fn dex_name(n: usize) -> String {
    if n <= 1 {
        "classes.dex".to_string()
    } else {
        format!("classes{n}.dex")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_filters_ask_for_verification() {
        let manifest = r#"<activity><intent-filter><action android:name="android.intent.action.MAIN"/></intent-filter><intent-filter><action android:name="android.intent.action.VIEW"/><data android:scheme="https" android:host="tides.example"/></intent-filter><intent-filter><data android:scheme="myapp"/></intent-filter></activity>"#;
        let patched = add_auto_verify(manifest).unwrap();
        assert_eq!(patched.matches(VERIFY).count(), 1, "{patched}");
        assert!(patched.contains(
            "<intent-filter android:autoVerify=\"true\"><action android:name=\"android.intent.action.VIEW\"/><data android:scheme=\"https\""
        ));
        // The launcher's filter and the scheme's are left as they are.
        assert!(patched.starts_with(
            "<activity><intent-filter><action android:name=\"android.intent.action.MAIN\"/>"
        ));
        assert!(patched.ends_with(
            "<intent-filter><data android:scheme=\"myapp\"/></intent-filter></activity>"
        ));
        // Asked again: nothing to add.
        assert_eq!(add_auto_verify(&patched), None);
        assert_eq!(
            add_auto_verify("<intent-filter><data android:scheme=\"myapp\"/></intent-filter>"),
            None
        );
    }

    #[test]
    fn the_signing_key_is_read_from_the_manifest() {
        let toml = "[package.metadata.android]\nresources = \"res\"\n\n[package.metadata.android.signing.release]\npath = \"/keys/release.keystore\"\nkeystore_password = \"s3cret\"\n";
        assert_eq!(
            manifest_value(toml, "package.metadata.android", "resources").as_deref(),
            Some("res")
        );
        assert_eq!(
            manifest_value(
                toml,
                "package.metadata.android.signing.release",
                "keystore_password"
            )
            .as_deref(),
            Some("s3cret")
        );
        assert_eq!(
            manifest_value(toml, "package.metadata.android", "path"),
            None
        );
    }
}

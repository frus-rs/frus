// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Google Play services' SMS APIs in an application's package (milestone 1022).
//!
//! frus's `sms-code` feature asks Google Play services for the SMS holding a one-time code
//! (the SMS User Consent and SMS Retriever APIs), through Google's
//! `play-services-auth-api-phone` library, which is Java: it must be in the package's own code,
//! with what it runs on (`play-services-base`, `-basement`, `-tasks`, `androidx.core` and
//! `androidx.collection`), the services' version in the manifest and their activity declared.
//! frus-shell leaves a marker in the library (`frus-play-services-sms=<version>;`) of an
//! application that uses the feature; `android_google` fetches and shrinks the libraries with
//! the others a package needs: about 150 KB of dex. The resources of `-base` and `-basement`
//! (the texts of the services' own prompts, such as *update Google Play services*) go into the
//! package too, as an Android library's do.

use std::path::Path;

use crate::android_google::{Artifact, Library, ANDROIDX_CORE};

const MARKER: &[u8] = b"frus-play-services-sms=";
const GMS: &str = "com/google/android/gms";
/// The versions `play-services-auth-api-phone` 18.1.0 names.
const BASE: &str = "18.5.0";
const BASEMENT: &str = "18.4.0";
const TASKS: &str = "18.2.0";
const COLLECTION: &str = "1.0.0";
/// What R8 keeps: what `FrusSms` calls by name, and the activity the manifest names.
const KEEP: &str = "\
-keep public class com.google.android.gms.auth.api.phone.SmsRetriever { public *; }
-keep public class com.google.android.gms.auth.api.phone.SmsRetrieverClient { public *; }
-keep public class com.google.android.gms.common.GoogleApiAvailabilityLight { public *; }
-keep public class com.google.android.gms.common.api.Status { public *; }
-keep public class com.google.android.gms.common.api.CommonStatusCodes { public *; }
-keep public class com.google.android.gms.tasks.Task { public *; }
-keep public interface com.google.android.gms.tasks.OnFailureListener { *; }
-keep class com.google.android.gms.common.api.GoogleApiActivity { *; }
";

/// The SMS library version an application's libraries ask for, if one does.
pub(crate) fn version_in(dir: &Path, libraries: &[String]) -> Option<String> {
    crate::android_google::marker_in(dir, libraries, MARKER)
}

fn basement() -> Artifact {
    Artifact::aar(GMS, "play-services-basement", BASEMENT)
}

/// Google Play services' SMS library at `version`, with what it runs on, as `android_google`
/// puts them into a package.
pub(crate) fn library(version: &str) -> Library {
    Library {
        key: format!("sms-{version}"),
        artifacts: vec![
            Artifact::aar(GMS, "play-services-auth-api-phone", version),
            Artifact::aar(GMS, "play-services-base", BASE),
            basement(),
            Artifact::aar(GMS, "play-services-tasks", TASKS),
            Artifact::aar("androidx/core", "core", ANDROIDX_CORE),
            Artifact::jar("androidx/collection", "collection", COLLECTION),
        ],
        keep: KEEP,
        rules_of: vec![
            "play-services-auth-api-phone",
            "play-services-base",
            "play-services-basement",
            "play-services-tasks",
        ],
        resources_of: vec!["play-services-base", "play-services-basement"],
    }
}

/// The services' version the libraries are built for, which the manifest must declare: the
/// basement's `google_play_services_version`.
pub(crate) fn services_version() -> Result<String, String> {
    crate::android_google::resource_value(&basement(), "integer", "google_play_services_version")
        .ok_or_else(|| "play-services-basement names no google_play_services_version".into())
}

/// Whether a manifest already declares Google Play services' version.
pub(crate) fn in_manifest(manifest: &str) -> bool {
    manifest.contains("com.google.android.gms.version")
}

/// `manifest` with what Google Play services' libraries declare: the services' version, and
/// the activity through which they resolve a problem (an update to install, for one).
pub(crate) fn add_to_manifest(manifest: &str, services_version: &str) -> String {
    if in_manifest(manifest) {
        return manifest.to_string();
    }
    let inside = format!(
        "<meta-data android:name=\"com.google.android.gms.version\" android:value=\"{services_version}\"/>\
         <activity android:name=\"com.google.android.gms.common.api.GoogleApiActivity\" \
         android:exported=\"false\" android:theme=\"@android:style/Theme.Translucent.NoTitleBar\"/>"
    );
    let mut xml = manifest.to_string();
    if let Some(at) = xml.rfind("</application>") {
        xml.insert_str(at, &inside);
    }
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_names_the_version() {
        let mut library = vec![0u8; 64];
        library.extend_from_slice(b"frus-play-services-sms=18.1.0;sms codes");
        assert_eq!(
            crate::android_google::marker_in_bytes(&library, MARKER).as_deref(),
            Some("18.1.0")
        );
    }

    #[test]
    fn the_manifest_gains_the_services_declarations_once() {
        let manifest = r#"<manifest package="com.acme.app"><application android:hasCode="true"><activity android:name="dev.frus.FrusActivity"/></application></manifest>"#;
        let patched = add_to_manifest(manifest, "12451000");
        assert!(in_manifest(&patched));
        assert!(patched.contains(
            "android:name=\"com.google.android.gms.version\" android:value=\"12451000\""
        ));
        let activity = patched.find("GoogleApiActivity").unwrap();
        assert!(activity > patched.find("dev.frus.FrusActivity").unwrap());
        assert!(activity < patched.find("</application>").unwrap());
        assert_eq!(add_to_manifest(&patched, "12451000"), patched);
    }

    #[test]
    fn the_library_brings_what_it_runs_on() {
        let library = library("18.1.0");
        let names: Vec<_> = library.artifacts.iter().map(|a| a.name).collect();
        assert_eq!(
            names,
            [
                "play-services-auth-api-phone",
                "play-services-base",
                "play-services-basement",
                "play-services-tasks",
                "core",
                "collection"
            ]
        );
        assert_eq!(library.key, "sms-18.1.0");
        assert!(library.resources_of.iter().all(|r| names.contains(r)));
    }
}

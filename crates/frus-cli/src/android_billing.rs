// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Google Play Billing in an application's package (milestone 807).
//!
//! frus's `purchases` feature talks to Google Play through Google's Billing Library, which is
//! Java: it must be in the package's own code, with an activity of its own declared in the
//! manifest. frus-shell leaves a marker in the library (`frus-play-billing-library=<version>;`)
//! of an application that uses the feature; `android_google` fetches and shrinks the library
//! with the others a package needs.
//!
//! The library goes with the one dependency its purchase flow runs on (`androidx.core`): about
//! 330 KB of dex rather than 1.4 MB. Its telemetry dependency is left out (the library skips
//! its logging without it), and so is `androidx.activity`, which only the alternative billing
//! programs' activity uses.

use std::path::Path;

use crate::android_google::{Artifact, Library, ANDROIDX_CORE};

const MARKER: &[u8] = b"frus-play-billing-library=";
/// What R8 keeps: the library's public API, which frus's bridge calls by name, and the
/// activity the manifest names.
const KEEP: &str = "\
-keep public class com.android.billingclient.api.** { public *; }
-keep class com.android.billingclient.api.ProxyBillingActivity { *; }
";

/// The Billing Library version an application's libraries ask for, if one does.
pub(crate) fn version_in(dir: &Path, libraries: &[String]) -> Option<String> {
    crate::android_google::marker_in(dir, libraries, MARKER)
}

/// The Billing Library at `version`, as `android_google` puts it into a package.
pub(crate) fn library(version: &str) -> Library {
    Library {
        key: format!("billing-{version}"),
        artifacts: vec![
            Artifact::aar("com/android/billingclient", "billing", version),
            Artifact::aar("androidx/core", "core", ANDROIDX_CORE),
        ],
        keep: KEEP,
        rules_of: vec!["billing"],
        resources_of: Vec::new(),
    }
}

/// Whether a manifest already declares the Billing Library.
pub(crate) fn in_manifest(manifest: &str) -> bool {
    manifest.contains("com.android.billingclient.api.ProxyBillingActivity")
}

/// `manifest` with what the Billing Library declares: the `BILLING` permission, the store's
/// service among the packages it may see, its version, and its activity.
pub(crate) fn add_to_manifest(manifest: &str, version: &str) -> String {
    if in_manifest(manifest) {
        return manifest.to_string();
    }
    let outside = "<uses-permission android:name=\"com.android.vending.BILLING\"/>\
        <queries><intent><action android:name=\"com.android.vending.billing.InAppBillingService.BIND\"/></intent>\
        <intent><action android:name=\"com.google.android.apps.play.billingtestcompanion.BillingOverrideService.BIND\"/></intent></queries>";
    let inside = format!(
        "<meta-data android:name=\"com.google.android.play.billingclient.version\" android:value=\"{version}\"/>\
         <activity android:name=\"com.android.billingclient.api.ProxyBillingActivity\" \
         android:configChanges=\"keyboard|keyboardHidden|screenLayout|screenSize|orientation\" \
         android:exported=\"false\" android:theme=\"@android:style/Theme.Translucent.NoTitleBar\"/>"
    );
    let mut xml = manifest.to_string();
    if let Some(at) = xml.find("<application") {
        xml.insert_str(at, outside);
    }
    if let Some(at) = xml.rfind("</application>") {
        xml.insert_str(at, &inside);
    }
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_gains_the_library_s_declarations_once() {
        let manifest = r#"<manifest package="com.acme.app"><uses-permission android:name="android.permission.INTERNET"/><application android:hasCode="true"><activity android:name="dev.frus.FrusActivity"/></application></manifest>"#;
        let patched = add_to_manifest(manifest, "8.3.0");
        assert!(in_manifest(&patched));
        let permission = patched.find("com.android.vending.BILLING").unwrap();
        assert!(permission < patched.find("<application").unwrap());
        assert!(patched.contains("InAppBillingService.BIND"));
        assert!(patched.contains(
            "android:name=\"com.google.android.play.billingclient.version\" android:value=\"8.3.0\""
        ));
        let activity = patched.find("ProxyBillingActivity").unwrap();
        assert!(activity > patched.find("dev.frus.FrusActivity").unwrap());
        assert!(activity < patched.find("</application>").unwrap());
        assert_eq!(add_to_manifest(&patched, "8.3.0"), patched);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus sms-hash [--release]` (milestone 1022): the eleven characters an SMS must end with for
//! Google Play services' SMS Retriever API to hand it to the application
//! (`sms_code::retrieve`), made from the Android package name and the key the build signs
//! with, as the application's own `sms_code::app_hash` makes them on the device. The server that
//! sends the codes is configured with it: one hash for debug builds, one for release builds.
//! An application Google Play re-signs (Play App Signing) has a third, made from Google's key:
//! read it from `sms_code::app_hash` in the installed application.

use std::process::Command;

use base64::Engine;
use sha2::{Digest, Sha256};

use crate::cargo::Mode;

/// Prints the application's hash, for its debug key or, with `release`, its release key.
pub(crate) fn command(release: bool) -> Result<(), String> {
    let dir = std::env::current_dir().map_err(|e| e.to_string())?;
    let project = crate::project::Project::find(&dir)?;
    let mode = if release { Mode::Release } else { Mode::Debug };
    let key = crate::android_pack::signing_key(&project, mode, false)?;
    let keytool = crate::android_pack::jdk_tool("keytool")?;
    let list = Command::new(&keytool)
        .args(["-J-Duser.language=en", "-list", "-keystore"])
        .arg(&key.path)
        .arg("-storepass")
        .arg(&key.password)
        .output()
        .map_err(|e| format!("could not run keytool: {e}"))?;
    let listing = String::from_utf8_lossy(&list.stdout);
    let alias = crate::android_pack::key_alias(&listing).ok_or_else(|| {
        format!(
            "{} holds no private key keytool can list",
            key.path.display()
        )
    })?;
    let exported = Command::new(&keytool)
        .args(["-exportcert", "-keystore"])
        .arg(&key.path)
        .arg("-storepass")
        .arg(&key.password)
        .arg("-alias")
        .arg(&alias)
        .output()
        .map_err(|e| format!("could not run keytool: {e}"))?;
    if !exported.status.success() || exported.stdout.is_empty() {
        return Err(format!(
            "keytool could not export the certificate of {}: {}",
            key.path.display(),
            String::from_utf8_lossy(&exported.stderr).trim()
        ));
    }
    println!("{}", app_hash(&project.android_package, &exported.stdout));
    eprintln!(
        "{} ({} key, {}). End each SMS with it for sms_code::retrieve.",
        project.android_package,
        if release { "release" } else { "debug" },
        key.path.display()
    );
    Ok(())
}

/// The hash: the first nine bytes of the SHA-256 of `"<package> <certificate in hex>"`, in
/// base64, cut to eleven characters, as Google Play services makes it.
pub(crate) fn app_hash(package: &str, certificate: &[u8]) -> String {
    let hex: String = certificate.iter().map(|b| format!("{b:02x}")).collect();
    let digest = Sha256::digest(format!("{package} {hex}").as_bytes());
    let encoded = base64::engine::general_purpose::STANDARD_NO_PAD.encode(&digest[..9]);
    encoded[..11].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_eleven_characters_of_the_digest() {
        let hash = app_hash("com.example.widgets", &[0x30, 0x82, 0x01, 0x0a]);
        assert_eq!(hash.len(), 11);
        // Made by hand: SHA-256("com.example.widgets 3082010a"), nine bytes, base64.
        let digest = Sha256::digest(b"com.example.widgets 3082010a");
        let expected = base64::engine::general_purpose::STANDARD.encode(&digest[..9]);
        assert_eq!(hash, expected[..11]);
        // Another package, another hash.
        assert_ne!(
            app_hash("com.example.other", &[0x30, 0x82, 0x01, 0x0a]),
            hash
        );
    }
}

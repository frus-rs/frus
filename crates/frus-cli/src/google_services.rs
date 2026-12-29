// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **`google-services.json`** (milestone 1031): the file Firebase's console gives for an
//! application, put into its package as Google's Gradle plugin would, as string resources that
//! Firebase's libraries read when the application starts.
//!
//! The file sits beside the application's `Cargo.toml`, under the name the console gives it, or
//! `google-services.<flavor>.json` for a flavor of its own. One file may hold several
//! applications: the one with the package's name is taken. It is read only when a plugin brings
//! one of Firebase's libraries.

use std::path::{Path, PathBuf};

use crate::json::Value;
use crate::project::Project;

const FILE: &str = "google-services.json";

/// The resources file, as Android reads it, of what `text` says of the application `id`.
fn resources(text: &str, id: &str) -> Result<String, String> {
    let json = crate::json::parse(text).map_err(|e| format!("it is not JSON: {e}"))?;
    let string = |value: Option<&Value>, key: &str| {
        value
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let project = json.get("project_info");
    let clients = json.get("client").and_then(Value::as_array).unwrap_or(&[]);
    let package = |client: &Value| {
        string(
            client
                .get("client_info")
                .and_then(|i| i.get("android_client_info")),
            "package_name",
        )
    };
    let client = clients
        .iter()
        .find(|client| package(client).as_deref() == Some(id))
        .ok_or_else(|| {
            let held: Vec<String> = clients.iter().filter_map(package).collect();
            format!(
                "it holds nothing for {id}, only for {}: add the application under that name in \
                 Firebase's console and take the file again",
                if held.is_empty() {
                    "no application".to_string()
                } else {
                    held.join(", ")
                }
            )
        })?;
    let key = client
        .get("api_key")
        .and_then(Value::as_array)
        .and_then(|keys| keys.first());
    let key = string(key, "current_key");
    // The client a sign-in's server is known by: type 3, the application's web client.
    let web_client = client
        .get("oauth_client")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .find(|c| c.get("client_type").and_then(Value::as_f64) == Some(3.0));
    let values = [
        (
            "google_app_id",
            string(client.get("client_info"), "mobilesdk_app_id"),
        ),
        ("gcm_defaultSenderId", string(project, "project_number")),
        ("google_api_key", key.clone()),
        ("google_crash_reporting_api_key", key),
        ("project_id", string(project, "project_id")),
        ("google_storage_bucket", string(project, "storage_bucket")),
        ("firebase_database_url", string(project, "firebase_url")),
        ("default_web_client_id", string(web_client, "client_id")),
    ];
    if values[0].1.is_none() {
        return Err(format!("it gives no mobilesdk_app_id for {id}"));
    }
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n");
    for (name, value) in values {
        if let Some(value) = value {
            out.push_str(&format!(
                "    <string name=\"{name}\" translatable=\"false\">{}</string>\n",
                crate::permissions::xml_escape(&value)
            ));
        }
    }
    out.push_str("</resources>\n");
    Ok(out)
}

/// Whether the libraries among `plugins` hold one of Firebase's.
fn has_firebase(plugins: &[crate::plugins::Plugin]) -> bool {
    plugins.iter().any(|p| {
        p.android
            .maven
            .iter()
            .any(|m| m.starts_with("com.google.firebase:"))
    })
}

/// The application's file, its flavor's own first.
fn file(root: &Path, flavor: Option<&str>) -> Option<PathBuf> {
    flavor
        .map(|flavor| root.join(format!("google-services.{flavor}.json")))
        .into_iter()
        .chain([root.join(FILE)])
        .find(|path| path.is_file())
}

/// Writes the resources of the application's file into `res/values`, and says whether there
/// are some. Without the file, a build with one of Firebase's libraries is warned: they are in
/// the package and will not start.
pub(crate) fn write(
    project: &Project,
    id: &str,
    plugins: &[crate::plugins::Plugin],
    res: &Path,
) -> Result<bool, String> {
    let to = res.join("values").join("frus_google_services.xml");
    let _ = std::fs::remove_file(&to);
    if !has_firebase(plugins) {
        return Ok(false);
    }
    let flavor = project.variant.flavor.as_ref().map(|f| f.name.as_str());
    let Some(file) = file(&project.root, flavor) else {
        crate::report::warn(&format!(
            "warning: a plugin uses Firebase and there is no {FILE} beside Cargo.toml: take it \
             from Firebase's console (Project settings, Your apps), or Firebase will not start."
        ));
        return Ok(false);
    };
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let xml = resources(&text, id).map_err(|why| format!("{}: {why}", file.display()))?;
    std::fs::create_dir_all(res.join("values")).map_err(|e| format!("{}: {e}", res.display()))?;
    std::fs::write(&to, xml).map_err(|e| format!("{}: {e}", to.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = r#"{
      "project_info": {"project_number": "1234", "project_id": "tides-1", "storage_bucket": "tides-1.appspot.com"},
      "client": [
        {"client_info": {"mobilesdk_app_id": "1:1234:android:aa", "android_client_info": {"package_name": "com.acme.tides"}},
         "oauth_client": [{"client_id": "a.apps", "client_type": 1}, {"client_id": "web.apps", "client_type": 3}],
         "api_key": [{"current_key": "K<1>"}]},
        {"client_info": {"mobilesdk_app_id": "1:1234:android:bb", "android_client_info": {"package_name": "com.acme.tides.dev"}},
         "oauth_client": [], "api_key": [{"current_key": "K2"}]}
      ], "configuration_version": "1"}"#;

    #[test]
    fn the_application_s_own_values_become_resources() {
        let xml = resources(TWO, "com.acme.tides").unwrap();
        for line in [
            r#"<string name="google_app_id" translatable="false">1:1234:android:aa</string>"#,
            r#"<string name="gcm_defaultSenderId" translatable="false">1234</string>"#,
            r#"<string name="google_api_key" translatable="false">K&lt;1&gt;</string>"#,
            r#"<string name="project_id" translatable="false">tides-1</string>"#,
            r#"<string name="default_web_client_id" translatable="false">web.apps</string>"#,
        ] {
            assert!(xml.contains(line), "{line} in {xml}");
        }
        assert!(!xml.contains("firebase_database_url"), "{xml}");
        let dev = resources(TWO, "com.acme.tides.dev").unwrap();
        assert!(dev.contains("android:bb") && !dev.contains("default_web_client_id"));
    }

    #[test]
    fn another_application_s_file_is_refused_by_name() {
        let why = resources(TWO, "com.acme.other").unwrap_err();
        assert!(
            why.contains("com.acme.other") && why.contains("com.acme.tides, com.acme.tides.dev"),
            "{why}"
        );
        assert!(resources("{", "a.b").unwrap_err().contains("not JSON"));
        assert!(resources("{}", "a.b")
            .unwrap_err()
            .contains("no application"));
    }

    #[test]
    fn a_flavor_s_own_file_goes_first() {
        let dir = std::env::temp_dir().join(format!("frus-gs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(file(&dir, Some("dev")), None);
        std::fs::write(dir.join(FILE), "").unwrap();
        assert_eq!(file(&dir, Some("dev")), Some(dir.join(FILE)));
        let own = dir.join("google-services.dev.json");
        std::fs::write(&own, "").unwrap();
        assert_eq!(file(&dir, Some("dev")), Some(own));
        assert_eq!(file(&dir, None), Some(dir.join(FILE)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

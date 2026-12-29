// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The plugins' Apple side** (milestone 862): their `Info.plist` keys and entitlements, merged
//! for iOS or macOS.
//!
//! A plugin's `apple` table counts for both, its `ios` or `macos` table for one, and wins over
//! `apple` for a key both declare. Across plugins a key declared twice with the same value is
//! taken once, and a list is the union of every plugin's lists (`UIBackgroundModes`: one plugin
//! plays audio, another follows the location); any other difference stops the build, naming
//! both plugins. The application's own declaration wins. The keys frus writes itself (the
//! bundle's name, identifier and versions) are not a plugin's to change.

use super::{who, Platform, Plugin};
use crate::json::Value;
use crate::permissions::xml_escape;

/// What a value cannot be in a property list, if anything.
pub(crate) fn not_a_plist_value(value: &Value) -> Option<String> {
    match value {
        Value::Null => Some("a property list has no null".into()),
        Value::Array(items) => items.iter().find_map(not_a_plist_value),
        Value::Object(members) => members.iter().find_map(|(_, v)| not_a_plist_value(v)),
        _ => None,
    }
}

/// The keys frus writes into every bundle's `Info.plist`.
const FRUS_KEYS: &[&str] = &[
    "CFBundleDevelopmentRegion",
    "CFBundleExecutable",
    "CFBundleIdentifier",
    "CFBundleInfoDictionaryVersion",
    "CFBundleName",
    "CFBundleDisplayName",
    "CFBundlePackageType",
    "CFBundleShortVersionString",
    "CFBundleVersion",
    "LSMinimumSystemVersion",
    "NSPrincipalClass",
];

/// One merged key: its value, and who declared it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Key {
    pub name: String,
    pub value: Value,
    pub from: String,
    pub from_app: bool,
}

/// Every plugin's Apple declarations for one platform, merged.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Merged {
    pub info_plist: Vec<Key>,
    pub entitlements: Vec<Key>,
    pub frameworks: Vec<String>,
}

/// Whether an entitlement needs a provisioning profile: macOS refuses to start a program
/// signed for this machine alone (ad hoc) that claims one, though `codesign` signs it.
pub(crate) fn is_restricted(entitlement: &str) -> bool {
    entitlement.starts_with("com.apple.developer.")
        || matches!(
            entitlement,
            "aps-environment"
                | "application-identifier"
                | "com.apple.application-identifier"
                | "keychain-access-groups"
                | "com.apple.developer.team-identifier"
        )
}

impl Merged {
    /// What a signature for this machine alone (ad hoc) can carry: the entitlements without the
    /// restricted ones, and the names of those left out.
    pub(crate) fn for_ad_hoc_signing(&self) -> (Merged, Vec<String>) {
        let mut kept = self.clone();
        let mut left_out = Vec::new();
        kept.entitlements.retain(|key| {
            let restricted = is_restricted(&key.name);
            if restricted {
                left_out.push(key.name.clone());
            }
            !restricted
        });
        (kept, left_out)
    }

    /// The entitlements, as the property list `codesign --entitlements` reads; None when no
    /// plugin declares one.
    pub(crate) fn entitlements_plist(&self) -> Option<String> {
        if self.entitlements.is_empty() {
            return None;
        }
        let mut plist = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n<dict>\n",
        );
        for key in &self.entitlements {
            plist.push_str(&format!(
                "\t<key>{}</key>\n\t{}\n",
                xml_escape(&key.name),
                plist_value(&key.value)
            ));
        }
        plist.push_str("</dict>\n</plist>\n");
        Some(plist)
    }
}

/// The plugins' declarations for `platform` (iOS or macOS), merged: the application's first,
/// which win. `app_keys` are the `Info.plist` keys the application writes itself (its usage
/// strings), which settle what plugins declare differently as well.
pub(crate) fn merge(
    plugins: &[Plugin],
    platform: Platform,
    app_keys: &[&str],
) -> Result<Merged, String> {
    let mut merged = Merged::default();
    let mut conflicts: Vec<(String, String)> = Vec::new();
    let ordered = plugins
        .iter()
        .filter(|p| p.is_app)
        .chain(plugins.iter().filter(|p| !p.is_app));
    for plugin in ordered {
        let own = match platform {
            Platform::Ios => &plugin.ios,
            _ => &plugin.macos,
        };
        // `apple` first, then the platform's own table over it.
        let mut info: Vec<(String, Value)> = plugin.apple.info_plist.clone();
        let mut entitlements: Vec<(String, Value)> = plugin.apple.entitlements.clone();
        for (target, specific) in [
            (&mut info, &own.info_plist),
            (&mut entitlements, &own.entitlements),
        ] {
            for (name, value) in specific {
                match target.iter_mut().find(|(n, _)| n == name) {
                    Some(slot) => slot.1 = value.clone(),
                    None => target.push((name.clone(), value.clone())),
                }
            }
        }
        for (name, _) in &info {
            if FRUS_KEYS.contains(&name.as_str()) {
                return Err(format!(
                    "{} declares the Info.plist key {name}, which frus writes itself from the \
                     application's Cargo.toml",
                    who(plugin)
                ));
            }
        }
        add(
            &mut merged.info_plist,
            info,
            plugin,
            "Info.plist key",
            &mut conflicts,
        );
        add(
            &mut merged.entitlements,
            entitlements,
            plugin,
            "entitlement",
            &mut conflicts,
        );
        for framework in plugin.apple.frameworks.iter().chain(&own.frameworks) {
            if !merged.frameworks.contains(framework) {
                merged.frameworks.push(framework.clone());
            }
        }
    }
    let unsettled: Vec<String> = conflicts
        .into_iter()
        .filter(|(key, _)| !app_keys.contains(&key.as_str()))
        .map(|(_, message)| message)
        .collect();
    if !unsettled.is_empty() {
        return Err(unsettled.join("\n\n"));
    }
    Ok(merged)
}

/// `declared` added to `merged`; what differs from another plugin's goes to `conflicts`, as
/// `(key, message)`.
fn add(
    merged: &mut Vec<Key>,
    declared: Vec<(String, Value)>,
    plugin: &Plugin,
    what: &str,
    conflicts: &mut Vec<(String, String)>,
) {
    for (name, value) in declared {
        let Some(old) = merged.iter_mut().find(|k| k.name == name) else {
            merged.push(Key {
                name,
                value,
                from: who(plugin),
                from_app: plugin.is_app,
            });
            continue;
        };
        if old.value == value {
            continue;
        }
        if let (Value::Array(have), Value::Array(more)) = (&mut old.value, &value) {
            for item in more {
                if !have.contains(item) {
                    have.push(item.clone());
                }
            }
            continue;
        }
        // The application's own declaration, taken first, wins.
        if old.from_app {
            continue;
        }
        let message = format!(
            "two plugins declare the {what} {name} differently:\n  {}: {}\n  {}: {}\n\
             The application chooses by declaring it in its own [{}.<apple|ios|macos>].",
            old.from,
            old.value.to_json(),
            who(plugin),
            value.to_json(),
            super::SECTION
        );
        conflicts.push((name, message));
    }
}

/// A value as property-list XML: `<string>`, `<integer>`, `<real>`, `<true/>`, `<array>`,
/// `<dict>`.
pub(crate) fn plist_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(true) => "<true/>".into(),
        Value::Bool(false) => "<false/>".into(),
        Value::Number(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => {
            format!("<integer>{}</integer>", *n as i64)
        }
        Value::Number(n) => format!("<real>{n}</real>"),
        Value::String(s) => format!("<string>{}</string>", xml_escape(s)),
        Value::Array(items) => {
            let inner: String = items.iter().map(plist_value).collect();
            format!("<array>{inner}</array>")
        }
        Value::Object(members) => {
            let inner: String = members
                .iter()
                .map(|(k, v)| format!("<key>{}</key>{}", xml_escape(k), plist_value(v)))
                .collect();
            format!("<dict>{inner}</dict>")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn plugin(name: &str, table: &str) -> Plugin {
        super::super::parse(
            name,
            "0.1.0",
            std::path::Path::new("/p"),
            false,
            &parse(table).unwrap(),
            &|_| true,
        )
        .unwrap()
    }

    #[test]
    fn info_plist_keys_and_entitlements_are_merged_per_platform() {
        let tags = plugin(
            "tags",
            r#"{"apple": {"info_plist": {"NFCReaderUsageDescription": "Reads tags.", "UIBackgroundModes": ["audio"]}},
                "ios": {"info_plist": {"NFCReaderUsageDescription": "Reads your tags."},
                        "entitlements": {"com.apple.developer.nfc.readersession.formats": ["TAG"]},
                        "frameworks": ["CoreNFC"]},
                "macos": {"entitlements": {"com.apple.security.device.bluetooth": true}}}"#,
        );
        let where_ = plugin(
            "where",
            r#"{"apple": {"info_plist": {"UIBackgroundModes": ["location", "audio"], "Retries": 3, "Scale": 1.5}}}"#,
        );
        let ios = merge(&[tags.clone(), where_.clone()], Platform::Ios, &[]).unwrap();
        let names: Vec<_> = ios.info_plist.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "NFCReaderUsageDescription",
                "UIBackgroundModes",
                "Retries",
                "Scale"
            ]
        );
        assert_eq!(
            ios.info_plist[0].value,
            Value::String("Reads your tags.".into()),
            "ios wins over apple"
        );
        assert_eq!(
            plist_value(&ios.info_plist[1].value),
            "<array><string>audio</string><string>location</string></array>"
        );
        assert_eq!(
            plist_value(&ios.info_plist[2].value),
            "<integer>3</integer>"
        );
        assert_eq!(plist_value(&ios.info_plist[3].value), "<real>1.5</real>");
        assert_eq!(ios.frameworks, ["CoreNFC"]);
        let entitlements = ios.entitlements_plist().unwrap();
        assert!(entitlements.contains(
            "<key>com.apple.developer.nfc.readersession.formats</key>\n\t<array><string>TAG</string></array>"
        ), "{entitlements}");
        assert!(!entitlements.contains("bluetooth"));
        let macos = merge(&[tags, where_], Platform::Macos, &[]).unwrap();
        assert_eq!(
            macos.info_plist[0].value,
            Value::String("Reads tags.".into())
        );
        assert!(macos
            .entitlements_plist()
            .unwrap()
            .contains("<key>com.apple.security.device.bluetooth</key>\n\t<true/>"));
        assert!(merge(&[], Platform::Ios, &[])
            .unwrap()
            .entitlements_plist()
            .is_none());
    }

    #[test]
    fn a_difference_between_plugins_is_named_and_the_application_chooses() {
        let a = plugin(
            "a",
            r#"{"ios": {"entitlements": {"aps-environment": "development"}}}"#,
        );
        let b = plugin(
            "b",
            r#"{"apple": {"entitlements": {"aps-environment": "production"}}}"#,
        );
        let error = merge(&[a.clone(), b.clone()], Platform::Ios, &[]).unwrap_err();
        assert!(
            error.contains("two plugins declare the entitlement aps-environment differently"),
            "{error}"
        );
        assert!(error.contains("a 0.1.0: \"development\""), "{error}");
        assert!(error.contains("b 0.1.0: \"production\""), "{error}");
        let mut app = plugin(
            "app",
            r#"{"ios": {"entitlements": {"aps-environment": "production"}}}"#,
        );
        app.is_app = true;
        // A, B and the application, last as the walk orders them: the application settles it.
        let merged = merge(&[a, b, app], Platform::Ios, &[]).unwrap();
        assert_eq!(
            merged.entitlements[0].value,
            Value::String("production".into())
        );
        assert!(merged.entitlements[0].from.contains("the application"));
        // So do the usage strings of the application's own permissions table.
        let c = plugin(
            "c",
            r#"{"apple": {"info_plist": {"NSCameraUsageDescription": "One."}}}"#,
        );
        let d = plugin(
            "d",
            r#"{"apple": {"info_plist": {"NSCameraUsageDescription": "Two."}}}"#,
        );
        assert!(merge(&[c.clone(), d.clone()], Platform::Ios, &[]).is_err());
        assert!(merge(&[c, d], Platform::Ios, &["NSCameraUsageDescription"]).is_ok());
        let sneaky = plugin(
            "sneaky",
            r#"{"apple": {"info_plist": {"CFBundleIdentifier": "x"}}}"#,
        );
        assert!(merge(&[sneaky], Platform::Macos, &[])
            .unwrap_err()
            .contains("frus writes itself"));
    }

    #[test]
    fn restricted_entitlements_are_left_out_of_an_ad_hoc_signature() {
        let p = plugin(
            "p",
            r#"{"macos": {"entitlements": {"com.apple.developer.icloud-services": ["CloudKit"],
                "aps-environment": "development", "com.apple.security.device.camera": true}}}"#,
        );
        let merged = merge(&[p], Platform::Macos, &[]).unwrap();
        let (kept, left_out) = merged.for_ad_hoc_signing();
        assert_eq!(
            left_out,
            ["com.apple.developer.icloud-services", "aps-environment"]
        );
        let names: Vec<_> = kept.entitlements.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names, ["com.apple.security.device.camera"]);
    }

    #[test]
    fn values_are_written_as_property_lists() {
        let value = parse(r#"{"a": [true, false, "x<y"], "b": {"c": 2}}"#).unwrap();
        assert_eq!(
            plist_value(&value),
            "<dict><key>a</key><array><true/><false/><string>x&lt;y</string></array><key>b</key><dict><key>c</key><integer>2</integer></dict></dict>"
        );
    }
}

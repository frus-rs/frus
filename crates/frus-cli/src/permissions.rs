// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The permissions an application declares** (milestone 744): one table in its `Cargo.toml`,
//! and every platform's own declaration written from it.
//!
//! ```toml
//! [package.metadata.frus.permissions]
//! camera = "Scans the code on your ticket."
//! microphone = "Records your voice notes."
//! location = "Shows the shops near you."
//! notifications = true
//! nfc = "Reads the tag on your locker."
//! bluetooth = "Reads your heart-rate strap."
//! contacts = "Invites your friends."
//! calendar = "Adds the concert to your calendar."
//! photos = "Picks a picture for your profile."
//! activity = "Counts your steps."
//! location_always = "Tracks your run with the screen off."
//! body_sensors = "Shows your heart rate during the workout."
//! biometrics = "Unlocks your saved cards."
//! ```
//!
//! The text is the reason the person reads in the system's question on macOS and iOS, which end
//! an application that asks without one: every permission but notifications must have it.
//! Notifications need none, so `true` declares them. `location_always` (milestone 904) needs
//! `location` declared too: the background is only asked for after it.
//!
//! What is written from it:
//!
//! - **macOS**: the usage strings, in the `Info.plist` of the `.app` that `frus build` and
//!   `frus run` make (see `bundle`).
//! - **Android**: the `[[package.metadata.android.uses_permission]]` tables cargo-apk turns into
//!   the manifest's `<uses-permission>`, added to `Cargo.toml` when one is missing.
//! - **Linux**: for `biometrics`, the polkit action of the packages (see `installer`,
//!   milestone 1028).
//! - **iOS** takes the same usage strings, from [`usage_strings`], once frus builds for it.

use std::fmt;
use std::path::Path;

/// The table the permissions are declared in.
pub(crate) const SECTION: &str = "package.metadata.frus.permissions";

/// The table cargo-apk reads a permission from, once per permission.
const ANDROID: &str = "[package.metadata.android.uses_permission]";

/// What an application may ask the person for: the shell's `Permission`, by the name the table
/// gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Camera,
    Microphone,
    Location,
    Notifications,
    /// Reading and writing NFC tags (`frus::nfc`, milestone 934): granted on install on
    /// Android, a reason shown on iOS.
    Nfc,
    /// Bluetooth Low Energy (`frus::ble`, milestone 941): "Nearby devices" from Android 12, the
    /// precise location before it, a reason shown on iOS and macOS.
    Bluetooth,
    Contacts,
    Calendar,
    Photos,
    Activity,
    LocationAlways,
    /// The sensors on the person's body, a heart rate monitor (`Sensor::HeartRate`,
    /// milestone 963): `BODY_SENSORS` on Android, Health's reason on iOS.
    BodySensors,
    /// The system's check of the device's owner (`frus::local_auth`, milestone 900).
    Biometrics,
}

impl Kind {
    const ALL: [Kind; 13] = [
        Kind::Camera,
        Kind::Microphone,
        Kind::Location,
        Kind::Notifications,
        Kind::Nfc,
        Kind::Bluetooth,
        Kind::Contacts,
        Kind::Calendar,
        Kind::Photos,
        Kind::Activity,
        Kind::LocationAlways,
        Kind::BodySensors,
        Kind::Biometrics,
    ];

    fn key(self) -> &'static str {
        match self {
            Kind::Camera => "camera",
            Kind::Microphone => "microphone",
            Kind::Location => "location",
            Kind::Notifications => "notifications",
            Kind::Nfc => "nfc",
            Kind::Bluetooth => "bluetooth",
            Kind::Contacts => "contacts",
            Kind::Calendar => "calendar",
            Kind::Photos => "photos",
            Kind::Activity => "activity",
            Kind::LocationAlways => "location_always",
            Kind::BodySensors => "body_sensors",
            Kind::Biometrics => "biometrics",
        }
    }

    /// What the application wants, in the words of the error that asks for a reason.
    fn wants(self) -> &'static str {
        match self {
            Kind::Camera => "the camera",
            Kind::Microphone => "the microphone",
            Kind::Location => "the location",
            Kind::Notifications => "notifications",
            Kind::Nfc => "NFC",
            Kind::Bluetooth => "Bluetooth",
            Kind::Contacts => "the contacts",
            Kind::Calendar => "the calendar",
            Kind::Photos => "the photos",
            Kind::Activity => "the physical activity",
            Kind::LocationAlways => "the location in the background",
            Kind::BodySensors => "the body sensors",
            Kind::Biometrics => "the fingerprint or face check",
        }
    }

    /// Whether the system's question shows a reason, which must then be declared.
    fn needs_reason(self) -> bool {
        self != Kind::Notifications
    }

    /// The `Info.plist` key holding the reason, on macOS and iOS alike.
    fn usage_key(self) -> Option<&'static str> {
        match self {
            Kind::Camera => Some("NSCameraUsageDescription"),
            Kind::Microphone => Some("NSMicrophoneUsageDescription"),
            Kind::Location => Some("NSLocationWhenInUseUsageDescription"),
            Kind::Notifications => None,
            Kind::Nfc => Some("NFCReaderUsageDescription"),
            Kind::Bluetooth => Some("NSBluetoothAlwaysUsageDescription"),
            Kind::Contacts => Some("NSContactsUsageDescription"),
            Kind::Calendar => Some("NSCalendarsUsageDescription"),
            Kind::Photos => Some("NSPhotoLibraryUsageDescription"),
            Kind::Activity => Some("NSMotionUsageDescription"),
            Kind::LocationAlways => Some("NSLocationAlwaysAndWhenInUseUsageDescription"),
            // A heart rate is read through Health on iOS.
            Kind::BodySensors => Some("NSHealthShareUsageDescription"),
            // Face ID's question; iOS ends an application that uses it without one.
            Kind::Biometrics => Some("NSFaceIDUsageDescription"),
        }
    }

    /// What Android's manifest must name, for every version the application runs on: the
    /// shell asks for the ones the device's version has.
    fn android_names(self) -> &'static [&'static str] {
        match self {
            Kind::Camera => &["android.permission.CAMERA"],
            Kind::Microphone => &["android.permission.RECORD_AUDIO"],
            Kind::Location => &[
                "android.permission.ACCESS_FINE_LOCATION",
                "android.permission.ACCESS_COARSE_LOCATION",
            ],
            Kind::Notifications => &["android.permission.POST_NOTIFICATIONS"],
            Kind::Nfc => &["android.permission.NFC"],
            // From Android 12 the first two; before, the last three (see `android_flags`).
            Kind::Bluetooth => &[
                "android.permission.BLUETOOTH_SCAN",
                "android.permission.BLUETOOTH_CONNECT",
                "android.permission.BLUETOOTH",
                "android.permission.BLUETOOTH_ADMIN",
                "android.permission.ACCESS_FINE_LOCATION",
            ],
            Kind::Contacts => &["android.permission.READ_CONTACTS"],
            Kind::Calendar => &[
                "android.permission.READ_CALENDAR",
                "android.permission.WRITE_CALENDAR",
            ],
            // Android 13's pair, and the storage before it.
            Kind::Photos => &[
                "android.permission.READ_MEDIA_IMAGES",
                "android.permission.READ_MEDIA_VIDEO",
                "android.permission.READ_EXTERNAL_STORAGE",
            ],
            Kind::Activity => &["android.permission.ACTIVITY_RECOGNITION"],
            Kind::LocationAlways => &["android.permission.ACCESS_BACKGROUND_LOCATION"],
            Kind::BodySensors => &["android.permission.BODY_SENSORS"],
            // Granted at install, with no question asked.
            Kind::Biometrics => &["android.permission.USE_BIOMETRIC"],
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

/// One permission the application declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Declared {
    pub kind: Kind,
    /// Why the application wants it, as the person reads it.
    pub reason: Option<String>,
}

/// The declared permissions, from the table's lines as the manifest holds them: `(key, value)`,
/// the value as written after the `=`.
pub(crate) fn parse(lines: &[(String, String)]) -> Result<Vec<Declared>, String> {
    let mut declared: Vec<Declared> = Vec::new();
    for (key, raw) in lines {
        let Some(kind) = Kind::ALL.into_iter().find(|kind| kind.key() == key) else {
            return Err(format!(
                "[{SECTION}] has `{key}`, which is not a permission frus knows: it knows {}",
                Kind::ALL.map(Kind::key).join(", ")
            ));
        };
        if declared.iter().any(|d| d.kind == kind) {
            return Err(format!("[{SECTION}] declares `{key}` twice"));
        }
        let missing_reason = || {
            format!(
                "[{SECTION}] `{key}` needs the reason the person is shown, as text: \
                 {key} = \"Why the application wants {}.\" macOS and iOS end an application \
                 that asks without one",
                kind.wants()
            )
        };
        let reason = match value(raw).map_err(|why| format!("[{SECTION}] `{key}`: {why}"))? {
            Value::Bool(false) => continue,
            Value::Bool(true) if kind.needs_reason() => return Err(missing_reason()),
            Value::Bool(true) => None,
            Value::Text(text) if text.trim().is_empty() => {
                if kind.needs_reason() {
                    return Err(missing_reason());
                }
                None
            }
            Value::Text(text) => {
                if let Some(c) = text
                    .chars()
                    .find(|c| c.is_control() && !matches!(c, '\n' | '\t'))
                {
                    return Err(format!(
                        "[{SECTION}] `{key}`: the reason holds the control character U+{:04X}, \
                         which an Info.plist cannot carry",
                        c as u32
                    ));
                }
                Some(text.trim().to_string())
            }
        };
        declared.push(Declared { kind, reason });
    }
    let has = |kind: Kind| declared.iter().any(|d| d.kind == kind);
    if has(Kind::LocationAlways) && !has(Kind::Location) {
        return Err(format!(
            "[{SECTION}] declares `location_always` without `location`: the location in the \
             background is only asked for once the location is granted, and iOS reads both \
             reasons. Add location = \"Why the application wants the location.\""
        ));
    }
    Ok(declared)
}

/// The `Info.plist` keys and their text, in the order declared: what macOS and iOS read before
/// they ask.
pub(crate) fn usage_strings(declared: &[Declared]) -> Vec<(&'static str, &str)> {
    declared
        .iter()
        .filter_map(|d| Some((d.kind.usage_key()?, d.reason.as_deref()?)))
        .collect()
}

/// The Android permissions frus itself uses, declared for every application: the vibrator that
/// stands in for the system's touch feedback (`frus::haptics`), reading which network the
/// device is on (`frus::connectivity`, milestone 777), and opening sockets: HTTP requests, web
/// views and network video all need INTERNET, and without it every connection fails as if the
/// device were offline (milestone 808). All three are granted when the application is
/// installed, without a question to the person.
pub(crate) const ALWAYS: [&str; 3] = [
    "android.permission.VIBRATE",
    "android.permission.ACCESS_NETWORK_STATE",
    "android.permission.INTERNET",
];

/// The Android permissions the declarations need, each once.
pub(crate) fn android_permissions(declared: &[Declared]) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = Vec::new();
    for name in declared.iter().flat_map(|d| d.kind.android_names()) {
        if !names.contains(name) {
            names.push(name);
        }
    }
    names
}

/// The text to add to `manifest` so that cargo-apk declares every permission in `wanted`, or
/// `None` when it already does. An inline `uses_permission = [...]` cannot be added to by
/// tables: what it lacks is an error, naming what to add.
pub(crate) fn android_additions(manifest: &str, wanted: &[&str]) -> Result<Option<String>, String> {
    let mut section = String::new();
    let mut named: Vec<String> = Vec::new();
    let mut inline = false;
    for line in manifest.lines() {
        let line = line.trim();
        if let Some(header) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = header.trim().to_string();
            continue;
        }
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        match (section.as_str(), key.trim()) {
            (ANDROID, "name") => {
                if let Ok(Value::Text(name)) = value(raw) {
                    named.push(name);
                }
            }
            ("package.metadata.android", "uses_permission") => {
                inline = true;
                named.extend(
                    raw.split('"')
                        .filter(|part| part.starts_with("android.permission."))
                        .map(str::to_string),
                );
            }
            _ => {}
        }
    }
    let missing: Vec<&str> = wanted
        .iter()
        .copied()
        .filter(|name| !named.iter().any(|n| n == name))
        .collect();
    if missing.is_empty() {
        return Ok(None);
    }
    if inline {
        return Err(format!(
            "[{SECTION}] needs {} in Android's manifest, and the `uses_permission` list of \
             [package.metadata.android] does not name it: add it there",
            missing.join(", ")
        ));
    }
    let newline = if manifest.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut text = String::new();
    if !manifest.is_empty() && !manifest.ends_with('\n') {
        text.push_str(newline);
    }
    text.push_str(newline);
    text.push_str(&format!(
        "# Written by frus: Android refuses, without asking, a permission its \
         manifest does not name.{newline}"
    ));
    for (i, name) in missing.iter().enumerate() {
        if i > 0 {
            text.push_str(newline);
        }
        text.push_str(&format!("[{ANDROID}]{newline}name = \"{name}\"{newline}"));
    }
    Ok(Some(text))
}

/// `manifest` (the `AndroidManifest.xml` cargo-apk wrote) with the attributes cargo-apk cannot
/// write on Bluetooth's permissions, or `None` when nothing is missing: `BLUETOOTH_SCAN` says
/// the scans never locate the person (`neverForLocation`), so that Android 12 and later deliver
/// results without the location, and the permissions Android 12 replaced stop at Android 11
/// (`maxSdkVersion="30"`). An attribute the application wrote itself is kept.
pub(crate) fn android_flags(manifest: &str) -> Option<String> {
    let mut xml = manifest.to_string();
    let wanted = [
        (
            "android.permission.BLUETOOTH_SCAN",
            "android:usesPermissionFlags",
            "neverForLocation",
        ),
        (
            "android.permission.BLUETOOTH",
            "android:maxSdkVersion",
            "30",
        ),
        (
            "android.permission.BLUETOOTH_ADMIN",
            "android:maxSdkVersion",
            "30",
        ),
    ];
    for (name, attribute, value) in wanted {
        let named = format!("android:name=\"{name}\"");
        let Some(at) = xml.find(&named) else {
            continue;
        };
        let Some(start) = xml[..at].rfind('<') else {
            continue;
        };
        let Some(length) = xml[start..].find('>') else {
            continue;
        };
        let element = &xml[start..start + length];
        if !element.starts_with("<uses-permission") || element.contains(attribute) {
            continue;
        }
        xml.insert_str(at, &format!("{attribute}=\"{value}\" "));
    }
    (xml != manifest).then_some(xml)
}

/// Adds to the application's `Cargo.toml` the Android permissions its declarations need, saying
/// which. Nothing is written when none is missing.
pub(crate) fn write_android(root: &Path, declared: &[Declared]) -> Result<(), String> {
    let mut wanted: Vec<&str> = ALWAYS.to_vec();
    wanted.extend(android_permissions(declared));
    let path = root.join("Cargo.toml");
    let manifest = std::fs::read_to_string(&path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let Some(addition) = android_additions(&manifest, &wanted)? else {
        return Ok(());
    };
    std::fs::write(&path, format!("{manifest}{addition}"))
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    crate::report::say(&format!(
        "Declared for Android in Cargo.toml: {}",
        wanted
            .iter()
            .filter(|name| addition.contains(*name))
            .copied()
            .collect::<Vec<_>>()
            .join(", ")
    ));
    Ok(())
}

/// `text` as XML character data: what a plist `<string>` may hold.
pub(crate) fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// A value of the table, as far as permissions go.
#[derive(Debug, PartialEq, Eq)]
enum Value {
    Bool(bool),
    Text(String),
}

/// The TOML value written after a key's `=`: a boolean, a basic string with its escapes, or a
/// literal string; a comment may follow.
fn value(raw: &str) -> Result<Value, String> {
    let raw = raw.trim();
    let (value, rest) = if raw.starts_with("\"\"\"") || raw.starts_with("'''") {
        return Err("write the reason on one line".into());
    } else if let Some(body) = raw.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = body.char_indices();
        let mut end = None;
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    end = Some(i + 1);
                    break;
                }
                '\\' => {
                    let (_, escape) = chars.next().ok_or("a string is not closed")?;
                    match escape {
                        'b' => out.push('\u{8}'),
                        't' => out.push('\t'),
                        'n' => out.push('\n'),
                        'f' => out.push('\u{c}'),
                        'r' => out.push('\r'),
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        'u' | 'U' => {
                            let digits = if escape == 'u' { 4 } else { 8 };
                            let hex: String = chars.by_ref().take(digits).map(|(_, c)| c).collect();
                            let code = u32::from_str_radix(&hex, 16)
                                .ok()
                                .filter(|_| hex.len() == digits)
                                .and_then(char::from_u32)
                                .ok_or_else(|| format!("`\\{escape}{hex}` is not a character"))?;
                            out.push(code);
                        }
                        other => return Err(format!("`\\{other}` is not an escape TOML knows")),
                    }
                }
                c => out.push(c),
            }
        }
        let end = end.ok_or("a string is not closed")?;
        (Value::Text(out), &body[end..])
    } else if let Some(body) = raw.strip_prefix('\'') {
        let end = body.find('\'').ok_or("a string is not closed")?;
        (Value::Text(body[..end].to_string()), &body[end + 1..])
    } else {
        let word = raw.split('#').next().unwrap_or("").trim();
        let rest = &raw[word.len()..];
        match word {
            "true" => (Value::Bool(true), rest),
            "false" => (Value::Bool(false), rest),
            other => {
                return Err(format!(
                    "`{other}` is neither the reason, as text, nor true or false"
                ))
            }
        }
    };
    let rest = rest.trim();
    if !rest.is_empty() && !rest.starts_with('#') {
        return Err(format!("`{rest}` follows the value"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn the_table_declares_each_permission_with_its_reason() {
        let declared = parse(&lines(&[
            (
                "camera",
                r#" "Scans the code on your ticket."  # shown by macOS"#,
            ),
            ("microphone", r#" 'Records C:\notes "as said".'"#),
            ("location", r#" "Shops \"near\" you \u00e9\n2""#),
            ("notifications", " true"),
        ]))
        .unwrap();
        assert_eq!(
            declared,
            [
                Declared {
                    kind: Kind::Camera,
                    reason: Some("Scans the code on your ticket.".into())
                },
                Declared {
                    kind: Kind::Microphone,
                    reason: Some(r#"Records C:\notes "as said"."#.into())
                },
                Declared {
                    kind: Kind::Location,
                    reason: Some("Shops \"near\" you \u{e9}\n2".into())
                },
                Declared {
                    kind: Kind::Notifications,
                    reason: None
                },
            ]
        );
        assert_eq!(
            usage_strings(&declared),
            [
                ("NSCameraUsageDescription", "Scans the code on your ticket."),
                (
                    "NSMicrophoneUsageDescription",
                    r#"Records C:\notes "as said"."#
                ),
                (
                    "NSLocationWhenInUseUsageDescription",
                    "Shops \"near\" you \u{e9}\n2"
                ),
            ]
        );
        assert_eq!(
            android_permissions(&declared),
            [
                "android.permission.CAMERA",
                "android.permission.RECORD_AUDIO",
                "android.permission.ACCESS_FINE_LOCATION",
                "android.permission.ACCESS_COARSE_LOCATION",
                "android.permission.POST_NOTIFICATIONS",
            ]
        );
    }

    /// **The biometric check declares Android's permission and Face ID's reason** (milestone
    /// 900), and like the camera it needs its reason: iOS ends an application that uses Face ID
    /// without one.
    #[test]
    fn biometrics_declare_their_permission_and_face_id_reason() {
        let declared = parse(&lines(&[("biometrics", r#" "Unlocks your cards.""#)])).unwrap();
        assert_eq!(
            usage_strings(&declared),
            [("NSFaceIDUsageDescription", "Unlocks your cards.")]
        );
        assert_eq!(
            android_permissions(&declared),
            ["android.permission.USE_BIOMETRIC"]
        );
        let error = parse(&lines(&[("biometrics", " true")])).unwrap_err();
        assert!(error.contains("`biometrics` needs the reason"), "{error}");
        assert!(error.contains("the fingerprint or face check"), "{error}");
    }

    /// **A missing reason is an error before anything is built**, naming the key and what to
    /// write: macOS would end the application at the question, with nothing to catch.
    #[test]
    fn a_permission_the_person_is_asked_for_needs_its_reason() {
        for raw in [" true", r#" """#, r#" "   ""#] {
            let error = parse(&lines(&[("camera", raw)])).unwrap_err();
            assert!(error.contains("`camera` needs the reason"), "{error}");
            assert!(error.contains("camera = \"Why the application wants the camera.\""));
        }
        let error = parse(&lines(&[("location", " true")])).unwrap_err();
        assert!(error.contains("wants the location"), "{error}");
        // Notifications show no reason: `true`, or text, declares them.
        assert_eq!(
            parse(&lines(&[("notifications", r#" "Reminders""#)])).unwrap()[0].kind,
            Kind::Notifications
        );
        // `false` declares nothing.
        assert_eq!(parse(&lines(&[("camera", " false # later")])).unwrap(), []);
    }

    /// NFC (milestone 934): iOS ends an application that reads a tag without the reason, and
    /// Android grants the permission on install.
    #[test]
    fn nfc_is_declared_with_its_reason() {
        let error = parse(&lines(&[("nfc", " true")])).unwrap_err();
        assert!(error.contains("wants NFC"), "{error}");
        let declared = parse(&lines(&[("nfc", r#" "Reads the tag on your locker.""#)])).unwrap();
        assert_eq!(
            usage_strings(&declared),
            [("NFCReaderUsageDescription", "Reads the tag on your locker.")]
        );
        assert_eq!(android_permissions(&declared), ["android.permission.NFC"]);
    }

    #[test]
    fn bluetooth_is_declared_with_its_reason() {
        let error = parse(&lines(&[("bluetooth", " true")])).unwrap_err();
        assert!(error.contains("wants Bluetooth"), "{error}");
        let declared = parse(&lines(&[(
            "bluetooth",
            r#" "Reads your heart-rate strap.""#,
        )]))
        .unwrap();
        assert_eq!(
            usage_strings(&declared),
            [(
                "NSBluetoothAlwaysUsageDescription",
                "Reads your heart-rate strap."
            )]
        );
        let android = android_permissions(&declared);
        for name in [
            "android.permission.BLUETOOTH_SCAN",
            "android.permission.BLUETOOTH_CONNECT",
            "android.permission.BLUETOOTH",
            "android.permission.ACCESS_FINE_LOCATION",
        ] {
            assert!(android.contains(&name), "{name}");
        }
    }

    #[test]
    fn bluetooth_permissions_get_their_android_attributes() {
        let manifest = r#"<manifest><uses-permission android:name="android.permission.BLUETOOTH_SCAN"/><uses-permission android:name="android.permission.BLUETOOTH"/><uses-permission android:name="android.permission.BLUETOOTH_ADMIN" android:maxSdkVersion="28"/><uses-permission android:name="android.permission.BLUETOOTH_CONNECT"/><application/></manifest>"#;
        let flagged = android_flags(manifest).unwrap();
        assert!(flagged.contains(r#"<uses-permission android:usesPermissionFlags="neverForLocation" android:name="android.permission.BLUETOOTH_SCAN"/>"#), "{flagged}");
        assert!(flagged.contains(r#"<uses-permission android:maxSdkVersion="30" android:name="android.permission.BLUETOOTH"/>"#), "{flagged}");
        // What the application wrote itself stays.
        assert!(
            flagged.contains(
                r#"android:name="android.permission.BLUETOOTH_ADMIN" android:maxSdkVersion="28"/>"#
            ),
            "{flagged}"
        );
        assert!(
            flagged.contains(
                r#"<uses-permission android:name="android.permission.BLUETOOTH_CONNECT"/>"#
            ),
            "{flagged}"
        );
        // Done once: nothing more to add.
        assert_eq!(android_flags(&flagged), None);
        assert_eq!(android_flags("<manifest><application/></manifest>"), None);
    }

    /// **The permissions of milestone 904** declare their Android names for every version and
    /// their usage strings; the background location needs the location.
    #[test]
    fn the_wider_permissions_declare_what_each_platform_reads() {
        let declared = parse(&lines(&[
            ("bluetooth", r#" "Finds your strap.""#),
            ("contacts", r#" "Invites friends.""#),
            ("calendar", r#" "Adds the concert.""#),
            ("photos", r#" "Picks a picture.""#),
            ("activity", r#" "Counts steps.""#),
            ("body_sensors", r#" "Shows the heart rate.""#),
            ("location", r#" "Shows the map.""#),
            ("location_always", r#" "Tracks your run.""#),
        ]))
        .unwrap();
        let keys: Vec<&str> = usage_strings(&declared).iter().map(|(k, _)| *k).collect();
        assert_eq!(
            keys,
            [
                "NSBluetoothAlwaysUsageDescription",
                "NSContactsUsageDescription",
                "NSCalendarsUsageDescription",
                "NSPhotoLibraryUsageDescription",
                "NSMotionUsageDescription",
                "NSHealthShareUsageDescription",
                "NSLocationWhenInUseUsageDescription",
                "NSLocationAlwaysAndWhenInUseUsageDescription",
            ]
        );
        let android = android_permissions(&declared);
        for name in [
            "android.permission.BLUETOOTH_SCAN",
            "android.permission.BLUETOOTH",
            "android.permission.READ_CONTACTS",
            "android.permission.WRITE_CALENDAR",
            "android.permission.READ_MEDIA_IMAGES",
            "android.permission.READ_EXTERNAL_STORAGE",
            "android.permission.ACTIVITY_RECOGNITION",
            "android.permission.ACCESS_BACKGROUND_LOCATION",
            "android.permission.BODY_SENSORS",
        ] {
            assert!(android.contains(&name), "{name}");
        }
        let error = parse(&lines(&[("location_always", r#" "x""#)])).unwrap_err();
        assert!(error.contains("without `location`"), "{error}");
        let error = parse(&lines(&[("contacts", " true")])).unwrap_err();
        assert!(error.contains("wants the contacts"), "{error}");
    }

    #[test]
    fn what_the_table_cannot_hold_is_said() {
        let error = parse(&lines(&[("address_book", r#" "x""#)])).unwrap_err();
        assert!(error.contains("`address_book`"), "{error}");
        assert!(
            error.contains(
                "camera, microphone, location, notifications, nfc, bluetooth, contacts, \
                 calendar, photos, activity, location_always"
            ),
            "{error}"
        );
        let error = parse(&lines(&[("camera", r#" "a""#), ("camera", r#" "b""#)])).unwrap_err();
        assert!(error.contains("twice"), "{error}");
        for (raw, says) in [
            (r#" "open"#, "not closed"),
            (r#" """long""""#, "one line"),
            (" 3", "neither the reason"),
            (r#" "a" "b""#, "follows the value"),
            (r#" "\q""#, "not an escape"),
            (r#" "\u00""#, "not a character"),
            (r#" "bell\u0007""#, "U+0007"),
        ] {
            let error = parse(&lines(&[("camera", raw)])).unwrap_err();
            assert!(error.contains(says), "{raw}: {error}");
        }
    }

    #[test]
    fn a_reason_is_escaped_for_xml() {
        assert_eq!(
            xml_escape(r#"Tom & Jerry's <"cam"> é"#),
            "Tom &amp; Jerry&apos;s &lt;&quot;cam&quot;&gt; é"
        );
    }

    const ANDROID_MANIFEST: &str = "[package]\nname = \"app\"\n\n\
        [package.metadata.android]\npackage = \"com.acme.app\"\n\n\
        [[package.metadata.android.uses_permission]]\nname = \"android.permission.CAMERA\"\n";

    /// **Android's manifest is completed, not rewritten**: what it names stays, what is missing
    /// is added as cargo-apk's tables, once.
    #[test]
    fn android_gets_the_permissions_it_does_not_name() {
        let wanted = [
            "android.permission.CAMERA",
            "android.permission.RECORD_AUDIO",
            "android.permission.POST_NOTIFICATIONS",
        ];
        let addition = android_additions(ANDROID_MANIFEST, &wanted)
            .unwrap()
            .unwrap();
        assert!(addition.starts_with("\n# Written by frus"), "{addition}");
        assert!(!addition.contains("CAMERA"), "{addition}");
        assert!(addition.contains(
            "[[package.metadata.android.uses_permission]]\nname = \"android.permission.RECORD_AUDIO\"\n\n\
             [[package.metadata.android.uses_permission]]\nname = \"android.permission.POST_NOTIFICATIONS\"\n"
        ));
        let completed = format!("{ANDROID_MANIFEST}{addition}");
        assert_eq!(android_additions(&completed, &wanted), Ok(None));
        assert_eq!(android_additions(ANDROID_MANIFEST, &wanted[..1]), Ok(None));

        // A manifest written with CRLF and no last newline is continued as written.
        let windows = "[package]\r\nname = \"app\"";
        let addition = android_additions(windows, &wanted[..1]).unwrap().unwrap();
        assert!(
            addition.starts_with("\r\n\r\n# Written by frus"),
            "{addition:?}"
        );
        assert!(!addition.replace("\r\n", "").contains('\n'), "{addition:?}");

        // An inline list is the developer's to complete.
        let inline = "[package.metadata.android]\nuses_permission = [{ name = \"android.permission.CAMERA\" }]\n";
        assert_eq!(android_additions(inline, &wanted[..1]), Ok(None));
        let error = android_additions(inline, &wanted).unwrap_err();
        assert!(error.contains("RECORD_AUDIO"), "{error}");
    }

    /// **An application that declares nothing still gets what frus uses**: the vibrator, the
    /// network state (milestone 777) and the internet (milestone 808).
    #[test]
    fn write_android_declares_what_frus_uses_without_being_asked() {
        let root = std::env::temp_dir().join(format!("frus-perm-always-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"app\"\n").unwrap();
        write_android(&root, &[]).unwrap();
        let written = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        for name in ALWAYS {
            assert_eq!(written.matches(name).count(), 1, "{written}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn write_android_adds_to_the_manifest_once() {
        let root = std::env::temp_dir().join(format!("frus-perm-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Cargo.toml"), ANDROID_MANIFEST).unwrap();
        let declared = parse(&lines(&[("camera", r#" "x""#), ("location", r#" "y""#)])).unwrap();
        write_android(&root, &declared).unwrap();
        let once = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        assert!(once.contains("ACCESS_FINE_LOCATION") && once.contains("ACCESS_COARSE_LOCATION"));
        // What frus itself uses, declared with nothing asked for (milestone 777).
        assert!(once.contains("android.permission.VIBRATE"), "{once}");
        assert!(
            once.contains("android.permission.ACCESS_NETWORK_STATE"),
            "{once}"
        );
        assert!(once.contains("android.permission.INTERNET"), "{once}");
        assert_eq!(once.matches("android.permission.CAMERA").count(), 1);
        write_android(&root, &declared).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("Cargo.toml")).unwrap(),
            once
        );
        // And it still reads as the same application.
        crate::project::Project::from_manifest(&root, &once).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }
}

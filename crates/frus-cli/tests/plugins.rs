// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus plugins` run on applications made here, with cargo's real dependency graph
//! (milestone 862): a plugin reached through another, one reached only on Android, one that is
//! only a dev dependency, and two that disagree.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A directory of its own under the system's temporary one, emptied.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("frus-plugins-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A library crate called `name` in `root/name`, its `Cargo.toml` ending with `extra`.
fn krate(root: &Path, name: &str, extra: &str) {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src").join("lib.rs"), "").unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n{extra}"),
    )
    .unwrap();
}

/// `frus plugins <platform>` in `dir`: whether it succeeded, and what it printed.
fn plugins(dir: &Path, platform: &str) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_frus"))
        .args(["plugins", platform])
        .current_dir(dir)
        .output()
        .expect("frus runs");
    (
        output.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    )
}

#[test]
fn the_graph_is_walked_and_its_plugins_merged() {
    let root = scratch("graph");
    krate(
        &root,
        "deep-plugin",
        r#"[package.metadata.frus.plugin.android]
permissions = ["android.permission.NFC"]
application = ['<service android:name="com.acme.deep.DeepService" android:exported="false"/>']

[package.metadata.frus.plugin.ios]
entitlements = { "com.apple.developer.nfc.readersession.formats" = ["TAG"] }
"#,
    );
    krate(
        &root,
        "ping-plugin",
        r#"[target.'cfg(target_os = "android")'.dependencies]
deep-plugin = { path = "../deep-plugin" }

[package.metadata.frus.plugin.android]
permissions = ["android.permission.BLUETOOTH"]
manifest = ['<uses-feature android:name="android.hardware.bluetooth" android:required="false"/>']

[package.metadata.frus.plugin.apple]
info_plist = { NSBluetoothAlwaysUsageDescription = "Finds your tags.", UIBackgroundModes = ["bluetooth-central"] }
"#,
    );
    krate(
        &root,
        "test-plugin",
        r#"[package.metadata.frus.plugin.android]
permissions = ["android.permission.DUMP"]
"#,
    );
    krate(
        &root,
        "app",
        r#"[workspace]

[dependencies]
ping-plugin = { path = "../ping-plugin" }

[dev-dependencies]
test-plugin = { path = "../test-plugin" }

[package.metadata.android]
package = "com.acme.app"

[package.metadata.frus.plugin.android]
application = ['<meta-data android:name="com.acme.key" android:value="${applicationId}"/>']

[package.metadata.frus.plugin.ios]
info_plist = { UIBackgroundModes = ["audio"] }
"#,
    );
    let app = root.join("app");

    let (ok, out) = plugins(&app, "android");
    assert!(ok, "{out}");
    // Reached through ping-plugin, on Android only; the dev dependency never.
    for line in [
        "deep-plugin 0.1.0",
        "ping-plugin 0.1.0",
        "the application (app)",
        "<uses-permission android:name=\"android.permission.NFC\"/>",
        "<uses-permission android:name=\"android.permission.BLUETOOTH\"/>",
        "<uses-feature android:name=\"android.hardware.bluetooth\" android:required=\"false\"/>",
        "<service android:name=\"com.acme.deep.DeepService\" android:exported=\"false\"/>",
        "<meta-data android:name=\"com.acme.key\" android:value=\"com.acme.app\"/>",
    ] {
        assert!(out.contains(line), "{line} missing from\n{out}");
    }
    assert!(!out.contains("test-plugin"), "{out}");
    assert!(!out.contains("DUMP"), "{out}");

    // iOS: deep-plugin is not in that graph; the lists are joined, the application's first.
    let (ok, out) = plugins(&app, "ios");
    assert!(ok, "{out}");
    assert!(!out.contains("deep-plugin"), "{out}");
    assert!(!out.contains("readersession"), "{out}");
    assert!(
        out.contains(
            "<key>NSBluetoothAlwaysUsageDescription</key><string>Finds your tags.</string>"
        ),
        "{out}"
    );
    assert!(
        out.contains(
            "<key>UIBackgroundModes</key><array><string>audio</string><string>bluetooth-central</string></array>"
        ),
        "{out}"
    );

    // Nothing for Windows.
    let (ok, out) = plugins(&app, "windows");
    assert!(ok, "{out}");
    assert!(out.contains("No package of this application declares anything for windows"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn two_plugins_that_disagree_are_both_named() {
    let root = scratch("conflict");
    for (name, value) in [("left-plugin", "1"), ("right-plugin", "2")] {
        krate(
            &root,
            name,
            &format!(
                "[package.metadata.frus.plugin.android]\napplication = ['<meta-data android:name=\"com.acme.key\" android:value=\"{value}\"/>']\n"
            ),
        );
    }
    krate(
        &root,
        "app",
        "[workspace]\n\n[dependencies]\nleft-plugin = { path = \"../left-plugin\" }\nright-plugin = { path = \"../right-plugin\" }\n",
    );
    let (ok, out) = plugins(&root.join("app"), "android");
    assert!(!ok, "{out}");
    assert!(
        out.contains("two plugins declare <meta-data android:name=\"com.acme.key\"> differently"),
        "{out}"
    );
    assert!(out.contains("left-plugin 0.1.0: <meta-data"), "{out}");
    assert!(out.contains("right-plugin 0.1.0: <meta-data"), "{out}");

    // The application declaring the element settles it, though the walk puts it last.
    krate(
        &root,
        "app",
        "[workspace]\n\n[dependencies]\nleft-plugin = { path = \"../left-plugin\" }\nright-plugin = { path = \"../right-plugin\" }\n\n[package.metadata.frus.plugin.android]\napplication = ['<meta-data android:name=\"com.acme.key\" android:value=\"3\"/>']\n",
    );
    let (ok, out) = plugins(&root.join("app"), "android");
    assert!(ok, "{out}");
    assert!(
        out.contains("<meta-data android:name=\"com.acme.key\" android:value=\"3\"/>"),
        "{out}"
    );
    assert!(!out.contains("differently"), "{out}");

    // A typo in a plugin's table is named with its crate.
    krate(
        &root,
        "left-plugin",
        "[package.metadata.frus.plugin.android]\npermision = [\"android.permission.NFC\"]\n",
    );
    let (ok, out) = plugins(&root.join("app"), "android");
    assert!(!ok, "{out}");
    assert!(
        out.contains("left-plugin: [package.metadata.frus.plugin.android] has `permision`"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A plugin that only a test helper turns on (an optional dependency of a shared crate, whose
/// feature a dev-dependency asks for) is not in the application's build, and not taken in:
/// cargo's graph unifies features across dev-dependencies, the build does not.
#[test]
fn a_plugin_only_a_test_helper_turns_on_is_left_out() {
    let root = scratch("features");
    krate(
        &root,
        "optional-plugin",
        "[package.metadata.frus.plugin.android]\npermissions = [\"android.permission.NFC\"]\n",
    );
    krate(
        &root,
        "shared",
        "[dependencies]\noptional-plugin = { path = \"../optional-plugin\", optional = true }\n\n[features]\nplug = [\"dep:optional-plugin\"]\n",
    );
    krate(
        &root,
        "helper",
        "[dependencies]\nshared = { path = \"../shared\", features = [\"plug\"] }\n",
    );
    krate(
        &root,
        "app",
        "[workspace]\n\n[dependencies]\nshared = { path = \"../shared\" }\n\n[dev-dependencies]\nhelper = { path = \"../helper\" }\n\n[features]\nplug = [\"shared/plug\"]\n",
    );
    let (ok, out) = plugins(&root.join("app"), "android");
    assert!(ok, "{out}");
    assert!(!out.contains("optional-plugin"), "{out}");
    assert!(!out.contains("NFC"), "{out}");
    let _ = std::fs::remove_dir_all(&root);
}

/// Milestone 1032: the Java base of frus's own push plugin is what its declaration gives.
#[test]
fn the_push_plugin_s_stubs_follow_its_declaration() {
    let push = Path::new(env!("CARGO_MANIFEST_DIR")).join("../frus-push");
    if !push.is_dir() {
        // In the published crate, which carries no other.
        return;
    }
    let output = Command::new(env!("CARGO_BIN_EXE_frus"))
        .args(["plugins", "stubs", "--check"])
        .current_dir(push)
        .output()
        .expect("frus runs");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

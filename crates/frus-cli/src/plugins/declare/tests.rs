// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A declaration read from a crate's sources, the stubs it gives, and the Java (compiled and
//! run when a JDK is here) and Swift (type-checked on a Mac) they hold.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;
use crate::plugins::{Android, Apple, Web};

/// A crate on disk, removed afterwards.
struct Crate(PathBuf);

impl Crate {
    fn new(name: &str, files: &[(&str, &str)]) -> Crate {
        let dir = std::env::temp_dir().join(format!("frus-declare-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Crate(dir)
    }
}

impl Drop for Crate {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LIB: &str = r#"
use serde::{Deserialize, Serialize};

mod types {
    /// A reading.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Reading {
        /// From 0 to 1.
        pub charge_level: f64,
        pub state: State,
        pub label: Option<String>,
        pub history: Vec<f64>,
        pub tags: std::collections::HashMap<String, i64>,
        #[serde(with = "serde_bytes")]
        pub raw: Vec<u8>,
    }
}
pub use types::Reading;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Charging,
    /// Plugged in, not charging.
    NotCharging,
}

/// A meter.
#[frus::plugin(windows = windows::handler)]
pub trait MeterApi {
    /// Now.
    async fn read() -> Reading;
    async fn set_label(label: Option<String>, times: u32);
    async fn many(items: Vec<Reading>) -> Vec<State>;
    /// Each change.
    #[event]
    fn changes() -> Reading;
}
"#;

fn meter() -> Plugin {
    Plugin {
        name: "meter".into(),
        version: "0.1.0".into(),
        android: Android {
            java: vec!["android/java".into()],
            handler: Some("com.acme.meter.MeterAndroid".into()),
            ..Android::default()
        },
        apple: Apple {
            swift: vec!["apple".into()],
            handler: Some("MeterApple".into()),
            ..Apple::default()
        },
        web: Web {
            scripts: vec!["web/meter.js".into()],
            handler: Some("MeterWeb".into()),
        },
        ..Plugin::default()
    }
}

#[test]
fn the_declaration_and_its_types_are_read_from_the_sources() {
    let dir = Crate::new("read", &[("src/lib.rs", LIB)]);
    let model = read(&dir.0).unwrap().unwrap();
    assert_eq!(model.name(), "MeterApi");
    assert_eq!(model.file, "src/lib.rs");
    let methods: Vec<String> = model
        .declaration
        .methods
        .iter()
        .map(|m| m.ident.to_string())
        .collect();
    assert_eq!(methods, ["read", "set_label", "many"]);
    assert_eq!(model.declaration.events[0].ident.to_string(), "changes");
    // Reached through the declaration, then through Reading's fields; the inline module too.
    let names: Vec<&str> = model.types.iter().map(TypeDef::name).collect();
    assert_eq!(names, ["Reading", "State"]);
    let TypeDef::Struct(reading) = &model.types[0] else {
        panic!()
    };
    assert_eq!(reading.fields[0].wire, "chargeLevel");
    assert_eq!(reading.fields[5].shape, Shape::Bytes);
    assert!(model
        .shapes()
        .contains(&Shape::List(Box::new(Shape::Named("State".into())))));

    // No declaration: nothing to do.
    let none = Crate::new("none", &[("src/lib.rs", "pub fn f() {}")]);
    assert!(read(&none.0).unwrap().is_none());
}

#[test]
fn a_mistake_is_named_with_its_place() {
    for (source, wanted) in [
        (
            "#[frus::plugin] pub trait A { async fn f() -> Missing; }",
            "`Missing`, used by the declaration `A`, is not a struct or an enum",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> (u8, u8); }",
            "src/lib.rs:1:47: a tuple has no native shape",
        ),
        (
            "#[frus::plugin] pub trait A { fn f(); }",
            "a call is `async fn`",
        ),
        (
            "#[frus::plugin] pub trait A { #[event] fn e(x: u8) -> u8; }",
            "an event takes no parameters",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f(&self); }",
            "takes no `self`",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> Result<u8, String>; }",
            "not `-> Result<T, _>`",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f(); }\n#[frus::plugin] pub trait B { async fn g(); }",
            "two plugin declarations, `A`",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> E; }\npub enum E { X { a: u8 } }",
            "`E::X` carries data",
        ),
        (
            "#[frus::plugin] pub trait A { async fn listen_e(); #[event] fn e() -> u8; }",
            "`listen_e` is declared twice",
        ),
    ] {
        let dir = Crate::new("mistake", &[("src/lib.rs", source)]);
        let error = read(&dir.0).err().unwrap_or_default();
        assert!(error.contains(wanted), "{source}\n{error}");
    }
}

#[test]
fn every_side_gets_its_stub_where_its_table_says() {
    let dir = Crate::new("stubs", &[("src/lib.rs", LIB)]);
    let model = read(&dir.0).unwrap().unwrap();
    let mut plugin = meter();
    plugin.root = dir.0.clone();
    let stubs = stubs(&plugin, &model).unwrap();
    let paths: Vec<&str> = stubs.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "android/java/com/acme/meter/MeterApi.java",
            "apple/MeterApi.swift",
            "web/MeterApi.d.ts"
        ]
    );
    let java = &stubs[0].text;
    assert!(java.starts_with(
        "// Generated by `frus plugins stubs` from the declaration `MeterApi` (src/lib.rs)."
    ));
    assert!(java.contains("package com.acme.meter;"));
    assert!(java.contains("public abstract class MeterApi extends dev.frus.plugin.FrusPlugin {"));
    assert!(java.contains(
        "public abstract void setLabel(String label, long times, dev.frus.plugin.Answer<Void> answer);"
    ));
    assert!(java
        .contains("public abstract void listenChanges(dev.frus.plugin.Emitter<Reading> events);"));
    assert!(java.contains("NOT_CHARGING(\"not_charging\")"));
    assert!(java.contains("out.put(\"chargeLevel\", value.chargeLevel);"));

    let swift = &stubs[1].text;
    assert!(swift.contains("protocol MeterApi: AnyObject {"));
    assert!(swift.contains("func setLabel(label: String?, times: Int, answer: FrusAnswer<Void>)"));
    assert!(swift.contains("func listenChanges(events: FrusEmitter<MeterApple.Reading>)"));
    assert!(swift.contains("case notCharging = \"not_charging\""));
    assert!(swift.contains("extension MeterApple: FrusPluginHandler {"));
    assert!(swift.ends_with("extension MeterApple: MeterApi {}\n"));

    let ts = &stubs[2].text;
    assert!(ts.contains("declare namespace MeterApi {"));
    assert!(ts.contains("chargeLevel: number;"));
    assert!(ts.contains("label: string | null;"));
    assert!(ts.contains("raw: Uint8Array;"));
    assert!(ts.contains("type State = \"charging\" | \"not_charging\";"));
    assert!(ts.contains("set_label(args: { label: string | null; times: number }): void | null | Promise<void | null>;"));
    assert!(
        ts.contains("listen(event: \"changes\", sink: Sink<Reading>): (() => void) | undefined;")
    );

    // Written, they are current; changed, they are stale; a script missing a name is told.
    assert_eq!(stale(&plugin, &stubs).len(), 3);
    for stub in &stubs {
        let path = dir.0.join(&stub.path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, stub.text.replace('\n', "\r\n")).unwrap();
    }
    assert!(
        stale(&plugin, &stubs).is_empty(),
        "line endings do not count"
    );
    std::fs::write(dir.0.join(&stubs[1].path), "// edited").unwrap();
    assert_eq!(stale(&plugin, &stubs)[0].path, "apple/MeterApi.swift");
    std::fs::write(
        dir.0.join("web/meter.js"),
        "globalThis.MeterWeb = { read() {}, set_label: () => null, listen(event, sink) { if (event === \"changes\") {} } };",
    )
    .unwrap();
    assert_eq!(missing_in_scripts(&plugin, &model), ["the method `many`"]);
    let warnings = warnings(&[plugin.clone()]);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings[0].contains("apple/MeterApi.swift is not what the declaration `MeterApi` gives")
    );
    assert!(warnings[1].contains("does not mention the method `many`"));

    // A side without the folder its stub goes in is told where.
    plugin.android.java.clear();
    assert!(super::stubs(&plugin, &model)
        .unwrap_err()
        .contains("`java` folder"));
}

/// The declaration's reader is one file in two crates: the copies must be the same.
#[test]
fn the_reader_is_the_macros_own() {
    let macros =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../frus-macros/src/plugin_declaration.rs");
    let Ok(original) = std::fs::read_to_string(&macros) else {
        // A published frus-cli has no frus-macros beside it.
        return;
    };
    assert!(
        same_text(&original, include_str!("model.rs")),
        "copy crates/frus-macros/src/plugin_declaration.rs to crates/frus-cli/src/plugins/declare/model.rs"
    );
}

fn tool(name: &str) -> bool {
    Command::new(name)
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The Java stub compiled with the runtime and a handler, and run: each call decoded,
/// dispatched and answered; then a handler that lacks a method does not compile.
#[test]
fn the_java_stub_compiles_and_dispatches() {
    if !tool("javac") || !tool("java") {
        return;
    }
    let dir = Crate::new("java", &[("src/lib.rs", LIB)]);
    let model = read(&dir.0).unwrap().unwrap();
    let mut plugin = meter();
    plugin.root = dir.0.clone();
    let stub = stubs(&plugin, &model).unwrap().remove(0);
    let src = dir.0.join("java");
    let write = |path: &str, text: &str| {
        let path = src.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for (name, text) in crate::plugins::android::RUNTIME {
        if *name != "PluginRuntime.java" {
            write(&format!("dev/frus/plugin/{name}"), text);
        }
    }
    write(
        "android/app/Activity.java",
        "package android.app; public class Activity { public android.content.Context getApplicationContext() { return null; } }",
    );
    write(
        "android/content/Context.java",
        "package android.content; public class Context {}",
    );
    write(
        "dev/frus/plugin/PluginRuntime.java",
        r#"package dev.frus.plugin;
final class PluginRuntime {
    static void nativeReply(long call, boolean ok, byte[] payload) {
        System.out.println("reply " + call + " " + ok + " " + show(PluginCodec.decode(payload)));
    }
    static void nativeEvent(String plugin, String event, int kind, byte[] payload) {
        System.out.println("event " + event + " " + kind);
    }
    static String show(Object v) {
        if (v instanceof byte[]) return ((byte[]) v).length + " bytes";
        if (v instanceof java.util.List) {
            StringBuilder s = new StringBuilder("[");
            for (Object o : (java.util.List<?>) v) s.append(s.length() > 1 ? ", " : "").append(show(o));
            return s.append("]").toString();
        }
        if (v instanceof java.util.Map) {
            StringBuilder s = new StringBuilder("{");
            for (java.util.Map.Entry<?, ?> e : ((java.util.Map<?, ?>) v).entrySet())
                s.append(s.length() > 1 ? ", " : "").append(e.getKey()).append("=").append(show(e.getValue()));
            return s.append("}").toString();
        }
        return String.valueOf(v);
    }
}
"#,
    );
    write("com/acme/meter/MeterApi.java", &stub.text);
    let handler = r#"package com.acme.meter;
import dev.frus.plugin.Answer;
import dev.frus.plugin.Emitter;
public final class MeterAndroid extends MeterApi {
    @Override public void read(Answer<Reading> answer) {
        answer.success(new Reading(0.5, State.NOT_CHARGING, null, java.util.Arrays.asList(1.0, 2.0),
                new java.util.HashMap<String, Long>(), new byte[] {1, 2}));
    }
    @Override public void setLabel(String label, long times, Answer<Void> answer) {
        System.out.println("label " + label + " x" + times);
        answer.success(null);
    }
    @Override public void many(java.util.List<Reading> items, Answer<java.util.List<State>> answer) {
        java.util.List<State> out = new java.util.ArrayList<State>();
        for (Reading r : items) out.add(r.state);
        answer.success(out);
    }
    @Override public void listenChanges(Emitter<Reading> events) {
        events.endOfStream();
    }
}
"#;
    write("com/acme/meter/MeterAndroid.java", handler);
    write(
        "dev/frus/plugin/Drive.java",
        r#"package dev.frus.plugin;
public final class Drive {
    public static void main(String[] a) {
        com.acme.meter.MeterAndroid p = new com.acme.meter.MeterAndroid();
        p.onCall(new PluginCall("read", null), new PluginResult(1));
        java.util.Map<String, Object> args = new java.util.LinkedHashMap<String, Object>();
        args.put("label", "kitchen");
        args.put("times", 2L);
        p.onCall(new PluginCall("set_label", args), new PluginResult(2));
        args.put("times", "two");
        p.onCall(new PluginCall("set_label", args), new PluginResult(3));
        p.onCall(new PluginCall("nothing", null), new PluginResult(4));
        java.util.Map<String, Object> r = new java.util.LinkedHashMap<String, Object>();
        r.put("chargeLevel", 1L);
        r.put("state", "charging");
        r.put("label", null);
        r.put("history", new java.util.ArrayList<Object>());
        r.put("tags", new java.util.LinkedHashMap<Object, Object>());
        r.put("raw", new byte[0]);
        java.util.Map<String, Object> items = new java.util.LinkedHashMap<String, Object>();
        items.put("items", java.util.Arrays.asList(r, r));
        p.onCall(new PluginCall("many", items), new PluginResult(5));
        r.put("state", "exploded");
        p.onCall(new PluginCall("many", items), new PluginResult(6));
        p.onListen("changes", new PluginEventSink("meter", "changes"));
    }
}
"#,
    );
    let mut sources = Vec::new();
    fn all(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            if entry.path().is_dir() {
                all(&entry.path(), out);
            } else {
                out.push(entry.path());
            }
        }
    }
    all(&src, &mut sources);
    let classes = dir.0.join("classes");
    let compiled = Command::new("javac")
        .args(["-nowarn", "-encoding", "UTF-8", "-d"])
        .arg(&classes)
        .args(&sources)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let ran = Command::new("java")
        .arg("-cp")
        .arg(&classes)
        .arg("dev.frus.plugin.Drive")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&ran.stdout).replace("\r\n", "\n");
    assert!(
        ran.status.success(),
        "{out}{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    for line in [
        "reply 1 true {chargeLevel=0.5, state=not_charging, label=null, history=[1.0, 2.0], tags={}, raw=2 bytes}",
        "label kitchen x2",
        "reply 2 true null",
        "reply 3 false {code=codec, message=the argument `times` of `set_label`: expected an integer, got String, details=null}",
        "reply 4 false {code=unimplemented",
        "reply 5 true [charging, charging]",
        "reply 6 false {code=codec, message=the argument `items` of `many`[0].state: no State \"exploded\", details=null}",
        "event changes 2",
    ] {
        assert!(out.contains(line), "{line}\n---\n{out}");
    }

    // The declaration drifts from the handler: the compiler says so.
    write(
        "com/acme/meter/MeterAndroid.java",
        &handler.replace(
            "listenChanges(Emitter<Reading> events)",
            "listenChange(Emitter<Reading> events)",
        ),
    );
    let drifted = Command::new("javac")
        .args(["-nowarn", "-encoding", "UTF-8", "-d"])
        .arg(&classes)
        .args(&sources)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&drifted.stderr);
    assert!(!drifted.status.success());
    assert!(errors.contains("listenChanges"), "{errors}");
}

/// On a Mac, the Swift stub type-checks with the runtime and a handler (CI's macOS job).
#[test]
fn on_a_mac_the_swift_stub_type_checks() {
    if Command::new("xcrun").arg("--version").output().is_err() {
        return;
    }
    let dir = Crate::new("swift", &[("src/lib.rs", LIB)]);
    let model = read(&dir.0).unwrap().unwrap();
    let mut plugin = meter();
    plugin.root = dir.0.clone();
    let stub = stubs(&plugin, &model).unwrap().remove(1);
    std::fs::write(dir.0.join("Runtime.swift"), crate::plugins::swift::RUNTIME).unwrap();
    std::fs::write(dir.0.join("MeterApi.swift"), &stub.text).unwrap();
    std::fs::write(
        dir.0.join("MeterApple.swift"),
        r#"import Foundation
final class MeterApple: NSObject {
    func read(answer: FrusAnswer<Reading>) {
        answer.success(Reading(chargeLevel: 0.5, state: .notCharging, label: nil, history: [1, 2], tags: [:], raw: Data([1, 2])))
    }
    func setLabel(label: String?, times: Int, answer: FrusAnswer<Void>) {
        answer.success(())
    }
    func many(items: [Reading], answer: FrusAnswer<[State]>) {
        answer.success(items.map { $0.state })
    }
    func listenChanges(events: FrusEmitter<Reading>) {
        events.endOfStream()
    }
}
"#,
    )
    .unwrap();
    let checked = Command::new("xcrun")
        .args(["swiftc", "-typecheck", "-module-name", "FrusPlugins"])
        .arg(dir.0.join("Runtime.swift"))
        .arg(dir.0.join("MeterApi.swift"))
        .arg(dir.0.join("MeterApple.swift"))
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&checked.stderr),
        stub.text
    );
}

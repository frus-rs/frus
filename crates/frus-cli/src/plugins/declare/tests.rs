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
            ..Web::default()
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
        // Milestones 881 and 885: variants carry data and enums flatten, but some forms have
        // no reading on the other sides.
        (
            "#[frus::plugin] pub trait A { async fn f() -> S; }\npub struct S { #[serde(flatten)] e: E }\n#[serde(untagged)] pub enum E { X { a: u8 } }",
            "`S::e`: `E` is untagged, so it has no key of its own",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> S; }\npub struct S { #[serde(flatten)] e: E, #[serde(flatten)] k: K }\npub enum E { X(u8) }\n#[serde(tag = \"t\")] pub enum K { Y }",
            "`S` flattens two enums (E, K)",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> S; }\npub struct S { #[serde(flatten)] e: E, #[serde(flatten)] m: std::collections::HashMap<String, u8> }\npub enum E { X(u8) }",
            "`S` flattens the enum `E` and a map",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> S; }\npub struct S { #[serde(flatten)] i: I, #[serde(flatten)] m: std::collections::HashMap<String, u8> }\npub struct I { #[serde(flatten)] e: E }\npub enum E { X(u8) }",
            "`S` flattens the enum `E` and a map",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> E; }\n#[serde(tag = \"t\")] pub enum E { X(K) }\npub enum K { A }",
            "`E::X`: `K` is an enum",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> S; }\npub struct S { #[serde(flatten)] i: I }\npub struct I { #[serde(flatten)] m: std::collections::HashMap<String, u8> }",
            "only the outer struct can have one",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> E; }\npub enum E { E(u8) }",
            "`E::E`: a variant named like its enum",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> E; }\npub enum E { X { foo_bar: u8, _foo_bar: u8 } }",
            "the fields of `E::X`: `foo_bar` and `_foo_bar` are both `fooBar`",
        ),
        (
            "#[frus::plugin] pub trait A { async fn listen_e(); #[event] fn e() -> u8; }",
            "`listen_e` is declared twice",
        ),
        // Attributes other than `///`: a `cfg` would gate the Rust side only (review of #532).
        (
            "#[frus::plugin] pub trait A { #[cfg(windows)] async fn f(); }",
            "`#[cfg]` on `f`: a declaration takes `///` comments only",
        ),
        (
            "#[frus::plugin] pub trait A { #[deprecated] async fn f(); }",
            "`#[deprecated]` on `f`",
        ),
        (
            "#[frus::plugin] #[allow(unused)] pub trait A { async fn f(); }",
            "`#[allow]` on the declaration",
        ),
        // Two names another language spells alike (review of #532).
        (
            "#[frus::plugin] pub trait A { async fn level_2(); async fn level2(); }",
            "`level_2` and `level2` are both `level2`",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f(foo_bar: u8, _foo_bar: u8); }",
            "the parameters of `f`: `foo_bar` and `_foo_bar` are both `fooBar`",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> S; }\npub struct S { foo_bar: u8, _foo_bar: u8 }",
            "the fields of `S`: `foo_bar` and `_foo_bar` are both `fooBar`",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> E; }\npub enum E { Full, full }",
            "the variants of `E`: `Full` and `full` are both",
        ),
        (
            "#[frus::plugin] pub trait A { async fn f() -> S; }\npub struct S { a: u8, #[serde(rename = \"a\")] b: u8 }",
            "the fields of `S` (on the wire): `a` and `b`",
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
    // A downloaded plugin cannot be written to: its stale stub is warned about.
    let followed = follow(&[plugin.clone()]);
    let warnings = followed.warnings;
    assert!(followed.written.is_empty());
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings[0].contains("apple/MeterApi.swift is not what the declaration `MeterApi` gives")
    );
    assert!(warnings[1].contains("does not mention the method `many`"));
    assert_eq!(
        std::fs::read_to_string(dir.0.join(&stubs[1].path)).unwrap(),
        "// edited"
    );
    // One whose sources are the developer's (milestone 882): written again, and said.
    plugin.local = true;
    let followed = follow(&[plugin.clone()]);
    assert_eq!(
        followed.written,
        ["meter 0.1.0: wrote apple/MeterApi.swift (iOS and macOS) from its declaration `MeterApi`."]
    );
    assert_eq!(followed.warnings.len(), 1, "{:?}", followed.warnings);
    assert!(stale(&plugin, &stubs).is_empty());
    // Nothing left to write: nothing said.
    assert!(follow(&[plugin.clone()]).written.is_empty());
    // A stub that cannot be written is a warning naming it.
    std::fs::remove_file(dir.0.join(&stubs[1].path)).unwrap();
    std::fs::create_dir_all(dir.0.join(&stubs[1].path)).unwrap();
    let followed = follow(&[plugin.clone()]);
    assert!(
        followed.warnings[0].contains("could not write the stubs of its declaration `MeterApi`"),
        "{:?}",
        followed.warnings
    );
    std::fs::remove_dir_all(dir.0.join(&stubs[1].path)).unwrap();
    plugin.local = false;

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

/// The Java runtime (with a stand-in for its JNI half that prints each answer) and the two
/// Android classes it names, under `src`.
fn java_world(src: &Path) {
    let write = |path: &str, text: &str| {
        let path = src.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for (name, text) in crate::plugins::android::RUNTIME {
        // Those two reach into Android, which these tests have not.
        if !["PluginRuntime.java", "Headless.java"].contains(name) {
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
}

/// Every file under `dir`.
fn all_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        if entry.path().is_dir() {
            all_files(&entry.path(), out);
        } else {
            out.push(entry.path());
        }
    }
}

/// Compiles every file under `src` into `classes`.
fn javac(src: &Path, classes: &Path) -> std::process::Output {
    let mut sources = Vec::new();
    all_files(src, &mut sources);
    Command::new("javac")
        .args(["-nowarn", "-encoding", "UTF-8", "-d"])
        .arg(classes)
        .args(&sources)
        .output()
        .unwrap()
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
    java_world(&src);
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
    // The registry a build writes: it also needs the handler to be a `FrusPluginHandler`.
    std::fs::write(
        dir.0.join("Registry.swift"),
        crate::plugins::swift::registry(&[("plugin".into(), "MeterApple".into(), true)]),
    )
    .unwrap();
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
        .arg(dir.0.join("Registry.swift"))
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

/// Raw identifiers are their plain names on the wire and in every language (review of #532).
#[test]
fn raw_identifiers_lose_their_prefix() {
    let dir = Crate::new(
        "raw",
        &[(
            "src/lib.rs",
            "#[frus::plugin] pub trait A { async fn r#type(r#in: u8) -> S; #[event] fn r#loop() -> u8; }
             pub struct S { r#type: u8, r#enum: E }
             pub enum E { Plain }",
        )],
    );
    let model = read(&dir.0).unwrap().unwrap();
    let m = &model.declaration.methods[0];
    assert_eq!((m.name.as_str(), m.params[0].name.as_str()), ("type", "in"));
    assert_eq!(model.declaration.events[0].name, "loop");
    let TypeDef::Struct(s) = &model.types[0] else {
        panic!()
    };
    assert_eq!(
        (s.fields[0].ident.as_str(), s.fields[0].wire.as_str()),
        ("type", "type")
    );
    let mut plugin = meter();
    plugin.root = dir.0.clone();
    let stubs = stubs(&plugin, &model).unwrap();
    assert!(
        stubs[0].text.contains("case \"type\": {"),
        "{}",
        stubs[0].text
    );
    assert!(!stubs.iter().any(|s| s.text.contains("r#")));
}

/// A 64-bit integer may arrive in a browser as a BigInt (review of #532).
#[test]
fn long_integers_are_number_or_bigint_in_typescript() {
    let dir = Crate::new(
        "bigint",
        &[(
            "src/lib.rs",
            "#[frus::plugin] pub trait A { async fn f(small: u32, big: i64, size: usize) -> Vec<u64>; }",
        )],
    );
    let model = read(&dir.0).unwrap().unwrap();
    let text = ts::generate(&model, "AWeb");
    assert!(
        text.contains(
            "f(args: { small: number; big: number | bigint; size: number | bigint }): \
             Array<number | bigint> | Promise<Array<number | bigint>>;"
        ),
        "{text}"
    );
}

/// iOS compiles `apple`'s and `ios`'s folders, macOS `apple`'s and `macos`'s: the Swift stub
/// goes where each one compiles it, once per folder (review of #532).
#[test]
fn the_swift_stub_goes_where_each_platform_compiles_it() {
    let dir = Crate::new("folders", &[("src/lib.rs", LIB)]);
    let model = read(&dir.0).unwrap().unwrap();
    let mut plugin = meter();
    plugin.root = dir.0.clone();
    plugin.apple = Apple {
        handler: Some("MeterApple".into()),
        ..Apple::default()
    };
    plugin.ios.swift = vec!["ios".into()];
    plugin.macos.swift = vec!["macos".into()];
    let swift = |plugin: &Plugin| -> Vec<Stub> {
        stubs(plugin, &model)
            .unwrap()
            .into_iter()
            .filter(|s| s.path.ends_with(".swift"))
            .collect()
    };
    let paths = |stubs: Vec<Stub>| -> Vec<String> { stubs.into_iter().map(|s| s.path).collect() };
    assert_eq!(
        paths(swift(&plugin)),
        ["ios/MeterApi.swift", "macos/MeterApi.swift"]
    );
    // A shared folder: once, compiled by both.
    plugin.apple.swift = vec!["apple".into()];
    assert_eq!(paths(swift(&plugin)), ["apple/MeterApi.swift"]);
    // A handler per platform, each in its own folder.
    plugin.apple = Apple::default();
    plugin.ios.handler = Some("MeterIos".into());
    plugin.macos.handler = Some("MeterMac".into());
    let both = swift(&plugin);
    assert!(both[0].text.contains("extension MeterIos: MeterApi {}"));
    assert!(both[1].text.contains("extension MeterMac: MeterApi {}"));
}

const ODD: &str = r#"
use serde::{Deserialize, Serialize};

/// Odd names, and a doc of C:\users and \u{1F600} that javac must not read as an escape.
#[derive(Serialize, Deserialize)]
pub struct Odd {
    pub r#type: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(skip_serializing)]
    pub secret: Option<String>,
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub inner: Inner,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Inner {
    #[serde(default)]
    pub tags: std::collections::HashMap<String, bool>,
}

/// Parameters named like the dispatch's own locals: C:\temp\u0041.
#[frus::plugin]
pub trait OddApi {
    async fn echo(call: u32, result: String, e: bool, answer: Odd, reply: i64) -> Odd;
}
"#;

/// Names that were the dispatch's own (`call`, `result`, `e`, `answer`, `reply`), a raw
/// identifier, backslashes in docs, and fields the Rust side leaves out: compiled and run
/// (review of #532).
#[test]
fn the_java_stub_takes_any_name_and_absent_fields() {
    if !tool("javac") || !tool("java") {
        return;
    }
    let dir = Crate::new("java-odd", &[("src/lib.rs", ODD)]);
    let model = read(&dir.0).unwrap().unwrap();
    let mut plugin = meter();
    plugin.root = dir.0.clone();
    plugin.android.handler = Some("com.acme.odd.OddAndroid".into());
    let stub = stubs(&plugin, &model).unwrap().remove(0);
    assert!(stub.text.contains("&#92;u{1F600}"), "{}", stub.text);
    assert!(
        stub.text.contains(
            "public abstract void echo(long call, String result, boolean e, Odd answer, long \
             reply, dev.frus.plugin.Answer<Odd> frusAnswer1);"
        ),
        "{}",
        stub.text
    );
    let src = dir.0.join("java");
    java_world(&src);
    let write = |path: &str, text: &str| {
        let path = src.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("com/acme/odd/OddApi.java", &stub.text);
    write(
        "com/acme/odd/OddAndroid.java",
        r#"package com.acme.odd;
public final class OddAndroid extends OddApi {
    @Override public void echo(long call, String result, boolean e, Odd answer, long reply,
            dev.frus.plugin.Answer<Odd> frusAnswer1) {
        answer.count = call + reply;
        answer.notes.add(result + " " + e + " " + answer.secret + " " + answer.inner.tags.size());
        frusAnswer1.success(answer);
    }
}
"#,
    );
    write(
        "dev/frus/plugin/Drive.java",
        r#"package dev.frus.plugin;
public final class Drive {
    public static void main(String[] a) {
        com.acme.odd.OddAndroid p = new com.acme.odd.OddAndroid();
        java.util.Map<String, Object> odd = new java.util.LinkedHashMap<String, Object>();
        odd.put("type", 7L);
        java.util.Map<String, Object> args = new java.util.LinkedHashMap<String, Object>();
        args.put("call", 1L);
        args.put("result", "r");
        args.put("e", true);
        args.put("answer", odd);
        args.put("reply", 2L);
        p.onCall(new PluginCall("echo", args), new PluginResult(1));
    }
}
"#,
    );
    let classes = dir.0.join("classes");
    let compiled = javac(&src, &classes);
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
        out.contains(
            "reply 1 true {type=7, notes=[r true null 0], secret=null, count=3, inner={tags={}}}"
        ),
        "{out}{}",
        String::from_utf8_lossy(&ran.stderr)
    );
}

/// On a Mac, the same names type-check in Swift (CI's macOS job).
#[test]
fn on_a_mac_the_swift_stub_takes_any_name() {
    if Command::new("xcrun").arg("--version").output().is_err() {
        return;
    }
    let dir = Crate::new("swift-odd", &[("src/lib.rs", ODD)]);
    let model = read(&dir.0).unwrap().unwrap();
    let mut plugin = meter();
    plugin.root = dir.0.clone();
    plugin.apple.handler = Some("OddApple".into());
    let stub = stubs(&plugin, &model)
        .unwrap()
        .into_iter()
        .find(|s| s.path.ends_with(".swift"))
        .unwrap();
    std::fs::write(dir.0.join("Runtime.swift"), crate::plugins::swift::RUNTIME).unwrap();
    // The registry a build writes: it also needs the handler to be a `FrusPluginHandler`.
    std::fs::write(
        dir.0.join("Registry.swift"),
        crate::plugins::swift::registry(&[("plugin".into(), "OddApple".into(), true)]),
    )
    .unwrap();
    std::fs::write(dir.0.join("OddApi.swift"), &stub.text).unwrap();
    std::fs::write(
        dir.0.join("OddApple.swift"),
        r#"import Foundation
final class OddApple: NSObject {
    func echo(call: Int, result: String, e: Bool, answer: Odd, reply: Int, frusAnswer1: FrusAnswer<Odd>) {
        frusAnswer1.success(answer)
    }
}
"#,
    )
    .unwrap();
    let checked = Command::new("xcrun")
        .args(["swiftc", "-typecheck", "-module-name", "FrusPlugins"])
        .arg(dir.0.join("Runtime.swift"))
        .arg(dir.0.join("Registry.swift"))
        .arg(dir.0.join("OddApi.swift"))
        .arg(dir.0.join("OddApple.swift"))
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&checked.stderr),
        stub.text
    );
}

/// Milestone 881: enums whose variants carry data, in the three forms `serde` tags them, and
/// a struct with flattened fields.
const SHAPES: &str = r#"
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A drawing's piece.
#[derive(Serialize, Deserialize)]
pub enum Shape {
    /// Nothing but where it is.
    Point,
    Circle(f64),
    Pair(i32, String),
    Rect { w: u16, #[serde(default)] label: Option<String> },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Start,
    Moved { x: f64 },
    Wrapped(Meta),
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "t", content = "c")]
pub enum Msg {
    Ping,
    Text(String),
    Two(u8, u8),
    Named { n: u8 },
}

#[derive(Serialize, Deserialize)]
pub struct Meta {
    pub author: String,
}

#[derive(Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    #[serde(flatten)]
    pub meta: Meta,
    #[serde(flatten)]
    pub rest: HashMap<String, i64>,
}

#[frus::plugin]
pub trait Shapes {
    async fn echo_shape(shape: Shape) -> Shape;
    async fn echo_event(event: Event) -> Event;
    async fn echo_msg(msg: Msg) -> Msg;
    async fn echo_page(page: Page) -> Page;
}
"#;

fn shapes_plugin(root: &Path) -> Plugin {
    Plugin {
        name: "shapes".into(),
        version: "0.1.0".into(),
        root: root.to_path_buf(),
        android: Android {
            java: vec!["android/java".into()],
            handler: Some("com.acme.shapes.ShapesAndroid".into()),
            ..Android::default()
        },
        apple: Apple {
            swift: vec!["apple".into()],
            handler: Some("ShapesApple".into()),
            ..Apple::default()
        },
        web: Web {
            scripts: vec!["web/shapes.js".into()],
            handler: Some("ShapesWeb".into()),
            ..Web::default()
        },
        ..Plugin::default()
    }
}

#[test]
fn variants_carrying_data_and_flattened_fields_reach_every_side() {
    let dir = Crate::new("shapes", &[("src/lib.rs", SHAPES)]);
    let model = read(&dir.0).unwrap().unwrap();
    let names: Vec<&str> = model.types.iter().map(TypeDef::name).collect();
    assert_eq!(names, ["Shape", "Event", "Msg", "Page", "Meta"]);
    let stubs = stubs(&shapes_plugin(&dir.0), &model).unwrap();

    let java = &stubs[0].text;
    for wanted in [
        "public abstract static class Shape {",
        "public static final class Circle extends Shape {",
        "public double value;",
        "public long value0;",
        "public java.lang.String value1;",
        "public static final class Rect extends Shape {",
        "public java.lang.String label;",
        "public static final class Wrapped extends Event {",
        "public Shapes.Meta value;",
        "return \"Point\";",
        "frus$out.put(\"kind\", \"moved\");",
        "frus$out.put(\"t\", \"Two\");",
        "frus$out.put(\"c\", frus$data);",
        // The flattened struct's entries merged, the map taking the others.
        "java.util.List<String> frus$known = java.util.Arrays.asList(\"title\", \"author\");",
    ] {
        assert!(java.contains(wanted), "{wanted}\n---\n{java}");
    }

    let swift = &stubs[1].text;
    for wanted in [
        "indirect enum Shape {",
        "case point\n",
        "case circle(Double)",
        "case pair(Int, String)",
        "case rect(w: Int, label: String?)",
        "case wrapped(Meta)",
        "return [\"Circle\": v0] as [String: Any]",
        "return [\"t\": \"Two\", \"c\": [v0, v1] as [Any]] as [String: Any]",
        "data[\"kind\"] = \"wrapped\"",
        "var map: [String: Any] = [",
        "for (key, item) in value.rest {",
        "let frusRestRestKnown: [String] = [\"title\", \"author\"]",
    ] {
        assert!(swift.contains(wanted), "{wanted}\n---\n{swift}");
    }

    let ts = &stubs[2].text;
    for wanted in [
        "  type Shape =\n",
        "    | \"Point\"\n",
        "    | { Circle: number }\n",
        "    | { Pair: [number, string] }\n",
        "    | { Rect: { w: number; label?: string | null } };\n",
        "    | { kind: \"moved\"; x: number }\n",
        "    | ({ kind: \"wrapped\" } & Meta);\n",
        "    | { t: \"Ping\" }\n",
        "    | { t: \"Two\"; c: [number, number] }\n",
        "  interface Page extends Meta {\n",
        "    [key: string]: unknown;\n",
    ] {
        assert!(ts.contains(wanted), "{wanted}\n---\n{ts}");
    }
}

/// The Java stub of [`SHAPES`] compiled and run: each value arrives as `serde` writes it
/// (the forms `frus-shell`'s codec tests pin), is decoded into its class, and is answered
/// back exactly as it came.
#[test]
fn the_java_stub_reads_and_writes_what_serde_writes() {
    if !tool("javac") || !tool("java") {
        return;
    }
    let dir = Crate::new("java-shapes", &[("src/lib.rs", SHAPES)]);
    let model = read(&dir.0).unwrap().unwrap();
    let stub = stubs(&shapes_plugin(&dir.0), &model).unwrap().remove(0);
    let src = dir.0.join("java");
    let write = |path: &str, text: &str| {
        let path = src.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    java_world(&src);
    write("com/acme/shapes/Shapes.java", &stub.text);
    write(
        "com/acme/shapes/ShapesAndroid.java",
        r#"package com.acme.shapes;
import dev.frus.plugin.Answer;
public final class ShapesAndroid extends Shapes {
    @Override public void echoShape(Shape shape, Answer<Shape> answer) {
        System.out.println("got " + shape);
        answer.success(shape);
    }
    @Override public void echoEvent(Event event, Answer<Event> answer) {
        System.out.println("got " + event);
        answer.success(event);
    }
    @Override public void echoMsg(Msg msg, Answer<Msg> answer) {
        System.out.println("got " + msg);
        answer.success(msg);
    }
    @Override public void echoPage(Page page, Answer<Page> answer) {
        System.out.println("got " + page.title + " by " + page.meta.author + " " + page.rest);
        answer.success(page);
    }
}
"#,
    );
    write(
        "dev/frus/plugin/Drive.java",
        r#"package dev.frus.plugin;
import java.util.*;
public final class Drive {
    static Map<String, Object> map(Object... kv) {
        Map<String, Object> m = new LinkedHashMap<String, Object>();
        for (int i = 0; i < kv.length; i += 2) m.put((String) kv[i], kv[i + 1]);
        return m;
    }
    static int n = 0;
    static void call(com.acme.shapes.ShapesAndroid p, String method, String arg, Object value) {
        n++;
        p.onCall(new PluginCall(method, map(arg, value)), new PluginResult(n));
    }
    public static void main(String[] a) {
        com.acme.shapes.ShapesAndroid p = new com.acme.shapes.ShapesAndroid();
        call(p, "echo_shape", "shape", "Point");
        call(p, "echo_shape", "shape", map("Circle", 2.5));
        call(p, "echo_shape", "shape", map("Pair", Arrays.asList(-1L, "x")));
        call(p, "echo_shape", "shape", map("Rect", map("w", 3L, "label", null)));
        call(p, "echo_event", "event", map("kind", "start"));
        call(p, "echo_event", "event", map("kind", "moved", "x", 1.5));
        call(p, "echo_event", "event", map("kind", "wrapped", "author", "ann"));
        call(p, "echo_msg", "msg", map("t", "Ping"));
        call(p, "echo_msg", "msg", map("t", "Text", "c", "hi"));
        call(p, "echo_msg", "msg", map("t", "Two", "c", Arrays.asList(1L, 2L)));
        call(p, "echo_msg", "msg", map("t", "Named", "c", map("n", 7L)));
        call(p, "echo_page", "page", map("title", "T", "author", "ann", "views", 3L));
        // What no variant reads.
        call(p, "echo_msg", "msg", map("t", "Nope"));
        call(p, "echo_shape", "shape", map("Circle", 1.0, "Point", null));
        call(p, "echo_shape", "shape", map("Pair", Arrays.asList(1L)));
        // A field the Rust side may leave out (`#[serde(default)]`).
        call(p, "echo_shape", "shape", map("Rect", map("w", 4L)));
    }
}
"#,
    );
    let classes = dir.0.join("classes");
    let compiled = javac(&src, &classes);
    assert!(
        compiled.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&compiled.stderr),
        stub.text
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
        "got Shape.Point\nreply 1 true Point",
        "got Shape.Circle(2.5)\nreply 2 true {Circle=2.5}",
        "got Shape.Pair(-1, x)\nreply 3 true {Pair=[-1, x]}",
        "got Shape.Rect {w=3, label=null}\nreply 4 true {Rect={w=3, label=null}}",
        "reply 5 true {kind=start}",
        "got Event.Moved {x=1.5}\nreply 6 true {kind=moved, x=1.5}",
        "reply 7 true {kind=wrapped, author=ann}",
        "reply 8 true {t=Ping}",
        "reply 9 true {t=Text, c=hi}",
        "reply 10 true {t=Two, c=[1, 2]}",
        "reply 11 true {t=Named, c={n=7}}",
        "got T by ann {views=3}\nreply 12 true {title=T, author=ann, views=3}",
        "reply 13 false {code=codec, message=the argument `msg` of `echo_msg`: no Msg \"Nope\"",
        "reply 14 false {code=codec, message=the argument `shape` of `echo_shape`: a Shape is a variant's name, or a map of one entry",
        "reply 15 false {code=codec, message=the argument `shape` of `echo_shape`.Pair: 2 values, not 1",
        "got Shape.Rect {w=4, label=null}\nreply 16 true {Rect={w=4, label=null}}",
    ] {
        assert!(out.contains(line), "{line}\n---\n{out}");
    }
}

/// On a Mac, the Swift stub of [`SHAPES`] type-checks with a handler (CI's macOS job).
#[test]
fn on_a_mac_the_swift_stub_of_data_enums_type_checks() {
    if Command::new("xcrun").arg("--version").output().is_err() {
        return;
    }
    let dir = Crate::new("swift-shapes", &[("src/lib.rs", SHAPES)]);
    let model = read(&dir.0).unwrap().unwrap();
    let stub = stubs(&shapes_plugin(&dir.0), &model).unwrap().remove(1);
    std::fs::write(dir.0.join("Runtime.swift"), crate::plugins::swift::RUNTIME).unwrap();
    std::fs::write(
        dir.0.join("Registry.swift"),
        crate::plugins::swift::registry(&[("shapes".into(), "ShapesApple".into(), true)]),
    )
    .unwrap();
    std::fs::write(dir.0.join("Shapes.swift"), &stub.text).unwrap();
    std::fs::write(
        dir.0.join("ShapesApple.swift"),
        r#"import Foundation
final class ShapesApple: NSObject {
    func echoShape(shape: Shape, answer: FrusAnswer<Shape>) {
        switch shape {
        case .rect(let w, _):
            answer.success(.rect(w: w, label: "seen"))
        default:
            answer.success(shape)
        }
    }
    func echoEvent(event: Event, answer: FrusAnswer<Event>) {
        answer.success(.wrapped(Meta(author: "ann")))
    }
    func echoMsg(msg: Msg, answer: FrusAnswer<Msg>) {
        answer.success(.two(1, 2))
    }
    func echoPage(page: Page, answer: FrusAnswer<Page>) {
        answer.success(Page(title: page.title, meta: page.meta, rest: ["views": 3]))
    }
}
"#,
    )
    .unwrap();
    let checked = Command::new("xcrun")
        .args(["swiftc", "-typecheck", "-module-name", "FrusPlugins"])
        .arg(dir.0.join("Runtime.swift"))
        .arg(dir.0.join("Registry.swift"))
        .arg(dir.0.join("Shapes.swift"))
        .arg(dir.0.join("ShapesApple.swift"))
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&checked.stderr),
        stub.text
    );
}

/// Milestone 885: untagged enums, and enums flattened into a struct.
const UNTAGGED: &str = r#"
use serde::{Deserialize, Serialize};

/// Any of several shapes, told apart by what they hold.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum Reading {
    Nothing,
    Number(f64),
    Word(String),
    Pair(i32, i32),
    Point { x: f64, #[serde(default)] label: Option<String> },
}

#[derive(Serialize, Deserialize)]
pub enum Mode {
    Off,
    Level(u8),
    Range(u8, u8),
    Named { n: String },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Kind {
    A,
    B { b: u8 },
}

#[derive(Serialize, Deserialize)]
pub struct Setting {
    pub name: String,
    #[serde(flatten)]
    pub mode: Mode,
}

#[derive(Serialize, Deserialize)]
pub struct Tagged {
    pub id: u8,
    #[serde(flatten)]
    pub kind: Kind,
}

#[frus::plugin]
pub trait Untagged {
    async fn echo_reading(reading: Reading) -> Reading;
    async fn echo_setting(setting: Setting) -> Setting;
    async fn echo_tagged(tagged: Tagged) -> Tagged;
}
"#;

fn untagged_plugin(root: &Path) -> Plugin {
    Plugin {
        name: "untagged".into(),
        version: "0.1.0".into(),
        root: root.to_path_buf(),
        android: Android {
            java: vec!["android/java".into()],
            handler: Some("com.acme.untagged.UntaggedAndroid".into()),
            ..Android::default()
        },
        apple: Apple {
            swift: vec!["apple".into()],
            handler: Some("UntaggedApple".into()),
            ..Apple::default()
        },
        web: Web {
            scripts: vec!["web/untagged.js".into()],
            handler: Some("UntaggedWeb".into()),
            ..Web::default()
        },
        ..Plugin::default()
    }
}

#[test]
fn untagged_and_flattened_enums_reach_every_side() {
    let dir = Crate::new("untagged", &[("src/lib.rs", UNTAGGED)]);
    let model = read(&dir.0).unwrap().unwrap();
    let stubs = stubs(&untagged_plugin(&dir.0), &model).unwrap();
    let java = &stubs[0].text;
    for wanted in [
        "public abstract static class Reading {",
        "public static final class Point extends Reading {",
        "if (value == null) {\n            return new Reading.Nothing();",
        "throw new IllegalArgumentException(at + \": no variant of Reading reads it\");",
        "if (frus$flat instanceof String) {",
        "for (String frus$name : java.util.Arrays.asList(\"Off\", \"Level\", \"Range\", \"Named\")) {",
        "out.kind = decodeKind(map, at);",
    ] {
        assert!(java.contains(wanted), "{wanted}\n---\n{java}");
    }
    let swift = &stubs[1].text;
    for wanted in [
        "case point(x: Double, label: String?)",
        "if FrusPluginValues.isNull(value) {\n            return Reading.nothing",
        "if let read = try? Reading.number(FrusPluginValues.double(value, at)) {",
        "if let list = value as? [Any], list.count == 2, let read = try? Reading.pair(",
        "if let name = frusFlatMode as? String {",
        "guard let frusOneMode = frusOneModeFound else {",
    ] {
        assert!(swift.contains(wanted), "{wanted}\n---\n{swift}");
    }
    let ts = &stubs[2].text;
    for wanted in [
        "    | null\n",
        "    | number\n",
        "    | [number, number]\n",
        "    | { x: number; label?: string | null };\n",
        "  type Setting = ({ name: string } & ({ Off: null } | { Level: number } | { Range: [number, number] } | { Named: { n: string } }));\n",
        "  type Tagged = ({ id: number } & Kind);\n",
    ] {
        assert!(ts.contains(wanted), "{wanted}\n---\n{ts}");
    }
}

/// The Java stub of [`UNTAGGED`] compiled and run: each value arrives as `serde` writes it
/// (pinned by `frus-shell`'s codec tests), is read as the variant `serde` would read it, and is
/// answered back as it came.
#[test]
fn the_java_stub_reads_untagged_and_flattened_enums_as_serde_does() {
    if !tool("javac") || !tool("java") {
        return;
    }
    let dir = Crate::new("java-untagged", &[("src/lib.rs", UNTAGGED)]);
    let model = read(&dir.0).unwrap().unwrap();
    let stub = stubs(&untagged_plugin(&dir.0), &model).unwrap().remove(0);
    let src = dir.0.join("java");
    let write = |path: &str, text: &str| {
        let path = src.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    java_world(&src);
    write("com/acme/untagged/Untagged.java", &stub.text);
    write(
        "com/acme/untagged/UntaggedAndroid.java",
        r#"package com.acme.untagged;
import dev.frus.plugin.Answer;
public final class UntaggedAndroid extends Untagged {
    @Override public void echoReading(Reading reading, Answer<Reading> answer) {
        System.out.println("got " + reading);
        answer.success(reading);
    }
    @Override public void echoSetting(Setting setting, Answer<Setting> answer) {
        System.out.println("got " + setting.name + " " + setting.mode);
        answer.success(setting);
    }
    @Override public void echoTagged(Tagged tagged, Answer<Tagged> answer) {
        System.out.println("got " + tagged.id + " " + tagged.kind);
        answer.success(tagged);
    }
}
"#,
    );
    write(
        "dev/frus/plugin/Drive.java",
        r#"package dev.frus.plugin;
import java.util.*;
public final class Drive {
    static Map<String, Object> map(Object... kv) {
        Map<String, Object> m = new LinkedHashMap<String, Object>();
        for (int i = 0; i < kv.length; i += 2) m.put((String) kv[i], kv[i + 1]);
        return m;
    }
    static int n = 0;
    static void call(com.acme.untagged.UntaggedAndroid p, String method, String arg, Object value) {
        n++;
        p.onCall(new PluginCall(method, map(arg, value)), new PluginResult(n));
    }
    public static void main(String[] a) {
        com.acme.untagged.UntaggedAndroid p = new com.acme.untagged.UntaggedAndroid();
        call(p, "echo_reading", "reading", null);
        call(p, "echo_reading", "reading", 2.5);
        call(p, "echo_reading", "reading", 3L);
        call(p, "echo_reading", "reading", "w");
        call(p, "echo_reading", "reading", Arrays.asList(1L, 2L));
        call(p, "echo_reading", "reading", map("x", 1.5, "label", "here"));
        call(p, "echo_reading", "reading", map("x", 1.5));
        call(p, "echo_reading", "reading", true);
        call(p, "echo_setting", "setting", map("name", "a", "Off", null));
        call(p, "echo_setting", "setting", map("name", "a", "Level", 3L));
        call(p, "echo_setting", "setting", map("name", "a", "Range", Arrays.asList(1L, 2L)));
        call(p, "echo_setting", "setting", map("name", "a", "Named", map("n", "x")));
        call(p, "echo_setting", "setting", map("name", "a"));
        call(p, "echo_tagged", "tagged", map("id", 1L, "kind", "A"));
        call(p, "echo_tagged", "tagged", map("id", 1L, "kind", "B", "b", 2L));
    }
}
"#,
    );
    let classes = dir.0.join("classes");
    let compiled = javac(&src, &classes);
    assert!(
        compiled.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&compiled.stderr),
        stub.text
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
        "got Reading.Nothing\nreply 1 true null",
        "got Reading.Number(2.5)\nreply 2 true 2.5",
        "got Reading.Number(3.0)\nreply 3 true 3.0",
        "got Reading.Word(w)\nreply 4 true w",
        "got Reading.Pair(1, 2)\nreply 5 true [1, 2]",
        "got Reading.Point {x=1.5, label=here}\nreply 6 true {x=1.5, label=here}",
        "got Reading.Point {x=1.5, label=null}\nreply 7 true {x=1.5, label=null}",
        "reply 8 false {code=codec, message=the argument `reading` of `echo_reading`: no variant of Reading reads it",
        "got a Mode.Off\nreply 9 true {name=a, Off=null}",
        "got a Mode.Level(3)\nreply 10 true {name=a, Level=3}",
        "got a Mode.Range(1, 2)\nreply 11 true {name=a, Range=[1, 2]}",
        "got a Mode.Named {n=x}\nreply 12 true {name=a, Named={n=x}}",
        "reply 13 false {code=codec, message=the argument `setting` of `echo_setting`: no key names a Mode",
        "got 1 Kind.A\nreply 14 true {id=1, kind=A}",
        "got 1 Kind.B {b=2}\nreply 15 true {id=1, kind=B, b=2}",
    ] {
        assert!(out.contains(line), "{line}\n---\n{out}");
    }
}

/// On a Mac, the Swift stub of [`UNTAGGED`] type-checks with a handler (CI's macOS job).
#[test]
fn on_a_mac_the_swift_stub_of_untagged_enums_type_checks() {
    if Command::new("xcrun").arg("--version").output().is_err() {
        return;
    }
    let dir = Crate::new("swift-untagged", &[("src/lib.rs", UNTAGGED)]);
    let model = read(&dir.0).unwrap().unwrap();
    let stub = stubs(&untagged_plugin(&dir.0), &model).unwrap().remove(1);
    std::fs::write(dir.0.join("Runtime.swift"), crate::plugins::swift::RUNTIME).unwrap();
    std::fs::write(
        dir.0.join("Registry.swift"),
        crate::plugins::swift::registry(&[("untagged".into(), "UntaggedApple".into(), true)]),
    )
    .unwrap();
    std::fs::write(dir.0.join("Untagged.swift"), &stub.text).unwrap();
    std::fs::write(
        dir.0.join("UntaggedApple.swift"),
        r#"import Foundation
final class UntaggedApple: NSObject {
    func echoReading(reading: Reading, answer: FrusAnswer<Reading>) {
        switch reading {
        case .point(let x, _):
            answer.success(.point(x: x, label: "seen"))
        default:
            answer.success(reading)
        }
    }
    func echoSetting(setting: Setting, answer: FrusAnswer<Setting>) {
        answer.success(Setting(name: setting.name, mode: .range(1, 2)))
    }
    func echoTagged(tagged: Tagged, answer: FrusAnswer<Tagged>) {
        answer.success(Tagged(id: tagged.id, kind: .b(b: 2)))
    }
}
"#,
    )
    .unwrap();
    let checked = Command::new("xcrun")
        .args(["swiftc", "-typecheck", "-module-name", "FrusPlugins"])
        .arg(dir.0.join("Runtime.swift"))
        .arg(dir.0.join("Registry.swift"))
        .arg(dir.0.join("Untagged.swift"))
        .arg(dir.0.join("UntaggedApple.swift"))
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&checked.stderr),
        stub.text
    );
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A few POMs in memory stand for the repositories.

use super::*;

/// A POM of `coordinate`, `inside` its `<project>`.
type Shelf = Vec<(&'static str, String)>;

fn needs(list: &[&str]) -> String {
    let each = |text: &&str| {
        let parts: Vec<&str> = text.split(':').collect();
        let version = parts
            .get(2)
            .map(|v| format!("<version>{v}</version>"))
            .unwrap_or_default();
        format!(
            "<dependency><groupId>{}</groupId><artifactId>{}</artifactId>{version}{}</dependency>",
            parts[0],
            parts[1],
            parts.get(3).copied().unwrap_or_default()
        )
    };
    let all: String = list.iter().map(each).collect();
    format!("<dependencies>{all}</dependencies>")
}

fn solve(roots: &[&str], shelf: &Shelf) -> Result<Vec<String>, String> {
    let roots: Vec<Coordinate> = roots
        .iter()
        .map(|r| Coordinate::parse(r).unwrap())
        .collect();
    let mut poms = |of: &Coordinate| {
        shelf
            .iter()
            .find(|(name, _)| *name == of.to_string())
            .map(|(_, inside)| {
                format!(
                    "<?xml version=\"1.0\"?>\n<!-- a comment --><project xmlns=\"x\">{inside}</project>"
                )
            })
            .ok_or_else(|| format!("no {of}"))
    };
    let mut out: Vec<String> = resolve(&roots, &mut poms)?
        .into_iter()
        .map(|l| l.coordinate.to_string())
        .collect();
    out.sort();
    Ok(out)
}

#[test]
fn a_coordinate_names_one_thing_for_good() {
    let read = Coordinate::parse("com.google.firebase:firebase-messaging:24.1.2").unwrap();
    assert_eq!(
        read.path("aar"),
        "com/google/firebase/firebase-messaging/24.1.2/firebase-messaging-24.1.2.aar"
    );
    for (wrong, why) in [
        ("a.b:c", "group:name:version"),
        ("a.b:c:1:d", "group:name:version"),
        ("a.b::1", "group:name:version"),
        ("a/../b:c:1", "group:name:version"),
        ("a.b:c:..", "group:name:version"),
        ("a.b:c:1.+", "changes with time"),
        ("a.b:c:latest.release", "changes with time"),
        ("a.b:c:1-SNAPSHOT", "changes with time"),
    ] {
        let error = Coordinate::parse(wrong).unwrap_err();
        assert!(error.contains(why), "{wrong}: {error}");
    }
}

#[test]
fn versions_are_ordered_as_gradle_orders_them() {
    for (a, b) in [
        ("1.10", "1.9"),
        ("1.0.1", "1.0"),
        ("1.0", "1.0-rc1"),
        ("1.0-rc2", "1.0-rc1"),
        ("1.0-rc1", "1.0-beta3"),
        ("1.0-beta1", "1.0-alpha9"),
        ("1.0-alpha1", "1.0-dev1"),
        ("33.1.0-android", "32.9-jre"),
        ("9999.0-empty-to-avoid-conflict-with-guava", "1.0"),
    ] {
        assert!(newer(a, b), "{a} > {b}");
        assert!(!newer(b, a), "{b} < {a}");
    }
    assert!(!newer("1.0", "1.0"));
}

#[test]
fn what_a_library_needs_comes_with_it_and_the_newest_version_wins() {
    let shelf: Shelf = vec![
        (
            "a:a:1",
            needs(&["b:b:1", "c:c:1::runtime", "t:t:1:<scope>test</scope>"]),
        ),
        // Asks for the newer `c`, and for one more nobody needs once `b:2` is taken.
        ("b:b:1", needs(&["c:c:2", "old:old:1"])),
        ("b:b:2", needs(&["c:c:2"])),
        ("c:c:1", String::new()),
        ("c:c:2", needs(&["b:b:2"])),
        ("old:old:1", String::new()),
    ];
    assert_eq!(
        solve(&["a:a:1"], &shelf).unwrap(),
        ["a:a:1", "b:b:2", "c:c:2"]
    );
}

#[test]
fn only_what_runs_with_the_library_is_taken() {
    let shelf: Shelf = vec![
        (
            "a:a:1",
            needs(&[
                "r:r:1:<scope>runtime</scope>",
                "p:p:1:<scope>provided</scope>",
                "t:t:1:<scope>test</scope>",
                "o:o:1:<optional>true</optional>",
            ]),
        ),
        ("r:r:1", String::new()),
    ];
    assert_eq!(solve(&["a:a:1"], &shelf).unwrap(), ["a:a:1", "r:r:1"]);
}

#[test]
fn an_exclusion_holds_below_where_it_is_written_only() {
    let without = "<exclusions><exclusion><groupId>x</groupId><artifactId>x</artifactId>\
                   </exclusion></exclusions>";
    let mut shelf: Shelf = vec![
        ("a:a:1", needs(&[&format!("b:b:1:{without}")])),
        ("b:b:1", needs(&["c:c:1"])),
        ("c:c:1", needs(&["x:x:1"])),
        ("x:x:1", String::new()),
        ("d:d:1", needs(&["c:c:1"])),
    ];
    assert_eq!(
        solve(&["a:a:1"], &shelf).unwrap(),
        ["a:a:1", "b:b:1", "c:c:1"]
    );
    // Another way to it, without the exclusion.
    assert_eq!(
        solve(&["a:a:1", "d:d:1"], &shelf).unwrap(),
        ["a:a:1", "b:b:1", "c:c:1", "d:d:1", "x:x:1"]
    );
    // All of them, with stars.
    shelf[0].1 = needs(&["b:b:1:<exclusions><exclusion><groupId>*</groupId>\
                          <artifactId>*</artifactId></exclusion></exclusions>"]);
    assert_eq!(solve(&["a:a:1"], &shelf).unwrap(), ["a:a:1", "b:b:1"]);
}

#[test]
fn versions_come_from_parents_properties_and_bills_of_materials() {
    let managed = |list: &[&str]| {
        format!(
            "<dependencyManagement>{}</dependencyManagement>",
            needs(list)
        )
    };
    let shelf: Shelf = vec![
        (
            "a:a:1",
            format!(
                "<parent><groupId>p</groupId><artifactId>p</artifactId><version>7</version>\
                 </parent><properties><own>3</own></properties>{}",
                needs(&[
                    "b:b",
                    "c:c",
                    "d:d:${own}",
                    "p:e:${project.version}",
                    "f:f:[4,5)"
                ])
            ),
        ),
        (
            "p:p:7",
            format!(
                "<packaging>pom</packaging><properties><bv>2</bv><own>9</own></properties>{}{}",
                managed(&[
                    "b:b:${bv}",
                    "bom:bom:1:<type>pom</type><scope>import</scope>"
                ]),
                needs(&["g:g:1"])
            ),
        ),
        ("bom:bom:1", managed(&["b:b:8", "c:c:5"])),
        ("b:b:2", String::new()),
        ("c:c:5", String::new()),
        ("d:d:3", String::new()),
        ("p:e:1", String::new()),
        ("f:f:4", String::new()),
        ("g:g:1", String::new()),
    ];
    assert_eq!(
        solve(&["a:a:1"], &shelf).unwrap(),
        ["a:a:1", "b:b:2", "c:c:5", "d:d:3", "f:f:4", "g:g:1", "p:e:1"]
    );
}

#[test]
fn what_cannot_be_resolved_says_what_and_why() {
    let shelf: Shelf = vec![("a:a:1", needs(&["b:b"])), ("c:c:1", needs(&["d:d:1"]))];
    let error = solve(&["a:a:1"], &shelf).unwrap_err();
    assert!(error.contains("a:a:1 needs b:b") && error.contains("no version"));
    assert!(solve(&["c:c:1"], &shelf).unwrap_err().contains("d:d:1"));
    // Parents in a circle.
    let round: Shelf = vec![(
        "a:a:1",
        "<parent><groupId>a</groupId><artifactId>a</artifactId><version>1</version></parent>"
            .into(),
    )];
    assert!(solve(&["a:a:1"], &round).unwrap_err().contains("never end"));
}

#[test]
fn kotlin_s_parts_are_not_there_twice() {
    let of = |version: &str| -> Vec<String> {
        [
            "kotlin-stdlib",
            "kotlin-stdlib-jdk8",
            "kotlin-stdlib-common",
        ]
        .iter()
        .map(|name| format!("org.jetbrains.kotlin:{name}:{version}"))
        .collect()
    };
    let shelf: Shelf = vec![
        ("org.jetbrains.kotlin:kotlin-stdlib:2.1.0", String::new()),
        ("org.jetbrains.kotlin:kotlin-stdlib:1.7.10", String::new()),
        (
            "org.jetbrains.kotlin:kotlin-stdlib-jdk8:1.7.10",
            String::new(),
        ),
        (
            "org.jetbrains.kotlin:kotlin-stdlib-common:1.7.10",
            String::new(),
        ),
    ];
    let old = of("1.7.10");
    let old: Vec<&str> = old.iter().map(String::as_str).collect();
    assert_eq!(solve(&old, &shelf).unwrap(), [old[1], old[0]]);
    let mut with_new = vec!["org.jetbrains.kotlin:kotlin-stdlib:2.1.0"];
    with_new.extend(&old);
    assert_eq!(
        solve(&with_new, &shelf).unwrap(),
        ["org.jetbrains.kotlin:kotlin-stdlib:2.1.0"]
    );
}

#[test]
fn a_mistake_in_a_plugin_s_table_names_the_plugin() {
    let mut plugin = Plugin {
        name: "tides".into(),
        version: "1.0.0".into(),
        ..Plugin::default()
    };
    plugin.android.maven = vec!["a:b".into()];
    let error = declared(std::slice::from_ref(&plugin)).unwrap_err();
    assert!(error.contains("tides 1.0.0") && error.contains("a:b"));
    plugin.android.maven = vec!["a:b:1".into(), "a:b:1".into()];
    plugin.android.repositories = vec!["http://x".into()];
    assert!(declared(std::slice::from_ref(&plugin))
        .unwrap_err()
        .contains("https://"));
    plugin.android.repositories = vec!["https://x".into()];
    let (roots, named) = declared(&[plugin.clone(), plugin]).unwrap();
    assert_eq!((roots.len(), named.len()), (1, 1));
    // With none named, nothing is added.
    let plain = Plugin::default();
    assert_eq!(
        with_libraries(std::slice::from_ref(&plain), &[]).unwrap(),
        [plain]
    );
}

/// The real thing, from the network: `cargo test -p frus-cli -- --ignored firebase`.
#[test]
#[ignore = "fetches from Google's repository"]
fn firebase_messaging_resolves_from_google_s_repository() {
    let repositories = Repositories::new(Vec::new());
    let root = Coordinate::parse("com.google.firebase:firebase-messaging:24.1.2").unwrap();
    let libraries = resolve(&[root], &mut |c| repositories.pom(c)).unwrap();
    for library in &libraries {
        println!("{} {}", library.coordinate, library.packaging);
    }
    let has = |name: &str| libraries.iter().any(|l| l.coordinate.name == name);
    assert!(has("firebase-installations") && has("play-services-cloud-messaging"));
    assert!(has("transport-runtime") && has("kotlin-stdlib"));
    let files = fetch_all(&repositories, &libraries).unwrap();
    assert!(files.len() > 20 && files.iter().all(|f| f.is_file()));
}

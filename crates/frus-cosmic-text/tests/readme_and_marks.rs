// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Where this copy differs from cosmic-text 0.19.0** (milestone 929), written down once and
//! checked, so that moving to a newer cosmic-text cannot drop a change without a test saying so.
//!
//! Moving to a new release means taking its source and applying frus's changes again by hand.
//! Each change below names:
//!
//! - the line of `README.md` that describes it;
//! - the places in the source that make it, each a piece of text that must be found in its file;
//! - the tests in `frus-text` that fail without it, which must still exist.
//!
//! And every comment marked `frus` is counted per file: a marked change that is lost, or one made
//! without being listed here, changes a count.

use std::path::{Path, PathBuf};

/// One change this copy makes to cosmic-text.
struct Divergence {
    /// A piece of the change's line in `README.md`.
    readme: &'static str,
    /// Where it is made: a file under `src/`, and text found in that file.
    sites: &'static [(&'static str, &'static str)],
    /// Tests of `frus-text` that fail without it: a file under `crates/frus-text/src/`, and the
    /// test function's name.
    tests: &'static [(&'static str, &'static str)],
}

const DIVERGENCES: &[Divergence] = &[
    Divergence {
        readme: "**Variable font axes**",
        sites: &[
            ("attrs.rs", "pub font_variations: FontVariations"),
            ("font/system.rs", "pub fn variations_id"),
            ("glyph_cache.rs", "pub font_variations: u32"),
            (
                "swash.rs",
                "The axis settings a glyph of `font` is drawn at (frus)",
            ),
        ],
        tests: &[
            (
                "shaping.rs",
                "an_axis_changes_advance_widths_and_the_drawn_glyph",
            ),
            ("shaping.rs", "a_wght_axis_becomes_the_weight"),
        ],
    },
    Divergence {
        readme: "**A language per span**",
        sites: &[
            ("attrs.rs", "pub fn language("),
            (
                "shape.rs",
                "frus: the run's language selects the font's localized forms",
            ),
        ],
        tests: &[("shaping.rs", "the_language_selects_a_localized_glyph")],
    },
    Divergence {
        readme: "**Script fallback per span's language.**",
        sites: &[
            ("font/fallback/mod.rs", "frus: per script **and locale**"),
            (
                "shape.rs",
                "frus: the run's language picks the script fallbacks",
            ),
        ],
        tests: &[
            ("shaping.rs", "han_locales_reduce_to_the_four_lists"),
            (
                "shaping.rs",
                "han_characters_take_the_face_of_their_language",
            ),
        ],
    },
    Divergence {
        readme: "**Fonts loaded when a script first needs them**",
        sites: &[
            ("font/fallback/mod.rs", "fn load_faces("),
            (
                "font/system.rs",
                "frus: the (script, language) pairs the fallback has been asked",
            ),
        ],
        tests: &[
            (
                "shaping.rs",
                "a_platform_face_is_loaded_for_a_script_on_first_use",
            ),
            ("shaping.rs", "a_missing_glyph_resolves_to_a_platform_font"),
        ],
    },
    Divergence {
        readme: "**A run is shaped with one set of features, axes and one language.**",
        sites: &[
            (
                "attrs.rs",
                "frus: a run is shaped with one set of features, axes and one language",
            ),
            ("attrs.rs", "frus: a tag set twice keeps the last value"),
        ],
        tests: &[("shaping.rs", "a_feature_changes_the_glyphs")],
    },
    Divergence {
        readme: "**Dictionary line breaking**",
        sites: &[
            ("linebreak.rs", "Line break opportunities (frus)."),
            (
                "lib.rs",
                "frus: line break opportunities, with dictionary breaks",
            ),
            (
                "shape.rs",
                "frus: with dictionary breaks for the scripts that need them.",
            ),
        ],
        tests: &[("shaping.rs", "thai_wraps_at_word_boundaries")],
    },
    Divergence {
        readme: "`FontSystem::set_fallback`",
        sites: &[("font/system.rs", "Replaces the font fallback lists (frus).")],
        tests: &[(
            "shaping.rs",
            "han_characters_take_the_face_of_their_language",
        )],
    },
    Divergence {
        readme: "**Fallback families per span**",
        sites: &[
            ("attrs.rs", "pub const fn fallback_families("),
            (
                "attrs.rs",
                "frus: a run falls back through one list of families.",
            ),
            (
                "shape.rs",
                "frus: the run's own fallback families come right after its family.",
            ),
        ],
        tests: &[
            (
                "lib.rs",
                "missing_characters_are_drawn_in_the_fallback_families",
            ),
            ("lib.rs", "the_fallback_chain_skips_what_is_not_loaded"),
        ],
    },
    Divergence {
        readme: "**A CR LF is one line break.**",
        sites: &[("bidi_para.rs", "frus: a CR LF is one line break.")],
        tests: &[
            ("lib.rs", "a_crlf_is_one_line_break"),
            ("lib.rs", "rich_text_breaks_once_at_a_crlf"),
        ],
    },
];

/// The comments marked `frus` in each file under `src/` that has any. A change made again after
/// an upgrade brings its marks with it; a different count means a change was lost or added.
const MARKS: &[(&str, usize)] = &[
    ("attrs.rs", 12),
    ("bidi_para.rs", 1),
    ("font/fallback/mod.rs", 6),
    ("font/mod.rs", 5),
    ("font/system.rs", 6),
    ("glyph_cache.rs", 1),
    ("layout.rs", 1),
    ("lib.rs", 3),
    ("linebreak.rs", 1),
    ("shape.rs", 6),
    ("swash.rs", 1),
];

fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .replace("\r\n", "\n")
}

/// Lines holding `frus` as a word: in `harfrust` or `frus_core` it is not one.
fn marks(source: &str) -> usize {
    source
        .lines()
        .filter(|line| {
            line.match_indices("frus").any(|(at, _)| {
                let before = line[..at].chars().next_back();
                let after = line[at + 4..].chars().next();
                let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
                !word(before) && !word(after)
            })
        })
        .count()
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every listed change is described in the README and made where the list says.
#[test]
fn every_change_is_described_and_in_place() {
    let readme = read(&here().join("README.md"));
    for change in DIVERGENCES {
        assert!(
            readme.contains(change.readme),
            "README.md no longer describes {:?}",
            change.readme
        );
        for (file, text) in change.sites {
            let source = read(&here().join("src").join(file));
            assert!(
                source.contains(text),
                "{} lost: src/{file} no longer holds {text:?}. Apply the change again (see README.md).",
                change.readme
            );
        }
    }
}

/// The README lists no change this file does not: each bullet of its list is one above.
#[test]
fn every_described_change_is_listed_here() {
    let readme = read(&here().join("README.md"));
    let list = readme
        .split("## What is changed, and why")
        .nth(1)
        .expect("the README's list of changes");
    let list = list.split("\n## ").next().unwrap();
    for bullet in list.lines().filter(|line| line.starts_with("- ")) {
        assert!(
            DIVERGENCES
                .iter()
                .any(|change| bullet.contains(change.readme)),
            "README.md describes a change this guard does not list: {bullet}"
        );
    }
}

/// The tests that catch the loss of each change still exist.
#[test]
fn every_change_has_its_tests() {
    let text_src = here().join("../frus-text/src");
    // The crate as published stands alone, without frus-text beside it.
    if !text_src.exists() {
        eprintln!("no frus-text beside this crate: its tests not looked for");
        return;
    }
    for change in DIVERGENCES {
        assert!(!change.tests.is_empty(), "{} has no test", change.readme);
        for (file, name) in change.tests {
            let source = read(&text_src.join(file));
            assert!(
                source.contains(&format!("fn {name}()")),
                "{}: frus-text's test {name} is gone from src/{file}",
                change.readme
            );
        }
    }
}

/// The marked lines per file are the ones counted above, and no other file has any.
#[test]
fn the_marked_lines_are_the_ones_counted() {
    let src = here().join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    let mut found: Vec<(String, usize)> = files
        .iter()
        .map(|path| {
            let name = path
                .strip_prefix(&src)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (name, marks(&read(path)))
        })
        .filter(|(_, count)| *count > 0)
        .collect();
    found.sort();
    let expected: Vec<(String, usize)> = MARKS
        .iter()
        .map(|(file, count)| (file.to_string(), *count))
        .collect();
    assert_eq!(
        found, expected,
        "the lines marked `frus` changed: list the change in DIVERGENCES and README.md, \
         or apply a lost one again, then update MARKS"
    );
}

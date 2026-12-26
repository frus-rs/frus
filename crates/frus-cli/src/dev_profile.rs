// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! How much each dependency of a hot-reload build is optimised (milestone 1017).
//!
//! The manifest `frus create` writes optimises every dependency fully in development, because a
//! renderer that is not optimised misses its frames. But most of a full optimisation goes into
//! crates no frame runs: what generates code for the build, the bindings of the operating
//! system, the engine's own connection. A hot-reload run therefore weighs them one by one:
//!
//! - fully, what each frame runs or each picture is decoded by ([`EVERY_FRAME`]);
//! - not at all, what runs while building or once in a while ([`SELDOM`]);
//! - lightly, the rest, the application's other dependencies among it;
//! - and none with debug information: a debugger steps through the application's own code.
//!
//! Only the manifest as `frus create` wrote it is read so. A developer who set another level, or
//! one for a crate by its name, gets exactly that.

use std::collections::BTreeSet;

/// The section of the template that is replaced, and all it holds.
const EVERY_PACKAGE: &str = "[profile.dev.package.\"*\"]";
const WRITTEN: &str = "opt-level = 3";

/// What draws, shapes and lays out, what decodes, and the small crates they lean on.
#[rustfmt::skip]
const EVERY_FRAME: &[&str] = &[
    // frus, the renderer, the text and the layout.
    "frus", "frus-core", "frus-cosmic-text", "frus-glyphon", "frus-gpu", "frus-image",
    "frus-layout", "frus-shell", "frus-text", "frus-widgets", "font-types", "harfrust",
    "lyon_algorithms", "lyon_geom", "lyon_path", "lyon_tessellation", "read-fonts", "skrifa",
    "swash", "taffy", "wgpu", "wgpu-core", "wgpu-hal", "zeno",
    // Pictures.
    "crc32fast", "fdeflate", "flate2", "image", "miniz_oxide", "png", "simd-adler32", "weezl",
    "zlib-rs", "zune-core", "zune-jpeg",
    // The small crates called at every step of the above.
    "ahash", "allocator-api2", "arrayvec", "bit-set", "bit-vec", "bitflags", "bytemuck",
    "core_maths", "equivalent", "etagere", "euclid", "foldhash", "fontdb", "grid", "half",
    "hashbrown", "indexmap", "libm", "linebender_resource_handle", "lru", "memchr", "num-traits",
    "once_cell", "rangemap", "rustc-hash", "self_cell", "slab", "slotmap", "smallvec", "smol_str",
    "ttf-parser", "unicode-bidi", "unicode-linebreak", "unicode-script", "unicode-segmentation",
    "unicode-width", "yazi",
];

/// What generates code while building, and what no frame waits for.
#[rustfmt::skip]
const SELDOM: &[&str] = &[
    // Read by the compiler.
    "bytemuck_derive", "cc", "displaydoc", "enumflags2_derive", "frus-macros", "futures-macro",
    "gl_generator", "jiff-static", "jni-macros", "jni-sys-macros", "khronos_api",
    "num_enum_derive", "phf_generator", "phf_macros", "pin-project-internal", "pkg-config",
    "proc-macro-crate", "proc-macro2", "quote", "regex", "regex-automata", "regex-syntax",
    "serde_derive", "serde_repr", "syn", "synstructure", "thiserror-impl", "toml_datetime",
    "toml_edit", "toml_parser", "tracing-attributes", "unicode-ident", "wasm-bindgen-macro",
    "wasm-bindgen-macro-support", "wayland-scanner", "windows-implement", "windows-interface",
    "winnow", "xml-rs", "yoke-derive", "zbus_macros", "zerocopy-derive", "zerofrom-derive",
    "zerovec-derive", "zvariant_derive",
    // The operating system's bindings, the console, and the hot-reload engine's connection.
    "accesskit_windows", "anstream", "arboard", "ash", "clipboard-win", "codespan-reporting",
    "const_format", "env_filter", "env_logger", "fax", "fluent-syntax", "generational-box",
    "gpu-allocator", "jiff", "jpeg-decoder", "khronos-egl", "libloading", "renderdoc-sys",
    "serde", "serde_core", "serde_json", "subsecond", "subsecond-types", "tiff", "tracing",
    "tracing-core", "tungstenite", "uuid", "windows", "windows-collections", "windows-core",
    "windows-future", "windows-numerics", "windows-result", "windows-strings", "windows-sys",
    "windows-threading",
];

/// `manifest` with the template's one level for every dependency replaced by a level for each.
/// `lock` is the text of the application's `Cargo.lock`: cargo warns of a level given to a crate
/// that is not there. Without one every level is written, as a build is the same either way.
pub(crate) fn lighten(manifest: &str, lock: Option<&str>) -> String {
    let lines: Vec<&str> = manifest.lines().collect();
    let Some(start) = lines.iter().position(|line| line.trim() == EVERY_PACKAGE) else {
        return manifest.to_string();
    };
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(lines.len(), |after| start + 1 + after);
    let mut set = lines[start + 1..end]
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let as_written = set.next() == Some(WRITTEN) && set.next().is_none();
    // Levels in one table (`[profile.dev.package]`) could name any crate.
    let one_table = lines
        .iter()
        .any(|line| matches!(line.trim(), "[profile.dev.package]" | "[profile.dev]"));
    if !as_written || one_table {
        return manifest.to_string();
    }
    let own: BTreeSet<&str> = lines.iter().filter_map(|line| package_of(line)).collect();
    let locked: Option<BTreeSet<&str>> = lock.map(|lock| {
        lock.lines()
            .filter_map(|line| line.trim().strip_prefix("name = \"")?.strip_suffix('"'))
            .collect()
    });

    let mut out = String::with_capacity(manifest.len() + 8192);
    let mut push = |line: &str| {
        out.push_str(line);
        out.push('\n');
    };
    lines[..=start].iter().for_each(|line| push(line));
    push("opt-level = 1\ndebug = false");
    for (names, level) in [(EVERY_FRAME, 3), (SELDOM, 0)] {
        for name in names {
            if own.contains(name) || locked.as_ref().is_some_and(|locked| !locked.contains(name)) {
                continue;
            }
            push(&format!(
                "[profile.dev.package.\"{name}\"]\nopt-level = {level}\ndebug = false"
            ));
        }
    }
    push("");
    lines[end..].iter().for_each(|line| push(line));
    out
}

/// The crate a section gives a level to: `[profile.dev.package.image]`, quoted or not, with or
/// without a version (`image@0.25`).
fn package_of(line: &str) -> Option<&str> {
    let name = line
        .trim()
        .strip_prefix("[profile.dev.package.")?
        .split(']')
        .next()?
        .trim_matches(['"', '\'']);
    name.split('@').next()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "[package]\nname = \"a\"\n\n# Why.\n[profile.dev.package.\"*\"]\n\
                            opt-level = 3\n\n# Shipping.\n[profile.release]\nlto = true\n";

    /// The level `manifest` gives `name`.
    fn level<'a>(manifest: &'a str, name: &str) -> Option<&'a str> {
        manifest
            .split_once(&format!("[profile.dev.package.\"{name}\"]\nopt-level = "))
            .map(|(_, rest)| &rest[..1])
    }

    #[test]
    fn each_dependency_has_its_level() {
        let out = lighten(MANIFEST, None);
        assert_eq!(level(&out, "*"), Some("1"));
        assert_eq!(level(&out, "wgpu-core"), Some("3"));
        assert_eq!(level(&out, "syn"), Some("0"));
        assert!(
            out.contains("[profile.release]\nlto = true\n"),
            "the rest stays: {out}"
        );
        assert_eq!(lighten(&out, None), out, "read again, it is left alone");
    }

    #[test]
    fn a_crate_not_in_the_lockfile_is_not_named() {
        let lock = "[[package]]\r\nname = \"syn\"\r\nversion = \"2.0.0\"\r\n";
        let out = lighten(MANIFEST, Some(lock));
        assert_eq!(level(&out, "syn"), Some("0"));
        assert_eq!(level(&out, "wgpu-core"), None);
    }

    #[test]
    fn the_developers_own_levels_win() {
        for own in [
            MANIFEST.replace("opt-level = 3", "opt-level = 2"),
            MANIFEST.replace("opt-level = 3", "opt-level = 3\ndebug = 1"),
            MANIFEST.replace("[profile.dev.package.\"*\"]\nopt-level = 3\n", ""),
            format!("{MANIFEST}\n[profile.dev]\npackage.syn.opt-level = 3\n"),
        ] {
            assert_eq!(lighten(&own, None), own);
        }
        let named = format!("{MANIFEST}\n[profile.dev.package.image]\nopt-level = 1\n");
        let out = lighten(&named, None);
        assert_eq!(level(&out, "image"), None, "not given twice");
        assert_eq!(level(&out, "png"), Some("3"));
    }

    #[test]
    fn no_crate_has_two_levels() {
        let mut seen = BTreeSet::new();
        for name in EVERY_FRAME.iter().chain(SELDOM) {
            assert!(seen.insert(name), "{name} is listed twice");
        }
    }

    /// What `frus create` writes is what is replaced: a change to the template that this module
    /// does not follow would quietly bring the long first build back.
    #[test]
    fn the_templates_profile_is_the_one_replaced() {
        let template = include_str!("../template/Cargo.toml.liquid");
        assert_eq!(level(&lighten(template, None), "*"), Some("1"));
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The guides of `docs/guide/`, shipped inside the program so that `frus mcp` can hand them to an
//! agent as resources (milestone 859), at the version of the `frus` it runs.
//!
//! A published crate holds only its own directory, so the guides are copied into `guides/`; a
//! test checks that the copies are the guides of the repository (`cp docs/guide/*.md
//! crates/frus-cli/guides/` after editing one).

/// Each guide: its name (the file's, without `.md`) and its text.
pub(crate) const GUIDES: &[(&str, &str)] = &[
    ("README", include_str!("../guides/README.md")),
    ("accessibility", include_str!("../guides/accessibility.md")),
    ("animation", include_str!("../guides/animation.md")),
    ("audio", include_str!("../guides/audio.md")),
    (
        "build-variants",
        include_str!("../guides/build-variants.md"),
    ),
    ("camera", include_str!("../guides/camera.md")),
    ("components", include_str!("../guides/components.md")),
    ("data", include_str!("../guides/data.md")),
    ("devtools", include_str!("../guides/devtools.md")),
    ("hardening", include_str!("../guides/hardening.md")),
    ("input", include_str!("../guides/input.md")),
    ("layout", include_str!("../guides/layout.md")),
    ("lists", include_str!("../guides/lists.md")),
    ("localization", include_str!("../guides/localization.md")),
    (
        "managing-state",
        include_str!("../guides/managing-state.md"),
    ),
    ("mcp", include_str!("../guides/mcp.md")),
    ("mobile", include_str!("../guides/mobile.md")),
    ("native-views", include_str!("../guides/native-views.md")),
    ("navigation", include_str!("../guides/navigation.md")),
    ("network", include_str!("../guides/network.md")),
    ("platform", include_str!("../guides/platform.md")),
    ("plugins", include_str!("../guides/plugins.md")),
    ("purchases", include_str!("../guides/purchases.md")),
    ("push", include_str!("../guides/push.md")),
    ("rendering", include_str!("../guides/rendering.md")),
    ("running", include_str!("../guides/running.md")),
    ("screen", include_str!("../guides/screen.md")),
    ("shaders", include_str!("../guides/shaders.md")),
    ("style", include_str!("../guides/style.md")),
    ("testing", include_str!("../guides/testing.md")),
    ("text", include_str!("../guides/text.md")),
    ("textures", include_str!("../guides/textures.md")),
    ("video", include_str!("../guides/video.md")),
    ("web", include_str!("../guides/web.md")),
    ("webview", include_str!("../guides/webview.md")),
];

/// A guide's title: its first heading.
pub(crate) fn title(text: &str) -> &str {
    text.lines()
        .find_map(|line| line.strip_prefix("# "))
        .map_or("", str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **The copies are the guides**: the same files, the same words. Outside the repository
    /// (the published crate) there is nothing to compare with.
    #[test]
    fn the_copies_are_the_guides_of_the_repository() {
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guide");
        let Ok(entries) = std::fs::read_dir(&docs) else {
            return;
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                e.file_name()
                    .to_str()?
                    .strip_suffix(".md")
                    .map(str::to_string)
            })
            .collect();
        names.sort();
        let shipped: Vec<&str> = GUIDES.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names, shipped,
            "the guides changed: copy docs/guide/*.md to crates/frus-cli/guides/ and list them in guides.rs"
        );
        for (name, text) in GUIDES {
            let original = std::fs::read_to_string(docs.join(format!("{name}.md"))).unwrap();
            assert_eq!(
                original.replace("\r\n", "\n"),
                text.replace("\r\n", "\n"),
                "{name}.md changed: copy docs/guide/*.md to crates/frus-cli/guides/"
            );
            assert!(!title(text).is_empty(), "{name}.md has a title");
        }
    }
}

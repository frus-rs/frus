// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Golden for **the bundled emoji face** (milestone 927): with the `bundled-emoji` feature,
//! frus carries a monochrome emoji face for a device with no colour emoji face of its own (the
//! web, a bare Linux), where emoji would otherwise draw as empty boxes.
//!
//! Which face wins depends on the machine: a colour face installed on it comes first, as it
//! should. So the golden names the bundled face, and draws the same thing everywhere; that it
//! is the face an emoji falls back to with no platform face is checked in `frus-text`, with a
//! font database that holds no system font.

use frus_core::{Color, FontFamily, Point, Scene, TextStyle};
use frus_test::render_scene;

fn golden(name: &str) -> String {
    format!("{}/tests/goldens/{name}.png", env!("CARGO_MANIFEST_DIR"))
}

/// A waving hand, a party popper and a slice of pizza, drawn by the bundled face through the
/// renderer: outlines, not missing-glyph boxes.
#[test]
fn bundled_emoji_face_matches_golden() {
    let text = "\u{1f44b} \u{1f389} \u{1f355}";
    let style = TextStyle::new(32.0)
        .family(FontFamily::Named("Noto Emoji"))
        .resolved();
    let mut scene = Scene::new();
    scene.text(Point::new(8.0, 8.0), text, &style, Color::WHITE);
    let Some(snapshot) = render_scene(&scene, 240, 56, Color::BLACK) else {
        eprintln!("no GPU adapter available: test skipped");
        return;
    };
    assert!(snapshot.lit_pixels(96) > 300, "the emoji are drawn");
    snapshot.assert_golden(golden("text_emoji_bundled"));
}

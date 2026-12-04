// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Guard for the frus divergences from upstream cosmic-text 0.19.0 (audit T-62).
//!
//! `frus-cosmic-text` is a fork with a handful of `frus`-marked changes, listed in its README.
//! An upgrade re-applies them by hand, and a change silently dropped would compile and pass the
//! rest of the suite while quietly removing a capability frus relies on (a variable-font axis, a
//! per-span language, Android's lazy face loading). This test pins each divergence's public
//! surface and the behaviours that are only the fork's, so a re-apply that misses one fails here:
//! the compile-time references below stop compiling if an API is gone, and the assertions fail if
//! a behaviour reverts to upstream's.

use cosmic_text::{Attrs, Family, FeatureTag, FontFeatures, FontVariations};

/// `FontFeatures::set` — a tag set twice keeps the **last** value (upstream pushed both).
#[test]
fn font_features_set_keeps_the_last_value() {
    let mut feats = FontFeatures::new();
    feats.set(FeatureTag::STYLISTIC_SET_1, 1);
    feats.set(FeatureTag::STYLISTIC_SET_1, 3);
    assert_eq!(
        feats.features.len(),
        1,
        "a tag set twice is one feature, not two"
    );
    assert_eq!(feats.features[0].value, 3, "the last value wins");
}

/// `FontVariations` and `Attrs::font_variations` — variable-font axes beyond `wght`.
#[test]
fn font_variations_axes_exist_and_replace_by_tag() {
    let slnt = FeatureTag::new(b"slnt");
    let mut vars = FontVariations::new();
    vars.set(slnt, 5.0);
    vars.set(slnt, -8.0);
    assert_eq!(vars.variations.len(), 1, "an axis set twice is one setting");
    assert_eq!(vars.variations[0].value, -8.0, "the last value wins");
    // The builder exists (compile-time guard).
    let _ = Attrs::new().font_variations(vars);
}

/// `Attrs::compatible` splits a run when a frus-tracked attribute (language, axes, fallback
/// families, features) differs — upstream only compared family/stretch/style/weight.
#[test]
fn compatible_splits_a_run_on_the_frus_attributes() {
    static FAMILIES: &[Family<'static>] = &[Family::Monospace];
    let base = Attrs::new().language(Some("sr-Cyrl"));

    let other_lang = Attrs::new().language(Some("ja"));
    assert!(
        !base.compatible(&other_lang),
        "a language change starts a new run"
    );

    let plain = Attrs::new();
    let mut v = FontVariations::new();
    v.set(FeatureTag::new(b"wdth"), 120.0);
    let with_axis = Attrs::new().font_variations(v);
    assert!(
        !plain.compatible(&with_axis),
        "an axis change starts a new run"
    );

    let with_fallback = Attrs::new().fallback_families(FAMILIES);
    assert!(
        !plain.compatible(&with_fallback),
        "a fallback-families change starts a new run"
    );
}

// --- Compile-time guards for the divergences whose behaviour needs a built FontSystem (which
// loads fonts): referencing them here is enough — if any is removed, this stops compiling. ---

/// `FontSystem::set_fallback` (replace the fallback lists) and `get_font_instance` (a font
/// instance per face, weight and axis set).
#[allow(dead_code)]
fn _font_system_divergences(
    fs: &mut cosmic_text::FontSystem,
    id: cosmic_text::fontdb::ID,
    weight: cosmic_text::fontdb::Weight,
) {
    fs.set_fallback(GuardFallback);
    let _ = fs.get_font_instance(id, weight, 0u32);
}

/// `Fallback::load_faces` (frus): a fallback loads faces the first time a script is shaped. The
/// `impl` overrides it, so removing the trait method is a compile error here.
struct GuardFallback;

impl cosmic_text::Fallback for GuardFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &[]
    }
    fn forbidden_fallback(&self) -> &[&'static str] {
        &[]
    }
    fn script_fallback(&self, _script: unicode_script::Script, _locale: &str) -> &[&'static str] {
        &[]
    }
    fn load_faces(
        &self,
        _script: unicode_script::Script,
        _locale: &str,
        _db: &mut cosmic_text::fontdb::Database,
    ) -> bool {
        false
    }
}

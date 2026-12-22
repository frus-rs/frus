// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Pixel tests for milestone 990: the Apple-style checkbox and radio button in each of their
//! states, light and dark, and the adaptive checkbox and radio under an Apple platform and
//! under another.
//!
//! With no GPU adapter the tests skip themselves, the harness returning `None`.

use frus_core::TargetPlatform;
use frus_test::render_widget;
use frus_widgets::{
    Checkbox, Container, CupertinoCheckbox, CupertinoRadio, Flex, Radio, Theme, Widget,
};

fn golden(name: &str) -> String {
    format!("{}/tests/goldens/{name}.png", env!("CARGO_MANIFEST_DIR"))
}

fn check(name: &str, width: u32, height: u32, theme: &Theme, root: &dyn Widget<()>) {
    let Some(snapshot) = render_widget(root, width, height, theme) else {
        eprintln!("no GPU adapter available: {name} skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 40, "{name}: the frame is empty");
    snapshot.assert_golden(golden(name));
}

/// Off, on, partly on, and the three unavailable; then the radio off, on, unavailable off
/// and on, and in the checkmark style.
fn states() -> Container<()> {
    let boxes = Flex::row()
        .gap(8.0)
        .child(CupertinoCheckbox::new(false).on_toggle(|_: bool| ()))
        .child(CupertinoCheckbox::new(true).on_toggle(|_: bool| ()))
        .child(CupertinoCheckbox::maybe(None).on_change(|_: Option<bool>| ()))
        .child(CupertinoCheckbox::<()>::new(false).enabled(false))
        .child(CupertinoCheckbox::<()>::new(true).enabled(false))
        .child(CupertinoCheckbox::<()>::maybe(None).enabled(false));
    let radios = Flex::row()
        .gap(8.0)
        .child(CupertinoRadio::new(false).on_select(()))
        .child(CupertinoRadio::new(true).on_select(()))
        .child(CupertinoRadio::<()>::new(false).enabled(false))
        .child(CupertinoRadio::<()>::new(true).enabled(false))
        .child(
            CupertinoRadio::new(true)
                .checkmark_style(true)
                .on_select(()),
        );
    Container::new()
        .padding(12.0)
        .child(Flex::column().gap(12.0).child(boxes).child(radios))
}

/// **The Apple-style checkbox and radio, light**: a white box with a grey outline, a blue box
/// with a white tick, a dash, the faded unavailable ones; the radio's white and blue discs,
/// the faded ones, and the blue tick.
#[test]
fn cupertino_toggles_light() {
    let theme = Theme::light().with_platform(TargetPlatform::MacOs);
    check("cupertino_toggles_light", 220, 120, &theme, &states());
}

/// **The same, dark**: the unticked box and the unchosen disc are faint white gradients, the
/// blue deeper and the tick pale blue.
#[test]
fn cupertino_toggles_dark() {
    let theme = Theme::dark().with_platform(TargetPlatform::MacOs);
    check("cupertino_toggles_dark", 220, 120, &theme, &states());
}

/// The adaptive pair, ticked and not, chosen and not.
fn adaptive() -> Container<()> {
    Container::new().padding(8.0).child(
        Flex::row()
            .gap(4.0)
            .child(Checkbox::adaptive(false).on_toggle(|_: bool| ()))
            .child(Checkbox::adaptive(true).on_toggle(|_: bool| ()))
            .child(Checkbox::adaptive_maybe(None).on_change(|_: Option<bool>| ()))
            .child(Radio::adaptive(false).on_select(()))
            .child(Radio::adaptive(true).on_select(())),
    )
}

/// **The adaptive checkbox and radio on iOS** are the Apple-style ones, each in a square a
/// finger can hit.
#[test]
fn adaptive_toggles_on_ios() {
    let theme = Theme::light().with_platform(TargetPlatform::Ios);
    check("adaptive_toggles_ios", 260, 64, &theme, &adaptive());
}

/// **The adaptive checkbox and radio on Android** are the other ones.
#[test]
fn adaptive_toggles_on_android() {
    let theme = Theme::light().with_platform(TargetPlatform::Android);
    check("adaptive_toggles_android", 260, 64, &theme, &adaptive());
}

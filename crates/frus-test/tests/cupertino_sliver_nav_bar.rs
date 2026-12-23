// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Pixel tests for milestone 992: the Apple-style navigation bar whose large title belongs
//! to the list, at rest, half collapsed, collapsed, and stretched by a pull past the top.
//!
//! With no GPU adapter the tests skip themselves, the harness returning `None`.

use frus_test::Stage;
use frus_widgets::{
    Brightness, Color, Container, CupertinoButton, CupertinoSliverNavigationBar, CustomScrollView,
    Insets, MediaQuery, Size, SliverList, Text, Theme,
};

const W: u32 = 320;
const H: u32 = 300;

fn golden(name: &str) -> String {
    format!("{}/tests/goldens/{name}.png", env!("CARGO_MANIFEST_DIR"))
}

/// A list of messages under the bar, in a phone's width with a 20-pixel status bar,
/// scrolled to `offset`; `held`, a finger holds it there (past the top, for a pull).
fn check(name: &str, theme: &Theme, offset: f32, held: bool) {
    let mut media = MediaQuery::new(Size::new(W as f32, H as f32));
    media.padding = Insets::new(20.0, 0.0, 0.0, 0.0);
    let _surface = media.install();
    let dark = theme.brightness() == Brightness::Dark;
    let view: CustomScrollView<()> = CustomScrollView::new()
        .height(H as f32)
        .sliver(
            CupertinoSliverNavigationBar::new("Inbox")
                .back(())
                .previous_page_title("Mailboxes")
                .trailing(
                    CupertinoButton::new("Edit")
                        .padding(Insets::ZERO)
                        .on_press(()),
                )
                .stretch(true),
        )
        .sliver(SliverList::new(30, 44.0, move |i| {
            let shade = match (dark, i % 2 == 0) {
                (false, true) => Color::from_argb_u32(0xFFE8F0FE),
                (false, false) => Color::from_argb_u32(0xFFFFF4E0),
                (true, true) => Color::from_argb_u32(0xFF1E2A44),
                (true, false) => Color::from_argb_u32(0xFF3A2E1C),
            };
            Container::new()
                .height(44.0)
                .color(shade)
                .padding_each(12.0, 16.0, 12.0, 16.0)
                .child(Text::new(format!("Message {i}")))
        }));
    let mut stage = Stage::new(W, H).theme(theme.clone());
    let id = stage.build(&view).scroll_regions()[0].id;
    stage.runtime.scroll.insert(id, (0.0, offset));
    if held {
        stage.runtime.scroll_held = Some(id);
    }
    stage.settle(&view);
    let Some(snapshot) = stage.render(&view) else {
        eprintln!("no GPU adapter available: {name} skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 40, "{name}: the frame is empty");
    snapshot.assert_golden(golden(name));
}

/// **At rest**: "Inbox" large under the bar, flush with the start; the back chevron with
/// "Mailboxes" and "Edit" in the bar, no title in its middle; the list under it all.
#[test]
fn cupertino_sliver_nav_bar_at_rest() {
    check("cupertino_sliver_nav_bar_rest", &Theme::light(), 0.0, false);
}

/// **Half collapsed**: the large title has gone halfway up under the bar with the list,
/// cut where the bar starts; the middle still waits.
#[test]
fn cupertino_sliver_nav_bar_half_collapsed() {
    check(
        "cupertino_sliver_nav_bar_half",
        &Theme::light(),
        26.0,
        false,
    );
}

/// **Collapsed, in the dark**: the bar 44 high under the status bar with "Inbox" in its
/// middle, and the list passing under it, blurred.
#[test]
fn cupertino_sliver_nav_bar_collapsed_dark() {
    check(
        "cupertino_sliver_nav_bar_collapsed_dark",
        &Theme::dark(),
        120.0,
        false,
    );
}

/// **Pulled past the top**: the bar grows with the pull and the large title grows a
/// little from its start; the list starts under it.
#[test]
fn cupertino_sliver_nav_bar_stretched() {
    check(
        "cupertino_sliver_nav_bar_stretched",
        &Theme::light(),
        -60.0,
        true,
    );
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Pixel tests for milestone 995: the Apple-style pull-down menu, open — light and dark, with
//! a leading column, and opening upwards from an anchor low on the screen.
//!
//! With no GPU adapter the tests skip themselves, the harness returning `None`.

use frus_test::Stage;
use frus_widgets::{
    Color, Container, CupertinoMenuAnchor, CupertinoMenuItem, Flex, Icons, Stack, TargetPlatform,
    Text, Theme,
};

const W: u32 = 390;
const H: u32 = 520;

fn golden(name: &str) -> String {
    format!("{}/tests/goldens/{name}.png", env!("CARGO_MANIFEST_DIR"))
}

/// Stripes behind everything, so the blur under the panel shows.
fn page(menu: CupertinoMenuAnchor<()>, low: bool) -> Stack<()> {
    let stripes = (0..13).fold(Flex::<()>::column(), |column, i| {
        column.child(Container::new().height(40.0).color(if i % 2 == 0 {
            Color::from_argb_u32(0xFF34_C759)
        } else {
            Color::from_argb_u32(0xFF00_7AFF)
        }))
    });
    let place = if low {
        Container::new().padding_each(H as f32 - 76.0, 0.0, 0.0, 24.0)
    } else {
        Container::new().padding_each(24.0, 0.0, 0.0, 24.0)
    };
    Stack::new()
        .layer(
            Container::new()
                .width(W as f32)
                .height(H as f32)
                .child(stripes),
        )
        .layer(place.child(menu))
}

fn anchor() -> Container<()> {
    Container::new()
        .width(44.0)
        .height(44.0)
        .radius(22.0)
        .color(Color::WHITE)
}

fn menu() -> CupertinoMenuAnchor<()> {
    CupertinoMenuAnchor::new(anchor(), true, ())
        .item(
            CupertinoMenuItem::text("Copy")
                .trailing_icon(Icons::CONTENT_COPY)
                .on_pressed(()),
        )
        .item(
            CupertinoMenuItem::text("Share")
                .subtitle(Text::new("With people nearby"))
                .on_pressed(()),
        )
        .item(CupertinoMenuItem::text("Unavailable"))
        .divider()
        .item(
            CupertinoMenuItem::text("Delete")
                .destructive()
                .trailing_icon(Icons::AUTO_DELETE)
                .on_pressed(()),
        )
}

fn render(name: &str, theme: Theme, view: &Stack<()>) {
    let stage = Stage::new(W, H).theme(theme.with_platform(TargetPlatform::Ios));
    let Some(snapshot) = stage.render(view) else {
        eprintln!("no GPU adapter available: {name} skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 1000, "{name}: the frame is empty");
    snapshot.assert_golden(golden(name));
}

/// **Open under an anchor high on the left**: lined up with its start, eight points below
/// it, the rows over a blur of the stripes — a hairline between two rows, the band before the
/// destructive one, the disabled row grey.
#[test]
fn cupertino_menu_light() {
    render("cupertino_menu_light", Theme::light(), &page(menu(), false));
}

/// **The same in the dark.**
#[test]
fn cupertino_menu_dark() {
    render("cupertino_menu_dark", Theme::dark(), &page(menu(), false));
}

/// **A leading column**: one row with a tick gives every row the room for one.
#[test]
fn cupertino_menu_leading_column() {
    let menu = CupertinoMenuAnchor::new(anchor(), true, ())
        .item(
            CupertinoMenuItem::text("Sort by name")
                .leading_icon(Icons::CHECK)
                .on_pressed(()),
        )
        .item(CupertinoMenuItem::text("Sort by date").on_pressed(()))
        .item(CupertinoMenuItem::text("Sort by size").on_pressed(()));
    render("cupertino_menu_leading", Theme::light(), &page(menu, false));
}

/// **Low on the screen it opens upwards**, its bottom eight points over the anchor.
#[test]
fn cupertino_menu_opens_upwards() {
    render(
        "cupertino_menu_upwards",
        Theme::light(),
        &page(menu(), true),
    );
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Pixel tests for milestone 996: the Apple-style expansion tile, shut and open, in light and
//! dark, inside an inset grouped list as the platform's settings show it.
//!
//! With no GPU adapter the tests skip themselves, the harness returning `None`.

use frus_test::Stage;
use frus_widgets::{
    Container, CupertinoColors, CupertinoExpansionTile, CupertinoListSection, CupertinoListTile,
    Flex, TargetPlatform, Text, Theme,
};

const W: u32 = 390;
const H: u32 = 360;

fn golden(name: &str) -> String {
    format!("{}/tests/goldens/{name}.png", env!("CARGO_MANIFEST_DIR"))
}

/// Two tiles in an inset grouped list: "Network" open or shut over two rows, "Bluetooth"
/// always shut.
fn page(open: bool, theme: &Theme) -> Container<()> {
    let rows = Flex::<()>::column()
        .child(CupertinoListTile::new(Text::new("Home")).additional_info(Text::new("Connected")))
        .child(CupertinoListTile::new(Text::new("Office")));
    let section = CupertinoListSection::inset_grouped()
        .header(Text::new("CONNECTIONS"))
        .child(CupertinoExpansionTile::new(Text::new("Network"), open, ()).child(rows))
        .child(
            CupertinoExpansionTile::new(Text::new("Bluetooth"), false, ())
                .child(Text::new("No devices")),
        );
    Container::new()
        .width(W as f32)
        .height(H as f32)
        .color(CupertinoColors::SYSTEM_GROUPED_BACKGROUND.resolve(theme))
        .child(section)
}

fn render(name: &str, theme: Theme, open: bool) {
    let theme = theme.with_platform(TargetPlatform::Ios);
    let view = page(open, &theme);
    let stage = Stage::new(W, H).theme(theme);
    let Some(snapshot) = stage.render(&view) else {
        eprintln!("no GPU adapter available: {name} skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 1000, "{name}: the frame is empty");
    snapshot.assert_golden(golden(name));
}

/// **Shut**: two rows, each with a blue chevron pointing along it.
#[test]
fn cupertino_expansion_tile_shut() {
    render("cupertino_expansion_tile_shut", Theme::light(), false);
}

/// **Open**: the first chevron turned down, and its two rows under it.
#[test]
fn cupertino_expansion_tile_open() {
    render("cupertino_expansion_tile_open", Theme::light(), true);
}

/// **Open, in the dark.**
#[test]
fn cupertino_expansion_tile_dark() {
    render("cupertino_expansion_tile_dark", Theme::dark(), true);
}

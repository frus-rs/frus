// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Pixel tests for milestone 997: a contact list in sections, each a group with a pinned
//! letter over one rounded card of names, scrolled so that one letter is being pushed off by
//! the end of its section; and two columns side by side.
//!
//! With no GPU adapter the tests skip themselves, the harness returning `None`.

use frus_test::Stage;
use frus_widgets::{
    BorderRadius, BoxDecoration, Color, Container, CustomScrollView, DecoratedSliver,
    SliverConstrainedCrossAxis, SliverCrossAxisGroup, SliverList, SliverMainAxisGroup,
    SliverPadding, SliverPersistentHeader, Text, Theme,
};

const W: u32 = 320;
const H: u32 = 360;

const SECTIONS: [(&str, &[&str]); 4] = [
    ("A", &["Ada", "Alan", "Alice", "Amara"]),
    ("B", &["Bea", "Bilal", "Bjorn"]),
    ("C", &["Camille", "Chen", "Chidi", "Clara", "Cosmin"]),
    ("D", &["Dana", "Dario", "Deniz", "Dmitri"]),
];

fn golden(name: &str) -> String {
    format!("{}/tests/goldens/{name}.png", env!("CARGO_MANIFEST_DIR"))
}

fn card() -> BoxDecoration {
    BoxDecoration::filled(Color::WHITE).radius(BorderRadius::uniform(14.0))
}

fn name_row(name: &str) -> Container<()> {
    Container::new()
        .padding_each(14.0, 16.0, 14.0, 16.0)
        .child(Text::new(name))
}

fn render(name: &str, view: &CustomScrollView<()>, offset: f32) {
    let mut stage = Stage::new(W, H).theme(Theme::light());
    let id = stage.build(view).scroll_regions()[0].id;
    stage.runtime.scroll.insert(id, (0.0, offset));
    let Some(snapshot) = stage.render(view) else {
        eprintln!("no GPU adapter available: {name} skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 1000, "{name}: the frame is empty");
    snapshot.assert_golden(golden(name));
}

/// **Sections**: "A" has gone, "B" is half pushed off by the end of its card, "C" is under
/// it with its card; the top corners of each card scroll with its first name.
#[test]
fn sliver_groups_sections() {
    let mut view = CustomScrollView::new().height(H as f32).width(W as f32);
    for (letter, names) in SECTIONS {
        let header = SliverPersistentHeader::new(32.0, 32.0, move |_| {
            Container::new()
                .color(Color::from_argb_u32(0xFFDCE3F0))
                .padding_each(6.0, 20.0, 6.0, 20.0)
                .child(Text::new(letter))
        })
        .pinned(true);
        let rows = SliverList::new(names.len(), 48.0, move |i| name_row(names[i]));
        view = view.sliver(
            SliverMainAxisGroup::new().sliver(header).sliver(
                SliverPadding::new(DecoratedSliver::new(card(), rows))
                    .padding_each(0.0, 12.0, 12.0, 12.0),
            ),
        );
    }
    // A is 32 + 4 × 48 + 12 = 236 long, B 32 + 3 × 48 + 12 = 188: 236 + 188 - 16 leaves 16
    // of B, half its letter.
    render("sliver_groups_sections", &view, 236.0 + 188.0 - 16.0);
}

/// **Side by side**: a 100-point column of letters, and the names in a card beside it, the
/// width the letters leave.
#[test]
fn sliver_groups_columns() {
    let letters = SliverConstrainedCrossAxis::new(
        100.0,
        SliverList::new(SECTIONS.len(), 48.0, |i| {
            Container::new()
                .color(Color::from_argb_u32(0xFFDCE3F0))
                .child(name_row(SECTIONS[i].0))
        }),
    );
    let names = DecoratedSliver::new(
        card(),
        SliverList::new(SECTIONS[2].1.len(), 48.0, |i| name_row(SECTIONS[2].1[i])),
    );
    let view = CustomScrollView::new()
        .height(H as f32)
        .width(W as f32)
        .sliver(
            SliverPadding::new(SliverCrossAxisGroup::new().sliver(letters).sliver(names))
                .padding(12.0),
        );
    render("sliver_groups_columns", &view, 0.0);
}

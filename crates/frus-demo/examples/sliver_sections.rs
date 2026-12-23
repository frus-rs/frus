// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Sectioned lists (milestone 997): two columns side by side, then a contact list in
//! sections, each with a letter that stays at the top while its own names pass and leaves
//! with them, over one rounded card per section.
//!
//! `cargo run -p frus-demo --example sliver_sections` on the desktop.

#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
fn main() -> frus_shell::anyhow::Result<()> {
    use frus_shell::FrusApp;
    use frus_widgets::{
        BorderRadius, BoxDecoration, Container, CustomScrollView, DecoratedSliver, ListTile,
        SliverConstrainedCrossAxis, SliverCrossAxisGroup, SliverList, SliverMainAxisGroup,
        SliverPadding, SliverPersistentHeader, SliverToBoxAdapter, Text, Widget,
    };

    const NAMES: [(&str, &[&str]); 6] = [
        ("A", &["Ada", "Alan", "Alice", "Amara", "Anders", "Aya"]),
        ("B", &["Bea", "Bilal", "Bjorn", "Bongani"]),
        ("C", &["Camille", "Chen", "Chidi", "Clara", "Cosmin"]),
        ("D", &["Dana", "Dario", "Deniz", "Dmitri", "Dorcas", "Duc"]),
        ("E", &["Efua", "Eitan", "Elena", "Emeka"]),
        ("F", &["Fatou", "Felix", "Fern", "Fiona", "Folake", "Freya"]),
    ];

    let app = FrusApp::from_fn(move |cx| {
        let theme = cx.theme();
        let scheme = theme.scheme;
        let card =
            BoxDecoration::filled(scheme.surface_container).radius(BorderRadius::uniform(16.0));

        // Two columns: a narrow index of the letters, and the most recent names beside it.
        let columns = SliverCrossAxisGroup::new()
            .sliver(SliverConstrainedCrossAxis::new(
                96.0,
                SliverList::new(NAMES.len(), 48.0, move |i| {
                    ListTile::new().title(NAMES[i].0.to_string())
                }),
            ))
            .sliver(DecoratedSliver::new(
                card.clone(),
                SliverList::new(4, 48.0, move |i| {
                    ListTile::new().title(format!("Recent: {}", NAMES[i].1[0]))
                }),
            ));

        let mut page = CustomScrollView::new()
            .sliver(SliverToBoxAdapter::new(
                Container::new().padding(16.0).child(Text::new("Contacts")),
            ))
            .sliver(SliverPadding::new(columns).padding_each(0.0, 12.0, 12.0, 12.0));
        for (letter, names) in NAMES {
            let header = SliverPersistentHeader::new(36.0, 36.0, move |_| {
                Container::new()
                    .color(scheme.surface)
                    .padding_each(8.0, 24.0, 8.0, 24.0)
                    .child(Text::new(letter))
            })
            .pinned(true);
            let rows = SliverList::new(names.len(), 56.0, move |i| {
                ListTile::new().title(names[i].to_string())
            });
            page = page.sliver(
                SliverMainAxisGroup::new().sliver(header).sliver(
                    SliverPadding::new(DecoratedSliver::new(card.clone(), rows))
                        .padding_each(0.0, 12.0, 12.0, 12.0),
                ),
            );
        }
        Box::new(Container::new().color(theme.background).child(page)) as Box<dyn Widget>
    })
    .title("frus sliver sections");
    frus_shell::run(app)
}

#[cfg(any(target_os = "android", target_arch = "wasm32"))]
fn main() {}

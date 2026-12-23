// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Slivers that hold slivers (milestone 997): [`SliverMainAxisGroup`] runs several along the
//! scroll as one section, [`SliverCrossAxisGroup`] lays several side by side, and
//! [`DecoratedSliver`] paints one background behind a whole sliver.
//!
//! ```
//! use frus_core::{BorderRadius, BoxDecoration, Color};
//! use frus_widgets::{
//!     CustomScrollView, DecoratedSliver, SliverList, SliverMainAxisGroup,
//!     SliverPersistentHeader, Text,
//! };
//!
//! let section = |name: &'static str| {
//!     SliverMainAxisGroup::new()
//!         .sliver(SliverPersistentHeader::new(40.0, 40.0, move |_| Text::new(name)).pinned(true))
//!         .sliver(DecoratedSliver::new(
//!             BoxDecoration::filled(Color::WHITE).radius(BorderRadius::uniform(12.0)),
//!             SliverList::new(20, 48.0, |i| Text::new(format!("Row {i}"))),
//!         ))
//! };
//! let _page: CustomScrollView = CustomScrollView::new()
//!     .sliver(section("Fruit"))
//!     .sliver(section("Vegetables"));
//! ```

use frus_core::BoxDecoration;

use crate::sliver::{Sliver, SliverKind};
use crate::transitions::DecorationPosition;

/// **Several slivers as one section** along the scroll: a header and its list, say, that
/// scroll as a unit.
///
/// What it changes is how far its pieces may paint. A pinned header in a group stays at the
/// top only while its own group passes under it, and is pushed off by the group's end: the
/// sticky section header of a contacts list, each letter leaving with its names. The pieces
/// are laid out one after the other as they would be in the view itself.
///
/// ```
/// # use frus_widgets::{SliverList, SliverMainAxisGroup, SliverToBoxAdapter, Text};
/// let _section: SliverMainAxisGroup = SliverMainAxisGroup::new()
///     .sliver(SliverToBoxAdapter::new(Text::new("A")))
///     .sliver(SliverList::new(10, 48.0, |i| Text::new(format!("Name {i}"))));
/// ```
pub struct SliverMainAxisGroup<Msg = crate::callback::Callback> {
    slivers: Vec<Sliver<Msg>>,
}

impl<Msg> SliverMainAxisGroup<Msg> {
    /// An empty group.
    pub fn new() -> Self {
        Self {
            slivers: Vec::new(),
        }
    }

    /// Adds a piece after the others.
    #[must_use]
    pub fn sliver(mut self, sliver: impl Into<Sliver<Msg>>) -> Self {
        self.slivers.push(sliver.into());
        self
    }

    /// Adds several pieces after the others.
    #[must_use]
    pub fn slivers(mut self, slivers: impl IntoIterator<Item = Sliver<Msg>>) -> Self {
        self.slivers.extend(slivers);
        self
    }
}

impl<Msg> Default for SliverMainAxisGroup<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg> From<SliverMainAxisGroup<Msg>> for Sliver<Msg> {
    fn from(group: SliverMainAxisGroup<Msg>) -> Self {
        Sliver {
            kind: SliverKind::MainGroup(group.slivers),
        }
    }
}

/// **Several slivers side by side**, sharing the width across the scroll (the height, in a
/// view that scrolls sideways): two lists in columns, a narrow index beside a wide list.
///
/// A piece wrapped in [`SliverConstrainedCrossAxis`] takes its own width first, up to its
/// limit. The rest is shared among the others in proportion to their flex: 1 each, or what
/// [`SliverCrossAxisExpanded`] gives. The group scrolls as far as its longest piece. A
/// shorter piece that would paint past the group's end is pulled back inside it. Down the
/// screen the pieces follow the reading direction.
///
/// ```
/// # use frus_widgets::{SliverConstrainedCrossAxis, SliverCrossAxisGroup, SliverList, Text};
/// let _columns: SliverCrossAxisGroup = SliverCrossAxisGroup::new()
///     .sliver(SliverConstrainedCrossAxis::new(
///         120.0,
///         SliverList::new(26, 40.0, |i| Text::new(format!("{}", (b'A' + i as u8) as char))),
///     ))
///     .sliver(SliverList::new(200, 56.0, |i| Text::new(format!("Entry {i}"))));
/// ```
pub struct SliverCrossAxisGroup<Msg = crate::callback::Callback> {
    slivers: Vec<Sliver<Msg>>,
}

impl<Msg> SliverCrossAxisGroup<Msg> {
    /// An empty group.
    pub fn new() -> Self {
        Self {
            slivers: Vec::new(),
        }
    }

    /// Adds a piece after the others across the scroll.
    #[must_use]
    pub fn sliver(mut self, sliver: impl Into<Sliver<Msg>>) -> Self {
        self.slivers.push(sliver.into());
        self
    }

    /// Adds several pieces after the others.
    #[must_use]
    pub fn slivers(mut self, slivers: impl IntoIterator<Item = Sliver<Msg>>) -> Self {
        self.slivers.extend(slivers);
        self
    }
}

impl<Msg> Default for SliverCrossAxisGroup<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg> From<SliverCrossAxisGroup<Msg>> for Sliver<Msg> {
    fn from(group: SliverCrossAxisGroup<Msg>) -> Self {
        Sliver {
            kind: SliverKind::CrossGroup(group.slivers),
        }
    }
}

/// **A piece's share of a [`SliverCrossAxisGroup`]**: `flex` parts of the width the
/// constrained pieces leave, where an unwrapped piece takes 1. Outside a group it changes
/// nothing.
pub struct SliverCrossAxisExpanded<Msg = crate::callback::Callback> {
    flex: u32,
    sliver: Sliver<Msg>,
}

impl<Msg> SliverCrossAxisExpanded<Msg> {
    /// `sliver`, taking `flex` shares. A flex of 0 is taken as 1.
    pub fn new(flex: u32, sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            flex: flex.max(1),
            sliver: sliver.into(),
        }
    }
}

impl<Msg> From<SliverCrossAxisExpanded<Msg>> for Sliver<Msg> {
    fn from(expanded: SliverCrossAxisExpanded<Msg>) -> Self {
        Sliver {
            kind: SliverKind::CrossExpanded(expanded.flex, Box::new(expanded.sliver)),
        }
    }
}

/// **A piece no wider than `max_extent`** across the scroll: a column of a
/// [`SliverCrossAxisGroup`] that keeps its own width, or a list held to a readable measure
/// in a wide window. It sits at the start of the reading direction.
pub struct SliverConstrainedCrossAxis<Msg = crate::callback::Callback> {
    max_extent: f32,
    sliver: Sliver<Msg>,
}

impl<Msg> SliverConstrainedCrossAxis<Msg> {
    /// `sliver`, at most `max_extent` across.
    pub fn new(max_extent: f32, sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            max_extent: max_extent.max(0.0),
            sliver: sliver.into(),
        }
    }
}

impl<Msg> From<SliverConstrainedCrossAxis<Msg>> for Sliver<Msg> {
    fn from(constrained: SliverConstrainedCrossAxis<Msg>) -> Self {
        Sliver {
            kind: SliverKind::ConstrainedCross(
                constrained.max_extent,
                Box::new(constrained.sliver),
            ),
        }
    }
}

/// **One decoration behind (or over) a whole sliver**: the card of a grouped list, painted
/// once round all its rows rather than on each.
///
/// The decoration covers the sliver's whole scroll extent, from where it starts to where it
/// ends, across its whole width. Only the part in the viewport shows. Over a pinned header
/// it stays under the header while the rest scrolls away. It is painted only while the
/// sliver shows.
pub struct DecoratedSliver<Msg = crate::callback::Callback> {
    decoration: BoxDecoration,
    position: DecorationPosition,
    sliver: Sliver<Msg>,
}

impl<Msg> DecoratedSliver<Msg> {
    /// Paints `decoration` behind `sliver`.
    pub fn new(decoration: BoxDecoration, sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            decoration,
            position: DecorationPosition::Background,
            sliver: sliver.into(),
        }
    }

    /// Behind the sliver (the default) or in front of it.
    #[must_use]
    pub fn position(mut self, position: DecorationPosition) -> Self {
        self.position = position;
        self
    }
}

impl<Msg> From<DecoratedSliver<Msg>> for Sliver<Msg> {
    fn from(decorated: DecoratedSliver<Msg>) -> Self {
        Sliver {
            kind: SliverKind::Decorated(
                Box::new(decorated.decoration),
                decorated.position,
                Box::new(decorated.sliver),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interaction::WidgetId;
    use crate::{
        build_ui, Container, CustomScrollView, Runtime, SliverList, SliverPersistentHeader,
        SliverToBoxAdapter, Theme, Ui,
    };
    use frus_core::{Color, Point, Primitive, Rect, Size};

    const RED: Color = Color::rgb(1.0, 0.0, 0.0);
    const BLUE: Color = Color::rgb(0.0, 0.0, 1.0);
    const GREEN: Color = Color::rgb(0.0, 1.0, 0.0);
    const GREY: Color = Color::rgb(0.5, 0.5, 0.5);

    fn view() -> CustomScrollView<u32> {
        CustomScrollView::new().width(400.0).height(400.0)
    }

    fn frame(view: &CustomScrollView<u32>, offset: f32, theme: &Theme) -> Ui<u32> {
        let mut runtime = Runtime::default();
        runtime.scroll.insert(WidgetId::ROOT, (0.0, offset));
        build_ui(view, Size::new(400.0, 400.0), &runtime, theme)
    }

    /// Every rectangle of `color`, in paint order, with its place in that order.
    fn painted(ui: &Ui<u32>, color: Color) -> Vec<(usize, Rect)> {
        fn walk(list: &[Primitive], color: Color, out: &mut Vec<(usize, Rect)>, n: &mut usize) {
            for p in list {
                *n += 1;
                match p {
                    Primitive::Rect { rect, color: c, .. } if *c == color => out.push((*n, *rect)),
                    Primitive::Layer { primitives, .. } => walk(primitives, color, out, n),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(ui.scene().primitives(), color, &mut out, &mut 0);
        out
    }

    /// The rectangles of `color` that reach into the viewport.
    fn shown(ui: &Ui<u32>, color: Color) -> Vec<Rect> {
        painted(ui, color)
            .into_iter()
            .map(|(_, r)| r)
            .filter(|r| r.y + r.height > 0.0 && r.y < 400.0)
            .collect()
    }

    fn rows(count: usize, color: Color, msg: u32) -> SliverList<u32> {
        SliverList::new(count, 50.0, move |_| {
            Container::<u32>::new().color(color).on_click(msg)
        })
    }

    /// A section: a pinned 40-point header of `color` and ten rows.
    fn section(color: Color) -> SliverMainAxisGroup<u32> {
        SliverMainAxisGroup::new()
            .sliver(
                SliverPersistentHeader::new(40.0, 40.0, move |_| {
                    Container::<u32>::new().color(color)
                })
                .pinned(true),
            )
            .sliver(rows(10, BLUE, 2))
    }

    /// **A pinned header leaves with its group**: it stays at the top while its own rows
    /// pass under it, is pushed off by the group's end, and the next section's header takes
    /// its place.
    #[test]
    fn a_pinned_header_leaves_with_its_group() {
        let v = view().sliver(section(RED)).sliver(section(GREEN));
        let theme = Theme::default();

        let ui = frame(&v, 0.0, &theme);
        assert_eq!(shown(&ui, RED), vec![Rect::new(0.0, 0.0, 400.0, 40.0)]);
        assert_eq!(shown(&ui, BLUE)[0].y, 40.0, "the rows start under it");
        assert_eq!(ui.scroll_regions()[0].max_y, 2.0 * 540.0 - 400.0);

        // In the middle of its rows, it stays.
        let ui = frame(&v, 200.0, &theme);
        assert_eq!(shown(&ui, RED), vec![Rect::new(0.0, 0.0, 400.0, 40.0)]);

        // Twenty points of its group left: pushed half off by them, the next header under.
        let ui = frame(&v, 520.0, &theme);
        assert_eq!(shown(&ui, RED), vec![Rect::new(0.0, -20.0, 400.0, 40.0)]);
        assert_eq!(shown(&ui, GREEN), vec![Rect::new(0.0, 20.0, 400.0, 40.0)]);

        // Its group gone, it is gone; the next one is pinned in its place.
        let ui = frame(&v, 600.0, &theme);
        assert!(shown(&ui, RED).is_empty());
        assert_eq!(shown(&ui, GREEN), vec![Rect::new(0.0, 0.0, 400.0, 40.0)]);
        let hit = ui.hit(Point::new(200.0, 60.0)).expect("a row");
        assert_eq!(ui.msg_for(hit), Some(2));
    }

    /// **Side by side**: a constrained piece takes its width first, the rest is shared by
    /// flex, and the group scrolls as far as its longest piece.
    #[test]
    fn a_cross_axis_group_shares_the_width() {
        let v = view().sliver(
            SliverCrossAxisGroup::new()
                .sliver(SliverConstrainedCrossAxis::new(100.0, rows(5, RED, 1)))
                .sliver(rows(20, BLUE, 2))
                .sliver(SliverCrossAxisExpanded::new(2, rows(10, GREEN, 3))),
        );
        let ui = frame(&v, 0.0, &Theme::default());
        assert_eq!(shown(&ui, RED)[0], Rect::new(0.0, 0.0, 100.0, 50.0));
        assert_eq!(shown(&ui, BLUE)[0], Rect::new(100.0, 0.0, 100.0, 50.0));
        assert_eq!(shown(&ui, GREEN)[0], Rect::new(200.0, 0.0, 200.0, 50.0));
        assert_eq!(ui.scroll_regions()[0].max_y, 1000.0 - 400.0, "the longest");
        let hit = ui
            .hit(Point::new(150.0, 25.0))
            .expect("a row of the middle column");
        assert_eq!(ui.msg_for(hit), Some(2));

        // Right to left, the first piece is on the right.
        let theme = Theme {
            direction: frus_core::TextDirection::Rtl,
            ..Theme::default()
        };
        let ui = frame(&v, 0.0, &theme);
        assert_eq!(shown(&ui, RED)[0].x, 300.0);
        assert_eq!(shown(&ui, GREEN)[0].x, 0.0);
    }

    /// A shorter piece's pinned header stays in its column while the group passes, and is
    /// pulled back inside the group at its end.
    #[test]
    fn a_short_piece_is_kept_inside_its_cross_group() {
        let v = view()
            .sliver(
                SliverCrossAxisGroup::new()
                    .sliver(
                        SliverPersistentHeader::new(40.0, 40.0, |_| {
                            Container::<u32>::new().color(RED)
                        })
                        .pinned(true),
                    )
                    .sliver(rows(10, BLUE, 2)),
            )
            .sliver(SliverToBoxAdapter::new(
                Container::<u32>::new().height(1000.0).color(GREY),
            ));
        let theme = Theme::default();
        let ui = frame(&v, 300.0, &theme);
        assert_eq!(shown(&ui, RED), vec![Rect::new(0.0, 0.0, 200.0, 40.0)]);
        let ui = frame(&v, 480.0, &theme);
        assert_eq!(shown(&ui, RED), vec![Rect::new(0.0, -20.0, 200.0, 40.0)]);
    }

    /// **One decoration under a whole list**, from its start to its end, behind the rows;
    /// in front of them when asked; and not painted once the list has gone.
    #[test]
    fn a_decorated_sliver_paints_its_whole_extent() {
        let card = BoxDecoration::filled(GREEN);
        let page = |position| {
            view()
                .sliver(SliverToBoxAdapter::new(
                    Container::<u32>::new().height(100.0).color(RED),
                ))
                .sliver(DecoratedSliver::new(card.clone(), rows(10, BLUE, 2)).position(position))
                .sliver(SliverToBoxAdapter::new(
                    Container::<u32>::new().height(1000.0).color(GREY),
                ))
        };
        let theme = Theme::default();
        let v = page(DecorationPosition::Background);
        let ui = frame(&v, 0.0, &theme);
        let green = painted(&ui, GREEN);
        assert_eq!(green.len(), 1);
        assert_eq!(green[0].1, Rect::new(0.0, 100.0, 400.0, 500.0));
        let first_row = painted(&ui, BLUE)[0].0;
        assert!(green[0].0 < first_row, "behind the rows");
        let hit = ui.hit(Point::new(200.0, 125.0)).expect("a row");
        assert_eq!(ui.msg_for(hit), Some(2), "the decoration takes no taps");

        let ui = frame(&v, 300.0, &theme);
        assert_eq!(
            painted(&ui, GREEN)[0].1,
            Rect::new(0.0, -200.0, 400.0, 500.0)
        );

        let ui = frame(&v, 700.0, &theme);
        assert!(painted(&ui, GREEN).is_empty(), "gone with the list");

        let v = page(DecorationPosition::Foreground);
        let ui = frame(&v, 0.0, &theme);
        let last_row = painted(&ui, BLUE).last().expect("rows").0;
        assert!(painted(&ui, GREEN)[0].0 > last_row, "in front of the rows");
    }

    /// A constrained piece wider than what is left gets what is left; flex shares the rest.
    #[test]
    fn the_shares_follow_the_reference() {
        let pieces: Vec<Sliver<u32>> = vec![
            SliverConstrainedCrossAxis::new(300.0, rows(1, RED, 1)).into(),
            SliverConstrainedCrossAxis::new(300.0, rows(1, RED, 1)).into(),
            rows(1, BLUE, 2).into(),
        ];
        assert_eq!(
            crate::ui::slivers::cross_shares(&pieces, 500.0),
            vec![300.0, 200.0, 0.0]
        );
        let pieces: Vec<Sliver<u32>> = vec![
            rows(1, BLUE, 2).into(),
            SliverCrossAxisExpanded::new(3, rows(1, BLUE, 2)).into(),
        ];
        assert_eq!(
            crate::ui::slivers::cross_shares(&pieces, 400.0),
            vec![100.0, 300.0]
        );
    }
}

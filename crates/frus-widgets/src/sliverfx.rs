// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What a box can be told and a sliver could not (milestone 998): faded
//! ([`SliverOpacity`], [`SliverAnimatedOpacity`], [`SliverFadeTransition`]), hidden
//! ([`SliverVisibility`], [`SliverOffstage`]), made inert ([`SliverIgnorePointer`]) or inset
//! by the safe area ([`SliverSafeArea`]); and two lists whose items take their extent from
//! somewhere else, [`SliverFillViewport`] from the viewport and
//! [`SliverPrototypeExtentList`] from a prototype.
//!
//! ```
//! use frus_widgets::{
//!     CustomScrollView, SliverAnimatedOpacity, SliverIgnorePointer, SliverList, Text,
//! };
//! use frus_core::Curve;
//!
//! let saving = true;
//! let _page: CustomScrollView = CustomScrollView::new().sliver(SliverIgnorePointer::new(
//!     SliverAnimatedOpacity::new(
//!         if saving { 0.4 } else { 1.0 },
//!         0.2,
//!         Curve::ease_in_out(),
//!         SliverList::new(50, 48.0, |i| Text::new(format!("Row {i}"))),
//!     ),
//! )
//! .ignoring(saving));
//! ```

use frus_core::{Curve, Insets};

use crate::media::Edges;
use crate::sliver::{Sliver, SliverKind, SliverList};
use crate::widget::Widget;

/// How a faded piece gets its opacity.
#[derive(Clone)]
pub(crate) enum Fade {
    /// This value, at once.
    Fixed(f32),
    /// Toward this value, over `duration` seconds along `curve`, on every change.
    Animated {
        to: f32,
        duration: f32,
        curve: Curve,
    },
}

/// What a [`SliverVisibility`] keeps of its piece.
pub(crate) struct Shown<Msg> {
    pub(crate) visible: bool,
    pub(crate) maintain_size: bool,
    pub(crate) maintain_interactivity: bool,
    pub(crate) maintain_semantics: bool,
    pub(crate) replacement: Option<Sliver<Msg>>,
}

/// **Fades a whole sliver** by a fixed opacity, `0.0` invisible, `1.0` solid.
///
/// The piece is composited as one group, so its parts do not show through each other where
/// they overlap: a card's background under its text fades with it. A transparent piece is
/// not painted, but still takes input, and is not read out unless
/// [`always_include_semantics`](Self::always_include_semantics) says so.
///
/// ```
/// # use frus_widgets::{SliverList, SliverOpacity, Text};
/// let _dim: SliverOpacity = SliverOpacity::new(0.5, SliverList::new(5, 48.0, |i| Text::new(format!("{i}"))));
/// ```
pub struct SliverOpacity<Msg = crate::callback::Callback> {
    opacity: f32,
    semantics: bool,
    sliver: Sliver<Msg>,
}

impl<Msg> SliverOpacity<Msg> {
    /// `sliver` at `opacity`, clamped to `0..=1`.
    pub fn new(opacity: f32, sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            opacity: opacity.clamp(0.0, 1.0),
            semantics: false,
            sliver: sliver.into(),
        }
    }

    /// Keeps a transparent piece in the accessibility tree.
    #[must_use]
    pub fn always_include_semantics(mut self, include: bool) -> Self {
        self.semantics = include;
        self
    }
}

impl<Msg> From<SliverOpacity<Msg>> for Sliver<Msg> {
    fn from(s: SliverOpacity<Msg>) -> Self {
        Sliver {
            kind: SliverKind::Fade(Fade::Fixed(s.opacity), s.semantics, Box::new(s.sliver)),
        }
    }
}

/// **Fades a whole sliver toward an opacity** on every change, over `duration` seconds along
/// `curve`: a section that dims while it cannot be used, and comes back when it can. It
/// starts at its first opacity, with no animation.
///
/// ```
/// # use frus_core::Curve;
/// # use frus_widgets::{SliverAnimatedOpacity, SliverToBoxAdapter, Text};
/// let _s: SliverAnimatedOpacity =
///     SliverAnimatedOpacity::new(0.0, 0.3, Curve::ease_in_out(), SliverToBoxAdapter::new(Text::new("Gone")));
/// ```
pub struct SliverAnimatedOpacity<Msg = crate::callback::Callback> {
    opacity: f32,
    duration: f32,
    curve: Curve,
    semantics: bool,
    sliver: Sliver<Msg>,
}

impl<Msg> SliverAnimatedOpacity<Msg> {
    /// `sliver`, fading to `opacity` (clamped to `0..=1`).
    pub fn new(opacity: f32, duration: f32, curve: Curve, sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            opacity: opacity.clamp(0.0, 1.0),
            duration: duration.max(0.0),
            curve,
            semantics: false,
            sliver: sliver.into(),
        }
    }

    /// Keeps a transparent piece in the accessibility tree.
    #[must_use]
    pub fn always_include_semantics(mut self, include: bool) -> Self {
        self.semantics = include;
        self
    }
}

impl<Msg> From<SliverAnimatedOpacity<Msg>> for Sliver<Msg> {
    fn from(s: SliverAnimatedOpacity<Msg>) -> Self {
        Sliver {
            kind: SliverKind::Fade(
                Fade::Animated {
                    to: s.opacity,
                    duration: s.duration,
                    curve: s.curve,
                },
                s.semantics,
                Box::new(s.sliver),
            ),
        }
    }
}

/// **Fades a whole sliver by a value the caller owns**, `0.0` invisible, `1.0` solid: the
/// explicit half of the pair, driven by an animation the application runs itself.
///
/// ```
/// # use frus_widgets::{SliverFadeTransition, SliverToBoxAdapter, Text};
/// let entering = 0.4_f32;
/// let _s: SliverFadeTransition = SliverFadeTransition::new(entering, SliverToBoxAdapter::new(Text::new("New")));
/// ```
pub struct SliverFadeTransition<Msg = crate::callback::Callback> {
    inner: SliverOpacity<Msg>,
}

impl<Msg> SliverFadeTransition<Msg> {
    /// `sliver` at `opacity`, clamped to `0..=1`.
    pub fn new(opacity: f32, sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            inner: SliverOpacity::new(opacity, sliver),
        }
    }

    /// Keeps a transparent piece in the accessibility tree.
    #[must_use]
    pub fn always_include_semantics(mut self, include: bool) -> Self {
        self.inner = self.inner.always_include_semantics(include);
        self
    }
}

impl<Msg> From<SliverFadeTransition<Msg>> for Sliver<Msg> {
    fn from(s: SliverFadeTransition<Msg>) -> Self {
        s.inner.into()
    }
}

/// **Takes a whole sliver out of the input path**: taps, drags and focus pass through it to
/// whatever is behind. It is still drawn and still read out.
///
/// ```
/// # use frus_widgets::{SliverIgnorePointer, SliverList, Text};
/// let saving = true;
/// let _s: SliverIgnorePointer =
///     SliverIgnorePointer::new(SliverList::new(5, 48.0, |i| Text::new(format!("{i}")))).ignoring(saving);
/// ```
pub struct SliverIgnorePointer<Msg = crate::callback::Callback> {
    ignoring: bool,
    sliver: Sliver<Msg>,
}

impl<Msg> SliverIgnorePointer<Msg> {
    /// `sliver`, ignored by input.
    pub fn new(sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            ignoring: true,
            sliver: sliver.into(),
        }
    }

    /// Turns it on or off from a condition; `false` leaves the piece fully interactive.
    #[must_use]
    pub fn ignoring(mut self, ignoring: bool) -> Self {
        self.ignoring = ignoring;
        self
    }
}

impl<Msg> From<SliverIgnorePointer<Msg>> for Sliver<Msg> {
    fn from(s: SliverIgnorePointer<Msg>) -> Self {
        Sliver {
            kind: SliverKind::IgnorePointer(s.ignoring, Box::new(s.sliver)),
        }
    }
}

/// **Takes a whole sliver out of the view**: it scrolls no distance, draws nothing, takes no
/// input and is not read out, and what follows closes up behind it.
///
/// ```
/// # use frus_widgets::{SliverOffstage, SliverToBoxAdapter, Text};
/// let expanded = false;
/// let _s: SliverOffstage = SliverOffstage::new(SliverToBoxAdapter::new(Text::new("More"))).offstage(!expanded);
/// ```
pub struct SliverOffstage<Msg = crate::callback::Callback> {
    offstage: bool,
    sliver: Sliver<Msg>,
}

impl<Msg> SliverOffstage<Msg> {
    /// `sliver`, out of the view.
    pub fn new(sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            offstage: true,
            sliver: sliver.into(),
        }
    }

    /// Turns it on or off from a condition; `false` lays the piece out as usual.
    #[must_use]
    pub fn offstage(mut self, offstage: bool) -> Self {
        self.offstage = offstage;
        self
    }
}

impl<Msg> From<SliverOffstage<Msg>> for Sliver<Msg> {
    fn from(s: SliverOffstage<Msg>) -> Self {
        Sliver {
            kind: SliverKind::Offstage(s.offstage, Box::new(s.sliver)),
        }
    }
}

/// **Shows or hides a whole sliver**, with a say in how much of it survives being hidden.
///
/// Hidden, it is gone, as [`SliverOffstage`] has it, and its
/// [`replacement`](Self::replacement), if any, stands in its place. With
/// [`maintain_size`](Self::maintain_size) it keeps its extent and is simply not drawn, takes
/// no input and is not read out, unless [`maintain_interactivity`](Self::maintain_interactivity)
/// and [`maintain_semantics`](Self::maintain_semantics) say otherwise.
///
/// ```
/// # use frus_widgets::{SliverList, SliverToBoxAdapter, SliverVisibility, Text};
/// let has_results = false;
/// let _s: SliverVisibility = SliverVisibility::new(SliverList::new(5, 48.0, |i| Text::new(format!("{i}"))))
///     .visible(has_results)
///     .replacement(SliverToBoxAdapter::new(Text::new("Nothing found")));
/// ```
pub struct SliverVisibility<Msg = crate::callback::Callback> {
    shown: Shown<Msg>,
    sliver: Sliver<Msg>,
}

impl<Msg> SliverVisibility<Msg> {
    /// `sliver`, shown. Combine with [`visible`](Self::visible) to make it conditional.
    pub fn new(sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            shown: Shown {
                visible: true,
                maintain_size: false,
                maintain_interactivity: false,
                maintain_semantics: false,
                replacement: None,
            },
            sliver: sliver.into(),
        }
    }

    /// Whether the piece is shown.
    #[must_use]
    pub fn visible(mut self, visible: bool) -> Self {
        self.shown.visible = visible;
        self
    }

    /// Keeps the piece's extent while hidden: laid out as usual, but not drawn.
    #[must_use]
    pub fn maintain_size(mut self) -> Self {
        self.shown.maintain_size = true;
        self
    }

    /// Keeps the hidden piece taking input. Only meaningful with
    /// [`maintain_size`](Self::maintain_size).
    #[must_use]
    pub fn maintain_interactivity(mut self) -> Self {
        self.shown.maintain_interactivity = true;
        self
    }

    /// Keeps the hidden piece in the accessibility tree. Only meaningful with
    /// [`maintain_size`](Self::maintain_size).
    #[must_use]
    pub fn maintain_semantics(mut self) -> Self {
        self.shown.maintain_semantics = true;
        self
    }

    /// What stands in the hidden piece's place when its extent is not maintained; nothing
    /// by default.
    #[must_use]
    pub fn replacement(mut self, replacement: impl Into<Sliver<Msg>>) -> Self {
        self.shown.replacement = Some(replacement.into());
        self
    }
}

impl<Msg> From<SliverVisibility<Msg>> for Sliver<Msg> {
    fn from(s: SliverVisibility<Msg>) -> Self {
        Sliver {
            kind: SliverKind::Visibility(Box::new(s.shown), Box::new(s.sliver)),
        }
    }
}

/// **Insets a whole sliver** away from the parts of the screen the system has taken: the
/// status bar over a list's first rows, the gesture handle under its last. The pieces inside
/// are told those edges are taken care of, as they are inside a box `SafeArea`.
///
/// ```
/// # use frus_core::Insets;
/// # use frus_widgets::{Edges, SliverList, SliverSafeArea, Text};
/// let _s: SliverSafeArea = SliverSafeArea::new(SliverList::new(50, 48.0, |i| Text::new(format!("{i}"))))
///     .edges(Edges::ALL.without_top())
///     .minimum(Insets::uniform(8.0));
/// ```
pub struct SliverSafeArea<Msg = crate::callback::Callback> {
    edges: Edges,
    minimum: Insets,
    sliver: Sliver<Msg>,
}

impl<Msg> SliverSafeArea<Msg> {
    /// `sliver`, inset on every edge.
    pub fn new(sliver: impl Into<Sliver<Msg>>) -> Self {
        Self {
            edges: Edges::ALL,
            minimum: Insets::ZERO,
            sliver: sliver.into(),
        }
    }

    /// The edges to keep clear; the others are left alone.
    #[must_use]
    pub fn edges(mut self, edges: Edges) -> Self {
        self.edges = edges;
        self
    }

    /// The least room on each side, whatever the screen takes: the greater of the two is
    /// kept.
    #[must_use]
    pub fn minimum(mut self, minimum: Insets) -> Self {
        self.minimum = minimum;
        self
    }
}

impl<Msg> From<SliverSafeArea<Msg>> for Sliver<Msg> {
    fn from(s: SliverSafeArea<Msg>) -> Self {
        Sliver {
            kind: SliverKind::SafeArea(s.edges, s.minimum, Box::new(s.sliver)),
        }
    }
}

/// **Items each a share of the viewport**: one page per screen at a fraction of `1.0`, or,
/// below it, a carousel whose neighbours peek in at the sides. The first and last items are
/// centred unless [`pad_ends`](Self::pad_ends) says not to.
///
/// ```
/// # use frus_widgets::{CustomScrollView, SliverFillViewport, Text};
/// let _pages: CustomScrollView = CustomScrollView::new()
///     .sliver(SliverFillViewport::new(3, |i| Text::new(format!("Page {i}"))).viewport_fraction(0.8));
/// ```
pub struct SliverFillViewport<Msg = crate::callback::Callback> {
    fraction: f32,
    pad_ends: bool,
    list: SliverList<Msg>,
}

impl<Msg: 'static> SliverFillViewport<Msg> {
    /// `count` items built by `build(index)` as they come into view.
    pub fn new<W: Widget<Msg> + 'static>(
        count: usize,
        build: impl Fn(usize) -> W + 'static,
    ) -> Self {
        Self {
            fraction: 1.0,
            pad_ends: true,
            list: SliverList::builder(count, build),
        }
    }

    /// The items, given whole.
    pub fn children(children: impl IntoIterator<Item = Box<dyn Widget<Msg>>>) -> Self {
        Self {
            fraction: 1.0,
            pad_ends: true,
            list: SliverList::children(children),
        }
    }
}

impl<Msg> SliverFillViewport<Msg> {
    /// The share of the viewport each item takes, above `0`; `1.0` by default.
    #[must_use]
    pub fn viewport_fraction(mut self, fraction: f32) -> Self {
        self.fraction = fraction.max(f32::EPSILON);
        self
    }

    /// Whether the first and last items are centred, by room in front of the first and
    /// after the last; `true` by default. Nothing to centre at a fraction of `1.0` or more.
    #[must_use]
    pub fn pad_ends(mut self, pad: bool) -> Self {
        self.pad_ends = pad;
        self
    }
}

impl<Msg> From<SliverFillViewport<Msg>> for Sliver<Msg> {
    fn from(s: SliverFillViewport<Msg>) -> Self {
        Sliver {
            kind: SliverKind::FillViewport(s.fraction, s.pad_ends, s.list),
        }
    }
}

/// **Items each as long as a prototype**: a row laid out once, never drawn, whose extent
/// every item takes. The fixed extent a long list scrolls fast with, without guessing it in
/// pixels that a larger text size would make wrong.
///
/// ```
/// # use frus_widgets::{SliverPrototypeExtentList, Text};
/// let _s: SliverPrototypeExtentList =
///     SliverPrototypeExtentList::new(Text::new("Prototype"), 1_000, |i| Text::new(format!("Row {i}")));
/// ```
pub struct SliverPrototypeExtentList<Msg = crate::callback::Callback> {
    prototype: Box<dyn Widget<Msg>>,
    list: SliverList<Msg>,
}

impl<Msg: 'static> SliverPrototypeExtentList<Msg> {
    /// `count` items built by `build(index)` as they come into view, each as long as
    /// `prototype`.
    pub fn new<W: Widget<Msg> + 'static>(
        prototype: impl Widget<Msg> + 'static,
        count: usize,
        build: impl Fn(usize) -> W + 'static,
    ) -> Self {
        Self {
            prototype: Box::new(prototype),
            list: SliverList::builder(count, build),
        }
    }

    /// The items, given whole, each as long as `prototype`.
    pub fn children(
        prototype: impl Widget<Msg> + 'static,
        children: impl IntoIterator<Item = Box<dyn Widget<Msg>>>,
    ) -> Self {
        Self {
            prototype: Box::new(prototype),
            list: SliverList::children(children),
        }
    }
}

impl<Msg> From<SliverPrototypeExtentList<Msg>> for Sliver<Msg> {
    fn from(s: SliverPrototypeExtentList<Msg>) -> Self {
        Sliver {
            kind: SliverKind::Prototype(s.prototype, s.list),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interaction::WidgetId;
    use crate::{
        build_ui, Container, CustomScrollView, DecoratedSliver, Runtime, SliverToBoxAdapter, Theme,
        Ui,
    };
    use frus_core::{BoxDecoration, Color, Point, Primitive, Rect, Size};

    const RED: Color = Color::rgb(1.0, 0.0, 0.0);
    const BLUE: Color = Color::rgb(0.0, 0.0, 1.0);
    const GREEN: Color = Color::rgb(0.0, 1.0, 0.0);

    fn view() -> CustomScrollView<u32> {
        CustomScrollView::new().width(400.0).height(400.0)
    }

    fn frame(view: &CustomScrollView<u32>, offset: f32) -> Ui<u32> {
        let mut runtime = Runtime::default();
        runtime.scroll.insert(WidgetId::ROOT, (0.0, offset));
        build_ui(view, Size::new(400.0, 400.0), &runtime, &Theme::default())
    }

    /// Every rectangle of `color`, and the opacity of the layer it is in (`1.0` in none).
    fn painted(ui: &Ui<u32>, color: Color) -> Vec<(Rect, f32)> {
        fn walk(list: &[Primitive], color: Color, alpha: f32, out: &mut Vec<(Rect, f32)>) {
            for p in list {
                match p {
                    Primitive::Rect { rect, color: c, .. } if *c == color => {
                        out.push((*rect, alpha))
                    }
                    Primitive::Layer {
                        primitives,
                        opacity,
                        ..
                    } => walk(primitives, color, alpha * opacity, out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(ui.scene().primitives(), color, 1.0, &mut out);
        out
    }

    fn layers(ui: &Ui<u32>) -> Vec<f32> {
        ui.scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Layer { opacity, .. } => Some(*opacity),
                _ => None,
            })
            .collect()
    }

    fn rows(count: usize, color: Color, msg: u32) -> SliverList<u32> {
        SliverList::new(count, 50.0, move |_| {
            Container::<u32>::new().color(color).on_click(msg)
        })
    }

    fn tapped(ui: &Ui<u32>, y: f32) -> Option<u32> {
        ui.hit(Point::new(200.0, y)).and_then(|h| ui.msg_for(h))
    }

    /// **One group**: a card and its rows are faded together, in one layer, and still
    /// take taps; at nothing they are not painted at all.
    #[test]
    fn a_faded_sliver_is_one_layer() {
        let card = || DecoratedSliver::new(BoxDecoration::filled(RED), rows(3, BLUE, 1));
        let v = view()
            .sliver(SliverOpacity::new(0.5, card()))
            .sliver(rows(5, GREEN, 2));
        let ui = frame(&v, 0.0);
        assert_eq!(
            layers(&ui),
            vec![0.5],
            "one layer for the card and its rows"
        );
        assert_eq!(
            painted(&ui, RED),
            vec![(Rect::new(0.0, 0.0, 400.0, 150.0), 0.5)]
        );
        assert!(painted(&ui, BLUE).iter().all(|(_, a)| *a == 0.5));
        assert!(painted(&ui, GREEN).iter().all(|(_, a)| *a == 1.0));
        assert_eq!(tapped(&ui, 25.0), Some(1));

        let v = view()
            .sliver(SliverOpacity::new(0.0, card()))
            .sliver(rows(5, GREEN, 2));
        let ui = frame(&v, 0.0);
        assert!(painted(&ui, RED).is_empty() && painted(&ui, BLUE).is_empty());
        assert!(layers(&ui).is_empty());
        assert_eq!(tapped(&ui, 25.0), Some(1), "still in the input path");
        assert_eq!(
            painted(&ui, GREEN)[0].0.y,
            150.0,
            "and still taking its room"
        );
    }

    /// **Animated**: it starts where it is told, then moves toward each new opacity.
    #[test]
    fn an_animated_fade_moves_toward_its_target() {
        let v = |to: f32| {
            view().sliver(SliverAnimatedOpacity::new(
                to,
                1.0,
                Curve::Linear,
                rows(3, BLUE, 1),
            ))
        };
        let mut runtime = Runtime::default();
        let theme = Theme::default();
        let size = Size::new(400.0, 400.0);
        assert!(!runtime.advance_values::<u32>(&v(1.0), 0.0));
        let ui = build_ui(&v(1.0), size, &runtime, &theme);
        assert!(layers(&ui).is_empty(), "solid: no layer");

        assert!(runtime.advance_values::<u32>(&v(0.0), 0.5), "still moving");
        let ui = build_ui(&v(0.0), size, &runtime, &theme);
        assert_eq!(layers(&ui), vec![0.5]);

        runtime.advance_values::<u32>(&v(0.0), 0.5);
        let ui = build_ui(&v(0.0), size, &runtime, &theme);
        assert!(painted(&ui, BLUE).is_empty(), "arrived: not painted");
    }

    /// **Ignored**: drawn, but taps go through it.
    #[test]
    fn an_ignored_sliver_takes_no_taps() {
        let v = view()
            .sliver(SliverIgnorePointer::new(rows(2, BLUE, 1)))
            .sliver(rows(2, GREEN, 2));
        let ui = frame(&v, 0.0);
        assert_eq!(painted(&ui, BLUE).len(), 2);
        assert_eq!(tapped(&ui, 25.0), None);
        assert_eq!(tapped(&ui, 125.0), Some(2));

        let v = view().sliver(SliverIgnorePointer::new(rows(2, BLUE, 1)).ignoring(false));
        assert_eq!(tapped(&frame(&v, 0.0), 25.0), Some(1));
    }

    /// **Offstage and hidden**: no room, what follows closes up; a replacement stands in;
    /// a hidden piece that keeps its size keeps its room and nothing else.
    #[test]
    fn hidden_slivers_take_the_room_they_say() {
        let v = view()
            .sliver(SliverOffstage::new(rows(4, BLUE, 1)))
            .sliver(rows(10, GREEN, 2));
        let ui = frame(&v, 0.0);
        assert!(painted(&ui, BLUE).is_empty());
        assert_eq!(painted(&ui, GREEN)[0].0.y, 0.0);
        assert_eq!(ui.scroll_regions()[0].max_y, 500.0 - 400.0);

        let hidden = || SliverVisibility::new(rows(4, BLUE, 1)).visible(false);
        let v = view()
            .sliver(hidden().replacement(SliverToBoxAdapter::new(
                Container::<u32>::new().height(30.0).color(RED),
            )))
            .sliver(rows(10, GREEN, 2));
        let ui = frame(&v, 0.0);
        assert_eq!(painted(&ui, RED)[0].0, Rect::new(0.0, 0.0, 400.0, 30.0));
        assert_eq!(painted(&ui, GREEN)[0].0.y, 30.0);

        let v = view()
            .sliver(hidden().maintain_size())
            .sliver(rows(10, GREEN, 2));
        let ui = frame(&v, 0.0);
        assert!(painted(&ui, BLUE).is_empty());
        assert_eq!(painted(&ui, GREEN)[0].0.y, 200.0, "its room kept");
        assert_eq!(tapped(&ui, 25.0), None);

        let v = view().sliver(hidden().maintain_size().maintain_interactivity());
        assert_eq!(tapped(&frame(&v, 0.0), 25.0), Some(1));

        let v = view().sliver(SliverVisibility::new(rows(4, BLUE, 1)));
        assert_eq!(painted(&frame(&v, 0.0), BLUE).len(), 4, "shown by default");
    }

    /// **Inset by the safe area** on the edges it keeps clear, by the minimum on the others;
    /// and the pieces inside are told those edges are taken care of.
    #[test]
    fn a_safe_sliver_keeps_clear_of_the_system() {
        let _surface = crate::MediaQuery {
            padding: frus_core::Insets::new(30.0, 0.0, 20.0, 0.0),
            ..crate::MediaQuery::of()
        }
        .install();
        let told = std::rc::Rc::new(std::cell::Cell::new(-1.0));
        let seen = told.clone();
        let v = view().sliver(SliverSafeArea::new(SliverList::new(10, 50.0, move |_| {
            seen.set(crate::MediaQuery::of().padding.top);
            Container::<u32>::new().color(BLUE)
        })));
        let ui = frame(&v, 0.0);
        assert_eq!(painted(&ui, BLUE)[0].0.y, 30.0);
        assert_eq!(ui.scroll_regions()[0].max_y, 30.0 + 500.0 + 20.0 - 400.0);
        assert_eq!(told.get(), 0.0, "the top is taken care of");

        let v = view().sliver(
            SliverSafeArea::new(rows(10, BLUE, 1))
                .edges(crate::Edges::ALL.without_top())
                .minimum(frus_core::Insets::new(8.0, 16.0, 8.0, 16.0)),
        );
        let ui = frame(&v, 0.0);
        assert_eq!(painted(&ui, BLUE)[0].0, Rect::new(16.0, 8.0, 368.0, 50.0));
    }

    /// **A share of the viewport each**, the first and last centred.
    #[test]
    fn viewport_filling_items_are_a_share_of_it() {
        let page = |color| move |_| Container::<u32>::new().color(color);
        let v = view().sliver(SliverFillViewport::new(3, page(BLUE)).viewport_fraction(0.5));
        let ui = frame(&v, 0.0);
        assert_eq!(painted(&ui, BLUE)[0].0, Rect::new(0.0, 100.0, 400.0, 200.0));
        assert_eq!(
            ui.scroll_regions()[0].max_y,
            100.0 + 3.0 * 200.0 + 100.0 - 400.0
        );

        let v = view().sliver(
            SliverFillViewport::new(3, page(BLUE))
                .viewport_fraction(0.5)
                .pad_ends(false),
        );
        assert_eq!(painted(&frame(&v, 0.0), BLUE)[0].0.y, 0.0);

        let v = view().sliver(SliverFillViewport::new(3, page(GREEN)));
        let ui = frame(&v, 400.0);
        assert!(
            painted(&ui, GREEN)
                .iter()
                .any(|(r, _)| *r == Rect::new(0.0, 0.0, 400.0, 400.0)),
            "a page each, the second one filling the viewport"
        );
    }

    /// **As long as the prototype**, which is never drawn.
    #[test]
    fn prototype_items_take_its_extent() {
        let v = view().sliver(SliverPrototypeExtentList::new(
            Container::<u32>::new().height(30.0).color(RED),
            20,
            |_| Container::<u32>::new().color(BLUE),
        ));
        let ui = frame(&v, 0.0);
        assert!(painted(&ui, RED).is_empty(), "the prototype is not drawn");
        assert_eq!(painted(&ui, BLUE)[1].0, Rect::new(0.0, 30.0, 400.0, 30.0));
        assert_eq!(ui.scroll_regions()[0].max_y, 600.0 - 400.0);
    }
}

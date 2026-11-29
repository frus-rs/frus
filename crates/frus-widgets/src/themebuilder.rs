// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`ThemeBuilder`]: builds its subtree **from the ambient theme**.
//!
//! Milestone 309 gave the framework `caller ?? theme ?? framework`, and milestone 310
//! carried it into layout. Both work by handing a widget the theme when it is asked how
//! it looks or how big it is. That covers everything a theme decides *about a widget*,
//! and nothing a theme decides *about a composition*.
//!
//! An application bar is the example that forced this. Whether it centres its title
//! changes **which children exist and in what order** — a centred title is a spring, a
//! title and another spring; a flush one is a title after the leading. By the time
//! `paint` is called the row has already been assembled, so no amount of theme-at-paint
//! can answer it. And an `AppBar` is put together by a builder that never sees a theme in
//! the first place.
//!
//! ```ignore
//! ThemeBuilder::new(|theme| {
//!     AppBar::new()
//!         .title(Text::new("Inbox"))
//!         .center_title(theme.widgets.app_bar.center_title.unwrap_or(platform()))
//! })
//! ```
//!
//! ## Why this is not `LayoutBuilder`
//!
//! [`LayoutBuilder`](crate::LayoutBuilder) also builds late, and its documentation is
//! blunt about the price: the content is rebuilt every frame from a **box**, so it has no
//! retained state — no persistent focus, no deferred overlays. A field inside one would
//! lose the caret between frames.
//!
//! A theme is not a box. It is the same from frame to frame unless the application
//! changes it, and when it changes, the tree is rebuilt anyway. So this builds **once per
//! instance**, the subtree keeps its positional identity, and retained state survives —
//! which is the whole reason an application bar can live in one and keep its overflow
//! menu open.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use frus_core::{Rect, Scene};
use frus_layout::Style;

use crate::interaction::Status;
use crate::nested::{nested_box, Unmargined};
use crate::theme::Theme;
use crate::widget::Widget;

/// What a [`ThemeBuilder`] holds until the theme arrives: a composition that has not been
/// made yet.
type Deferred<Msg> = Box<dyn FnOnce(&Theme) -> Box<dyn Widget<Msg>>>;

/// Builds its child from the ambient theme (`theme → widget`).
///
/// Transparent otherwise: it has no box, no paint and no identity of its own, so the
/// child sits exactly where the builder does.
pub struct ThemeBuilder<Msg = crate::callback::Callback> {
    /// Taken and run the first time the layout pass reaches this node. `FnOnce`, not
    /// `Fn`: what it captures is usually a builder holding boxed widgets, which cannot be
    /// produced twice.
    build: RefCell<Option<Deferred<Msg>>>,
    /// The built child, as the one-element slice [`Widget::children`] has to hand back.
    built: OnceCell<Vec<Box<dyn Widget<Msg>>>>,
    /// The built child itself, for its box: the node in `built` holds it without its
    /// margin, which is the builder's to leave (milestone 817).
    own: OnceCell<Rc<dyn Widget<Msg>>>,
    /// The axes it asks to fill on its child's behalf — for a page-level widget whose
    /// child sizes itself as a share of its parent (milestone 786).
    fill: crate::widget::FillAxes,
}

impl<Msg: 'static> ThemeBuilder<Msg> {
    /// Defers a subtree until the ambient theme is known.
    pub fn new<W: Widget<Msg> + 'static>(build: impl FnOnce(&Theme) -> W + 'static) -> Self {
        Self {
            build: RefCell::new(Some(Box::new(move |theme| {
                Box::new(build(theme)) as Box<dyn Widget<Msg>>
            }))),
            built: OnceCell::new(),
            own: OnceCell::new(),
            fill: crate::widget::FillAxes::NONE,
        }
    }

    /// Defers an **already boxed** subtree, which is what a builder's `build()` returns.
    pub fn boxed(build: impl FnOnce(&Theme) -> Box<dyn Widget<Msg>> + 'static) -> Self {
        Self {
            build: RefCell::new(Some(Box::new(build))),
            built: OnceCell::new(),
            own: OnceCell::new(),
            fill: crate::widget::FillAxes::NONE,
        }
    }

    /// Asks to fill `fill` of the room offered, for a child that sizes itself as a share
    /// of its parent — a page-level dialog or sheet (milestone 786).
    pub(crate) fn filling(mut self, fill: crate::widget::FillAxes) -> Self {
        self.fill = fill;
        self
    }

    /// The child, building it if the layout pass has not already.
    ///
    /// Every traversal goes through here rather than reading the cell directly, so a
    /// caller that reaches this node without the layout pass having been down it first —
    /// a bare `natural_size`, a test — gets a built subtree rather than an empty one.
    fn child(&self, theme: &Theme) -> &[Box<dyn Widget<Msg>>] {
        if self.built.get().is_none() {
            let built = match self.build.borrow_mut().take() {
                Some(build) => {
                    let (own, node) = Unmargined::split(build(theme));
                    let _ = self.own.set(own);
                    vec![node]
                }
                // Already taken and stored by another call: the `get` below finds it.
                None => Vec::new(),
            };
            let _ = self.built.set(built);
        }
        self.built.get().map(Vec::as_slice).unwrap_or(&[])
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for ThemeBuilder<Msg> {
    fn awaits_build(&self) -> bool {
        self.built.get().is_none() && self.build.borrow().is_some()
    }

    fn build_themed(&self, theme: &Theme) {
        self.child(theme);
    }

    fn style(&self) -> Style {
        Style::default()
    }

    fn style_themed(&self, theme: &Theme) -> Style {
        // The builder is **transparent**: it takes the child's box, so putting one around
        // a widget does not change where that widget lands. The box and not the inside of
        // it: the child pads itself, and taking the padding too applied it twice — an
        // 8-pixel padding under a builder came out at 16 (milestone 817).
        self.child(theme);
        let mut style = self
            .own
            .get()
            .map(|c| nested_box(c.style_themed(theme)))
            .unwrap_or_default();
        // A builder asked to fill takes the room it is given, not a share of a parent
        // that may have none to give (milestone 786).
        if self.fill.horizontal {
            style.width = frus_layout::Dimension::Auto;
        }
        if self.fill.vertical {
            style.height = frus_layout::Dimension::Auto;
        }
        style
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        // Unbuilt, this is empty — which is why `build_themed` runs on the way down in
        // the layout pass, before anything reads it. A traversal that arrives first
        // should call `crate::build_deferred`, not this.
        //
        // That rule was a comment for three milestones and the shell broke it: a tree
        // rebuilt outside a frame, on a burst of keystrokes, was read straight away and
        // every deferred subtree in it answered "no children" — so nothing inside one
        // could be found, focused, or scrolled to. It is a tripwire now, because the
        // failure it guards against is **silence**, and silence is what a reader of this
        // code would have to notice on their own.
        #[cfg(debug_assertions)]
        if self.built.get().is_none() && self.build.borrow().is_some() {
            panic!(
                "a ThemeBuilder's children were read before it was built: a traversal \
                 reached this tree before any layout pass did. Call `build_deferred(tree, \
                 &theme)` on it first — milestone 415."
            );
        }
        self.built.get().map(Vec::as_slice).unwrap_or(&[])
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "ThemeBuilder"
    }

    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        self.fill
    }

    /// Forwarded: the builder's box is its child's, flexible share included.
    fn fills_flex_share(&self) -> bool {
        self.own.get().is_some_and(|c| c.fills_flex_share())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::Container;
    use crate::ui::build_ui;
    use crate::{Runtime, WidgetId};
    use frus_core::Color;

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {}

    /// The point of the widget: a subtree that could not be decided until the theme was
    /// known. The same builder under two themes produces two different trees.
    #[test]
    fn the_subtree_is_built_from_the_ambient_theme() {
        let under = |theme: Theme| {
            // A subtree whose *shape* comes from the theme, which is the case no
            // paint-time or style-time hook can serve.
            let builder: ThemeBuilder<Msg> =
                ThemeBuilder::new(|t: &Theme| Container::new().width(t.radius).height(10.0));
            Widget::<Msg>::build_themed(&builder, &theme);
            let children = Widget::<Msg>::children(&builder);
            assert_eq!(children.len(), 1, "exactly one child, always");
            children[0].style().width
        };
        let sharp = Theme {
            radius: 0.0,
            ..Theme::default()
        };
        let round = Theme {
            radius: 24.0,
            ..Theme::default()
        };
        assert_eq!(under(sharp), frus_layout::Dimension::Length(0.0));
        assert_eq!(under(round), frus_layout::Dimension::Length(24.0));
    }

    /// A traversal that arrives before the layout pass must not see an empty node. Asking
    /// for the style builds the subtree, so a bare `natural_size` or a test is not a
    /// different answer from a real frame.
    #[test]
    fn asking_for_the_style_builds_it() {
        let builder: ThemeBuilder<Msg> =
            ThemeBuilder::new(|_: &Theme| Container::new().width(120.0).height(40.0));
        let style = Widget::<Msg>::style_themed(&builder, &Theme::default());
        assert_eq!(style.width, frus_layout::Dimension::Length(120.0));
        assert_eq!(
            Widget::<Msg>::children(&builder).len(),
            1,
            "and the child is there afterwards"
        );
    }

    /// Transparent: the builder has no box of its own, so the child lands exactly where
    /// it would have without it.
    #[test]
    fn the_builder_takes_no_room() {
        let bare: Container<Msg> = Container::new()
            .width(200.0)
            .height(50.0)
            .color(Color::rgb(1.0, 0.0, 0.0));
        let wrapped: ThemeBuilder<Msg> = ThemeBuilder::new(|_: &Theme| {
            Container::new()
                .width(200.0)
                .height(50.0)
                .color(Color::rgb(1.0, 0.0, 0.0))
        });
        let rect_of = |w: &dyn Widget<Msg>| {
            let runtime = Runtime::default();
            let ui = build_ui(
                w,
                frus_core::Size::new(400.0, 300.0),
                &runtime,
                &Theme::default(),
            );
            ui.scene()
                .primitives()
                .iter()
                .find_map(|p| match p {
                    frus_core::Primitive::Rect { rect, color, .. } if color.r > 0.5 => Some(*rect),
                    _ => None,
                })
                .expect("the child painted")
        };
        assert_eq!(rect_of(&bare), rect_of(&wrapped));
    }

    /// Where a column of `child` above a blue square paints both, in a 400 × 300 window.
    fn column_rects(child: Box<dyn Widget<Msg>>) -> (frus_core::Rect, frus_core::Rect) {
        let column: crate::Column<Msg> = crate::Column::new()
            .main_axis_size(crate::MainAxisSize::Min)
            .cross_axis_alignment(frus_layout::Align::Start)
            .child(child)
            .child(
                Container::new()
                    .width(10.0)
                    .height(10.0)
                    .color(Color::rgb(0.0, 0.0, 1.0)),
            );
        let runtime = Runtime::default();
        let ui = build_ui(
            &column,
            frus_core::Size::new(400.0, 300.0),
            &runtime,
            &Theme::default(),
        );
        let find = |red: bool| {
            ui.scene()
                .primitives()
                .iter()
                .find_map(|p| match p {
                    frus_core::Primitive::Rect { rect, color, .. }
                        if (color.r > 0.5) == red && (color.b > 0.5) != red =>
                    {
                        Some(*rect)
                    }
                    _ => None,
                })
                .expect("both boxes painted")
        };
        (find(true), find(false))
    }

    fn red() -> Container<Msg> {
        Container::new()
            .width(20.0)
            .height(20.0)
            .color(Color::rgb(1.0, 0.0, 0.0))
    }

    /// A padding straight under the builder pads **once**. The builder used to take its
    /// child's whole box, padding included, and the child then padded itself again
    /// inside it: an 8-pixel padding came out at 16 (milestone 817).
    #[test]
    fn a_padding_under_the_builder_pads_once() {
        let padded = || crate::Padding::new(frus_core::Insets::uniform(8.0), red());
        let bare = column_rects(Box::new(padded()));
        let wrapped = column_rects(Box::new(ThemeBuilder::boxed(move |_: &Theme| {
            Box::new(padded()) as Box<dyn Widget<Msg>>
        })));
        assert_eq!(bare.0, frus_core::Rect::new(8.0, 8.0, 20.0, 20.0));
        assert_eq!(
            wrapped, bare,
            "the box and what follows it, as without the builder"
        );
    }

    /// The same for a **margin**: it is space around the box, and the builder's box is
    /// its child's, so the space is left once.
    #[test]
    fn a_margin_under_the_builder_is_left_once() {
        let spaced = || red().margin(6.0);
        let bare = column_rects(Box::new(spaced()));
        let wrapped = column_rects(Box::new(ThemeBuilder::new(move |_: &Theme| spaced())));
        assert_eq!(bare.0, frus_core::Rect::new(6.0, 6.0, 20.0, 20.0));
        assert_eq!(
            wrapped, bare,
            "the box and what follows it, as without the builder"
        );
    }

    /// Built **once**, not once per traversal: the closure runs a single time however
    /// many passes go over the node, which is what lets the subtree keep retained state.
    #[test]
    fn the_subtree_is_built_once() {
        use std::rc::Rc;
        let calls = Rc::new(std::cell::Cell::new(0));
        let seen = calls.clone();
        let builder: ThemeBuilder<Msg> = ThemeBuilder::new(move |_: &Theme| {
            seen.set(seen.get() + 1);
            Container::new().width(1.0)
        });
        let theme = Theme::default();
        for _ in 0..3 {
            Widget::<Msg>::build_themed(&builder, &theme);
            let _ = Widget::<Msg>::style_themed(&builder, &theme);
            let _ = Widget::<Msg>::children(&builder);
        }
        assert_eq!(calls.get(), 1);
    }

    /// The subtree keeps a **stable identity** across frames, which is what separates this
    /// from `LayoutBuilder`: the child's id is the builder's child id, and it does not
    /// move because the builder was rebuilt.
    #[test]
    fn the_child_keeps_its_identity() {
        let id_of = || {
            let builder: ThemeBuilder<Msg> =
                ThemeBuilder::new(|_: &Theme| Container::new().width(1.0));
            Widget::<Msg>::build_themed(&builder, &Theme::default());
            let child = &Widget::<Msg>::children(&builder)[0];
            crate::ui::child_id(WidgetId::from_u64(7), 0, child.as_ref())
        };
        assert_eq!(id_of(), id_of());
    }
}

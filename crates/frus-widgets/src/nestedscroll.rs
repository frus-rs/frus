// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`NestedScrollView`]: headers that collapse over a body that scrolls on its own — a
//! profile page whose banner folds away as its tabs of posts scroll (milestone 912).
//!
//! # How the two scrolls share one gesture
//!
//! The view is a [`CustomScrollView`] whose last piece is the **body**, as long as the
//! viewport less what the pinned headers keep of it. So the view itself scrolls exactly as
//! far as its headers collapse, and no further. The scroll areas inside the body — one list
//! per tab, typically — record the view as theirs ([`Scrollable::nested`]), and every movement
//! along the view's axis is shared out between the two:
//!
//! - pushing the content **on** (a finger going up) collapses the headers first, and only
//!   then scrolls the list;
//! - pulling it **back** scrolls the list back to its start first, and only then brings the
//!   headers out again.
//!
//! The finger, the wheel and the fling all follow that rule, so the page reads as one surface.
//! A list whose content fits takes nothing, and the movement goes to the view itself.
//!
//! [`Scrollable::nested`]: crate::Scrollable::nested

use frus_core::{Rect, Scene};
use frus_layout::Style;

use crate::interaction::Status;
use crate::physics::ScrollPhysics;
use crate::scroll::Axis;
use crate::sliver::{CustomScrollView, Sliver, SliverKind};
use crate::theme::Theme;
use crate::widget::Widget;

/// **Headers that collapse over a body that scrolls on its own.**
///
/// ```
/// use frus_widgets::{
///     FlexibleSpaceBar, ListView, NestedScrollView, SliverAppBar, Text,
/// };
///
/// let _profile: NestedScrollView = NestedScrollView::new()
///     .header(
///         SliverAppBar::new()
///             .pinned(true)
///             .expanded_height(220.0)
///             .flexible_space(FlexibleSpaceBar::new().title(Text::new("Ada"))),
///     )
///     .body(ListView::builder(200, |i| Text::new(format!("Post {i}"))));
/// ```
///
/// The headers are any slivers — a [`SliverAppBar`](crate::SliverAppBar), a
/// [`SliverPersistentHeader`](crate::SliverPersistentHeader), a
/// [`SliverToBoxAdapter`](crate::SliverToBoxAdapter). The body is any widget: a list, or a
/// [`TabBar`](crate::TabBar) of lists, whose bar then stays at the top of the body, under the
/// collapsed headers, and each of whose lists keeps its own offset. Pushing the content on
/// collapses the headers before the list moves; pulling it back brings the list to its start
/// before the headers come out again — by finger, wheel and fling alike.
///
/// A pinned header stays collapsed on screen, and the body is given what is left: the view
/// scrolls exactly as far as its headers collapse. Unsized, it takes all the room its parent
/// offers.
pub struct NestedScrollView<Msg = crate::callback::Callback> {
    view: CustomScrollView<Msg>,
    has_body: bool,
}

impl<Msg> NestedScrollView<Msg> {
    /// A view with no headers and no body yet.
    pub fn new() -> Self {
        Self {
            view: CustomScrollView::new(),
            has_body: false,
        }
    }

    /// Adds a header after the others, above the body: the order they are said in is the
    /// order they are drawn in.
    ///
    /// ```
    /// # use frus_widgets::{NestedScrollView, SliverAppBar, Text};
    /// let _v: NestedScrollView = NestedScrollView::new().header(SliverAppBar::new().title(Text::new("Inbox")));
    /// ```
    pub fn header(mut self, sliver: impl Into<Sliver<Msg>>) -> Self {
        let at = self.view.slivers.len() - usize::from(self.has_body);
        self.view.slivers.insert(at, sliver.into());
        self
    }

    /// Adds several headers, in order.
    ///
    /// ```
    /// # use frus_widgets::{NestedScrollView, Sliver, SliverToBoxAdapter, Text};
    /// let headers: Vec<Sliver> = vec![SliverToBoxAdapter::new(Text::new("Banner")).into()];
    /// let _v: NestedScrollView = NestedScrollView::new().headers(headers);
    /// ```
    pub fn headers(self, slivers: impl IntoIterator<Item = Sliver<Msg>>) -> Self {
        slivers.into_iter().fold(self, Self::header)
    }

    /// **The body**: what scrolls under the headers, given the viewport less what the pinned
    /// headers keep. A second call replaces the first.
    ///
    /// ```
    /// # use frus_widgets::{ListView, NestedScrollView, Text};
    /// let _v: NestedScrollView = NestedScrollView::new().body(ListView::builder(50, |i| Text::new(format!("{i}"))));
    /// ```
    pub fn body(mut self, body: impl Widget<Msg> + 'static) -> Self {
        if self.has_body {
            self.view.slivers.pop();
        }
        self.view.slivers.push(Sliver {
            kind: SliverKind::Body(Box::new(body)),
        });
        self.has_body = true;
        self
    }

    /// Overrides how the headers behave at the ends and after a fling; unset, the
    /// platform's. The lists in the body keep their own.
    ///
    /// ```
    /// # use frus_widgets::{NestedScrollView, ScrollPhysics};
    /// let _v: NestedScrollView = NestedScrollView::new().physics(ScrollPhysics::CLAMPING);
    /// ```
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.view = self.view.physics(physics);
        self
    }

    /// Sets the viewport width, in logical pixels.
    ///
    /// ```
    /// # use frus_widgets::NestedScrollView;
    /// let _v: NestedScrollView = NestedScrollView::new().width(320.0);
    /// ```
    pub fn width(mut self, width: f32) -> Self {
        self.view = self.view.width(width);
        self
    }

    /// Sets the viewport height, in logical pixels.
    ///
    /// ```
    /// # use frus_widgets::NestedScrollView;
    /// let _v: NestedScrollView = NestedScrollView::new().height(480.0);
    /// ```
    pub fn height(mut self, height: f32) -> Self {
        self.view = self.view.height(height);
        self
    }

    /// Flex growth factor along the parent's main axis.
    ///
    /// ```
    /// # use frus_widgets::NestedScrollView;
    /// let _v: NestedScrollView = NestedScrollView::new().flex(1.0);
    /// ```
    pub fn flex(mut self, grow: f32) -> Self {
        self.view = self.view.flex(grow);
        self
    }

    /// Says how far the headers have collapsed whenever they move: the view's own position,
    /// which ends where they are fully collapsed.
    ///
    /// ```
    /// # use frus_widgets::NestedScrollView;
    /// let _v: NestedScrollView<f32> = NestedScrollView::new().on_scroll(|p| p.y().pixels);
    /// ```
    pub fn on_scroll<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_scroll: impl Fn(crate::ScrollPosition) -> R + 'static,
    ) -> Self {
        self.view = self.view.on_scroll(on_scroll);
        self
    }

    /// Keeps how far the headers have collapsed across the end of the process, under `id`.
    /// The lists in the body keep their own offsets under their own ids.
    ///
    /// ```
    /// # use frus_widgets::NestedScrollView;
    /// let _v: NestedScrollView = NestedScrollView::new().restoration_id("profile");
    /// ```
    pub fn restoration_id(mut self, id: &str) -> Self {
        self.view = self.view.restoration_id(id);
        self
    }

    /// What a finger dragging the headers does to the focus; unset, the scroll behaviour
    /// in force decides.
    ///
    /// ```
    /// # use frus_widgets::{KeyboardDismissBehavior, NestedScrollView};
    /// let _v: NestedScrollView =
    ///     NestedScrollView::new().keyboard_dismiss_behavior(KeyboardDismissBehavior::OnDrag);
    /// ```
    pub fn keyboard_dismiss_behavior(mut self, behavior: crate::KeyboardDismissBehavior) -> Self {
        self.view = self.view.keyboard_dismiss_behavior(behavior);
        self
    }
}

impl<Msg> Default for NestedScrollView<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

/// The view is its [`CustomScrollView`], less the scrollbar: the bar that says where the
/// reader is belongs to the list in the body, and a second one beside it for how far the
/// headers have collapsed would say nothing a reader looks for.
impl<Msg: Clone + 'static> Widget<Msg> for NestedScrollView<Msg> {
    fn build_in(
        &self,
        id: crate::interaction::WidgetId,
        runtime: &crate::runtime::Runtime,
        theme: &Theme,
    ) {
        Widget::<Msg>::build_in(&self.view, id, runtime, theme)
    }

    fn style(&self) -> Style {
        Widget::<Msg>::style(&self.view)
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn fill_axes(&self, theme: &Theme) -> crate::widget::FillAxes {
        Widget::<Msg>::fill_axes(&self.view, theme)
    }

    fn soft_extent(&self) -> crate::widget::FillAxes {
        Widget::<Msg>::soft_extent(&self.view)
    }

    fn sliver_view(&self) -> Option<&CustomScrollView<Msg>> {
        Some(&self.view)
    }

    fn scroll_axis(&self) -> Axis {
        Axis::Vertical
    }

    fn scroll_physics(&self) -> Option<ScrollPhysics> {
        Widget::<Msg>::scroll_physics(&self.view)
    }

    fn keyboard_dismiss_behavior(&self) -> Option<crate::KeyboardDismissBehavior> {
        Widget::<Msg>::keyboard_dismiss_behavior(&self.view)
    }

    fn scrollbars(&self) -> Option<crate::physics::Scrollbars> {
        Some(crate::physics::Scrollbars::Never)
    }

    fn on_scroll(&self, position: crate::ScrollPosition) -> Option<Msg> {
        Widget::<Msg>::on_scroll(&self.view, position)
    }

    fn scroll_grain(&self) -> f32 {
        Widget::<Msg>::scroll_grain(&self.view)
    }

    fn debug_name(&self) -> &'static str {
        "NestedScrollView"
    }
}

/// **How one movement is shared** between a [`NestedScrollView`] and a scroll area in its
/// body (milestone 912), in offsets: `delta` is how far the movement pushes the content on
/// (negative pulls it back), `inner` how far the area is scrolled, and `outer` and
/// `outer_max` how far the view's headers have collapsed and can.
///
/// Returns `(outer, inner)`: how far the view's offset and the area's move. They always add
/// up to `delta`, so no movement is lost. Pushing on collapses the headers first; pulling
/// back scrolls the area to its start first, then brings the headers out, and what neither
/// takes goes to the area, whose own physics refuses it at its edge and says so.
pub fn split_nested_scroll(delta: f32, inner: f32, outer: f32, outer_max: f32) -> (f32, f32) {
    if delta >= 0.0 {
        let to_outer = delta.min((outer_max - outer).max(0.0));
        (to_outer, delta - to_outer)
    } else {
        let to_inner = delta.max(-inner.max(0.0));
        let rest = delta - to_inner;
        let to_outer = rest.max(-outer.max(0.0));
        (to_outer, delta - to_outer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pushing on: the headers collapse before the list moves, and once they have, the
    /// list takes the rest.
    #[test]
    fn pushing_on_collapses_the_headers_first() {
        assert_eq!(split_nested_scroll(30.0, 0.0, 0.0, 100.0), (30.0, 0.0));
        assert_eq!(split_nested_scroll(30.0, 0.0, 90.0, 100.0), (10.0, 20.0));
        assert_eq!(split_nested_scroll(30.0, 50.0, 100.0, 100.0), (0.0, 30.0));
    }

    /// Pulling back: the list returns to its start first, then the headers come out, and
    /// what neither takes is the list's to refuse at its edge (a glow, a bounce).
    #[test]
    fn pulling_back_scrolls_the_list_home_first() {
        assert_eq!(split_nested_scroll(-30.0, 50.0, 100.0, 100.0), (0.0, -30.0));
        assert_eq!(
            split_nested_scroll(-30.0, 10.0, 100.0, 100.0),
            (-20.0, -10.0)
        );
        assert_eq!(split_nested_scroll(-30.0, 0.0, 10.0, 100.0), (-10.0, -20.0));
        // A list pulled past its start (a bounce) is home already.
        assert_eq!(split_nested_scroll(-30.0, -5.0, 50.0, 100.0), (-30.0, 0.0));
    }

    /// Nothing is lost: the two shares always make the movement.
    #[test]
    fn the_shares_add_up() {
        for delta in [-120.0, -7.5, 0.0, 3.0, 64.0, 500.0] {
            for (inner, outer) in [(0.0, 0.0), (40.0, 100.0), (0.0, 60.0), (12.0, 30.0)] {
                let (a, b) = split_nested_scroll(delta, inner, outer, 100.0);
                assert!((a + b - delta).abs() < 1e-4, "{delta} {inner} {outer}");
            }
        }
    }

    use crate::{build_ui, Container, ListView, Runtime, Size, SliverPersistentHeader};

    /// A view 400 tall: a header between 50 and 150, over a list of 100 rows of 40.
    fn page() -> NestedScrollView<()> {
        NestedScrollView::new()
            .height(400.0)
            .header(
                SliverPersistentHeader::new(50.0, 150.0, |_| Container::<()>::new()).pinned(true),
            )
            .body(ListView::new(100, 40.0, |_| {
                Container::<()>::new().height(40.0)
            }))
    }

    /// (outer, inner) of the frame's scroll areas.
    fn areas(view: &NestedScrollView<()>, runtime: &Runtime) -> (Scrollable, Scrollable) {
        let ui = build_ui(view, Size::new(300.0, 400.0), runtime, &Theme::default());
        let regions = ui.scroll_regions();
        let outer = regions
            .iter()
            .find(|a| a.nested.is_none())
            .copied()
            .expect("the view");
        let inner = regions
            .iter()
            .find(|a| a.nested.is_some())
            .copied()
            .expect("the list");
        (outer, inner)
    }

    use crate::Scrollable;

    /// **The view scrolls exactly as far as its headers collapse**, and the body is the
    /// viewport less what the pinned header keeps — whatever the body asks for itself. The
    /// list in it names the view as the one it shares its gestures with.
    #[test]
    fn the_body_is_the_viewport_less_the_pinned_header() {
        let view = page();
        let (outer, inner) = areas(&view, &Runtime::default());
        assert_eq!(outer.max_y, 100.0, "150 collapses to 50");
        assert_eq!(inner.viewport.height, 350.0, "400 less the pinned 50");
        assert_eq!(inner.viewport.y, 150.0, "under the expanded header");
        assert_eq!(inner.nested, Some(outer.id));
        assert_eq!(inner.max_y, 100.0 * 40.0 - 350.0);
    }

    /// A header that is not pinned scrolls away whole: the body then gets the whole viewport.
    #[test]
    fn a_header_that_scrolls_away_leaves_the_whole_viewport() {
        let view: NestedScrollView<()> = NestedScrollView::new()
            .height(400.0)
            .header(SliverPersistentHeader::new(50.0, 150.0, |_| {
                Container::<()>::new()
            }))
            .body(ListView::new(100, 40.0, |_| {
                Container::<()>::new().height(40.0)
            }));
        let (outer, inner) = areas(&view, &Runtime::default());
        assert_eq!(outer.max_y, 150.0);
        assert_eq!(inner.viewport.height, 400.0);
    }

    /// **Unsized, it takes all the room on offer** in its parent, as a custom scroll view
    /// does.
    #[test]
    fn an_unsized_view_takes_the_room() {
        let size = Size::new(300.0, 400.0);
        let plain: CustomScrollView<()> = CustomScrollView::new().sliver(
            crate::SliverToBoxAdapter::new(Container::<()>::new().height(900.0)),
        );
        let column = crate::Flex::column()
            .width(300.0)
            .height(400.0)
            .child(plain);
        let ui = build_ui(&column, size, &Runtime::default(), &Theme::default());
        let custom = ui.scroll_regions()[0].viewport.height;
        let view: NestedScrollView<()> = NestedScrollView::new()
            .header(
                SliverPersistentHeader::new(50.0, 150.0, |_| Container::<()>::new()).pinned(true),
            )
            .body(ListView::new(100, 40.0, |_| {
                Container::<()>::new().height(40.0)
            }));
        let column = crate::Flex::column().width(300.0).height(400.0).child(view);
        let ui = build_ui(&column, size, &Runtime::default(), &Theme::default());
        let outer = ui
            .scroll_regions()
            .iter()
            .find(|a| a.nested.is_none())
            .map(|a| a.viewport.height);
        assert_eq!((custom, outer), (400.0, Some(400.0)));
    }

    /// A header said after the body still goes above it.
    #[test]
    fn the_body_stays_last() {
        let view: NestedScrollView<()> = NestedScrollView::new()
            .body(Container::<()>::new())
            .header(SliverPersistentHeader::new(10.0, 20.0, |_| {
                Container::<()>::new()
            }))
            .body(Container::<()>::new());
        assert_eq!(view.view.slivers.len(), 2);
        assert!(matches!(view.view.slivers[1].kind, SliverKind::Body(_)));
    }

    fn clamping(mut area: Scrollable) -> Scrollable {
        area.physics = ScrollPhysics::CLAMPING;
        area
    }

    /// **A fling on the list collapses the headers first**: what the list travels while the
    /// headers can still collapse is handed to the view, the list staying where it is on
    /// screen, and once they have, the list carries on with the rest of the throw.
    #[test]
    fn a_fling_on_collapses_the_headers_then_scrolls_the_list() {
        let view = page();
        let mut runtime = Runtime::default();
        let (outer, inner) = areas(&view, &runtime);
        let regions = [clamping(outer), clamping(inner)];
        runtime.fling_scroll(regions[1], ScrollPhysics::CLAMPING, (0.0, 1500.0));
        for _ in 0..240 {
            runtime.advance_scroll(&regions, 1.0 / 60.0);
        }
        let at = |id| runtime.scroll.get(&id).map_or(0.0, |o| o.1);
        assert_eq!(at(outer.id), 100.0, "the headers collapsed");
        assert!(at(inner.id) > 0.0, "and the list went on: {}", at(inner.id));
    }

    /// **A fling back brings the list home, then the headers out**: the list that reaches
    /// its start hands what is left of the throw to the view, rather than glowing at an edge
    /// that has a header behind it.
    #[test]
    fn a_fling_back_brings_the_list_home_then_the_headers_out() {
        let view = page();
        let mut runtime = Runtime::default();
        let (outer, inner) = areas(&view, &runtime);
        runtime.scroll.insert(outer.id, (0.0, 100.0));
        runtime.scroll.insert(inner.id, (0.0, 30.0));
        let regions = [clamping(outer), clamping(inner)];
        runtime.fling_scroll(regions[1], ScrollPhysics::CLAMPING, (0.0, -2500.0));
        for _ in 0..240 {
            runtime.advance_scroll(&regions, 1.0 / 60.0);
        }
        let at = |id| runtime.scroll.get(&id).map_or(0.0, |o| o.1);
        assert_eq!(at(inner.id), 0.0, "the list came home");
        assert!(
            at(outer.id) < 100.0,
            "and the headers came out: {}",
            at(outer.id)
        );
    }
}

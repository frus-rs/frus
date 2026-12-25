// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`TapRegion`] and [`DragBoundary`]: two regions that change what a pointer means
//! inside them (milestone 1003).
//!
//! A **tap region** hears every press: inside it, or outside it. Regions that share a
//! [`TapGroup`] act as one, so a menu and the button that opened it can close together
//! on a press anywhere else, and a press on either is inside both. Nothing here needs the
//! focus, unlike a field's own `on_tap_outside`. A region in [`TapGroup::TEXT_FIELD`]
//! belongs to the focused field: a press there is not a tap outside it, so a toolbar of
//! formatting buttons beside a field leaves its keyboard up.
//!
//! A **drag boundary** keeps every [`crate::Draggable`] inside it from being carried out
//! of it: the copy under the finger stops at the edge, and so does the place a drop is
//! looked for.

use std::hash::{Hash, Hasher};

use frus_core::{Rect, Scene};
use frus_layout::Style;

use crate::interaction::{Status, WidgetId};
use crate::theme::Theme;
use crate::widget::{sizing_of, Widget};

/// The name of a set of [`TapRegion`]s that act as one: a press in any of them is inside
/// every one of them.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TapGroup(u64);

impl TapGroup {
    /// The group of the focused text field: a press in a region of this group is not a
    /// tap outside the field, which keeps its focus and its keyboard.
    pub const TEXT_FIELD: TapGroup = TapGroup(0x7465_7874_6669_656c);

    /// A group known by a number of the application's choosing.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }

    /// A group known by a name: the same name is the same group.
    pub fn named(name: &str) -> Self {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        name.hash(&mut hasher);
        Self(hasher.finish())
    }
}

impl From<&str> for TapGroup {
    fn from(name: &str) -> Self {
        Self::named(name)
    }
}

/// What a widget asks of the frame as a [`TapRegion`]: see [`Widget::tap_region_spec`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TapRegionSpec {
    /// The regions it acts as one with. `None` = it stands alone.
    pub group: Option<TapGroup>,
}

/// A [`TapRegion`] as the shell sees it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TapRegionArea {
    /// The region's identity.
    pub id: WidgetId,
    /// Its visible box, in absolute coordinates.
    pub rect: Rect,
    /// The regions it acts as one with.
    pub group: Option<TapGroup>,
}

/// A region that hears **every press**, inside it or outside it, whether or not anything
/// in it holds the focus.
///
/// ```ignore
/// let group = TapGroup::named("color-menu");
/// Column::new()
///     .push(TapRegion::new(button).group(group))
///     .push(TapRegion::new(menu).group(group).on_tap_outside(Msg::CloseMenu))
/// ```
///
/// The message is sent when the finger or the button goes down, before anything under it
/// reacts. A disabled region hears nothing and is inside no group.
pub struct TapRegion<Msg = crate::callback::Callback> {
    group: Option<TapGroup>,
    enabled: bool,
    on_tap_outside: Option<Msg>,
    on_tap_inside: Option<Msg>,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> TapRegion<Msg> {
    /// Makes `child` a region of its own, in no group.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            group: None,
            enabled: true,
            on_tap_outside: None,
            on_tap_inside: None,
            children: vec![Box::new(child)],
        }
    }

    /// The regions this one acts as one with: a press in any of them is inside all.
    pub fn group(mut self, group: impl Into<TapGroup>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Whether the region listens. Off, it hears nothing and is inside no group.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// The message for a press outside the region and every region of its group.
    pub fn on_tap_outside(mut self, message: impl Into<Msg>) -> Self {
        self.on_tap_outside = Some(message.into());
        self
    }

    /// The message for a press inside the region, or inside any region of its group.
    pub fn on_tap_inside(mut self, message: impl Into<Msg>) -> Self {
        self.on_tap_inside = Some(message.into());
        self
    }
}

impl<Msg: Clone> Widget<Msg> for TapRegion<Msg> {
    fn style(&self) -> Style {
        sizing_of(self.children.first().map(|c| c.style()).unwrap_or_default())
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    // The structural questions belong to the child, as for every wrapper that draws
    // nothing of its own (see `Draggable`).
    fn stack(&self) -> bool {
        self.children.first().is_some_and(|c| c.stack())
    }

    fn continuous(&self) -> bool {
        self.children.first().is_some_and(|c| c.continuous())
    }

    fn decorative(&self) -> bool {
        self.children.first().is_some_and(|c| c.decorative())
    }

    fn tap_region_spec(&self) -> Option<TapRegionSpec> {
        self.enabled.then_some(TapRegionSpec { group: self.group })
    }

    fn on_tap_outside(&self) -> Option<Msg> {
        self.on_tap_outside.clone()
    }

    fn on_tap_inside(&self) -> Option<Msg> {
        self.on_tap_inside.clone()
    }
}

/// A region a [`crate::Draggable`] inside it **cannot be carried out of**.
///
/// The copy under the finger stops at the region's edge, as a whole: none of it hangs
/// over. On an axis where the copy is larger than the region, it keeps to the region's top
/// or left edge. The drop is looked for where the copy is held, not where the finger has
/// wandered off to.
///
/// ```ignore
/// DragBoundary::new(Stack::new().push(Draggable::new(token).payload(1)))
/// ```
pub struct DragBoundary<Msg = crate::callback::Callback> {
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> DragBoundary<Msg> {
    /// Keeps the draggables inside `child` within its box.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            children: vec![Box::new(child)],
        }
    }
}

impl<Msg: Clone> Widget<Msg> for DragBoundary<Msg> {
    fn style(&self) -> Style {
        sizing_of(self.children.first().map(|c| c.style()).unwrap_or_default())
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn stack(&self) -> bool {
        self.children.first().is_some_and(|c| c.stack())
    }

    fn continuous(&self) -> bool {
        self.children.first().is_some_and(|c| c.continuous())
    }

    fn decorative(&self) -> bool {
        self.children.first().is_some_and(|c| c.decorative())
    }

    fn drag_boundary(&self) -> bool {
        true
    }
}

/// Where `rect` is drawn when kept inside `boundary` — the reference's
/// `nearestPositionWithinBoundary`: moved the least distance that puts it wholly inside,
/// and to the boundary's top-left corner on an axis where it is larger than the boundary.
pub fn nearest_within_boundary(rect: Rect, boundary: Rect) -> Rect {
    let along = |start: f32, len: f32, lo: f32, room: f32| {
        if len >= room {
            lo
        } else {
            start.clamp(lo, lo + room - len)
        }
    };
    Rect::new(
        along(rect.x, rect.width, boundary.x, boundary.width),
        along(rect.y, rect.height, boundary.y, boundary.height),
        rect.width,
        rect.height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rect_inside_stays_where_it_is() {
        let b = Rect::new(0.0, 0.0, 100.0, 100.0);
        let r = Rect::new(10.0, 20.0, 30.0, 30.0);
        assert_eq!(nearest_within_boundary(r, b), r);
    }

    #[test]
    fn a_rect_past_an_edge_is_pulled_back_inside() {
        let b = Rect::new(0.0, 0.0, 100.0, 100.0);
        let r = Rect::new(90.0, -15.0, 30.0, 30.0);
        assert_eq!(
            nearest_within_boundary(r, b),
            Rect::new(70.0, 0.0, 30.0, 30.0)
        );
    }

    #[test]
    fn a_rect_larger_than_the_boundary_keeps_to_its_corner() {
        let b = Rect::new(5.0, 5.0, 20.0, 100.0);
        let r = Rect::new(40.0, 40.0, 30.0, 30.0);
        assert_eq!(
            nearest_within_boundary(r, b),
            Rect::new(5.0, 40.0, 30.0, 30.0)
        );
    }

    /// A region inside another is inside both: a press in the inner box is in the outer
    /// one too, while a press beside the inner one is outside it alone.
    #[test]
    fn a_press_in_a_nested_region_is_inside_both() {
        use crate::{build_ui, Container, Flex, Runtime};
        use frus_core::{Point, Size};

        let page = TapRegion::new(
            Flex::column()
                .width(200.0)
                .height(200.0)
                .child(TapRegion::new(Container::new().width(200.0).height(50.0))),
        );
        let ui = build_ui::<()>(
            &page,
            Size::new(200.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        let regions = ui.tap_regions();
        assert_eq!(regions.len(), 2);
        let (outer, inner) = (regions[0].id, regions[1].id);
        assert_eq!(
            ui.tap_region_split(Point::new(100.0, 25.0)),
            (vec![outer, inner], vec![])
        );
        assert_eq!(
            ui.tap_region_split(Point::new(100.0, 150.0)),
            (vec![outer], vec![inner])
        );
    }

    /// A disabled region is not in the frame at all.
    #[test]
    fn a_disabled_region_is_not_recorded() {
        use crate::{build_ui, Container, Runtime};
        use frus_core::Size;

        let region = TapRegion::new(Container::new().width(50.0).height(50.0)).enabled(false);
        let ui = build_ui::<()>(
            &region,
            Size::new(100.0, 100.0),
            &Runtime::default(),
            &Theme::default(),
        );
        assert!(ui.tap_regions().is_empty());
    }

    #[test]
    fn the_same_name_is_the_same_group() {
        assert_eq!(TapGroup::named("menu"), TapGroup::from("menu"));
        assert_ne!(TapGroup::named("menu"), TapGroup::named("other"));
    }
}

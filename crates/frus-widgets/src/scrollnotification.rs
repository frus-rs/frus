// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`ScrollNotification`] and [`ScrollNotificationListener`]: the **phases** of a scroll,
//! heard from above (milestone 1004).
//!
//! [`crate::Widget::on_scroll`] says where a region is. That is enough for a bar that fades
//! with the offset, and not for what reacts to the gesture itself: a button that hides
//! while the user pushes the page down and comes back when they pull it up, a save that
//! waits for the list to come to rest, a header that settles once a fling ends. Those need
//! to know when a scroll **starts**, when it **ends**, and which way the **user** is
//! pushing, which is what this adds.
//!
//! A listener hears every scroll region inside it, however deep, with the
//! [`ScrollNotification::depth`] that says how many regions lie between: `0` for a region
//! directly inside it, `1` for a region inside that one, and so on. A listener that
//! [stops](ScrollNotificationListener::stops) them keeps them from the listeners above it.
//!
//! The order within a frame is the reference's: a start, then the user's new direction,
//! then the update; at rest, the end, then the user's direction going back to idle.

use std::collections::HashMap;

use frus_core::{Rect, Scene};
use frus_layout::Style;

use crate::interaction::{Status, WidgetId};
use crate::scrollposition::ScrollPosition;
use crate::theme::Theme;
use crate::widget::{sizing_of, Widget};

/// Which way the **user** is pushing a region's content.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScrollDirection {
    /// Not pushing it: no finger on it, or the scroll has ended.
    #[default]
    Idle,
    /// Towards the start: the offset going down, a page being pulled back up.
    Forward,
    /// Towards the end: the offset going up, a page being pushed down.
    Reverse,
}

/// What happened to a scroll region; see [`ScrollNotification`].
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ScrollPhase {
    /// The region began to move. `by_user` when a finger or the mouse is dragging it,
    /// rather than a wheel, a glide asked by the application or a correction.
    Start {
        /// Whether a drag started it.
        by_user: bool,
    },
    /// The region moved by `delta`, per axis, in offset terms: positive towards the end.
    Update {
        /// How far the offset moved since the last frame, `(x, y)`.
        delta: (f32, f32),
    },
    /// The region came to rest: nothing holds it, nothing flings it, nothing glides it.
    End,
    /// The way the user pushes the content changed.
    User(ScrollDirection),
}

/// A phase of a scroll region, as a [`ScrollNotificationListener`] hears it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ScrollNotification {
    /// What happened.
    pub phase: ScrollPhase,
    /// Where the region is now.
    pub position: ScrollPosition,
    /// How many scroll regions lie between the listener and this one: `0` for a region
    /// directly inside the listener.
    pub depth: usize,
    /// The region it is about.
    pub region: WidgetId,
}

/// What the runtime keeps of a listened region between frames, to tell its phases.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ScrollPhaseState {
    /// The offset seen last frame.
    pub last: (f32, f32),
    /// Whether a scroll is under way: started and not ended.
    pub active: bool,
    /// The way the user was last pushing it.
    pub direction: ScrollDirection,
}

impl ScrollPhaseState {
    /// The state of a region first seen at `offset`, at rest.
    pub fn at(offset: (f32, f32)) -> Self {
        Self {
            last: offset,
            ..Self::default()
        }
    }

    /// The phases of one frame: the region is at `offset` now, `held` by a drag or not,
    /// and `at_rest` when nothing at all is moving it. Updates the state.
    pub fn step(&mut self, offset: (f32, f32), held: bool, at_rest: bool) -> Vec<ScrollPhase> {
        let delta = (offset.0 - self.last.0, offset.1 - self.last.1);
        let moved = delta != (0.0, 0.0);
        self.last = offset;
        let mut phases = Vec::new();
        if !self.active && (moved || held) {
            self.active = true;
            phases.push(ScrollPhase::Start { by_user: held });
        }
        if held && moved {
            // The axis that moved more says which way: one region moves along one axis
            // almost always, and a diagonal pan along the stronger of its two.
            let along = if delta.1.abs() >= delta.0.abs() {
                delta.1
            } else {
                delta.0
            };
            let direction = if along > 0.0 {
                ScrollDirection::Reverse
            } else {
                ScrollDirection::Forward
            };
            if direction != self.direction {
                self.direction = direction;
                phases.push(ScrollPhase::User(direction));
            }
        }
        if moved {
            phases.push(ScrollPhase::Update { delta });
        }
        if self.active && !moved && !held && at_rest {
            self.active = false;
            phases.push(ScrollPhase::End);
            if self.direction != ScrollDirection::Idle {
                self.direction = ScrollDirection::Idle;
                phases.push(ScrollPhase::User(ScrollDirection::Idle));
            }
        }
        phases
    }
}

/// The phases of every region in `states` this frame, from `offsets` and the two
/// questions: is it held, is it at rest. Regions no longer listened to are forgotten.
pub(crate) fn step_all(
    states: &mut HashMap<WidgetId, ScrollPhaseState>,
    regions: impl IntoIterator<Item = (WidgetId, (f32, f32), bool, bool)>,
) -> Vec<(WidgetId, ScrollPhase)> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for (id, offset, held, at_rest) in regions {
        seen.push(id);
        match states.get_mut(&id) {
            Some(state) => out.extend(
                state
                    .step(offset, held, at_rest)
                    .into_iter()
                    .map(|p| (id, p)),
            ),
            None => {
                let mut state = ScrollPhaseState::at(offset);
                // A region that appears under a finger is already being scrolled.
                out.extend(
                    state
                        .step(offset, held, at_rest)
                        .into_iter()
                        .map(|p| (id, p)),
                );
                states.insert(id, state);
            }
        }
    }
    states.retain(|id, _| seen.contains(id));
    out
}

/// A listener as the frame records it: which regions are inside it, and how deep.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollListen {
    /// The listener's identity.
    pub id: WidgetId,
    /// The scroll region in force where the listener sits, if it sits inside one: a
    /// region's depth under the listener is counted up to it.
    pub host: Option<WidgetId>,
    /// The scroll regions inside the listener, in the frame's order.
    pub regions: Vec<WidgetId>,
    /// Whether it keeps what it hears from the listeners above it.
    pub stops: bool,
}

/// Hears the **phases** of every scroll region inside it: start, update, end and the
/// user's direction, as [`ScrollNotification`]s.
///
/// ```ignore
/// ScrollNotificationListener::new(list).on_notification(|n| match n.phase {
///     ScrollPhase::User(ScrollDirection::Reverse) => Msg::HideButton,
///     ScrollPhase::User(ScrollDirection::Forward) => Msg::ShowButton,
///     _ => Msg::Nothing,
/// })
/// ```
///
/// Listening costs nothing to the regions nobody listens to: the shell steps the phases
/// of the regions inside a listener only.
pub struct ScrollNotificationListener<Msg = crate::callback::Callback> {
    on_notification: Option<Box<dyn Fn(ScrollNotification) -> Option<Msg>>>,
    stops: bool,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> ScrollNotificationListener<Msg> {
    /// Listens to the scroll regions inside `child`.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            on_notification: None,
            stops: false,
            children: vec![Box::new(child)],
        }
    }

    /// The message for each notification.
    pub fn on_notification<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        message: impl Fn(ScrollNotification) -> R + 'static,
    ) -> Self {
        let make = crate::callback::handler1(message);
        self.on_notification = Some(Box::new(move |n| Some(make(n))));
        self
    }

    /// The message for the notifications `filter` keeps, and nothing for the others: a
    /// listener that only cares about the end of a scroll sends one message per scroll.
    pub fn on_notification_where(
        mut self,
        filter: impl Fn(ScrollNotification) -> Option<Msg> + 'static,
    ) -> Self {
        self.on_notification = Some(Box::new(filter));
        self
    }

    /// Keeps what this listener hears from the listeners above it, as the reference's
    /// listener does when it answers `true`.
    pub fn stops(mut self, stops: bool) -> Self {
        self.stops = stops;
        self
    }
}

impl<Msg: Clone> Widget<Msg> for ScrollNotificationListener<Msg> {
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

    fn scroll_listener(&self) -> Option<bool> {
        Some(self.stops)
    }

    fn on_scroll_notification(&self, notification: ScrollNotification) -> Option<Msg> {
        self.on_notification.as_ref().and_then(|f| f(notification))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ScrollDirection::*;
    use ScrollPhase::*;

    #[test]
    fn a_drag_starts_turns_moves_and_ends() {
        let mut s = ScrollPhaseState::at((0.0, 0.0));
        assert_eq!(s.step((0.0, 0.0), false, true), vec![]);
        // The finger engages before the content moves.
        assert_eq!(
            s.step((0.0, 0.0), true, false),
            vec![Start { by_user: true }]
        );
        assert_eq!(
            s.step((0.0, 10.0), true, false),
            vec![User(Reverse), Update { delta: (0.0, 10.0) }]
        );
        assert_eq!(
            s.step((0.0, 25.0), true, false),
            vec![Update { delta: (0.0, 15.0) }]
        );
        // Pulled back up: the direction turns.
        assert_eq!(
            s.step((0.0, 20.0), true, false),
            vec![User(Forward), Update { delta: (0.0, -5.0) }]
        );
        // Released into a fling: still moving, nobody pushing.
        assert_eq!(
            s.step((0.0, 12.0), false, false),
            vec![Update { delta: (0.0, -8.0) }]
        );
        // A frame of the fling with no visible movement is not an end.
        assert_eq!(s.step((0.0, 12.0), false, false), vec![]);
        assert_eq!(s.step((0.0, 12.0), false, true), vec![End, User(Idle)]);
        assert_eq!(s.step((0.0, 12.0), false, true), vec![]);
    }

    #[test]
    fn a_glide_starts_and_ends_without_the_user() {
        let mut s = ScrollPhaseState::at((0.0, 0.0));
        assert_eq!(
            s.step((0.0, 40.0), false, false),
            vec![Start { by_user: false }, Update { delta: (0.0, 40.0) }]
        );
        assert_eq!(s.step((0.0, 40.0), false, true), vec![End]);
    }

    /// A listener hears the regions inside it with their depth; one that stops keeps the
    /// inner region from the listener above.
    #[test]
    fn listeners_hear_nested_regions_with_their_depth() {
        use crate::scroll::Axis;
        use crate::{build_ui, Container, Flex, Runtime, SingleChildScrollView};
        use frus_core::Size;

        let page = |stops: bool| {
            ScrollNotificationListener::<()>::new(
                SingleChildScrollView::new()
                    .width(300.0)
                    .height(400.0)
                    .child(
                        Flex::column()
                            .width(300.0)
                            .child(
                                ScrollNotificationListener::new(
                                    SingleChildScrollView::new()
                                        .axis(Axis::Horizontal)
                                        .width(300.0)
                                        .height(100.0)
                                        .child(Container::new().width(900.0).height(100.0)),
                                )
                                .stops(stops),
                            )
                            .child(Container::new().width(300.0).height(2000.0)),
                    ),
            )
        };
        for stops in [false, true] {
            let widget = page(stops);
            let ui = build_ui::<()>(
                &widget,
                Size::new(300.0, 400.0),
                &Runtime::default(),
                &Theme::default(),
            );
            let listeners = ui.scroll_listeners();
            assert_eq!(listeners.len(), 2);
            let (inner, outer) = (listeners[0].id, listeners[1].id);
            let regions = ui.scroll_regions();
            let outer_region = regions
                .iter()
                .find(|a| a.host.is_none())
                .expect("the page")
                .id;
            let inner_region = regions
                .iter()
                .find(|a| a.host == Some(outer_region))
                .expect("the strip")
                .id;
            assert_eq!(ui.scroll_listeners_of(outer_region), vec![(outer, 0)]);
            let heard = ui.scroll_listeners_of(inner_region);
            if stops {
                assert_eq!(heard, vec![(inner, 0)]);
            } else {
                assert_eq!(heard, vec![(inner, 0), (outer, 1)]);
            }
        }
    }

    #[test]
    fn regions_no_longer_listened_are_forgotten() {
        let a = WidgetId::from_u64(1);
        let b = WidgetId::from_u64(2);
        let mut states = HashMap::new();
        step_all(
            &mut states,
            [(a, (0.0, 0.0), false, true), (b, (0.0, 0.0), false, true)],
        );
        assert_eq!(states.len(), 2);
        let out = step_all(&mut states, [(a, (0.0, 5.0), false, true)]);
        assert_eq!(states.len(), 1);
        // Moved this frame, so not yet at rest whatever the runtime says.
        assert_eq!(
            out,
            vec![
                (a, Start { by_user: false }),
                (a, Update { delta: (0.0, 5.0) })
            ]
        );
    }
}

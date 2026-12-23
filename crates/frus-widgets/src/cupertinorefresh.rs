// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoSliverRefreshControl`] — the Apple-style pull to refresh (milestone 993).
//!
//! ```
//! use frus_widgets::{CupertinoSliverRefreshControl, CustomScrollView, ScrollPhysics, SliverList, Text};
//!
//! let _view: CustomScrollView<&'static str> = CustomScrollView::new()
//!     .physics(ScrollPhysics::BOUNCING)
//!     .sliver(CupertinoSliverRefreshControl::new().on_refresh("reload").refreshing(false))
//!     .sliver(SliverList::new(40, 44.0, |i| Text::new(format!("Row {i}"))));
//! ```
//!
//! ## How it differs from [`RefreshIndicator`](crate::RefreshIndicator)
//!
//! The Material indicator is drawn **over** the list. This one is a piece **of** the list:
//! pulling the view past its start opens a gap above the first row, and the control draws
//! in it. Pulled far enough, the gap is held open — the control takes
//! [`indicator_extent`](CupertinoSliverRefreshControl::indicator_extent) of room in the
//! view — for as long as the application says it is working, and closes once it is done.
//!
//! It needs a view that can be pulled past its start: a bouncing one, which is the default
//! under an Apple platform's theme. Under a clamping view it never shows, as the reference's
//! does not.
//!
//! ## Who decides when it is over
//!
//! As with the Material indicator, the application. The message given to
//! [`on_refresh`](CupertinoSliverRefreshControl::on_refresh) is sent once the pull passes the
//! trigger distance, and the control keeps its room for as long as the tree is rebuilt with
//! [`refreshing(true)`](CupertinoSliverRefreshControl::refreshing).

use std::rc::Rc;

use frus_core::animation::Curve;

use crate::cupertinoactivity::CupertinoActivityIndicator;
use crate::widget::Widget;

/// How far the view must be pulled past its start to ask for a refresh, unless told
/// (`refresh.dart:354`).
pub const REFRESH_TRIGGER_PULL_DISTANCE: f32 = 100.0;
/// The room the control keeps while the application works, unless told (`:355`).
pub const REFRESH_INDICATOR_EXTENT: f32 = 60.0;
/// The default indicator's radius (`:21`).
const INDICATOR_RADIUS: f32 = 14.0;
/// The default indicator's distance from the top of the gap (`:22`).
const INDICATOR_MARGIN: f32 = 16.0;
/// What is left of the trigger distance when a closing control is ready for the next pull
/// (`:450`): waiting for the last pixels would make the next pull feel stuck.
const INACTIVE_RESET_FRACTION: f32 = 0.1;

/// Where a [`CupertinoSliverRefreshControl`] is in its cycle (`refresh.dart:187`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum RefreshIndicatorMode {
    /// Nothing pulled, or the last refresh has closed.
    #[default]
    Inactive,
    /// Pulled, but not far enough yet to refresh.
    Drag,
    /// Pulled far enough: the refresh was asked for, and the gap is still more than the
    /// room the control keeps.
    Armed,
    /// The application is working, and the control holds its room.
    Refresh,
    /// The work is over and the gap is closing.
    Done,
}

/// What a [`CupertinoSliverRefreshControl`]'s builder is told each frame it has room.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RefreshControlState {
    /// Where the control is in its cycle.
    pub mode: RefreshIndicatorMode,
    /// The room the control has: the gap the pull opened, and the room it keeps while
    /// working.
    pub pulled_extent: f32,
    /// How far the pull must go to ask for a refresh.
    pub trigger_distance: f32,
    /// The room the control keeps while the application works.
    pub indicator_extent: f32,
}

type RefreshBuild<Msg> = Rc<dyn Fn(RefreshControlState) -> Box<dyn Widget<Msg>>>;

/// **The Apple-style pull to refresh**: a piece of a [`CustomScrollView`](crate::CustomScrollView)
/// that draws in the gap a pull past the view's start opens, and holds that gap open while
/// the application works.
///
/// ```
/// use frus_widgets::{CupertinoSliverRefreshControl, Text};
///
/// let _default: CupertinoSliverRefreshControl<()> = CupertinoSliverRefreshControl::new()
///     .on_refresh(())
///     .refreshing(true);
/// let _own: CupertinoSliverRefreshControl<()> = CupertinoSliverRefreshControl::new()
///     .trigger_distance(120.0)
///     .indicator_extent(50.0)
///     .builder(|state| Box::new(Text::new(format!("{:?}", state.mode))));
/// ```
///
/// Put it first in the view, or after a header that lets the view be pulled past its start
/// in front of it, such as a [`CupertinoSliverNavigationBar`](crate::CupertinoSliverNavigationBar).
pub struct CupertinoSliverRefreshControl<Msg = crate::callback::Callback> {
    pub(crate) trigger: f32,
    pub(crate) extent: f32,
    pub(crate) message: Option<Msg>,
    pub(crate) refreshing: bool,
    pub(crate) build: Option<RefreshBuild<Msg>>,
}

impl<Msg: Clone + 'static> Default for CupertinoSliverRefreshControl<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg: Clone + 'static> CupertinoSliverRefreshControl<Msg> {
    /// A control with the reference's distances and its spinner. Nothing is asked for until
    /// [`on_refresh`](Self::on_refresh) gives it a message.
    pub fn new() -> Self {
        Self {
            trigger: REFRESH_TRIGGER_PULL_DISTANCE,
            extent: REFRESH_INDICATOR_EXTENT,
            message: None,
            refreshing: false,
            build: Some(Rc::new(build_refresh_indicator::<Msg>)),
        }
    }

    /// The message sent once the pull passes the trigger distance.
    #[must_use]
    pub fn on_refresh(mut self, message: impl Into<Msg>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// Whether the application is working: the control keeps its room for as long as this
    /// is `true`.
    #[must_use]
    pub fn refreshing(mut self, refreshing: bool) -> Self {
        self.refreshing = refreshing;
        self
    }

    /// How far the view must be pulled past its start to refresh; 100 unless told. Never
    /// less than the [indicator extent](Self::indicator_extent), nor than 1.
    #[must_use]
    pub fn trigger_distance(mut self, distance: f32) -> Self {
        self.trigger = distance.max(1.0);
        self.extent = self.extent.min(self.trigger);
        self
    }

    /// The room the control keeps while the application works; 60 unless told. Zero closes
    /// the gap at once. Never more than the [trigger distance](Self::trigger_distance).
    #[must_use]
    pub fn indicator_extent(mut self, extent: f32) -> Self {
        self.extent = extent.clamp(0.0, self.trigger);
        self
    }

    /// What is drawn in the gap, in place of the spinner: built each frame the control has
    /// room, from where it is in its cycle and how much room it has.
    #[must_use]
    pub fn builder(
        mut self,
        build: impl Fn(RefreshControlState) -> Box<dyn Widget<Msg>> + 'static,
    ) -> Self {
        self.build = Some(Rc::new(build));
        self
    }

    /// Draws nothing in the gap: the refresh is still asked for.
    #[must_use]
    pub fn no_indicator(mut self) -> Self {
        self.build = None;
        self
    }
}

impl<Msg: Clone + 'static> From<CupertinoSliverRefreshControl<Msg>> for crate::sliver::Sliver<Msg> {
    fn from(control: CupertinoSliverRefreshControl<Msg>) -> Self {
        crate::sliver::Sliver {
            kind: crate::sliver::SliverKind::Refresh(control),
        }
    }
}

/// **The reference's indicator** (`refresh.dart:373`): the spinner 16 below the top of the
/// gap, its ticks appearing one by one as the pull grows, turning once armed, and shrinking
/// away as the gap closes.
pub fn build_refresh_indicator<Msg: Clone + 'static>(
    state: RefreshControlState,
) -> Box<dyn Widget<Msg>> {
    let complete = (state.pulled_extent / state.trigger_distance).clamp(0.0, 1.0);
    let indicator: Box<dyn Widget<Msg>> = match state.mode {
        // The ticks appear one by one while the spinner fades in over the first third of the
        // pull (`:422`: the native control's curve, read off an iOS 13.5 app).
        RefreshIndicatorMode::Drag => {
            let fade = Curve::Interval {
                begin: 0.0,
                end: 0.35,
                inner: Box::new(Curve::ease_in_out()),
            };
            Box::new(crate::Opacity::new(
                fade.transform(complete),
                CupertinoActivityIndicator::partially_revealed(complete).radius(INDICATOR_RADIUS),
            ))
        }
        RefreshIndicatorMode::Armed | RefreshIndicatorMode::Refresh => {
            Box::new(CupertinoActivityIndicator::new().radius(INDICATOR_RADIUS))
        }
        RefreshIndicatorMode::Done => {
            Box::new(CupertinoActivityIndicator::new().radius(INDICATOR_RADIUS * complete))
        }
        RefreshIndicatorMode::Inactive => Box::new(crate::SizedBox::<Msg>::empty()),
    };
    // Held at the top of the gap and centred across it; free to run past the gap's bottom
    // while the gap is still smaller than the spinner.
    Box::new(
        crate::Stack::new().fit(crate::StackFit::Expand).layer(
            crate::Positioned::new(
                crate::Row::new()
                    .main_axis_alignment(crate::Justify::Center)
                    .child_boxed(indicator),
            )
            .start(0.0)
            .end(0.0)
            .top(INDICATOR_MARGIN),
        ),
    )
}

/// What a control keeps from one frame to the next (`refresh.dart:447`).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct RefreshControlMachine {
    pub(crate) mode: RefreshIndicatorMode,
    /// Whether the control holds its room in the view.
    pub(crate) has_layout_extent: bool,
    /// The room the offset was last corrected for: when the room the control holds changes,
    /// the offset moves by as much, so that nothing on screen jumps (`:107`).
    pub(crate) compensation: f32,
    /// When the refresh was asked for: until a frame later, the application has not had
    /// the message, and its `refreshing` flag does not answer it yet.
    pub(crate) asked_at: Option<f32>,
}

impl RefreshControlMachine {
    /// The room the control holds in the view.
    pub(crate) fn layout_extent(&self, extent: f32) -> f32 {
        if self.has_layout_extent {
            extent
        } else {
            0.0
        }
    }

    /// Whether the refresh is still under way: the application says so, or has not yet had
    /// the chance to.
    fn working(&self, refreshing: bool, now: f32) -> bool {
        refreshing || self.asked_at.is_some_and(|at| now <= at)
    }

    /// Steps the machine for a control with `box_extent` of room this frame
    /// (`refresh.dart:474`), and answers whether the refresh is to be asked for now.
    /// Several states can be passed through in one step.
    pub(crate) fn step(
        &mut self,
        box_extent: f32,
        trigger: f32,
        extent: f32,
        has_message: bool,
        refreshing: bool,
        now: f32,
    ) -> bool {
        use RefreshIndicatorMode as M;
        let mut ask = false;
        let mut mode = self.mode;
        loop {
            match mode {
                M::Inactive => {
                    if box_extent <= 0.0 {
                        break;
                    }
                    mode = M::Drag;
                }
                M::Drag => {
                    if box_extent <= 0.0 {
                        mode = M::Inactive;
                    } else if box_extent >= trigger {
                        if has_message {
                            ask = true;
                            self.asked_at = Some(now);
                            self.has_layout_extent = true;
                        }
                        mode = M::Armed;
                    }
                    break;
                }
                M::Armed => {
                    // Armed with nothing asked, or the work already over: straight to done.
                    if self.mode == M::Armed && !self.working(refreshing, now) {
                        self.go_to_done();
                        mode = M::Done;
                        continue;
                    }
                    if box_extent > extent {
                        break;
                    }
                    mode = M::Refresh;
                }
                M::Refresh => {
                    if self.working(refreshing, now) {
                        break;
                    }
                    self.go_to_done();
                    mode = M::Done;
                }
                M::Done => {
                    if box_extent <= trigger * INACTIVE_RESET_FRACTION {
                        mode = M::Inactive;
                    }
                    break;
                }
            }
        }
        self.mode = mode;
        ask
    }

    fn go_to_done(&mut self) {
        self.has_layout_extent = false;
        self.asked_at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RefreshIndicatorMode as M;

    fn stepped(m: &mut RefreshControlMachine, extent: f32, refreshing: bool, now: f32) -> bool {
        m.step(extent, 100.0, 60.0, true, refreshing, now)
    }

    #[test]
    fn a_short_pull_drags_and_goes_back() {
        let mut m = RefreshControlMachine::default();
        assert!(!stepped(&mut m, 0.0, false, 0.0));
        assert_eq!(m.mode, M::Inactive);
        stepped(&mut m, 40.0, false, 0.1);
        assert_eq!(m.mode, M::Drag);
        assert!(!m.has_layout_extent);
        stepped(&mut m, 0.0, false, 0.2);
        assert_eq!(m.mode, M::Inactive);
    }

    #[test]
    fn a_full_pull_asks_once_and_holds_its_room() {
        let mut m = RefreshControlMachine::default();
        stepped(&mut m, 60.0, false, 0.0);
        assert!(stepped(&mut m, 100.0, false, 0.1), "the trigger asks");
        assert_eq!(m.mode, M::Armed);
        assert!(m.has_layout_extent);
        // The application has not had the message yet: still armed, not done.
        assert!(!stepped(&mut m, 120.0, false, 0.1));
        assert_eq!(m.mode, M::Armed);
        // It answers it is working; the gap closes to the kept room.
        assert!(!stepped(&mut m, 80.0, true, 0.2), "asked only once");
        assert_eq!(m.mode, M::Armed);
        stepped(&mut m, 60.0, true, 0.3);
        assert_eq!(m.mode, M::Refresh);
        stepped(&mut m, 60.0, true, 0.4);
        assert_eq!(m.mode, M::Refresh);
        // The work is over: the room is let go and the gap closes.
        stepped(&mut m, 60.0, false, 0.5);
        assert_eq!(m.mode, M::Done);
        assert!(!m.has_layout_extent);
        stepped(&mut m, 30.0, false, 0.6);
        assert_eq!(m.mode, M::Done);
        stepped(&mut m, 9.0, false, 0.7);
        assert_eq!(m.mode, M::Inactive);
    }

    #[test]
    fn an_application_that_does_not_work_goes_straight_to_done() {
        let mut m = RefreshControlMachine::default();
        stepped(&mut m, 110.0, false, 0.0);
        assert_eq!(m.mode, M::Armed);
        stepped(&mut m, 110.0, false, 0.1);
        assert_eq!(m.mode, M::Done);
        assert!(!m.has_layout_extent);
    }

    #[test]
    fn without_a_message_it_arms_and_lets_go() {
        let mut m = RefreshControlMachine::default();
        assert!(!m.step(110.0, 100.0, 60.0, false, false, 0.0));
        assert_eq!(m.mode, M::Armed);
        assert!(!m.has_layout_extent, "nothing is waited for");
        m.step(110.0, 100.0, 60.0, false, false, 0.1);
        assert_eq!(m.mode, M::Done);
    }

    #[test]
    fn a_closing_control_is_ready_again_before_it_is_shut() {
        let mut m = RefreshControlMachine {
            mode: M::Done,
            ..Default::default()
        };
        stepped(&mut m, 10.5, false, 0.0);
        assert_eq!(m.mode, M::Done);
        stepped(&mut m, 10.0, false, 0.1);
        assert_eq!(m.mode, M::Inactive);
    }

    #[test]
    fn the_default_indicator_builds_in_every_mode() {
        for mode in [M::Inactive, M::Drag, M::Armed, M::Refresh, M::Done] {
            let _ = build_refresh_indicator::<()>(RefreshControlState {
                mode,
                pulled_extent: 50.0,
                trigger_distance: 100.0,
                indicator_extent: 60.0,
            });
        }
    }

    #[test]
    fn the_distances_keep_their_order() {
        let c: CupertinoSliverRefreshControl<()> =
            CupertinoSliverRefreshControl::new().trigger_distance(40.0);
        assert_eq!((c.trigger, c.extent), (40.0, 40.0));
        let c: CupertinoSliverRefreshControl<()> =
            CupertinoSliverRefreshControl::new().indicator_extent(500.0);
        assert_eq!(c.extent, 100.0);
    }
}

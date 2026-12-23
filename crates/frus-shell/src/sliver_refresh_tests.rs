// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The Apple-style pull to refresh through the shell (milestone 993): a finger pulling a
//! bouncing list past its start drags the control, past the trigger arms it and asks for
//! the refresh once, the control keeps its room while the application works, and lets it go
//! when the work is over.

use std::cell::RefCell;

use crate::app::testing::Driver;
use crate::{Application, Command};
use frus_widgets::{
    CupertinoSliverRefreshControl, CustomScrollView, Point, RefreshControlState,
    RefreshIndicatorMode, ScrollPhysics, SliverList, Text, Theme, Widget,
};

const W: f32 = 320.0;
const H: f32 = 480.0;

thread_local! {
    /// What the control's builder was last given, frame after frame.
    static SEEN: RefCell<Vec<RefreshControlState>> = const { RefCell::new(Vec::new()) };
}

fn last() -> Option<RefreshControlState> {
    SEEN.with(|seen| seen.borrow().last().copied())
}

fn modes() -> Vec<RefreshIndicatorMode> {
    SEEN.with(|seen| {
        let mut modes: Vec<RefreshIndicatorMode> = Vec::new();
        for state in seen.borrow().iter() {
            if modes.last() != Some(&state.mode) {
                modes.push(state.mode);
            }
        }
        modes
    })
}

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Reload,
    Loaded,
}

struct Feed {
    refreshing: bool,
    reloads: usize,
    /// Whether a reload starts work the application then reports, or is answered at once.
    works: bool,
}

impl Application for Feed {
    type Message = Msg;

    fn update(&mut self, message: Msg) -> Command<Msg> {
        match message {
            Msg::Reload => {
                self.reloads += 1;
                self.refreshing = self.works;
            }
            Msg::Loaded => self.refreshing = false,
        }
        Command::none()
    }

    fn view(&self, _theme: &Theme) -> Box<dyn Widget<Msg>> {
        Box::new(
            CustomScrollView::new()
                .physics(ScrollPhysics::BOUNCING)
                .height(H)
                .sliver(
                    CupertinoSliverRefreshControl::new()
                        .on_refresh(Msg::Reload)
                        .refreshing(self.refreshing)
                        .builder(|state| {
                            SEEN.with(|seen| seen.borrow_mut().push(state));
                            frus_widgets::build_refresh_indicator(state)
                        }),
                )
                .sliver(SliverList::new(40, 44.0, |i| Text::new(format!("Row {i}")))),
        )
    }
}

fn feed(works: bool) -> Driver<Feed> {
    SEEN.with(|seen| seen.borrow_mut().clear());
    let mut d = Driver::new(
        Feed {
            refreshing: false,
            reloads: 0,
            works,
        },
        W,
        H,
    );
    d.run(0.2);
    d
}

/// Pulls from `y` down by `by`, ten pixels a frame, the finger still down at the end.
fn pull(d: &mut Driver<Feed>, y: f32, by: f32) -> Point {
    let mut at = Point::new(W / 2.0, y);
    d.press(at);
    d.frame(1.0 / 60.0);
    let steps = (by / 10.0).ceil() as usize;
    for _ in 0..steps {
        at = Point::new(at.x, at.y + 10.0);
        d.move_to(at);
        d.frame(1.0 / 60.0);
    }
    at
}

#[test]
fn nothing_is_built_before_the_list_is_pulled() {
    let d = feed(true);
    assert_eq!(last(), None, "no room, nothing built");
    assert_eq!(d.app().reloads, 0);
}

#[test]
fn a_short_pull_drags_and_asks_for_nothing() {
    let mut d = feed(true);
    let at = pull(&mut d, 100.0, 60.0);
    let seen = last().expect("the pull opened a gap");
    assert_eq!(seen.mode, RefreshIndicatorMode::Drag);
    assert!(seen.pulled_extent > 0.0 && seen.pulled_extent < 100.0);
    d.release(at);
    d.run(1.5);
    assert_eq!(d.app().reloads, 0, "a short pull asks for nothing");
    // Closed: nothing is built once the gap is shut, so the builder saw only the drag.
    assert_eq!(modes(), vec![RefreshIndicatorMode::Drag]);
}

#[test]
fn a_long_pull_asks_once_and_the_room_is_kept_while_working() {
    let mut d = feed(true);
    let at = pull(&mut d, 60.0, 400.0);
    assert_eq!(d.app().reloads, 1, "asked once, however far the pull went");
    assert!(d.app().refreshing);
    assert!(modes().contains(&RefreshIndicatorMode::Armed));

    // Let go: the gap closes to the room the control keeps, and holds it.
    d.release(at);
    d.run(2.0);
    let seen = last().unwrap();
    assert_eq!(seen.mode, RefreshIndicatorMode::Refresh);
    assert!(
        (seen.pulled_extent - 60.0).abs() < 0.5,
        "the kept room: {}",
        seen.pulled_extent
    );
    d.run(1.0);
    assert_eq!(last().unwrap().mode, RefreshIndicatorMode::Refresh);
    assert_eq!(d.app().reloads, 1);

    // The work is over: the room is let go, and the gap closes.
    d.update(Msg::Loaded);
    d.run(0.05);
    assert_eq!(last().unwrap().mode, RefreshIndicatorMode::Done);
    d.run(2.0);
    let seen = modes();
    assert_eq!(
        seen[..4],
        [
            RefreshIndicatorMode::Drag,
            RefreshIndicatorMode::Armed,
            RefreshIndicatorMode::Refresh,
            RefreshIndicatorMode::Done,
        ],
        "{seen:?}"
    );
    // The last pixels of the gap: ready for the next pull, so built as inactive and, as the
    // reference's machine has it, as a drag while some room is left. Nothing more is asked.
    assert!(
        seen[4..].iter().all(|m| matches!(
            m,
            RefreshIndicatorMode::Inactive | RefreshIndicatorMode::Drag
        )),
        "{seen:?}"
    );
    assert_eq!(d.app().reloads, 1);
}

#[test]
fn a_refresh_answered_at_once_closes_without_holding_room() {
    let mut d = feed(false);
    let at = pull(&mut d, 60.0, 400.0);
    assert_eq!(d.app().reloads, 1);
    d.release(at);
    d.run(2.0);
    let seen = modes();
    assert!(!seen.contains(&RefreshIndicatorMode::Refresh), "{seen:?}");
    assert!(seen.contains(&RefreshIndicatorMode::Done), "{seen:?}");
}

#[test]
fn a_second_pull_after_the_first_closed_asks_again() {
    let mut d = feed(true);
    let at = pull(&mut d, 60.0, 400.0);
    d.release(at);
    d.run(1.0);
    d.update(Msg::Loaded);
    d.run(2.0);
    let at = pull(&mut d, 60.0, 400.0);
    d.release(at);
    d.run(0.5);
    assert_eq!(d.app().reloads, 2);
}

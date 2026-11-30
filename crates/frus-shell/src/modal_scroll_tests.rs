// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Milestone 861: **an open dialog keeps the page behind it still.**
//!
//! The wheel over a dialog's scrim scrolled the page behind it, and so did a finger dragged
//! across the scrim: the shell picks the area to scroll from every scrollable under the
//! pointer, and nothing told it which of them an overlay had covered. Driven here through the
//! shell's frame (`Driver`) and an application's `view`, as a user meets it: the page under the
//! scrim stays where it is, the dialog's own list scrolls, and once the dialog is closed the
//! page scrolls again.

use std::cell::RefCell;

use frus_widgets::{
    component, BuildContext, Callback, Container, Dialog, Drawer, ListView, Model, Point, Rect,
    Scoped, Text, Widget,
};

use crate::app::testing::Driver;
use crate::FrusApp;

#[derive(Default)]
struct Shown {
    open: bool,
    /// Whether a press on the scrim closes the dialog.
    must_answer: bool,
    /// A drawer that closes under a swipe instead of the dialog.
    drawer: bool,
}

thread_local! {
    /// Whether the dialog is open, for the test to change from outside the tree.
    static SHOWN: RefCell<Option<Model<Shown>>> = const { RefCell::new(None) };
}

const WIDTH: f32 = 400.0;
const HEIGHT: f32 = 800.0;

fn driver(open: bool, must_answer: bool) -> Driver<FrusApp> {
    driver_of(Shown {
        open,
        must_answer,
        drawer: false,
    })
}

fn driver_of(shown: Shown) -> Driver<FrusApp> {
    frus_widgets::__use_memory_prefs();
    let shown = Model::new(shown);
    SHOWN.with(|s| *s.borrow_mut() = Some(shown.clone()));
    let app = FrusApp::from_fn(move |_cx| {
        let close = shown.clone();
        let screen = component(move |cx: &BuildContext| {
            let (open, must_answer, drawer) =
                cx.select(|s: &Shown| (s.open, s.must_answer, s.drawer));
            let page = ListView::new(200, 56.0, |i| Text::new(format!("Page row {i}")));
            if drawer {
                let close = close.clone();
                return Box::new(
                    Drawer::new(open)
                        .on_dismiss(Callback::new(move || close.update(|s| s.open = false)))
                        .drag_to_dismiss(true)
                        .panel(Text::new("Drawer"))
                        .body(page),
                ) as Box<dyn Widget>;
            }
            let list = Container::new()
                .width(240.0)
                .height(160.0)
                .child(ListView::new(100, 40.0, |i| {
                    Text::new(format!("Dialog row {i}"))
                }));
            let dialog = Dialog::new(open).child(list);
            let dialog = if must_answer {
                dialog
            } else {
                let close = close.clone();
                dialog.on_dismiss(Callback::new(move || close.update(|s| s.open = false)))
            };
            Box::new(dialog.body(page)) as Box<dyn Widget>
        });
        Box::new(Scoped::new(shown.clone(), screen)) as Box<dyn Widget>
    });
    let mut driver = Driver::new(app, WIDTH, HEIGHT);
    settle(&mut driver);
    driver
}

fn settle(driver: &mut Driver<FrusApp>) {
    for _ in 0..90 {
        driver.frame(1.0 / 60.0);
    }
}

fn set_open(driver: &mut Driver<FrusApp>, open: bool) {
    SHOWN.with(|s| s.borrow().as_ref().unwrap().update(|s| s.open = open));
    settle(driver);
}

/// The page's list: the widest scroll area.
fn page(driver: &Driver<FrusApp>) -> (Rect, f32) {
    let (viewport, (_, y)) = driver
        .offsets()
        .into_iter()
        .max_by(|a, b| a.0.width.total_cmp(&b.0.width))
        .expect("the page's list");
    (viewport, y)
}

/// The dialog's list: the 240-wide scroll area, when the dialog is open.
fn dialog_list(driver: &Driver<FrusApp>) -> Option<(Rect, f32)> {
    driver
        .offsets()
        .into_iter()
        .find(|(viewport, _)| (viewport.width - 240.0).abs() < 1.0)
        .map(|(viewport, (_, y))| (viewport, y))
}

/// On the scrim, far from the dialog's panel, over the page's list.
const ON_SCRIM: Point = Point::new(20.0, 120.0);

fn middle(r: Rect) -> Point {
    Point::new(r.x + r.width * 0.5, r.y + r.height * 0.5)
}

/// One notch of the wheel downwards at `at`, and time for the scroll to get there.
fn wheel_down(driver: &mut Driver<FrusApp>, at: Point) {
    driver.wheel(at, -120.0);
    settle(driver);
}

/// A finger dragged up by `by` from `from`, slowly enough not to fling.
fn drag_up(driver: &mut Driver<FrusApp>, from: Point, by: f32) {
    driver.press(from);
    driver.frame(1.0 / 60.0);
    for step in 1..=10 {
        driver.move_to(Point::new(from.x, from.y - by * step as f32 / 10.0));
        driver.frame(1.0 / 60.0);
    }
    driver.release(Point::new(from.x, from.y - by));
    settle(driver);
}

/// The fixture: with no dialog, the wheel and a finger scroll the page.
#[test]
fn with_no_dialog_the_page_scrolls() {
    let mut d = driver(false, false);
    assert!(dialog_list(&d).is_none(), "no dialog");
    wheel_down(&mut d, ON_SCRIM);
    let (_, after_wheel) = page(&d);
    assert!(
        after_wheel > 0.0,
        "the wheel scrolls the page: {after_wheel}"
    );
    drag_up(&mut d, Point::new(20.0, 600.0), 200.0);
    assert!(page(&d).1 > after_wheel + 50.0, "and so does a finger");
}

/// **The bug**: the wheel and a finger on a dialog's scrim scrolled the page behind it.
#[test]
fn the_page_behind_an_open_dialog_does_not_scroll() {
    for must_answer in [false, true] {
        let mut d = driver(true, must_answer);
        assert!(dialog_list(&d).is_some(), "the dialog is open");
        wheel_down(&mut d, ON_SCRIM);
        assert_eq!(
            page(&d).1,
            0.0,
            "the wheel on the scrim scrolled the page (must answer: {must_answer})"
        );
        drag_up(&mut d, Point::new(20.0, 600.0), 200.0);
        assert_eq!(
            page(&d).1,
            0.0,
            "a finger on the scrim scrolled the page (must answer: {must_answer})"
        );
        // A dialog that must be answered is still open; a press on the other's scrim — the
        // drag's release did not count as one, it moved — leaves it open as well.
        assert!(dialog_list(&d).is_some(), "the dialog is still open");
    }
}

/// The dialog's own list takes the wheel and the finger, and the page behind it stays put.
#[test]
fn the_dialog_s_own_list_still_scrolls() {
    let mut d = driver(true, false);
    let (viewport, start) = dialog_list(&d).expect("the dialog's list");
    assert_eq!(start, 0.0);
    wheel_down(&mut d, middle(viewport));
    let (_, after_wheel) = dialog_list(&d).unwrap();
    assert!(after_wheel > 0.0, "the wheel scrolls the dialog's list");
    let from = Point::new(middle(viewport).x, viewport.y + viewport.height - 10.0);
    drag_up(&mut d, from, 100.0);
    assert!(
        dialog_list(&d).unwrap().1 > after_wheel + 30.0,
        "and so does a finger"
    );
    assert_eq!(page(&d).1, 0.0, "the page did not move");
}

/// Closed again, the dialog leaves the page to the wheel and the finger.
#[test]
fn once_the_dialog_is_closed_the_page_scrolls_again() {
    let mut d = driver(true, false);
    wheel_down(&mut d, ON_SCRIM);
    assert_eq!(page(&d).1, 0.0);
    set_open(&mut d, false);
    assert!(dialog_list(&d).is_none(), "closed, its exit played out");
    wheel_down(&mut d, ON_SCRIM);
    assert!(page(&d).1 > 0.0, "the page scrolls again");
}

/// A press on the scrim of a dialog that must be answered reaches nothing behind it, and a tap
/// on the scrim of the other closes it.
#[test]
fn a_tap_on_the_scrim_closes_only_a_dialog_that_may_be_closed() {
    let mut d = driver(true, true);
    d.press(ON_SCRIM);
    d.release(ON_SCRIM);
    settle(&mut d);
    assert!(dialog_list(&d).is_some(), "it must be answered");
    let mut d = driver(true, false);
    d.press(ON_SCRIM);
    d.release(ON_SCRIM);
    settle(&mut d);
    assert!(dialog_list(&d).is_none(), "the scrim closed it");
}

fn is_open() -> bool {
    SHOWN.with(|s| s.borrow().as_ref().unwrap().with(|s| s.open))
}

/// A drawer that closes under a swipe still does, its scrim over the page notwithstanding: its
/// drag detector is the overlay's own, registered with the page.
#[test]
fn a_drawer_still_closes_under_a_swipe() {
    let mut d = driver_of(Shown {
        open: true,
        must_answer: false,
        drawer: true,
    });
    assert!(is_open());
    // On the panel, dragged towards the edge it lives on.
    drag_left(&mut d, Point::new(200.0, 400.0), 250.0);
    assert!(!is_open(), "the swipe closed it");
}

fn drag_left(driver: &mut Driver<FrusApp>, from: Point, by: f32) {
    driver.press(from);
    driver.frame(1.0 / 60.0);
    for step in 1..=10 {
        driver.move_to(Point::new(from.x - by * step as f32 / 10.0, from.y));
        driver.frame(1.0 / 60.0);
    }
    driver.release(Point::new(from.x - by, from.y));
    settle(driver);
}

/// A mouse dragged across the scrim and let go there closes nothing; a click there does.
#[test]
fn a_mouse_drag_across_the_scrim_closes_nothing() {
    let mut d = driver(true, false);
    d.press_mouse(ON_SCRIM);
    d.move_mouse(Point::new(ON_SCRIM.x, ON_SCRIM.y + 200.0));
    d.release_mouse(Point::new(ON_SCRIM.x, ON_SCRIM.y + 200.0));
    settle(&mut d);
    assert!(is_open(), "a drag is not a click");
    d.press_mouse(ON_SCRIM);
    d.release_mouse(ON_SCRIM);
    settle(&mut d);
    assert!(!is_open(), "a click closes it");
}

/// A finger already scrolling the page when a dialog opens over it — a long press on a row
/// that opens one — stops scrolling it.
#[test]
fn a_scroll_under_way_stops_when_a_dialog_opens_over_it() {
    let mut d = driver(false, false);
    let from = Point::new(20.0, 600.0);
    d.press(from);
    d.frame(1.0 / 60.0);
    for step in 1..=4 {
        d.move_to(Point::new(from.x, from.y - 20.0 * step as f32));
        d.frame(1.0 / 60.0);
    }
    let before = page(&d).1;
    assert!(before > 20.0, "the finger is scrolling the page: {before}");
    SHOWN.with(|s| s.borrow().as_ref().unwrap().update(|s| s.open = true));
    for _ in 0..30 {
        d.frame(1.0 / 60.0);
    }
    assert!(dialog_list(&d).is_some(), "the dialog opened");
    let held = page(&d).1;
    for step in 1..=10 {
        d.move_to(Point::new(from.x, from.y - 80.0 - 30.0 * step as f32));
        d.frame(1.0 / 60.0);
    }
    d.release(Point::new(from.x, from.y - 380.0));
    settle(&mut d);
    assert!(
        (page(&d).1 - held).abs() < 1.0,
        "the page went on scrolling under the dialog: {held} then {}",
        page(&d).1
    );
    assert!(is_open(), "and the release closed nothing");
}

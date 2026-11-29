// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Milestone 857: a frame takes the layout fingerprint of each component that was not built
//! as it was, and asks each kept component whether its nodes' interaction state moved by
//! reading which widgets' state changed, not by asking every node. Checked through the shell's
//! own frame against the same frame laid out and painted from nothing.

use std::cell::RefCell;

use frus_widgets::{
    component, BuildContext, Callback, Column, Container, ListTile, Scaffold,
    SingleChildScrollView, Switch, UseState, Widget,
};

use crate::app::testing::Driver;
use crate::FrusApp;

thread_local! {
    /// The count of each row, to change one from the test as a handler would.
    static COUNTS: RefCell<Vec<UseState<u32>>> = const { RefCell::new(Vec::new()) };
}

/// A row with a state of its own. Its count is in its title, and from 2 on it grows a box
/// under its tile, so a change of state can change its height.
fn row(index: usize) -> Box<dyn Widget> {
    Box::new(component(move |cx: &BuildContext| {
        let count = cx.use_state(|| 0u32);
        COUNTS.with(|all| {
            let mut all = all.borrow_mut();
            if all.len() <= index {
                all.resize(index + 1, count.clone());
            }
            all[index] = count.clone();
        });
        let tapped = count.clone();
        let mut column = Column::new().child(
            ListTile::new()
                .on_tap(Callback::new(move || tapped.update(|n| *n += 1)))
                .title(format!("Conversation {index} ({})", count.get()))
                .subtitle(format!(
                    "The last message of conversation {index}, long enough to wrap \
                     onto a second line when the window is narrow"
                ))
                .trailing(Switch::new(index.is_multiple_of(3))),
        );
        if count.get() >= 2 {
            column = column.child(Container::new().height(30.0 * count.get() as f32));
        }
        Box::new(column) as Box<dyn Widget>
    }))
}

fn screen_of(rows: usize) -> FrusApp {
    FrusApp::from_fn(move |_cx| {
        let mut list = Column::new();
        for index in 0..rows {
            list = list.child(row(index));
        }
        Box::new(Scaffold::new().body(SingleChildScrollView::new().child(list)))
    })
}

fn bump(index: usize) -> Callback {
    Callback::new(move || {
        COUNTS.with(|all| {
            if let Some(count) = all.borrow().get(index) {
                count.update(|n| *n += 1);
            }
        })
    })
}

fn settled_with(rows: usize) -> Driver<FrusApp> {
    COUNTS.with(|all| all.borrow_mut().clear());
    frus_widgets::__use_memory_prefs();
    let mut driver = Driver::new(screen_of(rows), 400.0, 800.0);
    for _ in 0..30 {
        driver.frame(1.0 / 60.0);
    }
    driver
}

/// Forgets every kept layout, fingerprint and paint, builds the frame again from nothing, and
/// says whether it is the frame that was shown.
fn is_the_frame(driver: &mut Driver<FrusApp>) -> bool {
    let kept = driver.frame_digest();
    driver.forget_layout();
    driver.forget_paint();
    driver.frame(1.0 / 60.0);
    let fresh = driver.frame_digest();
    if kept != fresh {
        eprintln!("kept:\n{kept}\nfresh:\n{fresh}");
    }
    kept == fresh
}

fn shows(driver: &Driver<FrusApp>, text: &str) -> bool {
    driver.texts().iter().any(|(shown, _)| shown == text)
}

/// **One row's state changes among forty**: the other rows' fingerprints are taken as they
/// were, and the frame is the one built from nothing.
#[test]
fn one_row_changes_and_the_others_keep_their_fingerprints() {
    let mut driver = settled_with(40);
    driver.update(bump(7));
    driver.frame(1.0 / 60.0);
    let (kept, taken) = driver.layout_prints();
    assert!(shows(&driver, "Conversation 7 (1)"), "{:?}", driver.texts());
    assert!(
        kept >= 39,
        "the rows not built are kept: {kept} kept, {taken} taken"
    );
    assert!(
        taken <= 10,
        "what was built, and the path to it: {kept} kept, {taken} taken"
    );
    assert!(is_the_frame(&mut driver));
}

/// **A row that grows** moves the kept rows below it.
#[test]
fn a_row_that_grows_moves_the_kept_rows_below() {
    let mut driver = settled_with(30);
    for _ in 0..3 {
        driver.update(bump(4));
        driver.frame(1.0 / 60.0);
    }
    assert!(shows(&driver, "Conversation 4 (3)"));
    assert!(is_the_frame(&mut driver));
}

/// **A new theme** reaches the kept rows' layout.
#[test]
fn a_new_theme_reaches_kept_fingerprints() {
    let mut driver = settled_with(20);
    driver.update(bump(2));
    driver.frame(1.0 / 60.0);
    frus_widgets::host::app().set_theme_mode(frus_widgets::ThemeMode::Dark);
    for _ in 0..30 {
        driver.frame(1.0 / 60.0);
    }
    let dark = is_the_frame(&mut driver);
    frus_widgets::host::app().set_theme_mode(frus_widgets::ThemeMode::System);
    assert!(dark);
}

/// **A narrower window** — new constraints and a new surface — wraps the kept rows anew.
#[test]
fn a_narrower_window_wraps_kept_rows_anew() {
    let mut driver = settled_with(20);
    driver.update(bump(3));
    driver.frame(1.0 / 60.0);
    driver.resize(240.0, 800.0);
    driver.frame(1.0 / 60.0);
    assert!(is_the_frame(&mut driver));
    driver.update(bump(9));
    driver.frame(1.0 / 60.0);
    assert!(is_the_frame(&mut driver));
}

/// **The reader's font size** reaches the kept rows' measurements.
#[test]
fn a_new_text_size_reaches_kept_fingerprints() {
    let mut driver = settled_with(20);
    driver.update(bump(3));
    driver.frame(1.0 / 60.0);
    driver.set_text_scale(1.3);
    driver.frame(1.0 / 60.0);
    assert!(is_the_frame(&mut driver));
    driver.update(bump(5));
    driver.frame(1.0 / 60.0);
    assert!(is_the_frame(&mut driver));
}

/// **A press on a kept row** is seen through the log of changed states: the row is painted
/// with its press, and painted back once it is let go.
#[test]
fn a_press_on_a_kept_row_is_seen() {
    let mut driver = settled_with(20);
    driver.update(bump(1));
    driver.frame(1.0 / 60.0);
    let at = driver
        .texts()
        .into_iter()
        .find(|(t, _)| t == "Conversation 6 (0)")
        .map(|(_, r)| frus_widgets::Point::new(r.x + 4.0, r.y + r.height * 0.5))
        .expect("row 6 is shown");
    driver.press(at);
    for _ in 0..30 {
        driver.frame(1.0 / 60.0);
    }
    assert!(is_the_frame(&mut driver), "while held");
    driver.release(at);
    for _ in 0..30 {
        driver.frame(1.0 / 60.0);
    }
    assert!(shows(&driver, "Conversation 6 (1)"));
    assert!(is_the_frame(&mut driver), "let go");
}

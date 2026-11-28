// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Milestone 859: **what preparing an open overlay costs a frame.**
//!
//! Since milestone 854 the overlays' components are built before an overlay is laid out
//! (`build_deferred_at` in `process_overlays`), on every frame the overlay is drawn. Nothing
//! is built again when nothing changed, but the content is walked. This measures that walk
//! against the whole frame, with a dialog of a hundred rows open, each row a component that
//! reads a model in scope.
//!
//! `cargo test -p frus-widgets --release --lib overlay_cost -- --ignored --nocapture`

use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::{
    build_deferred, build_ui, component, BuildContext, Button, Column, Container, Dialog, Model,
    Row, Runtime, Scoped, Size, Text, Theme, Widget,
};

thread_local! {
    /// The time `process_overlays` spent preparing overlays (`build_deferred_at`) on this
    /// thread, summed.
    pub(super) static OVERLAY_PREP: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

#[derive(Default)]
struct Cart {
    items: u32,
}

fn page(rows: usize, model: &Model<Cart>) -> Box<dyn Widget> {
    let mut list = Column::new();
    for i in 0..rows {
        list = list.child(component(move |cx: &BuildContext| {
            let n = cx.select(|c: &Cart| c.items);
            Box::new(
                Row::new()
                    .child(Text::new(format!("Row {i}: {n} items")))
                    .child(Button::new("Add")),
            ) as Box<dyn Widget>
        }));
    }
    Box::new(Scoped::new(
        model.clone(),
        Column::new().child(Text::new("Page")).child(
            Dialog::new(true)
                .child(list)
                .body(Container::new().width(100.0).height(40.0)),
        ),
    ))
}

/// One frame as the shell runs it: the build, then the layout and paint.
fn frame(runtime: &Runtime, root: &dyn Widget, theme: &Theme) {
    runtime.states.begin_build();
    build_deferred(root, theme, runtime);
    let _ = build_ui(root, Size::new(800.0, 2400.0), runtime, theme);
    runtime.states.end_frame();
}

/// The frame's time and the overlay preparation's, averaged over `frames`, in microseconds.
fn measure(rows: usize, frames: u32) -> (f64, f64) {
    let runtime = Runtime::default();
    let theme = Theme::default();
    let model = Model::new(Cart::default());
    let root = page(rows, &model);
    for _ in 0..20 {
        frame(&runtime, root.as_ref(), &theme);
    }
    OVERLAY_PREP.with(|t| t.set(Duration::ZERO));
    let started = Instant::now();
    for _ in 0..frames {
        frame(&runtime, root.as_ref(), &theme);
    }
    let total = started.elapsed().as_secs_f64() * 1e6 / f64::from(frames);
    let prep = OVERLAY_PREP.with(Cell::get).as_secs_f64() * 1e6 / f64::from(frames);
    (total, prep)
}

/// The numbers, printed. Ignored by default: a measurement, not a check (its numbers depend
/// on the machine and the build).
#[test]
#[ignore = "a measurement: run with --release --ignored --nocapture"]
fn overlay_cost_of_preparing_an_open_dialog() {
    for rows in [10, 100, 300] {
        let (total, prep) = measure(rows, 200);
        println!(
            "dialog of {rows} rows: frame {total:.0} us, overlay preparation {prep:.1} us \
             ({:.2}% of the frame)",
            prep / total * 100.0
        );
    }
}

/// **The preparation is measured at all**: an open dialog's is not nothing, and is less
/// than the frame it is part of. (The numbers themselves are the ignored test's.)
#[test]
fn the_preparation_of_an_open_overlay_is_part_of_its_frame() {
    let (total, prep) = measure(10, 3);
    assert!(prep > 0.0, "the dialog was prepared");
    assert!(prep < total, "{prep} of {total}");
}

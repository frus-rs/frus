// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Milestone 859: **what preparing an open overlay costs a frame.**
//!
//! Since milestone 854 the overlays' components are built before an overlay is laid out
//! (`build_deferred_at` in `process_overlays`). Nothing is built again when nothing changed,
//! but the content is walked, and that walk was about a third of a frame with a dialog of
//! rows open. Since milestone 859 it is done on the frames that rebuild, and on the others
//! only for content not prepared yet (`StateStore::overlay_needs_build`).
//!
//! `cargo test -p frus-widgets --release --lib overlay_cost -- --include-ignored --nocapture`

use std::cell::Cell;
use std::rc::Rc;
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

/// A page with a dialog open over it, whose panel holds `rows` rows, each a component reading
/// the cart in scope. `built` counts the rows' builds; each row keeps a state of its own
/// (`use_state`), made once.
fn page(rows: usize, model: &Model<Cart>, built: &Rc<Cell<u32>>) -> Box<dyn Widget> {
    let mut list = Column::new();
    for i in 0..rows {
        let built = built.clone();
        list = list.child(component(move |cx: &BuildContext| {
            built.set(built.get() + 1);
            let n = cx.select(|c: &Cart| c.items);
            let made = cx.use_state(|| i);
            Box::new(
                Row::new()
                    .child(Text::new(format!("Row {}: {n} items", made.get())))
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

/// A frame that rebuilds, as the shell runs one: the build, then the layout and paint.
fn build_frame(runtime: &Runtime, root: &dyn Widget, theme: &Theme) {
    runtime.states.begin_build();
    build_deferred(root, theme, runtime);
    let _ = build_ui(root, Size::new(800.0, 2400.0), runtime, theme);
    runtime.states.end_frame();
}

/// A frame that only lays out and paints again (an animation, a scroll, the pointer).
fn layout_frame(runtime: &Runtime, root: &dyn Widget, theme: &Theme) {
    let _ = build_ui(root, Size::new(800.0, 2400.0), runtime, theme);
    runtime.states.end_frame();
}

/// The frame's time and the overlay preparation's, averaged over `frames`, in microseconds.
fn measure(rows: usize, frames: u32, rebuild: bool) -> (f64, f64) {
    let runtime = Runtime::default();
    let theme = Theme::default();
    let model = Model::new(Cart::default());
    let root = page(rows, &model, &Rc::default());
    for _ in 0..20 {
        build_frame(&runtime, root.as_ref(), &theme);
    }
    OVERLAY_PREP.with(|t| t.set(Duration::ZERO));
    let started = Instant::now();
    for _ in 0..frames {
        if rebuild {
            build_frame(&runtime, root.as_ref(), &theme);
        } else {
            layout_frame(&runtime, root.as_ref(), &theme);
        }
    }
    let total = started.elapsed().as_secs_f64() * 1e6 / f64::from(frames);
    let prep = OVERLAY_PREP.with(Cell::get).as_secs_f64() * 1e6 / f64::from(frames);
    (total, prep)
}

/// The numbers, printed. Ignored by default: a measurement, not a check (its numbers depend
/// on the machine and the build).
#[test]
#[ignore = "a measurement: run with --release --include-ignored --nocapture"]
fn overlay_cost_of_preparing_an_open_dialog() {
    for rows in [10, 100, 300] {
        for (rebuild, what) in [(true, "rebuilding"), (false, "layout only")] {
            let (total, prep) = measure(rows, 200, rebuild);
            println!(
                "dialog of {rows} rows, frames {what}: frame {total:.0} us, overlay preparation \
                 {prep:.1} us ({:.2}% of the frame)",
                prep / total * 100.0
            );
        }
    }
}

/// **A frame that rebuilds prepares the open overlay; one that only lays out does not**, and
/// nothing is lost by it: the rows' states live on through the frames that skip it (no sweep
/// runs there), and a change of the model is built at the next rebuild, in the overlay.
#[test]
fn an_open_overlay_is_prepared_on_the_frames_that_rebuild() {
    let runtime = Runtime::default();
    let theme = Theme::default();
    let model = Model::new(Cart::default());
    let built = Rc::new(Cell::new(0));
    let root = page(3, &model, &built);
    build_frame(&runtime, root.as_ref(), &theme);
    assert_eq!(built.get(), 3, "each row built once");

    OVERLAY_PREP.with(|t| t.set(Duration::ZERO));
    build_frame(&runtime, root.as_ref(), &theme);
    assert!(
        OVERLAY_PREP.with(Cell::get) > Duration::ZERO,
        "a rebuild prepares the overlay"
    );

    OVERLAY_PREP.with(|t| t.set(Duration::ZERO));
    for _ in 0..5 {
        layout_frame(&runtime, root.as_ref(), &theme);
    }
    assert_eq!(
        OVERLAY_PREP.with(Cell::get),
        Duration::ZERO,
        "frames that only lay out leave it alone"
    );
    assert_eq!(built.get(), 3, "nothing was built meanwhile");

    // The model changes: the next rebuild builds the rows that read it, in the overlay, and
    // they find the state each made at first (not swept, not made again).
    model.update(|c| c.items = 7);
    build_frame(&runtime, root.as_ref(), &theme);
    assert_eq!(built.get(), 6, "the three readers were built again");
    let ui = build_ui(root.as_ref(), Size::new(800.0, 2400.0), &runtime, &theme);
    runtime.states.end_frame();
    let texts: Vec<String> = ui
        .scene()
        .primitives()
        .iter()
        .filter_map(|p| match p {
            frus_core::Primitive::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    for i in 0..3 {
        assert!(
            texts.iter().any(|t| *t == format!("Row {i}: 7 items")),
            "row {i} kept its state and shows the change: {texts:?}"
        );
    }
}

/// **The preparation is measured at all**: an open dialog's is not nothing, and is less
/// than the frame it is part of. (The numbers themselves are the ignored test's.)
#[test]
fn the_preparation_of_an_open_overlay_is_part_of_its_frame() {
    let (total, prep) = measure(10, 3, true);
    assert!(prep > 0.0, "the dialog was prepared");
    assert!(prep < total, "{prep} of {total}");
}

/// An overlay's panel whose children the test replaces between two frames, the panel staying
/// where it is: content made again at the address the last one had, as a row a list builds
/// every frame, or a bar closed and opened again, can be.
struct Panel {
    kids: std::cell::UnsafeCell<Vec<Box<dyn Widget>>>,
}

/// The panel, as the overlay shows it.
struct PanelView(Rc<Panel>);

impl Widget for PanelView {
    fn style(&self) -> frus_layout::Style {
        frus_layout::Style::default()
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        // SAFETY: the test replaces the children between two frames only, when nothing
        // borrowed from the tree is alive.
        unsafe { &*self.0.kids.get() }
    }
    fn paint(&self, _: frus_core::Rect, _: crate::Status, _: &Theme, _: &mut frus_core::Scene) {}
    fn on_click(&self) -> Option<crate::callback::Callback> {
        None
    }
}

/// A widget showing `kids[1]` over the page, centred, `kids[0]` where it stands.
struct Host {
    kids: Vec<Box<dyn Widget>>,
}

impl Widget for Host {
    fn style(&self) -> frus_layout::Style {
        frus_layout::Style::default()
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.kids
    }
    fn paint(&self, _: frus_core::Rect, _: crate::Status, _: &Theme, _: &mut frus_core::Scene) {}
    fn on_click(&self) -> Option<crate::callback::Callback> {
        None
    }
    fn overlay(&self) -> Option<(&dyn Widget, crate::Placement)> {
        Some((self.kids[1].as_ref(), crate::Placement::Center))
    }
}

/// **Content made again at the address of the content prepared is built** on a frame that
/// only lays out: it holds components no walk has built, which the layout would read (a
/// panic in a debug build, an empty fingerprint in a release one, milestone 854).
#[test]
fn fresh_content_at_the_address_of_prepared_content_is_built() {
    let runtime = Runtime::default();
    let theme = Theme::default();
    let model = Model::new(Cart { items: 4 });
    let built = Rc::new(Cell::new(0));
    let reader = |built: &Rc<Cell<u32>>| -> Box<dyn Widget> {
        let built = built.clone();
        Box::new(component(move |cx: &BuildContext| {
            built.set(built.get() + 1);
            let n = cx.select(|c: &Cart| c.items);
            Box::new(Text::new(format!("Reader: {n}"))) as Box<dyn Widget>
        }))
    };
    let panel = Rc::new(Panel {
        kids: std::cell::UnsafeCell::new(vec![reader(&built)]),
    });
    let root: Box<dyn Widget> = Box::new(Scoped::new(
        model.clone(),
        Host {
            kids: vec![
                Box::new(Text::new("Page")),
                Box::new(PanelView(panel.clone())),
            ],
        },
    ));
    build_frame(&runtime, root.as_ref(), &theme);
    layout_frame(&runtime, root.as_ref(), &theme);
    assert_eq!(built.get(), 1, "built once, by the rebuild");

    // The panel's reader is made again, the panel staying where it was: same address, a
    // component never built.
    // SAFETY: between two frames, nothing borrowed from the tree is alive.
    unsafe { *panel.kids.get() = vec![reader(&built)] };
    OVERLAY_PREP.with(|t| t.set(Duration::ZERO));
    let ui = build_ui(root.as_ref(), Size::new(800.0, 600.0), &runtime, &theme);
    runtime.states.end_frame();
    assert!(
        OVERLAY_PREP.with(Cell::get) > Duration::ZERO,
        "the fresh content was prepared"
    );
    assert_eq!(built.get(), 2, "and its reader built");
    let shown = ui
        .scene()
        .primitives()
        .iter()
        .any(|p| matches!(p, frus_core::Primitive::Text { text, .. } if text == "Reader: 4"));
    assert!(shown, "the reader shows the page's cart");
}

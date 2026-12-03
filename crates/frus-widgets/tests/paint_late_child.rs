// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Cross-platform guards for the layout/paint paths behind two bugs seen on an Android
//! device (audit T-01, T-02):
//!
//! - a bare `Text` appended as a late child of a `Column` inside a
//!   `SingleChildScrollView` did not paint, while a `Card` in the same slot did;
//! - a long `Text` inside a `Card` overflowed horizontally instead of wrapping.
//!
//! **Both are green here**: the desktop/offscreen pipeline lays out and paints them
//! correctly, through the very frame-to-frame caches the shell uses (the two builds
//! share one `Runtime`). That is the point of these tests — they pin the correct
//! cross-platform behaviour so a future fix to the **Android** layout/text-measurement
//! path (where the bugs actually live) cannot regress it. They are guards, not a
//! reproduction: the device bug needs the device.

use std::cell::RefCell;
use std::rc::Rc;

use frus_core::{Primitive, Size};
use frus_widgets::{
    build_deferred, build_ui, Card, Container, Flex, Runtime, SingleChildScrollView, State,
    StateContext, StateHandle, StatefulWidget, Text, Theme, Ui, Widget,
};

type Msg = ();

/// A scrollable column of `labels`, each a bare `Text` — the device scenario.
fn scrolled_column(labels: &[&str]) -> SingleChildScrollView<Msg> {
    let mut column = Flex::<Msg>::column();
    for label in labels {
        column = column.child(Text::new(*label));
    }
    SingleChildScrollView::new().child(column)
}

/// Does the scene carry a `Text` primitive whose words contain `needle`, drawn inside
/// the `height`-tall viewport (top edge above the bottom, so not clipped away)?
fn text_is_painted(scene: &frus_core::Scene, needle: &str, height: f32) -> bool {
    scene.primitives().iter().any(|p| match p {
        Primitive::Text { text, position, .. } => {
            text.contains(needle) && position.y < height && position.y >= -0.5
        }
        _ => false,
    })
}

#[test]
fn a_late_bare_text_child_of_a_scrolled_column_paints() {
    let size = Size::new(400.0, 800.0);
    let theme = Theme::default();
    let rt = Runtime::default();

    // Frame 1: two children, measured and cached.
    let first = scrolled_column(&["alpha", "beta"]);
    let ui1 = build_ui(&first, size, &rt, &theme);
    assert!(
        text_is_painted(ui1.scene(), "alpha", size.height),
        "sanity: the first child paints on frame 1"
    );

    // Frame 2 (same Runtime): a third bare Text is appended — the late child.
    let second = scrolled_column(&["alpha", "beta", "LATECHILD"]);
    let ui2 = build_ui(&second, size, &rt, &theme);

    assert!(
        text_is_painted(ui2.scene(), "alpha", size.height),
        "the existing children still paint on frame 2"
    );
    assert!(
        text_is_painted(ui2.scene(), "LATECHILD", size.height),
        "the late bare Text child must paint, but its primitive is missing or clipped away"
    );
}

// ---- The faithful scenario: a real component grows its Column via set_state ----
// This is what the device hit: a StatefulWidget whose build() adds a bare Text to a
// scrolled Column after set_state. The component is a paint-cache boundary
// (`Lock::Built`), so the two frames exercise the component cache path the plain
// tree above does not.

type Captured = Rc<RefCell<Option<StateHandle<GrowerState>>>>;

/// A component whose scrolled Column grows by one bare Text once `extra` is set.
struct Grower {
    out: Captured,
}

struct GrowerState {
    out: Captured,
    extra: bool,
}

impl StatefulWidget for Grower {
    type State = GrowerState;
    fn create_state(&self) -> GrowerState {
        GrowerState {
            out: self.out.clone(),
            extra: false,
        }
    }
}

impl State for GrowerState {
    type Widget = Grower;
    fn init_state(&mut self, cx: &StateContext<Self>) {
        *self.out.borrow_mut() = Some(cx.handle());
    }
    fn build(&self, _cx: &StateContext<Self>) -> Box<dyn Widget> {
        let mut column = Flex::column()
            .child(Text::new("alpha"))
            .child(Text::new("beta"));
        if self.extra {
            column = column.child(Text::new("LATECHILD"));
        }
        Box::new(SingleChildScrollView::new().child(column))
    }
}

fn build_scene<'a>(
    rt: &'a Runtime,
    root: &'a dyn Widget,
    size: Size,
    theme: &Theme,
) -> Ui<frus_widgets::Callback> {
    rt.states.begin_build();
    build_deferred(root, theme, rt);
    let ui = build_ui(root, size, rt, theme);
    rt.states.end_frame();
    ui
}

#[test]
fn a_component_that_grows_its_scrolled_column_paints_the_new_child() {
    let size = Size::new(400.0, 800.0);
    let theme = Theme::default();
    let rt = Runtime::default();
    let out: Captured = Rc::new(RefCell::new(None));

    let root = Grower { out: out.clone() }.into_widget();

    // Frame 1: two children; the component mounts and captures its handle.
    let ui1 = build_scene(&rt, &root, size, &theme);
    assert!(
        text_is_painted(ui1.scene(), "alpha", size.height),
        "sanity: the component paints its first child on frame 1"
    );

    // The component grows itself, exactly as a handler would.
    out.borrow()
        .as_ref()
        .expect("mounted")
        .set_state(|s| s.extra = true);

    // Frame 2: the late bare Text must appear.
    let ui2 = build_scene(&rt, &root, size, &theme);
    assert!(
        text_is_painted(ui2.scene(), "alpha", size.height),
        "the existing children still paint after the component rebuilds"
    );
    assert!(
        text_is_painted(ui2.scene(), "LATECHILD", size.height),
        "a component that grows its scrolled Column by one bare Text must paint it"
    );
}

// ---- T-02: a Card must constrain its child's width so long text wraps ----
// On device a long Text in a Card overflowed horizontally ("RIGHT OVERFLOWED BY 222
// PIXELS") instead of wrapping: the Card handed its single child an unbounded main
// axis, so the Text never saw a max width.

const LONG: &str =
    "This is a deliberately long single line of text that is far wider than the card \
     it sits in and must wrap onto several lines instead of running off the edge.";

/// The wrap width (`max_width`) and `soft_wrap` of the first `Text` primitive whose
/// words contain `needle`.
fn text_wrap(scene: &frus_core::Scene, needle: &str) -> Option<(Option<f32>, bool)> {
    scene.primitives().iter().find_map(|p| match p {
        Primitive::Text {
            text,
            max_width,
            soft_wrap,
            ..
        } if text.contains(needle) => Some((*max_width, *soft_wrap)),
        _ => None,
    })
}

#[test]
fn a_card_constrains_a_long_text_child_so_it_wraps() {
    let size = Size::new(600.0, 400.0);
    let theme = Theme::default();
    let rt = Runtime::default();

    // A card in a 200px-wide slot: its content box is narrower than the text's natural
    // width, so the text must be told to wrap at the card's inner width.
    let card_width = 200.0_f32;
    let root = Container::<Msg>::new()
        .width(card_width)
        .child(Card::new().child(Text::new(LONG)));
    let ui = build_ui(&root, size, &rt, &theme);

    let (max_width, soft_wrap) =
        text_wrap(ui.scene(), "deliberately").expect("the long text is painted");
    assert!(
        matches!(max_width, Some(w) if w <= card_width),
        "the card must bound its child's wrap width to its own, got max_width={max_width:?} \
         (None/too-wide = the text runs off the card instead of wrapping)"
    );
    assert!(soft_wrap, "the bounded text must actually wrap");
}

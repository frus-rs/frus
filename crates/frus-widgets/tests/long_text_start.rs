// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Device finding 2026-12-04 (audit T-01/T-02): a LONG bare `Text` added as a **late**
//! child of a scrolled `Column` did not paint on an Android device, while a short late
//! child did, and the long *first* child did. The trigger is the combination — a child
//! that is both **late** (added on a later frame, through the frame-to-frame caches) and
//! **wrapping** (long enough to take a `max_width`).
//!
//! These guards pin the correct cross-platform behaviour: the long text must be painted,
//! on screen, and bounded to the viewport width so it wraps rather than running off the
//! edge. They exercise the same `Runtime` across two frames, as the shell does.

use std::cell::RefCell;
use std::rc::Rc;

use frus_core::{Primitive, Rect, Size};
use frus_widgets::{
    build_deferred, build_ui, Align, Column, Runtime, SingleChildScrollView, State, StateContext,
    StateHandle, StatefulWidget, Text, Theme, Ui, Widget,
};

type Msg = ();

const LONG: &str = "No answer was waited for. This line is deliberately long so it must wrap \
    onto several lines instead of running off the right edge of the scrolling column on a \
    narrow phone.";

/// The position and wrap width of the first `Text` primitive whose words contain `needle`.
fn long_text(scene: &frus_core::Scene) -> Option<(frus_core::Point, Option<f32>)> {
    scene.primitives().iter().find_map(|p| match p {
        Primitive::Text {
            text,
            position,
            max_width,
            ..
        } if text.contains("deliberately long") => Some((*position, *max_width)),
        _ => None,
    })
}

#[test]
fn a_long_bare_text_under_align_start_in_a_scroll_is_painted_on_screen() {
    let size = Size::new(400.0, 800.0);
    let theme = Theme::default();
    let rt = Runtime::default();

    let root = SingleChildScrollView::<Msg>::new().child(
        Column::<Msg>::new()
            .cross_axis_alignment(Align::Start)
            .child(Text::new("Short title"))
            .child(Text::new(LONG)),
    );
    let ui = build_ui(&root, size, &rt, &theme);

    let (pos, max_width) =
        long_text(ui.scene()).expect("the long bare text must be painted at all");
    assert!(
        pos.x >= -0.5 && pos.x < size.width,
        "the long text must start on screen, got x={}",
        pos.x
    );
    assert!(
        pos.y >= -0.5 && pos.y < size.height,
        "the long text must be within the viewport, got y={}",
        pos.y
    );
    assert!(
        matches!(max_width, Some(w) if w <= size.width + 0.5),
        "the long text must be bounded to the viewport width so it wraps, got {max_width:?}"
    );
}

// ---- The faithful device scenario: a component grows its scrolled Column by a LONG
// wrapping bare Text on a later frame (the dio cancel page after Cancel). ----

type Captured = Rc<RefCell<Option<StateHandle<GrowerState>>>>;

/// A component whose scrolled Column grows by one long bare Text once `extra` is set.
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
        let mut column = Column::new()
            .cross_axis_alignment(Align::Start)
            .child(Text::new("Waiting for the server…"));
        if self.extra {
            column = column.child(Text::new(LONG));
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
fn a_component_that_grows_its_scrolled_column_by_a_long_text_paints_it_wrapped() {
    let size = Size::new(400.0, 800.0);
    let theme = Theme::default();
    let rt = Runtime::default();
    let out: Captured = Rc::new(RefCell::new(None));

    let root = Grower { out: out.clone() }.into_widget();

    // Frame 1: one short child; the component mounts and captures its handle.
    let ui1 = build_scene(&rt, &root, size, &theme);
    assert!(
        long_text(ui1.scene()).is_none(),
        "sanity: the long text is not present before the component grows"
    );

    // The component grows itself, exactly as the Cancel handler does.
    out.borrow()
        .as_ref()
        .expect("mounted")
        .set_state(|s| s.extra = true);

    // Frame 2: the late LONG bare Text must appear, on screen, and wrapped.
    let ui2 = build_scene(&rt, &root, size, &theme);
    let (pos, max_width) = long_text(ui2.scene())
        .expect("the late long bare Text must paint, but its primitive is missing");
    assert!(
        pos.x >= -0.5 && pos.x < size.width && pos.y >= -0.5 && pos.y < size.height,
        "the late long text must be on screen, got {pos:?}"
    );
    assert!(
        matches!(max_width, Some(w) if w <= size.width + 0.5),
        "the late long text must be bounded to the viewport width so it wraps, got {max_width:?}"
    );
}

// ---- The real device shape: a scrollview as a Scaffold *body* shrink-wraps its scroll
// axis to its content (milestone 590), not the whole body. When a late child grows the
// content, that shrink-wrapped viewport must grow too, or the new child falls outside the
// content clip and is never drawn — exactly the Huawei repro (clip bottom 754, text top
// 767). A *root* scrollview gets tight window constraints and never shrink-wraps, which is
// why `long_text_start` above passed while the device failed. ----

/// Position and clip of the first `Text` primitive whose words contain `needle`.
fn text_pos_clip(scene: &frus_core::Scene, needle: &str) -> Option<(frus_core::Point, Rect)> {
    scene.primitives().iter().find_map(|p| match p {
        Primitive::Text {
            text,
            position,
            clip,
            ..
        } if text.contains(needle) => Some((*position, *clip)),
        _ => None,
    })
}

/// A root `Column` holding the scrollview — the shrink-wrap case without a Scaffold (which
/// needs surface setup a bare `build_ui` does not give it). The outer column stretches the
/// scrollview's **width** (so its text wraps) and leaves its **height** to its content (so
/// the scroll axis shrink-wraps, exactly as a Scaffold body does on the device).
fn scaffold_body(extra: bool) -> Column<Msg> {
    let mut inner = Column::<Msg>::new()
        .cross_axis_alignment(Align::Start)
        .child(Text::new("Request cancelled."));
    if extra {
        inner = inner.child(Text::new(LONG));
    }
    Column::<Msg>::new()
        .cross_axis_alignment(Align::Start)
        .child(SingleChildScrollView::<Msg>::new().child(inner))
}

#[test]
fn a_late_long_child_in_a_scaffold_body_scrollview_is_not_clipped_away() {
    // A tall body so the content is far shorter than the room — the shrink-wrap case.
    let size = Size::new(400.0, 1200.0);
    let theme = Theme::default();
    let rt = Runtime::default();

    // Frame 1: the scrollview shrink-wraps to just the short title.
    let root1 = scaffold_body(false);
    let _ = build_ui(&root1, size, &rt, &theme);

    // Frame 2 (same Runtime, shared layout cache): the long detail is appended.
    let root2 = scaffold_body(true);
    let ui2 = build_ui(&root2, size, &rt, &theme);

    let (pos, clip) = text_pos_clip(ui2.scene(), "deliberately long")
        .expect("the late long detail text must be painted at all");

    // The room (1200) is far taller than the whole content, so a correct shrink-wrapped
    // viewport holds all of it and there is nothing to scroll. The defect sized the viewport
    // to the content's *unwrapped* (one-line) height, so the detail's later lines spilled
    // past it: the viewport reported room to scroll (`max_y > 0`) and the content clip ended
    // above the text's lower lines. Pin both: nothing scrolls, and the clip contains the
    // text's full wrapped height.
    let regions = ui2.scroll_regions();
    let region = regions.first().expect("the scrollview is a scroll region");
    assert!(
        region.max_y <= 0.5,
        "the shrink-wrapped viewport did not grow to the wrapped content: it reports \
         max_y={:.1} of scrollable overflow in a body with ample room, so the lower lines \
         of the detail are scrolled out of view and clipped (viewport={:?})",
        region.max_y,
        region.viewport
    );
    // And the clip must contain more than the single first line the one-line mis-measure
    // left room for: the detail wraps to several lines below `pos.y`.
    let two_lines = 16.0 * 1.2 * 2.0;
    assert!(
        clip.y + clip.height >= pos.y + two_lines - 0.5,
        "the late long text (top y={:.1}) is clipped to {:.1}px below it, less than its \
         wrapped height — the content clip did not grow with the viewport (clip={clip:?})",
        pos.y,
        clip.y + clip.height - pos.y
    );
}

// ---- Device finding 2026-12-06: with the scroll view's own **padding** (the dio pages use
// `padding_each(16, 16, 32, 16)`), the last line of a wrapping paragraph was still cut off.
// The content was measured against the whole offered width but drawn inside the padding,
// so it wrapped into fewer lines when measured than when drawn. ----

#[test]
fn a_padded_shrink_wrapped_scrollview_measures_its_text_inside_the_padding() {
    let size = Size::new(400.0, 1200.0);
    let theme = Theme::default();
    let rt = Runtime::default();

    // A wide horizontal padding, so the paragraph wraps into clearly more lines in the
    // 200 px the padding leaves than it would in the whole 400.
    let root = Column::<Msg>::new()
        .cross_axis_alignment(Align::Start)
        .child(
            SingleChildScrollView::<Msg>::new()
                .padding_each(16.0, 100.0, 32.0, 100.0)
                .child(
                    Column::<Msg>::new()
                        .cross_axis_alignment(Align::Start)
                        .child(Text::new(LONG)),
                ),
        );
    let ui = build_ui(&root, size, &rt, &theme);

    let (_, max_width) = long_text(ui.scene()).expect("the paragraph must be painted");
    assert!(
        matches!(max_width, Some(w) if w <= 200.5),
        "sanity: the paragraph is drawn inside the padding, got {max_width:?}"
    );
    let regions = ui.scroll_regions();
    let region = regions.first().expect("the scrollview is a scroll region");
    assert!(
        region.max_y <= 0.5,
        "the shrink-wrapped viewport is shorter than its padded content: it reports \
         max_y={:.1} of overflow in a body with ample room, so the paragraph's last lines are \
         cut off (viewport={:?})",
        region.max_y,
        region.viewport
    );
}

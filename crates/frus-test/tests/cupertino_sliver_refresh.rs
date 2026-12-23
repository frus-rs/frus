// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Pixel tests for milestone 993: the Apple-style pull to refresh in each of its states —
//! dragged, armed, refreshing and closing — and the adaptive Material indicator under an
//! Apple platform's theme.
//!
//! With no GPU adapter the tests skip themselves, the harness returning `None`.

use frus_test::Stage;
use frus_widgets::{
    Color, Container, CupertinoSliverRefreshControl, CustomScrollView, Flex, RefreshIndicator,
    ScrollPhysics, SingleChildScrollView, SliverList, TargetPlatform, Text, Theme, WidgetId,
};

const W: u32 = 320;
const H: u32 = 260;

fn golden(name: &str) -> String {
    format!("{}/tests/goldens/{name}.png", env!("CARGO_MANIFEST_DIR"))
}

fn accept(name: &str, stage: &Stage, view: &CustomScrollView<()>) {
    let Some(snapshot) = stage.render(view) else {
        eprintln!("no GPU adapter available: {name} skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 40, "{name}: the frame is empty");
    snapshot.assert_golden(golden(name));
}

fn feed(refreshing: bool) -> CustomScrollView<()> {
    CustomScrollView::new()
        .physics(ScrollPhysics::BOUNCING)
        .height(H as f32)
        .sliver(
            CupertinoSliverRefreshControl::new()
                .on_refresh(())
                .refreshing(refreshing),
        )
        .sliver(SliverList::new(20, 44.0, |i| {
            let shade = if i % 2 == 0 {
                Color::from_argb_u32(0xFFE8F0FE)
            } else {
                Color::from_argb_u32(0xFFFFF4E0)
            };
            Container::new()
                .height(44.0)
                .color(shade)
                .padding_each(12.0, 16.0, 12.0, 16.0)
                .child(Text::new(format!("Message {i}")))
        }))
}

fn stage() -> Stage {
    Stage::new(W, H).theme(Theme::light().with_platform(TargetPlatform::Ios))
}

/// The view held by a finger `pull` px past its start.
fn held(stage: &mut Stage, view: &CustomScrollView<()>, pull: f32) -> WidgetId {
    let id = stage.build(view).scroll_regions()[0].id;
    stage.runtime.scroll.insert(id, (0.0, -pull));
    stage.runtime.scroll_held = Some(id);
    stage.settle(view);
    id
}

/// The finger lets go of `id`: the view springs back from where it was pulled to, as the
/// shell has it bounce.
fn let_go(stage: &mut Stage, id: WidgetId) {
    stage.runtime.scroll_held = None;
    let at = stage.runtime.scroll.get(&id).copied().unwrap_or((0.0, 0.0));
    stage.runtime.scroll_target.insert(id, at);
}

/// Frames at sixty a second, each starting as the shell's does with the offset corrections
/// the last one found.
fn run(stage: &mut Stage, view: &CustomScrollView<()>, frames: usize) {
    for _ in 0..frames {
        stage.runtime.apply_scroll_corrections();
        stage.advance(view, 1.0 / 60.0);
    }
    stage.runtime.apply_scroll_corrections();
}

/// **Dragged** 50 px: half the ticks of the spinner, faded in, 16 below the top of the gap.
#[test]
fn cupertino_refresh_drag() {
    let view = feed(false);
    let mut stage = stage();
    held(&mut stage, &view, 50.0);
    accept("cupertino_refresh_drag", &stage, &view);
}

/// **Armed** at 120 px: every tick, the brightest turning; the refresh has been asked for.
#[test]
fn cupertino_refresh_armed() {
    let view = feed(false);
    let mut stage = stage();
    held(&mut stage, &view, 120.0);
    accept("cupertino_refresh_armed", &stage, &view);
}

/// **Refreshing**, let go: the gap has closed to the 60 px the control keeps, the spinner
/// turning in it above the first row.
#[test]
fn cupertino_refresh_refreshing() {
    let mut stage = stage();
    let id = held(&mut stage, &feed(false), 120.0);
    let view = feed(true);
    let_go(&mut stage, id);
    run(&mut stage, &view, 120);
    accept("cupertino_refresh_refreshing", &stage, &view);
}

/// **Closing**, the work over: the gap on its way shut and the spinner shrinking with it.
#[test]
fn cupertino_refresh_done() {
    let mut stage = stage();
    let id = held(&mut stage, &feed(false), 120.0);
    let working = feed(true);
    let_go(&mut stage, id);
    run(&mut stage, &working, 120);
    let view = feed(false);
    run(&mut stage, &view, 4);
    accept("cupertino_refresh_done", &stage, &view);
}

/// **The adaptive Material indicator** under an Apple platform's theme, pulled past the
/// top: the Apple-style spinner where the ring would be, with no disc behind it.
#[test]
fn adaptive_refresh_indicator_on_ios() {
    let mut rows = Flex::column().gap(6.0);
    for i in 0..8 {
        rows = rows.child(
            Container::new()
                .height(30.0)
                .color(Color::from_argb_u32(0xFFE8F0FE))
                .child(Text::new(format!("Row {i}"))),
        );
    }
    let root: Container<()> = Container::new().width(260.0).padding(10.0).child(
        RefreshIndicator::adaptive(
            SingleChildScrollView::new()
                .width(240.0)
                .height(160.0)
                .child(rows),
        )
        .on_refresh(()),
    );
    let mut stage = Stage::new(260, 190).theme(Theme::light().with_platform(TargetPlatform::Ios));
    stage.settle(&root);
    let area = stage.build(&root).refresh_areas()[0];
    stage
        .runtime
        .refresh_pull(area.id, 70.0, area.viewport.height);
    stage.advance(&root, 1.0 / 60.0);
    let Some(snapshot) = stage.render(&root) else {
        eprintln!("no GPU adapter available: adaptive_refresh_indicator_ios skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 40, "the frame is empty");
    snapshot.assert_golden(golden("adaptive_refresh_indicator_ios"));
}

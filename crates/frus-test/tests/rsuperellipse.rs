// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Pixel tests for milestone 994: continuous corners — the rounded superellipse — drawn by
//! the GPU renderer as a fill, a border, a clip and a shape.
//!
//! With no GPU adapter the tests skip themselves, the harness returning `None`.

use frus_core::{BorderRadius, ClipShape, LayerFilter, Primitive, Rect, Scene};
use frus_test::{render_scene, Stage};
use frus_widgets::{
    BoxShape, Card, ClipRSuperellipse, Color, Container, Flex, ShapeBorder, Stack, Theme,
};

fn golden(name: &str) -> String {
    format!("{}/tests/goldens/{name}.png", env!("CARGO_MANIFEST_DIR"))
}

/// **The curve against the arc**: a box with continuous corners of 56, and over it the
/// outline of the rounded rectangle of the same radius, with that rectangle filled
/// alongside. The two meet on the straight edges and on the diagonal — the reference puts
/// the curve's middle exactly where the arc's is — and either side of the diagonal the
/// continuous corner leaves the edge sooner and comes round more gently, inside the arc:
/// the red line showing beyond the blue.
#[test]
fn continuous_corners_beside_an_arc() {
    let r = 56.0;
    let view = Flex::<()>::row()
        .gap(24.0)
        .padding(20.0)
        .child(
            Stack::new()
                .layer(
                    Container::new()
                        .width(180.0)
                        .height(180.0)
                        .radius(r)
                        .shape(BoxShape::RoundedSuperellipse)
                        .color(Color::from_argb_u32(0xFF2F6FEB)),
                )
                .layer(
                    Container::new()
                        .width(180.0)
                        .height(180.0)
                        .radius(r)
                        .border(1.0, Color::from_argb_u32(0xFFFF3B30)),
                ),
        )
        .child(
            Container::new()
                .width(180.0)
                .height(180.0)
                .radius(r)
                .color(Color::from_argb_u32(0xFF2F6FEB)),
        );
    let stage = Stage::new(444, 220).theme(Theme::light());
    let Some(snapshot) = stage.render(&view) else {
        eprintln!("no GPU adapter available: test skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 1000, "the frame is empty");
    snapshot.assert_golden(golden("rsuperellipse_against_arc"));
}

/// **Every way of asking for it**: a container's gradient fill with a border, a clip
/// around a striped child, and a card's shape with its outline — each following the
/// curve, nothing square showing at a corner.
#[test]
fn continuous_corners_as_fill_border_clip_and_shape() {
    let stripes = (0..6).fold(Flex::<()>::column(), |column, i| {
        column.child(Container::new().height(24.0).color(if i % 2 == 0 {
            Color::from_argb_u32(0xFFFF9500)
        } else {
            Color::from_argb_u32(0xFF34C759)
        }))
    });
    let view = Flex::<()>::row()
        .gap(20.0)
        .padding(20.0)
        .child(
            Container::new()
                .width(140.0)
                .height(140.0)
                .radius(36.0)
                .shape(BoxShape::RoundedSuperellipse)
                .color(Color::from_argb_u32(0xFF5856D6))
                .gradient(Color::from_argb_u32(0xFFAF52DE), [1.0, 1.0])
                .border(4.0, Color::from_argb_u32(0xFF1C1C1E)),
        )
        .child(
            ClipRSuperellipse::new(32.0)
                .child(Container::new().width(140.0).height(144.0).child(stripes)),
        )
        .child(
            Card::new()
                .outlined()
                .margin(0.0)
                .padding(0.0)
                .shape(ShapeBorder::superellipse(28.0))
                .color(Color::from_argb_u32(0xFFF2F2F7))
                .child(Container::new().width(140.0).height(140.0)),
        );
    let stage = Stage::new(520, 190).theme(Theme::light());
    let Some(snapshot) = stage.render(&view) else {
        eprintln!("no GPU adapter available: test skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 1000, "the frame is empty");
    snapshot.assert_golden(golden("rsuperellipse_fill_border_clip_shape"));
}

/// **The compositor cuts a layer to the curve**: a solid layer clipped with continuous
/// corners keeps its middle and its edges' middles, and loses its corners — and loses
/// them further along the edge than an arc of the same radius would, which the arc's
/// clip, alongside, does not.
#[test]
fn a_layer_clipped_with_continuous_corners() {
    let layer = |x: f32, shape: ClipShape| {
        let inner = Rect::new(x, 8.0, 112.0, 112.0);
        let mut content = Scene::new();
        content.fill_rect(inner, Color::rgb(1.0, 0.0, 0.0));
        Primitive::Layer {
            primitives: content.split_off(0),
            opacity: 1.0,
            clip: inner,
            clip_shape: shape,
            transform: None,
            filter: LayerFilter::NONE,
            owner: 0,
        }
    };
    let mut scene = Scene::new();
    scene.push_primitive(layer(
        8.0,
        ClipShape::RSuperellipse(BorderRadius::uniform(40.0)),
    ));
    scene.push_primitive(layer(136.0, ClipShape::RRect(BorderRadius::uniform(40.0))));
    let Some(frame) = render_scene(&scene, 256, 128, Color::BLACK) else {
        eprintln!("no GPU adapter available: test skipped");
        return;
    };
    let red = |x: u32, y: u32| frame.pixel(x, y)[0];
    // The middles stay.
    assert!(red(64, 64) > 200 && red(64, 9) > 200 && red(9, 64) > 200);
    // The corner goes.
    assert!(red(10, 10) < 40, "the corner is cut");
    // Where the arc is still on the edge — a little short of its radius in — the
    // continuous corner has already left it.
    let (sx, ax) = (8 + 36, 136 + 36);
    assert!(
        red(sx, 8) < red(ax, 8),
        "the continuous corner bends sooner: {} against the arc's {}",
        red(sx, 8),
        red(ax, 8)
    );
}

/// **A backdrop under continuous corners is cut by them** (milestone 995): the blur shows
/// inside the curve and not in the box's corners outside it.
#[test]
fn a_backdrop_cut_to_continuous_corners() {
    let mut scene = Scene::new();
    for i in 0..16 {
        let color = if i % 2 == 0 {
            Color::rgb(0.0, 0.0, 1.0)
        } else {
            Color::rgb(0.0, 1.0, 0.0)
        };
        scene.fill_rect(Rect::new(0.0, i as f32 * 8.0, 128.0, 8.0), color);
    }
    let inner = Rect::new(16.0, 16.0, 96.0, 96.0);
    scene.push_primitive(Primitive::Layer {
        primitives: Vec::new(),
        opacity: 1.0,
        clip: inner,
        clip_shape: ClipShape::RSuperellipse(BorderRadius::uniform(32.0)),
        transform: None,
        filter: LayerFilter {
            backdrop: Some(frus_core::Backdrop::blur(12.0)),
            ..LayerFilter::NONE
        },
        owner: 0,
    });
    let Some(frame) = render_scene(&scene, 128, 128, Color::BLACK) else {
        eprintln!("no GPU adapter available: test skipped");
        return;
    };
    // Inside, the stripes are blurred together: blue and green at once.
    let middle = frame.pixel(64, 60);
    assert!(middle[1] > 40 && middle[2] > 40, "{middle:?}");
    // The box's corner, outside the curve, is the stripe it always was.
    let corner = frame.pixel(17, 17);
    assert!(
        corner[1] < 20 || corner[2] < 20,
        "the corner outside the curve is not blurred: {corner:?}"
    );
}

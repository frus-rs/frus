// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **A Lottie animation as painted**, read back from the GPU (milestone 691): the frame shown
//! is the moment asked for, in the colour the file gives.

use frus_core::{Alignment, AlignmentGeometry, BoxFit, Color, Rect, Scene};
use frus_lottie::Animation;
use frus_test::render_scene;

/// A red 20-unit square whose centre moves from (20, 50) to (80, 50) over 60 frames, in a
/// 100-unit animation.
const MOVING: &str = r#"{"v":"5.7.4","fr":30,"ip":0,"op":60,"w":100,"h":100,"nm":"t","ddd":0,
  "assets":[],"layers":[{"ddd":0,"ind":1,"ty":4,"nm":"s","sr":1,"ip":0,"op":60,"st":0,"bm":0,
  "ks":{"o":{"a":0,"k":100},"r":{"a":0,"k":0},
        "p":{"a":1,"k":[{"t":0,"s":[20,50,0],"i":{"x":[1],"y":[1]},"o":{"x":[0],"y":[0]}},
                        {"t":60,"s":[80,50,0]}]},
        "a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}},
  "shapes":[{"ty":"gr","nm":"g","it":[
    {"ty":"rc","nm":"r","d":1,"p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[20,20]},"r":{"a":0,"k":0}},
    {"ty":"fl","nm":"f","c":{"a":0,"k":[1,0,0,1]},"o":{"a":0,"k":100},"r":1},
    {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},
     "r":{"a":0,"k":0},"o":{"a":0,"k":100},"sk":{"a":0,"k":0},"sa":{"a":0,"k":0}}]}]}]}"#;

const SIZE: u32 = 200;

fn frame(progress: f32) -> Option<frus_test::Snapshot> {
    let animation = Animation::parse(MOVING.as_bytes()).unwrap();
    let mut scene = Scene::new();
    scene.set_clip(Rect::new(0.0, 0.0, SIZE as f32, SIZE as f32));
    animation.paint(
        &mut scene,
        Rect::new(0.0, 0.0, SIZE as f32, SIZE as f32),
        BoxFit::Contain,
        AlignmentGeometry::Physical(Alignment::CENTER),
        progress,
        1.0,
    );
    render_scene(&scene, SIZE, SIZE, Color::WHITE)
}

fn red(pixel: [u8; 4]) -> bool {
    pixel[0] > 230 && pixel[1] < 25 && pixel[2] < 25
}

#[test]
fn the_square_is_where_the_moment_puts_it() {
    let Some(start) = frame(0.0) else {
        return;
    };
    // Twice the animation's units: the square spans 20..60 on the first frame.
    assert!(
        red(start.pixel(40, 100)),
        "at the start: {:?}",
        start.pixel(40, 100)
    );
    assert!(!red(start.pixel(150, 100)), "and not at the end's place");
    let end = frame(1.0).expect("rendered once already");
    // The last frame, 59 of 60: the square spans 138..178.
    assert!(
        red(end.pixel(158, 100)),
        "at the end: {:?}",
        end.pixel(158, 100)
    );
    assert!(!red(end.pixel(40, 100)), "and gone from the start");
}

/// A 2×1 PNG — a red pixel, then a blue one — shown 40×20 at (30, 40) and turned a quarter
/// about that corner, over a 100-unit animation.
const TURNED_IMAGE: &str = r#"{"v":"5.7.4","fr":30,"ip":0,"op":60,"w":100,"h":100,"nm":"t",
  "ddd":0,"assets":[{"id":"image_0","w":40,"h":20,"u":"","e":1,
    "p":"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAADklEQVR4nGP4z8AAQv8BD/kD/YURmXYAAAAASUVORK5CYII="}],
  "layers":[{"ddd":0,"ind":1,"ty":2,"nm":"picture","refId":"image_0","sr":1,"ip":0,"op":60,
    "st":0,"bm":0,"ks":{"o":{"a":0,"k":100},"r":{"a":0,"k":90},"p":{"a":0,"k":[50,30,0]},
    "a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}}}]}"#;

#[test]
fn an_image_layer_is_drawn_turned_with_its_layer() {
    let animation = Animation::parse(TURNED_IMAGE.as_bytes()).unwrap();
    let mut scene = Scene::new();
    scene.set_clip(Rect::new(0.0, 0.0, SIZE as f32, SIZE as f32));
    animation.paint(
        &mut scene,
        Rect::new(0.0, 0.0, SIZE as f32, SIZE as f32),
        BoxFit::Contain,
        AlignmentGeometry::Physical(Alignment::CENTER),
        0.0,
        1.0,
    );
    let Some(shot) = render_scene(&scene, SIZE, SIZE, Color::WHITE) else {
        return;
    };
    assert!(
        animation.unsupported().is_empty(),
        "{:?}",
        animation.unsupported()
    );
    // Turned a quarter about (50, 30): it spans x 30..50, y 30..70, its left at the top.
    // Twice the animation's units on screen.
    let blue = |p: [u8; 4]| p[2] > 200 && p[0] < 40 && p[1] < 40;
    assert!(red(shot.pixel(80, 70)), "left: {:?}", shot.pixel(80, 70));
    assert!(
        blue(shot.pixel(80, 130)),
        "right: {:?}",
        shot.pixel(80, 130)
    );
    let white = |p: [u8; 4]| p[0] > 245 && p[1] > 245 && p[2] > 245;
    assert!(
        white(shot.pixel(50, 100)) && white(shot.pixel(110, 100)),
        "nothing beside it"
    );
}

/// A mask path: the rectangle from `(x0, y0)` to `(x1, y1)`, in the layer's units.
fn rect_path(x0: f32, y0: f32, x1: f32, y1: f32) -> String {
    format!(
        r#"{{"a":0,"k":{{"i":[[0,0],[0,0],[0,0],[0,0]],"o":[[0,0],[0,0],[0,0],[0,0]],
            "v":[[{x0},{y0}],[{x1},{y0}],[{x1},{y1}],[{x0},{y1}]],"c":true}}}}"#
    )
}

/// A red square from (20, 20) to (80, 80) over a 100-unit animation, its layer at the
/// animation's origin, with `masks` (its `masksProperties`) and filled by `rule`; with
/// `hole`, the square's path also holds one from (40, 40) to (60, 60), wound the same way.
fn masked_square(masks: &str, rule: u8, hole: bool) -> Option<frus_test::Snapshot> {
    let hole = if hole {
        r#"{"ty":"rc","nm":"h","d":1,"p":{"a":0,"k":[50,50]},"s":{"a":0,"k":[20,20]},"r":{"a":0,"k":0}},"#
    } else {
        ""
    };
    let source = format!(
        r#"{{"v":"5.7.4","fr":30,"ip":0,"op":60,"w":100,"h":100,"nm":"t","ddd":0,"assets":[],
        "layers":[{{"ddd":0,"ind":1,"ty":4,"nm":"s","sr":1,"ip":0,"op":60,"st":0,"bm":0,
          "hasMask":true,"masksProperties":[{masks}],
          "ks":{{"o":{{"a":0,"k":100}},"r":{{"a":0,"k":0}},"p":{{"a":0,"k":[0,0,0]}},
                "a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}}}},
          "shapes":[{{"ty":"gr","nm":"g","it":[
            {hole}
            {{"ty":"rc","nm":"r","d":1,"p":{{"a":0,"k":[50,50]}},"s":{{"a":0,"k":[60,60]}},"r":{{"a":0,"k":0}}}},
            {{"ty":"fl","nm":"f","c":{{"a":0,"k":[1,0,0,1]}},"o":{{"a":0,"k":100}},"r":{rule}}},
            {{"ty":"tr","p":{{"a":0,"k":[0,0]}},"a":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},
             "r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}},"sk":{{"a":0,"k":0}},"sa":{{"a":0,"k":0}}}}]}}]}}]}}"#
    );
    let animation = Animation::parse(source.as_bytes()).unwrap();
    let mut scene = Scene::new();
    scene.set_clip(Rect::new(0.0, 0.0, SIZE as f32, SIZE as f32));
    animation.paint(
        &mut scene,
        Rect::new(0.0, 0.0, SIZE as f32, SIZE as f32),
        BoxFit::Contain,
        AlignmentGeometry::Physical(Alignment::CENTER),
        0.0,
        1.0,
    );
    render_scene(&scene, SIZE, SIZE, Color::WHITE)
}

/// Whether the snapshot is red at `(x, y)` in the animation's units (two pixels each).
fn red_at(shot: &frus_test::Snapshot, x: u32, y: u32) -> bool {
    red(shot.pixel(2 * x, 2 * y))
}

fn white_at(shot: &frus_test::Snapshot, x: u32, y: u32) -> bool {
    let [r, g, b, _] = shot.pixel(2 * x, 2 * y);
    r > 230 && g > 230 && b > 230
}

fn mask(mode: &str, path: &str, extra: &str) -> String {
    format!(r#"{{"mode":"{mode}","pt":{path},"o":{{"a":0,"k":100}},"x":{{"a":0,"k":0}}{extra}}}"#)
}

#[test]
fn an_even_odd_fill_leaves_a_hole_where_paths_overlap() {
    let Some(even_odd) = masked_square("", 2, true) else {
        return;
    };
    assert!(red_at(&even_odd, 30, 50), "{:?}", even_odd.pixel(60, 100));
    assert!(
        white_at(&even_odd, 50, 50),
        "the hole: {:?}",
        even_odd.pixel(100, 100)
    );
    let non_zero = masked_square("", 1, true).expect("rendered once already");
    assert!(
        red_at(&non_zero, 50, 50),
        "no hole non-zero: {:?}",
        non_zero.pixel(100, 100)
    );
}

#[test]
fn added_masks_show_what_either_covers() {
    let masks = [
        mask("a", &rect_path(20.0, 20.0, 35.0, 80.0), ""),
        mask("a", &rect_path(65.0, 20.0, 80.0, 80.0), ""),
    ]
    .join(",");
    let Some(shot) = masked_square(&masks, 1, false) else {
        return;
    };
    assert!(red_at(&shot, 27, 50), "{:?}", shot.pixel(54, 100));
    assert!(red_at(&shot, 72, 50), "{:?}", shot.pixel(144, 100));
    assert!(white_at(&shot, 50, 50), "{:?}", shot.pixel(100, 100));
}

#[test]
fn a_subtracted_mask_cuts_a_hole() {
    let masks = [
        mask("a", &rect_path(0.0, 0.0, 100.0, 100.0), ""),
        mask("s", &rect_path(40.0, 40.0, 60.0, 60.0), ""),
    ]
    .join(",");
    let Some(shot) = masked_square(&masks, 1, false) else {
        return;
    };
    assert!(red_at(&shot, 30, 50), "{:?}", shot.pixel(60, 100));
    assert!(white_at(&shot, 50, 50), "{:?}", shot.pixel(100, 100));
    // Subtracting first takes from everything.
    let first = mask("s", &rect_path(40.0, 40.0, 60.0, 60.0), "");
    let shot = masked_square(&first, 1, false).expect("rendered once already");
    assert!(red_at(&shot, 30, 50), "{:?}", shot.pixel(60, 100));
    assert!(white_at(&shot, 50, 50), "{:?}", shot.pixel(100, 100));
}

#[test]
fn an_inverted_mask_shows_what_its_path_leaves_out() {
    let inverted = mask("a", &rect_path(40.0, 40.0, 60.0, 60.0), r#","inv":true"#);
    let Some(shot) = masked_square(&inverted, 1, false) else {
        return;
    };
    assert!(red_at(&shot, 30, 50), "{:?}", shot.pixel(60, 100));
    assert!(white_at(&shot, 50, 50), "{:?}", shot.pixel(100, 100));
}

#[test]
fn a_mask_at_half_opacity_shows_half_the_layer() {
    let faded = r#"{"mode":"a","pt":PATH,"o":{"a":0,"k":50}}"#
        .replace("PATH", &rect_path(0.0, 0.0, 100.0, 100.0));
    let Some(shot) = masked_square(&faded, 1, false) else {
        return;
    };
    let [r, g, b, _] = shot.pixel(100, 100);
    assert!(
        r > 230 && (100..230).contains(&g) && g.abs_diff(b) < 8,
        "{:?}",
        [r, g, b]
    );
}

#[test]
fn an_expanded_mask_reaches_past_its_path() {
    let expanded = r#"{"mode":"a","pt":PATH,"o":{"a":0,"k":100},"x":{"a":0,"k":10}}"#
        .replace("PATH", &rect_path(40.0, 40.0, 60.0, 60.0));
    let Some(shot) = masked_square(&expanded, 1, false) else {
        return;
    };
    assert!(
        red_at(&shot, 34, 50),
        "within 10: {:?}",
        shot.pixel(68, 100)
    );
    assert!(white_at(&shot, 25, 50), "beyond: {:?}", shot.pixel(50, 100));
    let contracted = expanded.replace(r#""k":10}"#, r#""k":-5}"#);
    let shot = masked_square(&contracted, 1, false).expect("rendered once already");
    assert!(red_at(&shot, 50, 50), "{:?}", shot.pixel(100, 100));
    assert!(white_at(&shot, 42, 50), "eroded: {:?}", shot.pixel(84, 100));
}

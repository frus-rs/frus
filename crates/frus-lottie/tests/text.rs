// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Text layers, written by hand: where their words must land, in what colour, and when.

use frus_core::{Alignment, AlignmentGeometry, BoxFit, Color, PathVerb, Primitive, Rect, Scene};
use frus_lottie::Animation;

/// A 400×200, 30 fps, 2-second animation with one text layer at `position`, whose `"t"` is
/// `text`, and a font list naming "Sans" (the default family, regular) and "Sans-Bold".
fn animation(text: &str, position: [f32; 2]) -> String {
    format!(
        r#"{{"v":"5.7.4","fr":30,"ip":0,"op":60,"w":400,"h":200,"nm":"t","ddd":0,"assets":[],
        "fonts":{{"list":[
          {{"fName":"Sans","fFamily":"sans-serif","fStyle":"Regular","ascent":75}},
          {{"fName":"Sans-Bold","fFamily":"sans-serif","fStyle":"Bold","ascent":75}}]}},
        "layers":[{{"ddd":0,"ind":1,"ty":5,"nm":"words","sr":1,"ip":0,"op":60,"st":0,"bm":0,
          "ks":{{"o":{{"a":0,"k":100}},"r":{{"a":0,"k":0}},"p":{{"a":0,"k":[{},{},0]}},
                "a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}}}},
          "t":{text}}}]}}"#,
        position[0], position[1]
    )
}

/// A text property holding one document.
fn document(fields: &str) -> String {
    format!(
        r#"{{"d":{{"k":[{{"s":{{{fields}}},"t":0}}]}},"p":{{}},"m":{{"g":1,"a":{{"a":0,"k":[0,0]}}}},"a":[]}}"#
    )
}

fn painted(animation: &Animation, progress: f32) -> Vec<Primitive> {
    let mut scene = Scene::new();
    scene.set_clip(Rect::new(0.0, 0.0, 400.0, 200.0));
    animation.paint(
        &mut scene,
        Rect::new(0.0, 0.0, 400.0, 200.0),
        BoxFit::Fill,
        AlignmentGeometry::Physical(Alignment::CENTER),
        progress,
        1.0,
    );
    scene.primitives().to_vec()
}

/// Every path in `primitives`, layers opened.
fn paths(primitives: &[Primitive]) -> Vec<Primitive> {
    let mut out = Vec::new();
    for p in primitives {
        match p {
            Primitive::Path { .. } => out.push(p.clone()),
            Primitive::Layer { primitives, .. } => out.extend(paths(primitives)),
            _ => {}
        }
    }
    out
}

/// `(left, top, right, bottom)` of a path's end points.
fn extent(p: &Primitive) -> (f32, f32, f32, f32) {
    let Primitive::Path { path, .. } = p else {
        panic!("a path")
    };
    let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for verb in path.verbs() {
        let point = match *verb {
            PathVerb::MoveTo(p) | PathVerb::LineTo(p) => p,
            PathVerb::QuadTo { to, .. } | PathVerb::CubicTo { to, .. } => to,
            PathVerb::Close => continue,
        };
        b = (
            b.0.min(point.x),
            b.1.min(point.y),
            b.2.max(point.x),
            b.3.max(point.y),
        );
    }
    b
}

fn fill(p: &Primitive) -> Color {
    match p {
        Primitive::Path { fill: Some(c), .. } => *c,
        p => panic!("{p:?}"),
    }
}

/// **A text layer draws its words** — it used to be left out — on the baseline at the
/// layer's position, in the document's size and fill colour.
#[test]
fn a_text_layer_draws_its_words_at_its_position() {
    let a = Animation::parse(
        animation(
            &document(r#""s":40,"f":"Sans","t":"Hi","j":0,"tr":0,"lh":48,"ls":0,"fc":[1,0,0]"#),
            [50.0, 100.0],
        )
        .as_bytes(),
    )
    .unwrap();
    assert!(a.unsupported().is_empty(), "{:?}", a.unsupported());
    let drawn = paths(&painted(&a, 0.0));
    assert_eq!(drawn.len(), 1, "the words, one compound path");
    let c = fill(&drawn[0]);
    assert_eq!((c.r, c.g, c.b, c.a), (1.0, 0.0, 0.0, 1.0));
    let (x0, y0, x1, y1) = extent(&drawn[0]);
    assert!((y1 - 100.0).abs() < 0.5, "on the baseline: {y1}");
    assert!((65.0..80.0).contains(&y0), "the i's dot above: {y0}");
    assert!((50.0..56.0).contains(&x0) && x1 < 110.0, "{x0}..{x1}");
}

/// **Justification is about the layer's origin**: right-justified text ends there,
/// centred text is centred on it; and a second line is a line height below.
#[test]
fn justification_and_lines() {
    let at = |j: u32, text: &str| {
        let a = Animation::parse(
            animation(
                &document(&format!(
                    r#""s":30,"f":"Sans","t":"{text}","j":{j},"tr":0,"lh":50,"ls":0,"fc":[0,0,0]"#
                )),
                [200.0, 80.0],
            )
            .as_bytes(),
        )
        .unwrap();
        extent(&paths(&painted(&a, 0.0))[0])
    };
    let left = at(0, "Hello");
    let right = at(1, "Hello");
    let centre = at(2, "Hello");
    assert!((200.0..205.0).contains(&left.0), "{left:?}");
    assert!(right.2 <= 200.0 && right.2 > 195.0, "{right:?}");
    assert!(
        ((centre.0 + centre.2) / 2.0 - 200.0).abs() < 3.0,
        "{centre:?}"
    );
    let two = at(0, "Hello\\rHello");
    assert!((two.3 - 130.0).abs() < 0.5, "the second baseline: {two:?}");
}

/// **The font list's style reaches the glyphs, tracking spaces them**, and a stroke is
/// drawn over the fill.
#[test]
fn font_style_tracking_and_stroke() {
    let width = |fields: &str| {
        let a = Animation::parse(animation(&document(fields), [10.0, 100.0]).as_bytes()).unwrap();
        let drawn = paths(&painted(&a, 0.0));
        let (x0, _, x1, _) = extent(&drawn[0]);
        (x1 - x0, drawn)
    };
    let (regular, _) = width(r#""s":40,"f":"Sans","t":"Wide","j":0,"fc":[0,0,0]"#);
    let (bold, _) = width(r#""s":40,"f":"Sans-Bold","t":"Wide","j":0,"fc":[0,0,0]"#);
    assert!(bold > regular * 1.05, "{bold} vs {regular}");
    // 100 thousandths of 40 is 4 after each of the three gaps.
    let (tracked, _) = width(r#""s":40,"f":"Sans","t":"Wide","j":0,"tr":100,"fc":[0,0,0]"#);
    assert!(
        (tracked - regular - 12.0).abs() < 0.5,
        "{tracked} vs {regular}"
    );
    let (_, drawn) =
        width(r#""s":40,"f":"Sans","t":"Wide","j":0,"fc":[0,0,1],"sc":[1,0,0],"sw":2,"of":true"#);
    assert_eq!(drawn.len(), 2, "fill, then stroke");
    assert_eq!(fill(&drawn[0]).b, 1.0);
    assert_eq!(fill(&drawn[1]).r, 1.0);
}

/// **A keyframed document changes on its frame**: the first text until frame 30, the
/// second from then on — never both, never between.
#[test]
fn a_keyframed_document_switches_on_its_frame() {
    let text = r#"{"d":{"k":[
        {"s":{"s":40,"f":"Sans","t":"I","j":0,"fc":[1,0,0]},"t":0},
        {"s":{"s":40,"f":"Sans","t":"IIIIII","j":0,"fc":[0,0,1]},"t":30}]},
        "p":{},"m":{"g":1,"a":{"a":0,"k":[0,0]}},"a":[]}"#;
    let a = Animation::parse(animation(text, [10.0, 100.0]).as_bytes()).unwrap();
    let visible = |progress: f32| -> Vec<Primitive> {
        paths(&painted(&a, progress))
            .into_iter()
            .filter(|p| fill(p).a > 0.0)
            .collect()
    };
    let early = visible(0.2); // frame 12
    assert_eq!(early.len(), 1);
    assert_eq!(fill(&early[0]).r, 1.0);
    let late = visible(0.75); // frame 45
    assert_eq!(late.len(), 1);
    assert_eq!(fill(&late[0]).b, 1.0);
    assert!(
        extent(&late[0]).2 - extent(&late[0]).0 > (extent(&early[0]).2 - extent(&early[0]).0) * 3.0
    );
}

/// **A paragraph box wraps its lines in its width**, the first baseline an ascent below its
/// top.
#[test]
fn a_paragraph_box_wraps_its_lines() {
    let a = Animation::parse(
        animation(
            &document(
                r#""s":20,"f":"Sans","t":"one two three four five six","j":0,"lh":24,"fc":[0,0,0],"sz":[80,200],"ps":[0,0]"#,
            ),
            [100.0, 0.0],
        )
        .as_bytes(),
    )
    .unwrap();
    let (x0, y0, x1, y1) = extent(&paths(&painted(&a, 0.0))[0]);
    assert!(x0 >= 100.0 && x1 <= 181.0, "inside the box: {x0}..{x1}");
    assert!(y0 > 0.0 && y0 < 15.0, "the first line's top: {y0}");
    assert!(y1 > 15.0 + 2.0 * 24.0, "three lines and more: {y1}");
}

/// Every path in `primitives` with how opaque it is drawn: its fill's alpha times the
/// opacity of each layer around it.
fn visible(primitives: &[Primitive], alpha: f32) -> Vec<(Primitive, f32)> {
    let mut out = Vec::new();
    for p in primitives {
        match p {
            Primitive::Path { fill: Some(c), .. } => out.push((p.clone(), alpha * c.a)),
            Primitive::Layer {
                primitives,
                opacity,
                ..
            } => out.extend(visible(primitives, alpha * opacity)),
            _ => {}
        }
    }
    out
}

/// A text property with one document and `animators` (a JSON array's items).
fn animated(text: &str, animators: &str) -> String {
    format!(
        r#"{{"d":{{"k":[{{"s":{{"s":40,"f":"Sans","t":"{text}","j":0,"fc":[0,0,0]}},"t":0}}]}},
        "p":{{}},"m":{{"g":1,"a":{{"a":0,"k":[0,0]}}}},"a":[{animators}]}}"#
    )
}

/// The characters drawn at `progress`, opaque enough to see, left to right.
fn shown(a: &Animation, progress: f32) -> Vec<(f32, f32, f32, f32)> {
    let mut seen: Vec<(f32, f32, f32, f32)> = visible(&painted(a, progress), 1.0)
        .into_iter()
        .filter(|(_, alpha)| *alpha > 0.5)
        .map(|(p, _)| extent(&p))
        .collect();
    seen.sort_by(|a, b| a.0.total_cmp(&b.0));
    seen
}

/// **Text animators move each character on its own** (milestone 931): the classic reveal —
/// an animator fading characters to nothing over a range whose start sweeps from the first
/// character to past the last — shows the word a character at a time.
#[test]
fn a_range_sweeping_through_the_word_reveals_it() {
    let reveal = r#"{"nm":"reveal","s":{"t":0,"b":1,"r":1,"sh":1,
        "s":{"a":1,"k":[{"t":0,"s":[0],"o":{"x":[0],"y":[0]},"i":{"x":[1],"y":[1]}},{"t":60,"s":[100]}]},
        "e":{"a":0,"k":100},"o":{"a":0,"k":0}},
        "a":{"o":{"a":0,"k":0}}}"#;
    let a =
        Animation::parse(animation(&animated("HHHH", reveal), [10.0, 100.0]).as_bytes()).unwrap();
    assert!(a.unsupported().is_empty(), "{:?}", a.unsupported());
    assert_eq!(shown(&a, 0.0).len(), 0, "all hidden at the start");
    let half = shown(&a, 0.5);
    assert_eq!(half.len(), 2, "half way, the first two: {half:?}");
    assert!(
        half[1].2 < 10.0 + 2.0 * 30.0,
        "the first two, not any two: {half:?}"
    );
    assert_eq!(shown(&a, 1.0).len(), 4, "all shown at the end");
}

/// **Each character takes its share of a move and a colour**: a ramp up from the first to the
/// last lifts the last character most, and turns it red, while the first barely moves.
#[test]
fn characters_take_their_share_of_a_move_and_a_colour() {
    let still =
        Animation::parse(animation(&animated("HHHH", ""), [10.0, 100.0]).as_bytes()).unwrap();
    let lift = r#"{"s":{"t":0,"b":1,"r":1,"sh":2},
        "a":{"p":{"a":0,"k":[0,-40]},"fc":{"a":0,"k":[1,0,0]}}}"#;
    let a = Animation::parse(animation(&animated("HHHH", lift), [10.0, 100.0]).as_bytes()).unwrap();
    // Without animators the line is one path; every H's top is its top.
    let (top, after) = (shown(&still, 0.0)[0].1, shown(&a, 0.0));
    assert_eq!(after.len(), 4);
    let rise: Vec<f32> = after.iter().map(|a| top - a.1).collect();
    assert!(
        rise.windows(2).all(|w| w[0] < w[1]),
        "rising along the word: {rise:?}"
    );
    assert!(
        rise[0] > 0.0 && rise[0] < 10.0 && rise[3] > 30.0,
        "{rise:?}"
    );
    let last = visible(&painted(&a, 0.0), 1.0)
        .into_iter()
        .max_by(|x, y| extent(&x.0).0.total_cmp(&extent(&y.0).0))
        .unwrap();
    let red = fill(&last.0);
    assert!(
        red.r > 0.6 && red.b < 0.1,
        "the last character mostly red: {red:?}"
    );
}

/// **A character scales and turns about its own middle**, on its baseline: doubled, it
/// grows on both sides of where it stood.
#[test]
fn a_character_scales_about_its_middle() {
    let one = |animators: &str| {
        let a = Animation::parse(animation(&animated("H", animators), [100.0, 100.0]).as_bytes())
            .unwrap();
        shown(&a, 0.0)[0]
    };
    let still = one("");
    let grown = one(r#"{"s":{"t":0},"a":{"s":{"a":0,"k":[200,200]}}}"#);
    let (mid, grown_mid) = ((still.0 + still.2) / 2.0, (grown.0 + grown.2) / 2.0);
    assert!(
        (mid - grown_mid).abs() < 1.0,
        "same middle: {mid} {grown_mid}"
    );
    assert!(
        grown.2 - grown.0 > 1.8 * (still.2 - still.0),
        "{still:?} {grown:?}"
    );
    assert!(
        (grown.3 - still.3).abs() < 1.0,
        "on its baseline: {still:?} {grown:?}"
    );
}

/// **What a text layer's animators use that is not drawn is named**: a selector run by an
/// expression, randomness, and properties such as the stroke's width; the rest is drawn.
#[test]
fn what_text_animators_use_that_is_not_drawn_is_named() {
    let expression = r#"{"s":{"t":1},"a":{"o":{"a":0,"k":0}}}"#;
    let a =
        Animation::parse(animation(&animated("A", expression), [10.0, 100.0]).as_bytes()).unwrap();
    assert_eq!(a.unsupported(), ["text animator selector"]);
    assert_eq!(shown(&a, 0.0).len(), 1, "drawn without it");
    let width = r#"{"s":{"t":0},"a":{"sw":{"a":0,"k":20},"o":{"a":0,"k":50}}}"#;
    let a = Animation::parse(animation(&animated("A", width), [10.0, 100.0]).as_bytes()).unwrap();
    assert_eq!(a.unsupported(), ["text animator property"]);
    let drawn = visible(&painted(&a, 0.0), 1.0);
    assert!(
        (drawn[0].1 - 0.5).abs() < 0.02,
        "the opacity still: {drawn:?}"
    );
}

/// **Skew slants each character** (milestone 972): an upright stroke leans, wider for it, its
/// top and bottom where they were.
#[test]
fn skew_slants_each_character() {
    let one = |animators: &str| {
        let a = Animation::parse(animation(&animated("I", animators), [100.0, 100.0]).as_bytes())
            .unwrap();
        assert!(a.unsupported().is_empty(), "{:?}", a.unsupported());
        shown(&a, 0.0)[0]
    };
    let upright = one(r#"{"s":{"t":0},"a":{"sk":{"a":0,"k":0}}}"#);
    let slanted = one(r#"{"s":{"t":0},"a":{"sk":{"a":0,"k":30},"sa":{"a":0,"k":0}}}"#);
    let (w0, w1) = (upright.2 - upright.0, slanted.2 - slanted.0);
    // tan 30° of a cap height of about 29 is about 17.
    assert!(w1 - w0 > 12.0, "leaning: {upright:?} {slanted:?}");
    assert!((slanted.1 - upright.1).abs() < 1.0 && (slanted.3 - upright.3).abs() < 1.0);
}

/// **Tracking moves each character and those after it** (milestone 972), as the reference
/// player does: on a left-aligned line the first stays, each one after moves by the tracking
/// of all before it and its own.
#[test]
fn tracking_spreads_the_characters_after_the_first() {
    let at = |tracking: f32| {
        let animators = format!(r#"{{"s":{{"t":0}},"a":{{"t":{{"a":0,"k":{tracking}}}}}}}"#);
        let a = Animation::parse(animation(&animated("HHH", &animators), [10.0, 100.0]).as_bytes())
            .unwrap();
        assert!(a.unsupported().is_empty(), "{:?}", a.unsupported());
        shown(&a, 0.0)
    };
    let (still, spread) = (at(0.0), at(20.0));
    assert_eq!(spread.len(), 3);
    let moved: Vec<f32> = still.iter().zip(&spread).map(|(a, b)| b.0 - a.0).collect();
    assert!(moved[0].abs() < 0.5, "the first stays: {moved:?}");
    assert!(
        (moved[1] - 20.0).abs() < 0.5 && (moved[2] - 40.0).abs() < 0.5,
        "{moved:?}"
    );
}

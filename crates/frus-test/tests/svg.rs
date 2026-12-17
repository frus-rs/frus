// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **SVG pictures as painted, against a reference rasteriser** (milestone 690).
//!
//! Each picture is drawn by frus — parsed by `frus-svg`, painted as paths, rendered on the
//! GPU — and by resvg, the reference renderer of the parser frus uses, onto the same white
//! canvas. The two must agree everywhere but along edges, where two antialiasing schemes
//! never quite do: a gradient aimed the wrong way, a stroke join missing, a clip ignored or
//! an opacity applied twice moves far more pixels than that.

use frus_core::{Alignment, AlignmentGeometry, BoxFit, Color, Rect, Scene};
use frus_svg::Svg;
use frus_test::{render_scene, Snapshot};
use resvg::{tiny_skia, usvg};

const SIZE: u32 = 160;

/// resvg's picture of `source` on white, as a snapshot.
fn reference(source: &str) -> Snapshot {
    let tree = usvg::Tree::from_data(source.as_bytes(), &usvg::Options::default()).unwrap();
    let mut pixmap = tiny_skia::Pixmap::new(SIZE, SIZE).unwrap();
    pixmap.fill(tiny_skia::Color::WHITE);
    let scale = SIZE as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // Opaque everywhere (the canvas is), so premultiplied is plain.
    Snapshot {
        width: SIZE,
        height: SIZE,
        rgba: pixmap.data().to_vec(),
    }
}

/// resvg's picture of `source` laid on white **in linear light**, as frus lays a layer:
/// where the picture is translucent — a blur's fringe, what a mask half keeps — the two
/// renderers would otherwise differ by the space they mix in (milestone 437), not by what
/// they drew.
fn reference_in_linear_light(source: &str) -> Snapshot {
    reference_in_linear_light_at(source, SIZE)
}

/// As [`reference_in_linear_light`], `size` pixels a side.
fn reference_in_linear_light_at(source: &str, size: u32) -> Snapshot {
    let tree = usvg::Tree::from_data(source.as_bytes(), &usvg::Options::default()).unwrap();
    laid_on_white_in_linear_light(&tree, size)
}

/// resvg's picture of `tree`, `size` pixels a side, laid on white in linear light.
fn laid_on_white_in_linear_light(tree: &usvg::Tree, size: u32) -> Snapshot {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let lin = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let srgb = |v: f32| {
        if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    let mut rgba = Vec::with_capacity(pixmap.data().len());
    for p in pixmap.data().chunks(4) {
        let a = f32::from(p[3]) / 255.0;
        for &c in &p[..3] {
            let straight = if a > 0.0 {
                (f32::from(c) / 255.0 / a).min(1.0)
            } else {
                0.0
            };
            let over_white = lin(straight) * a + (1.0 - a);
            rgba.push((srgb(over_white) * 255.0).round() as u8);
        }
        rgba.push(255);
    }
    Snapshot {
        width: size,
        height: size,
        rgba,
    }
}

/// frus's picture of `source` on white, or `None` without a GPU.
fn painted(source: &str) -> Option<Snapshot> {
    painted_at(source, SIZE)
}

/// As [`painted`], `size` pixels a side.
fn painted_at(source: &str, size: u32) -> Option<Snapshot> {
    let svg = Svg::parse(source.as_bytes()).unwrap();
    assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
    let mut scene = Scene::new();
    scene.set_clip(Rect::new(0.0, 0.0, size as f32, size as f32));
    svg.paint(
        &mut scene,
        Rect::new(0.0, 0.0, size as f32, size as f32),
        BoxFit::Contain,
        AlignmentGeometry::Physical(Alignment::CENTER),
        None,
        1.0,
    );
    render_scene(&scene, size, size, Color::WHITE)
}

/// Fewer than 2 % of the pixels may differ by more than 40 levels on a channel: the
/// edges, where frus's multisampling and resvg's coverage disagree by a step.
fn matches_the_reference(name: &str, source: &str) {
    agrees(name, source, reference(source));
}

/// As [`matches_the_reference`], the reference laid on white in linear light.
fn matches_the_reference_in_linear_light(name: &str, source: &str) {
    agrees(name, source, reference_in_linear_light(source));
}

fn agrees(name: &str, source: &str, theirs: Snapshot) {
    agrees_at(name, source, SIZE, theirs);
}

fn agrees_at(name: &str, source: &str, size: u32, theirs: Snapshot) {
    let Some(ours) = painted_at(source, size) else {
        return;
    };
    let off = ours.diff_count(&theirs, 40);
    let limit = (size * size) as usize / 50;
    if off > limit {
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("svg");
        ours.write_png(dir.join(format!("{name}.frus.png")));
        theirs.write_png(dir.join(format!("{name}.resvg.png")));
        panic!(
            "{name}: {off} pixels differ (at most {limit}); both pictures are in {}",
            dir.display()
        );
    }
}

#[test]
fn shapes_and_fill_rules() {
    matches_the_reference(
        "shapes",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <rect x="5" y="5" width="40" height="30" rx="6" fill="#e53935"/>
          <circle cx="72" cy="22" r="18" fill="#43a047"/>
          <ellipse cx="25" cy="70" rx="20" ry="12" fill="#1e88e5"/>
          <path d="M55 50 L95 95 L55 95 Z M65 70 L85 92 L65 92 Z" fill="#8e24aa" fill-rule="evenodd"/>
          <path d="M5 95 L25 50 L45 95 L5 65 L45 65 Z" fill="#fb8c00" fill-rule="nonzero"/>
        </svg>"##,
    );
}

#[test]
fn strokes_with_caps_joins_and_dashes() {
    matches_the_reference(
        "strokes",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <polyline points="10,20 40,10 70,30 90,10" fill="none" stroke="#3949ab" stroke-width="6"
                    stroke-linejoin="round" stroke-linecap="round"/>
          <polyline points="10,50 40,40 70,60 90,40" fill="none" stroke="#00897b" stroke-width="6"
                    stroke-linejoin="miter"/>
          <polyline points="10,80 40,70 70,90 90,70" fill="none" stroke="#c0ca33" stroke-width="6"
                    stroke-linejoin="bevel" stroke-dasharray="10 5"/>
        </svg>"##,
    );
}

#[test]
fn gradients_with_stops_spread_and_transforms() {
    matches_the_reference(
        "gradients",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <linearGradient id="a" x1="0" y1="0" x2="1" y2="0.3">
              <stop offset="0" stop-color="#d81b60"/><stop offset="0.5" stop-color="#fdd835"/>
              <stop offset="1" stop-color="#1e88e5"/></linearGradient>
            <radialGradient id="b" cx="0.5" cy="0.5" r="0.5" fx="0.3" fy="0.3">
              <stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#2e7d32"/></radialGradient>
            <linearGradient id="c" x1="0" y1="0" x2="10" y2="0" gradientUnits="userSpaceOnUse"
                            spreadMethod="reflect" gradientTransform="rotate(30)">
              <stop offset="0" stop-color="#6a1b9a"/><stop offset="1" stop-color="#ffb300"/></linearGradient>
          </defs>
          <rect x="5" y="5" width="90" height="25" fill="url(#a)"/>
          <circle cx="30" cy="62" r="25" fill="url(#b)"/>
          <rect x="60" y="40" width="35" height="55" fill="url(#c)"/>
        </svg>"##,
    );
}

#[test]
fn transforms_and_clips() {
    matches_the_reference(
        "groups",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs><clipPath id="c"><circle cx="70" cy="70" r="25"/></clipPath></defs>
          <g transform="translate(10 55) rotate(-15) scale(1.2 0.8)">
            <rect width="30" height="20" fill="#43a047"/>
          </g>
          <g clip-path="url(#c)">
            <rect x="40" y="40" width="60" height="60" fill="#fb8c00"/>
            <rect x="40" y="65" width="60" height="10" fill="#3949ab"/>
          </g>
        </svg>"##,
    );
}

/// **Group opacity is one layer, blended as frus blends** — in linear light, where SVG
/// renderers blend in sRGB. Two overlapping squares at half opacity are faded as one (the
/// overlap shows the top square alone, not the two mixed), and a half-faded red over
/// white is the linear mix: paler than resvg's by a few dozen levels on the darker
/// channels. That difference is the framework's (milestone 437 and the roadmap), not the
/// picture's, so it is pinned here rather than compared.
#[test]
fn group_opacity_fades_the_group_as_one_in_linear_light() {
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
        <g opacity="0.5">
          <rect x="5" y="5" width="40" height="40" fill="#e53935"/>
          <rect x="25" y="25" width="40" height="40" fill="#1e88e5"/>
        </g></svg>"##;
    let Some(ours) = painted(source) else {
        return;
    };
    let lin = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let srgb = |v: f32| {
        if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    let over_white =
        |c: [u8; 3]| c.map(|v| (srgb(0.5 * lin(v as f32 / 255.0) + 0.5) * 255.0).round() as i32);
    let close =
        |got: [u8; 4], want: [i32; 3]| (0..3).all(|i| (i32::from(got[i]) - want[i]).abs() <= 3);
    // The red square alone (svg 15, 15 → 24, 24 on the canvas).
    let red = ours.pixel(24, 24);
    assert!(
        close(red, over_white([0xe5, 0x39, 0x35])),
        "red at half: {red:?}"
    );
    // Where they overlap, the blue square alone: the group was faded as one.
    let overlap = ours.pixel(56, 56);
    assert!(
        close(overlap, over_white([0x1e, 0x88, 0xe5])),
        "overlap: {overlap:?}"
    );
}

/// A 2×1 PNG: a red pixel, then a blue one.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAADklEQVR4nGP4z8AAQv8BD/kD/YURmXYAAAAASUVORK5CYII=";

/// A 20-unit SVG — a circle with a gradient, a green square — as a `data:` address.
const NESTED: &str = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyMCIgaGVpZ2h0PSIyMCIgdmlld0JveD0iMCAwIDIwIDIwIj48ZGVmcz48bGluZWFyR3JhZGllbnQgaWQ9ImciPjxzdG9wIG9mZnNldD0iMCIgc3RvcC1jb2xvcj0iI2U1MzkzNSIvPjxzdG9wIG9mZnNldD0iMSIgc3RvcC1jb2xvcj0iIzFlODhlNSIvPjwvbGluZWFyR3JhZGllbnQ+PC9kZWZzPjxjaXJjbGUgY3g9IjEwIiBjeT0iMTAiIHI9IjgiIGZpbGw9InVybCgjZykiLz48cmVjdCB4PSIyIiB5PSIyIiB3aWR0aD0iNiIgaGVpZ2h0PSI2IiBmaWxsPSIjNDNhMDQ3Ii8+PC9zdmc+";

#[test]
fn an_embedded_svg_is_drawn_like_the_reference_straight_and_turned() {
    matches_the_reference(
        "nested",
        &format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
              <image x="5" y="5" width="40" height="40" href="{NESTED}"/>
              <image x="50" y="40" width="40" height="40" transform="rotate(30 70 60)"
                     href="{NESTED}"/></svg>"##
        ),
    );
}

/// The reference is built without its bitmap decoder, so a bitmap is checked by its colours:
/// red on the left of the picture, blue on its right, wherever the picture turns it.
#[test]
fn an_embedded_bitmap_is_drawn_straight_and_turned() {
    let Some(ours) = painted(&format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
          <image x="10" y="10" width="40" height="20" href="data:image/png;base64,{PNG}"/>
          <image x="50" y="50" width="40" height="20" transform="rotate(90 50 50)"
                 href="data:image/png;base64,{PNG}"/></svg>"##
    )) else {
        return;
    };
    let at = |x: f32, y: f32| {
        let scale = SIZE as f32 / 100.0;
        ours.pixel((x * scale) as u32, (y * scale) as u32)
    };
    let red = |p: [u8; 4]| p[0] > 200 && p[1] < 40 && p[2] < 40;
    let blue = |p: [u8; 4]| p[2] > 200 && p[0] < 40 && p[1] < 40;
    let white = |p: [u8; 4]| p[0] > 245 && p[1] > 245 && p[2] > 245;
    assert!(red(at(15.0, 20.0)), "straight, left: {:?}", at(15.0, 20.0));
    assert!(
        blue(at(45.0, 20.0)),
        "straight, right: {:?}",
        at(45.0, 20.0)
    );
    // Turned a quarter about its corner: it spans x 30..50, y 50..90, its left at the top.
    assert!(red(at(40.0, 55.0)), "turned, left: {:?}", at(40.0, 55.0));
    assert!(blue(at(40.0, 85.0)), "turned, right: {:?}", at(40.0, 85.0));
    assert!(
        white(at(25.0, 70.0)) && white(at(55.0, 70.0)),
        "nothing beside it"
    );
    assert!(white(at(40.0, 95.0)), "nothing past it");
}

#[test]
fn alpha_and_luminance_masks() {
    matches_the_reference_in_linear_light(
        "masks",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <mask id="alpha" mask-type="alpha">
              <circle cx="25" cy="25" r="20" fill="#000"/></mask>
            <linearGradient id="fade" x1="0" x2="1">
              <stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient>
            <mask id="luminance" maskContentUnits="objectBoundingBox">
              <rect width="1" height="1" fill="url(#fade)"/></mask>
            <mask id="ring" x="50" y="50" width="45" height="45" maskUnits="userSpaceOnUse">
              <circle cx="72" cy="72" r="22" fill="#fff"/>
              <circle cx="72" cy="72" r="10" fill="#000"/></mask>
          </defs>
          <g mask="url(#alpha)">
            <rect x="0" y="0" width="50" height="50" fill="#e53935"/>
            <rect x="20" y="0" width="10" height="50" fill="#1e88e5"/>
          </g>
          <rect x="55" y="5" width="40" height="40" fill="#43a047" mask="url(#luminance)"/>
          <g transform="rotate(20 72 72)">
            <rect x="45" y="45" width="55" height="55" fill="#8e24aa" mask="url(#ring)"/>
          </g>
          <rect x="5" y="55" width="40" height="40" fill="#fb8c00" mask="url(#luminance)"
                transform="rotate(-30 25 75)"/>
        </svg>"##,
    );
}

#[test]
fn gaussian_blurs_and_drop_shadows() {
    matches_the_reference_in_linear_light(
        "blurs",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <filter id="soft"><feGaussianBlur stdDeviation="3"/></filter>
            <filter id="smear" x="-50%" width="200%"><feGaussianBlur stdDeviation="5 0.5"/></filter>
            <filter id="shadow"><feDropShadow dx="2" dy="3" stdDeviation="2"
              flood-color="#1a237e" flood-opacity="0.6"/></filter>
          </defs>
          <rect x="10" y="10" width="30" height="30" fill="#e53935" filter="url(#soft)"/>
          <circle cx="72" cy="25" r="12" fill="#1e88e5" filter="url(#smear)"/>
          <rect x="15" y="60" width="30" height="25" rx="4" fill="#ffb300" filter="url(#shadow)"/>
          <g transform="translate(60 55) scale(1.5)" filter="url(#soft)">
            <circle cx="10" cy="15" r="8" fill="#43a047"/>
          </g>
        </svg>"##,
    );
}

/// A drop shadow as design tools export it: an alpha matrix, an offset, a blur, an `out`
/// composite, a tinting matrix with its colour in linear light, a blend and a merge.
#[test]
fn a_design_tool_shadow_graph() {
    matches_the_reference_in_linear_light(
        "shadow-graph",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <filter id="f" x="10" y="10" width="80" height="80" filterUnits="userSpaceOnUse">
              <feFlood flood-opacity="0" result="BackgroundImageFix"/>
              <feColorMatrix in="SourceAlpha" type="matrix"
                values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0" result="hardAlpha"/>
              <feOffset dx="3" dy="5"/>
              <feGaussianBlur stdDeviation="4"/>
              <feComposite in2="hardAlpha" operator="out"/>
              <feColorMatrix type="matrix"
                values="0 0 0 0 0.02 0 0 0 0 0.02 0 0 0 0 0.2 0 0 0 0.8 0"/>
              <feBlend mode="normal" in2="BackgroundImageFix" result="shadow"/>
              <feBlend mode="normal" in="SourceGraphic" in2="shadow"/>
            </filter>
          </defs>
          <rect x="25" y="25" width="45" height="40" rx="6" fill="#ffeb3b" fill-opacity="0.4"
                filter="url(#f)"/>
        </svg>"##,
    );
}

/// **A clip path's shapes with transforms of their own** (milestone 740): a shape in a
/// `<clipPath>` carrying a `transform`, or reached through a `<use>` that adds one, is
/// placed by those transforms once. A clip path holds shapes, text and `<use>` only; the
/// parser puts each transform on a group around the shape, and frus applied the group's
/// transform on top of the shape's own, which already included it.
#[test]
fn clip_shapes_with_transforms_of_their_own() {
    matches_the_reference(
        "clip-shapes",
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
             viewBox="0 0 100 100">
          <defs>
            <rect id="tile" width="16" height="16" transform="rotate(45 8 8)"/>
            <clipPath id="moved">
              <rect width="30" height="30" transform="translate(15 10)"/>
            </clipPath>
            <clipPath id="scaled">
              <rect x="40" y="5" width="20" height="15" transform="scale(1.5 2)"/>
            </clipPath>
            <clipPath id="used">
              <circle cx="10" cy="10" r="10" transform="translate(10 50) scale(1.5)"/>
              <use xlink:href="#tile" x="50" y="55" transform="scale(1.2)"/>
            </clipPath>
          </defs>
          <rect width="100" height="100" fill="#e53935" clip-path="url(#moved)"/>
          <rect width="100" height="100" fill="#1e88e5" clip-path="url(#scaled)"/>
          <rect width="100" height="100" fill="#43a047" clip-path="url(#used)"/>
        </svg>"##,
    );
}

/// **A clip path's own transform, and the clipped element's**: the clip is drawn in the
/// clipped element's space, its own `transform` applied first.
#[test]
fn clip_and_clipped_transforms() {
    matches_the_reference(
        "clip-transforms",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <clipPath id="turned" transform="rotate(30 25 25)">
              <rect x="10" y="10" width="30" height="30"/>
            </clipPath>
            <clipPath id="band">
              <rect x="0" y="0" width="40" height="12" transform="translate(0 10)"/>
            </clipPath>
          </defs>
          <rect width="50" height="50" fill="#8e24aa" clip-path="url(#turned)"/>
          <rect x="0" y="0" width="40" height="40" fill="#fb8c00" clip-path="url(#band)"
                transform="translate(55 5) rotate(20 20 20)"/>
          <g transform="translate(10 55) scale(0.9)">
            <g clip-path="url(#turned)">
              <rect width="50" height="50" fill="#3949ab"/>
            </g>
          </g>
        </svg>"##,
    );
}

/// **`clipPathUnits="objectBoundingBox"`**: the clip's shapes, their transforms and its own
/// in fractions of the clipped element's box.
#[test]
fn clip_in_object_bounding_box_units() {
    matches_the_reference(
        "clip-bbox",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <clipPath id="half" clipPathUnits="objectBoundingBox">
              <rect width="0.5" height="0.5" transform="translate(0.25 0.1)"/>
            </clipPath>
            <clipPath id="disc" clipPathUnits="objectBoundingBox" transform="translate(0.1 0)">
              <circle cx="0.4" cy="0.5" r="0.4"/>
            </clipPath>
          </defs>
          <rect x="5" y="5" width="60" height="40" fill="#00897b" clip-path="url(#half)"/>
          <rect x="10" y="50" width="80" height="45" fill="#f4511e" clip-path="url(#disc)"
                transform="rotate(-10 50 72)"/>
        </svg>"##,
    );
}

/// **A mask's content in transformed groups**, in user and in bounding-box units, on a
/// transformed element. A mask may hold groups, unlike a clip path.
#[test]
fn mask_content_in_transformed_groups() {
    matches_the_reference_in_linear_light(
        "mask-groups",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <mask id="moved">
              <g transform="translate(10 10)">
                <g transform="scale(1.5)"><rect width="20" height="20" fill="#fff"/></g>
              </g>
            </mask>
            <mask id="box" maskContentUnits="objectBoundingBox">
              <g transform="translate(0.5 0)"><rect width="0.5" height="1" fill="#fff"/></g>
            </mask>
          </defs>
          <rect width="50" height="50" fill="#e53935" mask="url(#moved)"/>
          <rect x="55" y="5" width="40" height="40" fill="#1e88e5" mask="url(#box)"/>
          <g transform="translate(5 55) rotate(10 20 20)">
            <rect width="40" height="40" fill="#43a047" mask="url(#moved)"/>
          </g>
        </svg>"##,
    );
}

/// resvg's picture of `source` on white, its text laid out with the bundled DejaVu Sans
/// faces — the files frus draws its default text with.
fn reference_with_dejavu(source: &str) -> Snapshot {
    let tree = with_dejavu(source);
    let mut pixmap = tiny_skia::Pixmap::new(SIZE, SIZE).unwrap();
    pixmap.fill(tiny_skia::Color::WHITE);
    let scale = SIZE as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Snapshot {
        width: SIZE,
        height: SIZE,
        rgba: pixmap.data().to_vec(),
    }
}

/// As [`reference_with_dejavu`], laid on white in linear light: a line a pixel thin (an
/// underline) is otherwise as dark as one renderer mixes and as light as the other does.
fn reference_with_dejavu_in_linear_light(source: &str) -> Snapshot {
    laid_on_white_in_linear_light(&with_dejavu(source), SIZE)
}

/// `source` parsed with the bundled DejaVu Sans faces to lay its text out in.
fn with_dejavu(source: &str) -> usvg::Tree {
    let mut db = usvg::fontdb::Database::new();
    for face in ["DejaVuSans.ttf", "DejaVuSans-Bold.ttf"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../frus-text/assets")
            .join(face);
        db.load_font_data(std::fs::read(path).expect("a bundled face"));
    }
    let options = usvg::Options {
        fontdb: std::sync::Arc::new(db),
        ..usvg::Options::default()
    };
    usvg::Tree::from_data(source.as_bytes(), &options).unwrap()
}

/// **Text, shaped by frus's text stack and drawn as glyph outlines**, against the reference
/// renderer laying out the same font files: positions, anchors, a `<tspan>` with its own
/// size, offsets and paint, bold, a style sheet, a gradient over the text and a turned group.
#[test]
fn text_matches_the_reference_in_the_same_font() {
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <style>.title { font-size: 16px; font-weight: bold }</style>
            <linearGradient id="g"><stop offset="0" stop-color="#d81b60"/>
              <stop offset="1" stop-color="#1e88e5"/></linearGradient>
          </defs>
          <g font-family="DejaVu Sans">
            <text x="50" y="22" class="title" text-anchor="middle" fill="#3949ab">Hello</text>
            <text x="6" y="48" font-size="13" fill="#e53935">Pay<tspan dx="3" dy="-5" font-size="8"
                  fill="#43a047">2</tspan><tspan x="60" dy="5" font-size="13">end</tspan></text>
            <g transform="rotate(-12 50 80)">
              <text x="94" y="84" font-size="20" text-anchor="end" fill="url(#g)">Turn</text>
            </g>
          </g>
        </svg>"##;
    agrees("text", source, reference_with_dejavu(source));
}

/// **Text along a path, turned glyphs, `textLength`, decorations and vertical text**
/// (milestone 971), against the reference renderer laying out the same font files. One
/// picture each, so that any one of them drawn wrong moves more pixels than edges do.
#[test]
fn text_layout_features_match_the_reference_in_the_same_font() {
    let pictures = [
        (
            "text-on-a-path",
            r##"<defs><path id="arc" d="M8 70 Q50 -10 92 70"/></defs>
            <text font-size="15" fill="#3949ab"><textPath href="#arc">Along a curve</textPath></text>"##,
        ),
        (
            "text-rotate",
            r##"<text x="10" y="60" font-size="26" fill="#e53935" rotate="0 30 -30 60">Turn</text>"##,
        ),
        (
            "text-length",
            r##"<text x="8" y="40" font-size="18" fill="#43a047" textLength="84">wide</text>
            <text x="8" y="80" font-size="18" fill="#1e88e5" textLength="84"
                  lengthAdjust="spacingAndGlyphs">wide</text>"##,
        ),
        (
            "text-decoration",
            r##"<text x="8" y="40" font-size="22" fill="#212121" text-decoration="underline">Under</text>
            <text x="8" y="80" font-size="22" fill="#8e24aa" text-decoration="line-through overline">Gone</text>"##,
        ),
        (
            "text-vertical",
            r##"<text x="50" y="8" font-size="22" fill="#00897b" writing-mode="tb">Down</text>"##,
        ),
    ];
    for (name, body) in pictures {
        let source = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><g font-family="DejaVu Sans">{body}</g></svg>"#
        );
        agrees(
            name,
            &source,
            reference_with_dejavu_in_linear_light(&source),
        );
    }
}

/// **Patterns** (milestone 930): a tile drawn again wherever it repeats over the shape, cut to
/// the shape.
///
/// The reference draws a tile once into a bitmap of whole pixels and repeats the bitmap, so a
/// tile 25.6 pixels wide repeats every 26 and drifts from where it belongs; frus repeats the
/// vectors at the exact period. Every tile here is a whole number of pixels on the canvas
/// (the picture is drawn 1.6 times its units) so the two agree. A checkerboard in the picture's units over a rectangle, and the same tile turned
/// by `patternTransform` over a circle.
#[test]
fn patterns_in_user_space_straight_and_turned() {
    matches_the_reference(
        "pattern_user_space",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <pattern id="checks" width="10" height="10" patternUnits="userSpaceOnUse">
              <rect width="5" height="5" fill="#3949ab"/>
              <rect x="5" y="5" width="5" height="5" fill="#e53935"/></pattern>
            <pattern id="turned" href="#checks" patternTransform="translate(3 2) rotate(30)"/>
          </defs>
          <rect x="5" y="5" width="50" height="40" fill="url(#checks)"/>
          <circle cx="65" cy="68" r="28" fill="url(#turned)"/>
        </svg>"##,
    );
}

/// **A pattern sized by its shape**: `patternUnits="objectBoundingBox"` (the default) gives the
/// tile as fractions of the shape's box, and `patternContentUnits="objectBoundingBox"` the
/// content too, which the parser fits after the fact; and a `viewBox` that scales the content
/// into the tile.
#[test]
fn patterns_sized_by_their_shape_and_by_a_view_box() {
    matches_the_reference(
        "pattern_bounding_box",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <pattern id="stripes" width="0.25" height="0.5" patternContentUnits="objectBoundingBox">
              <rect width="0.125" height="0.5" fill="#00897b"/></pattern>
            <pattern id="dots" width="12.5" height="12.5" patternUnits="userSpaceOnUse" viewBox="0 0 4 4">
              <circle cx="2" cy="2" r="1.5" fill="#8e24aa"/></pattern>
          </defs>
          <rect x="5" y="5" width="60" height="40" fill="url(#stripes)"/>
          <rect x="10" y="52" width="85" height="43" fill="url(#dots)"/>
        </svg>"##,
    );
}

/// **A tile's content past its rectangle is cut off**, and a pattern paints a stroke too.
#[test]
fn a_pattern_cuts_its_tile_and_paints_a_stroke() {
    matches_the_reference(
        "pattern_overflow_stroke",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <pattern id="big" width="15" height="15" patternUnits="userSpaceOnUse">
              <circle cx="7.5" cy="7.5" r="10.5" fill="#fb8c00"/>
              <rect x="3.75" y="3.75" width="7.5" height="7.5" fill="#1e88e5"/></pattern>
          </defs>
          <rect x="4" y="4" width="56" height="56" fill="url(#big)"/>
          <circle cx="70" cy="72" r="20" fill="none" stroke="url(#big)" stroke-width="10"/>
        </svg>"##,
    );
}

/// **Groups blending with what is under them** (milestone 932): `mix-blend-mode` on four
/// groups over a gradient, each blending only with the picture.
#[test]
fn groups_blend_with_what_is_under_them() {
    matches_the_reference(
        "group_blend_modes",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs><linearGradient id="g"><stop offset="0" stop-color="#1e88e5"/>
            <stop offset="1" stop-color="#fdd835"/></linearGradient></defs>
          <rect width="100" height="100" fill="url(#g)"/>
          <g style="mix-blend-mode:multiply"><circle cx="28" cy="28" r="20" fill="#e53935"/></g>
          <g style="mix-blend-mode:screen"><circle cx="72" cy="28" r="20" fill="#43a047"/></g>
          <g style="mix-blend-mode:difference"><circle cx="28" cy="72" r="20" fill="#ffffff"/></g>
          <g style="mix-blend-mode:darken"><circle cx="72" cy="72" r="20" fill="#8e24aa"/></g>
        </svg>"##,
    );
}

/// **`feBlend` and `feComponentTransfer` in sRGB**: a square multiplied with a flood, and one
/// whose channels are scaled and shifted, and faded by its alpha function.
#[test]
fn blend_and_component_transfer_filters() {
    matches_the_reference(
        "blend_transfer",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <filter id="mul" color-interpolation-filters="sRGB">
              <feFlood flood-color="#fdd835" result="f"/>
              <feBlend in="SourceGraphic" in2="f" mode="multiply"/></filter>
            <filter id="ct" color-interpolation-filters="sRGB">
              <feComponentTransfer>
                <feFuncR type="linear" slope="0.5" intercept="0.25"/>
                <feFuncG type="table" tableValues="1 0"/>
                <feFuncB type="identity"/>
                <feFuncA type="linear" slope="0.6"/></feComponentTransfer></filter>
          </defs>
          <rect x="10" y="10" width="35" height="80" fill="#1e88e5" filter="url(#mul)"/>
          <rect x="55" y="10" width="35" height="80" fill="#e53935" filter="url(#ct)"/>
        </svg>"##,
    );
}

/// **Filters that work on pixels, drawn as bitmaps** (milestone 939): turbulence, lighting,
/// a convolution, a displacement map, arithmetic compositing and a blend in linear light,
/// one of them in a turned group, among shapes that stay vectors.
#[test]
fn pixel_filters_drawn_as_bitmaps() {
    // At the bitmap's own fineness, 5.12 pixels a unit: lighting and displacement work on
    // pixels, and come out otherwise at another one, in the reference renderer as in browsers.
    let source = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <filter id="noise" x="0" y="0" width="1" height="1">
              <feTurbulence type="fractalNoise" baseFrequency="0.04" numOctaves="2" seed="3"/>
              <feComposite in2="SourceGraphic" operator="in"/></filter>
            <filter id="light" x="0" y="0" width="1" height="1">
              <feGaussianBlur in="SourceAlpha" stdDeviation="3" result="b"/>
              <feDiffuseLighting in="b" surfaceScale="4" lighting-color="#fdd835">
                <feDistantLight azimuth="225" elevation="40"/></feDiffuseLighting>
              <feComposite in2="SourceGraphic" operator="in"/></filter>
            <filter id="sharp" x="0" y="0" width="1" height="1">
              <feConvolveMatrix order="3" kernelMatrix="1 1 1 1 1 1 1 1 1"/></filter>
            <filter id="wave" x="-0.2" y="-0.2" width="1.4" height="1.4">
              <feTurbulence baseFrequency="0.05" seed="1" result="t"/>
              <feDisplacementMap in="SourceGraphic" in2="t" scale="6"
                xChannelSelector="R" yChannelSelector="G"/></filter>
            <filter id="mix" x="0" y="0" width="1" height="1">
              <feFlood flood-color="#43a047" result="f"/>
              <feComposite in="SourceGraphic" in2="f" operator="arithmetic" k2="0.5" k3="0.5"/></filter>
            <filter id="mul" x="0" y="0" width="1" height="1">
              <feFlood flood-color="#fdd835" result="f"/>
              <feBlend in="SourceGraphic" in2="f" mode="multiply"/></filter>
          </defs>
          <rect width="100" height="100" fill="#eceff1"/>
          <rect x="5" y="5" width="28" height="40" fill="#1e88e5" filter="url(#noise)"/>
          <circle cx="52" cy="25" r="16" fill="#e53935" filter="url(#light)"/>
          <rect x="72" y="8" width="24" height="34" fill="#8e24aa" filter="url(#sharp)"/>
          <g transform="rotate(15 22 75)">
            <rect x="8" y="60" width="28" height="28" fill="#00897b" filter="url(#wave)"/></g>
          <rect x="44" y="58" width="22" height="34" fill="#e53935" filter="url(#mix)"/>
          <rect x="72" y="58" width="22" height="34" fill="#1e88e5" filter="url(#mul)"/>
          <path d="M0 50 H100" stroke="#263238" stroke-width="1.5"/>
        </svg>"##;
    agrees_at(
        "pixel_filters",
        source,
        512,
        reference_in_linear_light_at(source, 512),
    );
}

/// **`feMorphology` as frus's dilate and erode layers** (milestone 939): a ring grown and a
/// bar shrunk, unequal radii included.
#[test]
fn morphology_dilates_and_erodes() {
    matches_the_reference(
        "morphology",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
          <defs>
            <filter id="grow"><feMorphology operator="dilate" radius="3 1"/></filter>
            <filter id="shrink"><feMorphology operator="erode" radius="4"/></filter>
          </defs>
          <circle cx="30" cy="50" r="16" fill="none" stroke="#1e88e5" stroke-width="3"
            filter="url(#grow)"/>
          <rect x="60" y="15" width="30" height="70" fill="#e53935" filter="url(#shrink)"/>
        </svg>"##,
    );
}

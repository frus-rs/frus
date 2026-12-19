// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! resvg's picture of each cell, on white, as `<dir>/<name>.png`, `size` pixels a side: the
//! cell's size in physical pixels (160 on a screen at scale 1).
//!
//!     cargo run --features references --bin references -- <dir> [size]
//!
//! Each picture is drawn `k` times larger and every `k` by `k` block averaged **in linear
//! light**, the way frus covers an edge: an edge pixel is the area each colour covers, mixed in
//! linear light. resvg mixes the colours on either side of an edge in sRGB; at a scale where
//! edges fall between pixels that alone puts a contrasting edge more than 40 levels apart
//! (milestone 979). `k` is at least 8, and large enough that every pattern tile is a whole
//! number of pixels: resvg rounds a tile to whole pixels, and its tiles would drift otherwise.
//! A picture with a filter is drawn at its own size (`k` is 1), as before.

use frus_svg_pictures::PICTURES;
use resvg::{tiny_skia, usvg};

/// The least factor a picture is drawn larger by.
const LEAST: u32 = 8;
/// The most, whatever its tiles: 153 × 40 is about 6,000 pixels a side.
const MOST: u32 = 40;

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = std::path::PathBuf::from(args.next().expect("an output directory"));
    let size: u32 = args
        .next()
        .map_or(160, |s| s.parse().expect("a size in pixels"));
    std::fs::create_dir_all(&dir).unwrap();
    for picture in PICTURES {
        let tree = usvg::Tree::from_data(picture.source.as_bytes(), &usvg::Options::default())
            .expect(picture.name);
        let scale = size as f32 / tree.size().width();
        // A filter works on the pixels of the drawing it is applied at: a morphology's kernel
        // or a blur's region drawn 8 times larger is not the same filter.
        let k = if tree.filters().is_empty() {
            factor(&tiles(&tree), scale)
        } else {
            1
        };
        let big = size * k;
        let mut pixmap = tiny_skia::Pixmap::new(big, big).unwrap();
        if !picture.linear {
            pixmap.fill(tiny_skia::Color::WHITE);
        }
        let s = scale * k as f32;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(s, s),
            &mut pixmap.as_mut(),
        );
        let rgba = averaged(&on_white_in_linear_light(pixmap.data()), big, k);
        let out =
            tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(size, size).unwrap())
                .unwrap();
        out.save_png(dir.join(format!("{}.png", picture.name)))
            .unwrap();
    }
    println!(
        "{} pictures, {size} pixels a side, in {}",
        PICTURES.len(),
        dir.display()
    );
}

/// Every pattern tile's width and height in the picture's units, scaled by the transforms
/// above it: what resvg multiplies by the drawing's scale and rounds.
fn tiles(tree: &usvg::Tree) -> Vec<f32> {
    let mut out = Vec::new();
    walk(tree.root(), &mut out);
    out
}

fn walk(group: &usvg::Group, out: &mut Vec<f32>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => walk(g, out),
            usvg::Node::Path(path) => {
                let paints = [
                    path.fill().map(usvg::Fill::paint),
                    path.stroke().map(usvg::Stroke::paint),
                ];
                for paint in paints.into_iter().flatten() {
                    if let usvg::Paint::Pattern(pattern) = paint {
                        let (sx, sy) = path
                            .abs_transform()
                            .pre_concat(pattern.transform())
                            .get_scale();
                        let rect = pattern.rect();
                        out.push(rect.width() * sx);
                        out.push(rect.height() * sy);
                        walk(pattern.root(), out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The least `k` from [`LEAST`] to [`MOST`] at which every tile, drawn at `scale × k`, is
/// within a hundredth of a pixel of a whole number; [`MOST`] if none is.
fn factor(tiles: &[f32], scale: f32) -> u32 {
    (LEAST..=MOST)
        .find(|&k| {
            tiles.iter().all(|t| {
                let px = t * scale * k as f32;
                (px - px.round()).abs() < 0.01
            })
        })
        .unwrap_or(MOST)
}

fn lin(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Premultiplied pixels laid on white in linear light, as frus lays a layer: the desktop
/// test's `laid_on_white_in_linear_light`. Opaque pixels come back as they were.
fn on_white_in_linear_light(data: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(data.len());
    for p in data.chunks(4) {
        let a = f32::from(p[3]) / 255.0;
        for &c in &p[..3] {
            let straight = if a > 0.0 {
                (f32::from(c) / 255.0 / a).min(1.0)
            } else {
                0.0
            };
            rgba.push((srgb(lin(straight) * a + (1.0 - a)) * 255.0).round() as u8);
        }
        rgba.push(255);
    }
    rgba
}

/// Opaque `side`-pixel RGBA cut into `k` by `k` blocks, each averaged in linear light.
fn averaged(data: &[u8], side: u32, k: u32) -> Vec<u8> {
    let table: Vec<f32> = (0..=255u8).map(|v| lin(f32::from(v) / 255.0)).collect();
    let (side, k) = (side as usize, k as usize);
    let small = side / k;
    let mut sums = vec![0.0f32; small * small * 3];
    for y in 0..side {
        let row = &data[y * side * 4..(y + 1) * side * 4];
        let out = &mut sums[(y / k) * small * 3..(y / k + 1) * small * 3];
        for x in 0..side {
            let p = &row[x * 4..x * 4 + 3];
            let o = &mut out[(x / k) * 3..(x / k) * 3 + 3];
            for c in 0..3 {
                o[c] += table[p[c] as usize];
            }
        }
    }
    let n = (k * k) as f32;
    let mut rgba = Vec::with_capacity(small * small * 4);
    for px in sums.chunks(3) {
        for &c in px {
            rgba.push((srgb(c / n) * 255.0).round().clamp(0.0, 255.0) as u8);
        }
        rgba.push(255);
    }
    rgba
}

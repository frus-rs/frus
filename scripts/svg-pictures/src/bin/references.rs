// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! resvg's picture of each cell, on white, as `<dir>/<name>.png`, `size` pixels a side: the
//! cell's size in physical pixels (160 on a screen at scale 1).
//!
//!     cargo run --features references --bin references -- <dir> [size]

use frus_svg_pictures::PICTURES;
use resvg::{tiny_skia, usvg};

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
        let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
        if !picture.linear {
            pixmap.fill(tiny_skia::Color::WHITE);
        }
        let scale = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        let rgba = if picture.linear {
            on_white_in_linear_light(pixmap.data())
        } else {
            pixmap.data().to_vec()
        };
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

/// Premultiplied pixels laid on white in linear light, as frus lays a layer: the desktop
/// test's `laid_on_white_in_linear_light`.
fn on_white_in_linear_light(data: &[u8]) -> Vec<u8> {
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

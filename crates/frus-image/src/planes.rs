// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What a decoder of still pictures gives, made RGBA, and what a HEIF container asks for next:
//! crops, turns, mirrors, tiles and an alpha.

use crate::hdr::Hdr;
use crate::heic::HevcPicture;
use crate::heif::{Colour, Rgba, Transform};

/// One decoded picture's planes, each sample widened to 16 bits.
pub(crate) struct Planes {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    /// Chroma subsampling, horizontal and vertical, as shifts; `None` for monochrome.
    pub chroma: Option<(u32, u32)>,
    pub y: Vec<u16>,
    pub u: Vec<u16>,
    pub v: Vec<u16>,
    pub chroma_width: usize,
    pub primaries: u16,
    pub transfer: u16,
    pub matrix: u16,
    pub full_range: bool,
}

impl Planes {
    /// The planes of what a decoder of HEVC gave; `None` when they are not all there.
    pub fn from_i420(picture: HevcPicture) -> Option<Self> {
        let (width, height) = (picture.width as usize, picture.height as usize);
        let (half_width, half_height) = (width.div_ceil(2), height.div_ceil(2));
        let (luma, chroma) = (width.checked_mul(height)?, half_width * half_height);
        if luma == 0 || picture.planes.len() != luma + 2 * chroma {
            return None;
        }
        let part = |from: usize, long: usize| {
            let part = &picture.planes[from..from + long];
            part.iter().map(|v| u16::from(*v)).collect()
        };
        Some(Self {
            width: picture.width,
            height: picture.height,
            depth: 8,
            chroma: Some((1, 1)),
            y: part(0, luma),
            u: part(luma, chroma),
            v: part(luma + chroma, chroma),
            chroma_width: half_width,
            primaries: 2,
            transfer: picture.transfer,
            matrix: picture.matrix,
            full_range: picture.full_range,
        })
    }

    /// How the picture is read when it is HDR, by what `colour` says or, failing that, the stream.
    pub fn hdr(&self, colour: Colour) -> Option<Hdr> {
        let said = |file: Option<u16>, own: u16| file.or((own != 2).then_some(own));
        Hdr::of(
            said(colour.transfer, self.transfer),
            said(colour.primaries, self.primaries),
        )
    }

    /// The picture in RGBA8, opaque, with the matrix and range `colour` gives or, failing
    /// that, the stream's own. An HDR one is brought to sRGB.
    pub fn to_rgba(&self, colour: Colour) -> Rgba {
        let matrix = colour.matrix.unwrap_or(self.matrix);
        let full = colour.full_range.unwrap_or(self.full_range);
        let max = ((1u32 << self.depth) - 1) as f32;
        let scale = (1u32 << self.depth.saturating_sub(8)) as f32;
        let luma = |y: u16| -> f32 {
            if full {
                f32::from(y) / max
            } else {
                (f32::from(y) - 16.0 * scale) / (219.0 * scale)
            }
        };
        let chroma = |c: u16| -> f32 {
            if full {
                (f32::from(c) - (max + 1.0) / 2.0) / max
            } else {
                (f32::from(c) - 128.0 * scale) / (224.0 * scale)
            }
        };
        // The luma weights of red and blue.
        let (kr, kb) = match matrix {
            1 => (0.2126, 0.0722),
            4 => (0.30, 0.11),
            7 => (0.212, 0.087),
            9 | 10 => (0.2627, 0.0593),
            _ => (0.299, 0.114),
        };
        let hdr = self.hdr(colour);
        let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let (w, h) = (self.width as usize, self.height as usize);
        let mut pixels = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let ly = luma(self.y[y * w + x]);
                let rgb = match self.chroma {
                    None => [ly, ly, ly],
                    Some((sx, sy)) => {
                        let k = (y >> sy) * self.chroma_width + (x >> sx);
                        let (u, v) = (self.u[k], self.v[k]);
                        match matrix {
                            // Identity: the planes are green, blue and red.
                            0 => [luma(v), ly, luma(u)],
                            // YCgCo.
                            8 => {
                                let (cg, co) = (chroma(u), chroma(v));
                                let t = ly - cg;
                                [t + co, ly + cg, t - co]
                            }
                            _ => {
                                let (cb, cr) = (chroma(u), chroma(v));
                                let r = ly + (2.0 - 2.0 * kr) * cr;
                                let b = ly + (2.0 - 2.0 * kb) * cb;
                                let g = (ly - kr * r - kb * b) / (1.0 - kr - kb);
                                [r, g, b]
                            }
                        }
                    }
                };
                let [r, g, b] = match hdr {
                    Some(hdr) => hdr.to_srgb(rgb),
                    None => rgb.map(to8),
                };
                pixels.extend_from_slice(&[r, g, b, 255]);
            }
        }
        Rgba {
            width: self.width,
            height: self.height,
            pixels,
        }
    }

    /// The picture's luma as an alpha plane, in the red channel of an RGBA picture.
    pub fn to_alpha(&self, colour: Colour) -> Rgba {
        let full = colour.full_range.unwrap_or(self.full_range);
        let max = ((1u32 << self.depth) - 1) as f32;
        let scale = (1u32 << self.depth.saturating_sub(8)) as f32;
        let pixels = self
            .y
            .iter()
            .flat_map(|&a| {
                let a = if full {
                    f32::from(a) / max
                } else {
                    (f32::from(a) - 16.0 * scale) / (219.0 * scale)
                };
                let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
                [a, a, a, 255]
            })
            .collect();
        Rgba {
            width: self.width,
            height: self.height,
            pixels,
        }
    }
}

impl Rgba {
    /// Pieces of one size laid row by row, `columns` a row, and cut to `width` by `height`.
    pub fn assembled(width: u32, height: u32, columns: usize, pieces: &[Rgba]) -> Self {
        let mut out = Rgba {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        };
        for (k, piece) in pieces.iter().enumerate() {
            let (x0, y0) = (
                (k % columns) as u32 * piece.width,
                (k / columns) as u32 * piece.height,
            );
            let w = piece.width.min(width.saturating_sub(x0)) as usize;
            let h = piece.height.min(height.saturating_sub(y0));
            for y in 0..if w == 0 { 0 } else { h } {
                let src = (y * piece.width) as usize * 4;
                let dst = ((y0 + y) * width + x0) as usize * 4;
                out.pixels[dst..dst + w * 4].copy_from_slice(&piece.pixels[src..src + w * 4]);
            }
        }
        out
    }

    /// Takes the red of `plane` for its alpha, when they are of one size.
    pub fn set_alpha(&mut self, plane: &Rgba, premultiplied: bool) {
        if (plane.width, plane.height) != (self.width, self.height) {
            return;
        }
        let (pixels, _) = self.pixels.as_chunks_mut::<4>();
        for (pixel, a) in pixels.iter_mut().zip(plane.pixels.as_chunks::<4>().0) {
            let a = a[0];
            pixel[3] = a;
            if premultiplied && a > 0 && a < 255 {
                for c in &mut pixel[..3] {
                    *c = (u32::from(*c) * 255 / u32::from(a)).min(255) as u8;
                }
            }
        }
    }

    /// Cropped, turned and mirrored, in order.
    pub fn transformed(self, transforms: &[Transform]) -> Self {
        transforms
            .iter()
            .fold(self, |out, transform| match *transform {
                Transform::Crop(x, y, w, h) => cropped(out, x, y, w, h),
                Transform::Rotate(quarters) => rotated(out, quarters),
                Transform::Mirror(axis) => mirrored(out, axis),
            })
    }
}

// --- Crop, rotation and mirroring ---

/// The `w` by `h` part of `image` whose top-left corner is at `(x, y)`.
fn cropped(image: Rgba, x: u32, y: u32, w: u32, h: u32) -> Rgba {
    let stride = image.width as usize * 4;
    let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
    for row in y as usize..(y + h) as usize {
        let start = row * stride + x as usize * 4;
        pixels.extend_from_slice(&image.pixels[start..start + w as usize * 4]);
    }
    Rgba {
        width: w,
        height: h,
        pixels,
    }
}

/// `image` turned anticlockwise by `quarters` quarter turns.
fn rotated(image: Rgba, quarters: u8) -> Rgba {
    let (w, h) = (image.width as usize, image.height as usize);
    let at = |x: usize, y: usize| &image.pixels[(y * w + x) * 4..(y * w + x) * 4 + 4];
    match quarters % 4 {
        0 => image,
        2 => {
            let mut pixels = Vec::with_capacity(image.pixels.len());
            for y in (0..h).rev() {
                for x in (0..w).rev() {
                    pixels.extend_from_slice(at(x, y));
                }
            }
            Rgba { pixels, ..image }
        }
        q => {
            // A quarter anticlockwise: the new picture's row `y` is the old column
            // `w - 1 - y`, read down; three quarters: the old column `y`, read up.
            let mut pixels = Vec::with_capacity(image.pixels.len());
            for ny in 0..w {
                for nx in 0..h {
                    let (x, y) = if q == 1 {
                        (w - 1 - ny, nx)
                    } else {
                        (ny, h - 1 - nx)
                    };
                    pixels.extend_from_slice(at(x, y));
                }
            }
            Rgba {
                width: image.height,
                height: image.width,
                pixels,
            }
        }
    }
}

/// `image` mirrored: about its vertical axis (`0`, left and right swapped) or its
/// horizontal one (`1`, top and bottom).
fn mirrored(image: Rgba, axis: u8) -> Rgba {
    let (w, h) = (image.width as usize, image.height as usize);
    let mut pixels = Vec::with_capacity(image.pixels.len());
    for y in 0..h {
        let sy = if axis == 1 { h - 1 - y } else { y };
        for x in 0..w {
            let sx = if axis == 0 { w - 1 - x } else { x };
            let k = (sy * w + sx) * 4;
            pixels.extend_from_slice(&image.pixels[k..k + 4]);
        }
    }
    Rgba { pixels, ..image }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **A filtered group drawn as a bitmap**, when its filter has a primitive no layer draws.
//!
//! Lighting, turbulence, a convolution, a displacement map, arithmetic compositing, and the
//! colour operations that mix channels in linear light all work on the pixels of the group,
//! not on its shapes, and frus's layers have none of them. Such a group is drawn once, when
//! the picture is parsed, by the parser's own reference renderer, which has every primitive,
//! and stands in the picture as a bitmap; everything around it stays vectors.
//!
//! The bitmap has `PIXELS_PER_UNIT` pixels per unit of the picture, more for a small
//! picture (an icon), so that it stays sharp at the sizes it is shown, and at most
//! `MAX_SIDE` pixels a side. None of those primitives costs more per pixel in a finer
//! bitmap; morphology, whose cost grows with the square of its radius in pixels, is a layer
//! instead (`effect.rs`).

use frus_core::{Affine, ImageData};
use resvg::tiny_skia;

use crate::{text, Item};

/// Pixels per unit of the picture, at least.
const PIXELS_PER_UNIT: f32 = 4.0;
/// The picture's longest side is worth at least this many pixels, so that a small picture's
/// filtered group is not drawn coarse.
const PICTURE_PIXELS: f32 = 512.0;
/// The bitmap's longest side, at most.
const MAX_SIDE: f32 = 2048.0;

/// `node`, a filtered group of a picture whose size is `picture`, drawn as a bitmap in the
/// picture's coordinates; its opacity, clip and mask are drawn in it. `None` when it holds
/// what this renderer would draw otherwise than frus does — text, laid out by frus, and
/// bitmaps — or nothing at all.
pub(crate) fn group(node: &usvg::Node, picture: (f32, f32)) -> Option<Item> {
    let usvg::Node::Group(group) = node else {
        return None;
    };
    if !drawable(group) {
        return None;
    }
    let bbox = node.abs_layer_bounding_box()?;
    let (bx, by, bw, bh) = (bbox.x(), bbox.y(), bbox.width(), bbox.height());
    let mut scale = PIXELS_PER_UNIT.max(PICTURE_PIXELS / picture.0.max(picture.1).max(1e-3));
    scale = scale.min(MAX_SIDE / bw.max(bh));
    let width = (bw * scale).ceil().max(1.0) as u32;
    let height = (bh * scale).ceil().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;

    // `render_node` draws the group through its own transform, after `transform` and a move
    // by the bounding box's corner; the transforms of the groups around it are brought in
    // here, so that the bitmap is the group as it stands in the picture.
    let own = group.transform();
    let around = group.abs_transform().pre_concat(own.invert()?);
    let transform = tiny_skia::Transform::from_scale(scale, scale)
        .pre_translate(-bx, -by)
        .pre_concat(around)
        .pre_translate(bx, by);
    resvg::render_node(node, transform, &mut pixmap.as_mut())?;

    // tiny-skia's pixels are premultiplied; an image's are not.
    let mut rgba = pixmap.take();
    if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return None;
    }
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = p[3];
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
            }
        }
    }
    Some(Item::Image {
        image: ImageData::from_rgba(width, height, rgba).into_handle(),
        transform: Affine::scale(1.0 / scale, 1.0 / scale).then(Affine::translation(bx, by)),
    })
}

/// Whether everything in `group` is drawn by the reference renderer as frus draws it.
fn drawable(group: &usvg::Group) -> bool {
    group.children().iter().all(|node| match node {
        usvg::Node::Group(child) => drawable(child),
        usvg::Node::Path(path) => !path.id().starts_with(text::MARKER),
        // Drawn by frus's decoder, not by the reference renderer, which is built without one.
        usvg::Node::Image(image) => matches!(image.kind(), usvg::ImageKind::SVG(_)),
        usvg::Node::Text(_) => false,
    })
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Render orchestration: gathers the content painters — rectangles, images,
//! paths, text — and handles **layers** ([`Primitive::Layer`]).
//!
//! A layer is rendered **separately** into a full-surface texture (a pre-pass,
//! submitted on its own so the instance buffers are not aliased), then composited
//! as a single block at its group opacity by the [`CompositePainter`]. Group alpha
//! is therefore correct, with no double-blending where children overlap.
//!
//! Every pipeline is created up front ([`Painters::new`]) then **warmed up**
//! ([`Painters::warm_up`]): the first real frame compiles no shader, so it never
//! stutters.

use crate::batch;
use bytemuck::{Pod, Zeroable};
use frus_core::{
    BoxFit, Color, ColorFilter, ImageData, ImageFilter, LayerFilter, MaskShader, Path, Point,
    Primitive, Rect, Scene,
};
use std::collections::HashMap;
use wgpu::util::DeviceExt;

use crate::filter::FilterPainter;
use crate::image::ImagePainter;
use crate::painter::Painter;
use crate::path::PathPainter;
use crate::text::TextPainter;

/// A vertex of the unit quad, which covers the whole surface.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct QuadVertex {
    pos: [f32; 2],
}

impl QuadVertex {
    fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRS: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Float32x2];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<QuadVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRS,
        }
    }
}

const QUAD_VERTICES: &[QuadVertex] = &[
    QuadVertex { pos: [0.0, 0.0] },
    QuadVertex { pos: [1.0, 0.0] },
    QuadVertex { pos: [1.0, 1.0] },
    QuadVertex { pos: [0.0, 0.0] },
    QuadVertex { pos: [1.0, 1.0] },
    QuadVertex { pos: [0.0, 1.0] },
];
const QUAD_VERTEX_COUNT: u32 = 6;

/// The unit quad's vertex layout, shared with the custom pipelines (milestone 792).
pub(crate) fn quad_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    QuadVertex::layout()
}

/// A composite instance: the clip, the **inverse** transform (screen → texture)
/// and the group opacity.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CompInstance {
    clip: [f32; 4],
    /// The linear part of the affine inverse: `ia, ib, ic, id`.
    inv_lin: [f32; 4],
    /// `ie, if, opacity, _` — the inverse's translation plus the group opacity.
    inv_tr_opacity: [f32; 4],
    /// The clip shape: `[kind, _, _, _]` (0 = rect, 1 = rrect, 2 = oval).
    shape: [f32; 4],
    /// The corner radii of a rrect: `[tl, tr, br, bl]`.
    radii: [f32; 4],
    /// Where the layer's texture lies on the target: `[x, y, width, height]`, in pixels
    /// (milestone 610). The whole target for a layer that may draw anywhere.
    region: [f32; 4],
    /// Where the composite quad lies on the target: `[x, y, width, height]`, in pixels. The
    /// region itself for a layer that is not transformed; the box its transformed region
    /// covers, held to its clip, for one that is (milestone 831).
    quad: [f32; 4],
    /// A pattern's tile, `[x, y, width, height]` in the layer's flat coordinates, whose
    /// texture is repeated across the clip; a width of nought for every other layer
    /// (milestone 978).
    tile: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Viewport {
    size: [f32; 2],
    _pad: [f32; 2],
}

/// A layer's colour filter and mask, as the fragment shader reads them.
///
/// This rides in a **uniform** rather than in the instance, because a colour matrix
/// alone is twenty floats and a vertex attribute budget is a small, fixed thing. Each
/// layer already has its own bind group for its texture, so a slice of one shared
/// buffer costs nothing extra.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct FilterParams {
    /// `[colour kind, mask kind, colour blend, mask blend]`. Colour kind: 0 none,
    /// 1 matrix, 2 a colour blended in. Mask kind: 0 none, 1 linear, 2 radial.
    flags: [f32; 4],
    /// The colour matrix, one row per output channel, then the constant column.
    rows: [[f32; 4]; 4],
    constants: [f32; 4],
    /// The colour of a `Mode` colour filter.
    mode_color: [f32; 4],
    /// Linear: `(from.x, from.y, to.x, to.y)`. Radial: `(cx, cy, radius, _)`.
    mask_geom: [f32; 4],
    mask_c0: [f32; 4],
    mask_c1: [f32; 4],
    /// `[mode + 1, _, _, _]`: how the layer meets what is under it, `0` painting it over
    /// (milestone 646).
    blend: [f32; 4],
}

impl FilterParams {
    /// Uniform bindings must start at a device-aligned offset; 256 bytes is the
    /// strictest alignment in practice, so the layers take one slot each.
    const STRIDE: wgpu::BufferAddress = 256;

    /// Translates a scene-level filter into the numbers the shader wants. The image
    /// filter is not here: it has already run, as a pre-pass over the layer texture.
    fn new(filter: &LayerFilter) -> FilterParams {
        let mut p = FilterParams::default();
        match filter.color {
            None => {}
            Some(ColorFilter::Matrix(m)) => {
                p.flags[0] = 1.0;
                for row in 0..4 {
                    p.rows[row] = [m[row * 5], m[row * 5 + 1], m[row * 5 + 2], m[row * 5 + 3]];
                    p.constants[row] = m[row * 5 + 4];
                }
            }
            Some(ColorFilter::Mode(color, mode)) => {
                p.flags[0] = 2.0;
                p.flags[2] = mode.code() as f32;
                p.mode_color = color.to_array();
            }
        }
        if let Some(mask) = filter.mask {
            p.flags[1] = mask.shader.code() as f32 + 1.0;
            p.flags[3] = mask.blend.code() as f32;
            let (geom, c0, c1) = match mask.shader {
                MaskShader::Linear {
                    from,
                    to,
                    from_color,
                    to_color,
                } => ([from.x, from.y, to.x, to.y], from_color, to_color),
                MaskShader::Radial {
                    center,
                    radius,
                    from_color,
                    to_color,
                } => ([center.x, center.y, radius, 0.0], from_color, to_color),
            };
            p.mask_geom = geom;
            p.mask_c0 = c0.to_array();
            p.mask_c1 = c1.to_array();
        }
        if let Some(mode) = filter.blend {
            p.blend[0] = mode.code() as f32 + 1.0;
        }
        p
    }
}

/// The MSAA sample count we aim for: 4× is a good quality/cost trade-off and the
/// most widely supported, including the llvmpipe software rasteriser.
pub(crate) const MSAA_SAMPLES: u32 = 4;

/// Returns the MSAA sample count to use for `format` on this adapter:
/// [`MSAA_SAMPLES`] when supported, otherwise 1, which disables MSAA. Called once
/// at init by the windowed renderer and by the offscreen path alike.
pub(crate) fn preferred_sample_count(adapter: &wgpu::Adapter, format: wgpu::TextureFormat) -> u32 {
    let flags = adapter.get_texture_format_features(format).flags;
    if flags.sample_count_supported(MSAA_SAMPLES) {
        MSAA_SAMPLES
    } else {
        1
    }
}

/// A layer ready to be composited: its texture, opacity and clip, plus the
/// **inverse** transform (screen → texture) to apply when sampling.
struct LayerComposite {
    view: wgpu::TextureView,
    /// The coverage mask (`ClipShape::Path`): the path rendered in white. Other
    /// shapes get a solid 1×1 white texture, a neutral multiplication.
    mask: wgpu::TextureView,
    opacity: f32,
    clip: [f32; 4],
    /// The clip shape: `[kind, _, _, _]` — `kind` 0 = rect, 1 = rrect, 2 = oval,
    /// 3 = path, meaning a mask.
    shape: [f32; 4],
    /// The corner radii of a rrect: `[tl, tr, br, bl]`; for a path, where its mask lies on
    /// the target: `[x, y, width, height]`.
    radii: [f32; 4],
    /// The affine inverse `[ia, ib, ic, id, ie, if]`; identity means no transform.
    inverse: [f32; 6],
    /// The colour filter and mask, applied in the compositing fragment.
    filter: LayerFilter,
    /// Where its texture lies on the target, when it is not the whole of it.
    region: Option<[f32; 4]>,
    /// Where its composite quad lies, when it is not the region (milestone 831).
    quad: Option<[f32; 4]>,
    /// An application's shader or GPU pass colouring it, through a pipeline of its own
    /// (milestone 792).
    custom: Option<crate::custom::CustomDraw>,
    /// A pattern's tile, `[x, y, width, height]` in the layer's flat coordinates: its texture
    /// holds that one tile and is repeated (milestone 978).
    tile: Option<[f32; 4]>,
}

/// **The part of the target a layer can draw on**, in whole pixels: its clip, held to the
/// target (milestone 610). `None` when it may draw anywhere, and has the whole target: a
/// layer that is filtered or painted over a backdrop, or one with such a layer inside it.
/// Those spread their content past its clip. A layer clipped to a path has a region too
/// (milestone 980): its path moves with it, and its mask covers only its clip. Each layer of
/// a Lottie animation is clipped to a path, and a row of four masked ones on a phone held
/// 160 textures the size of the screen, 1.2 GB.
///
/// A layer used to be rendered into a texture the size of the target and composited by a
/// quad covering it, whatever it held: on a phone, a group-opacity layer of 56 × 32 px cost
/// two passes over 1080 × 2340 multisampled pixels a frame.
fn layer_region(
    clip: Rect,
    _clip_shape: &frus_core::ClipShape,
    transform: &Option<frus_core::LayerTransform>,
    filter: &LayerFilter,
    primitives: &[Primitive],
    w: u32,
    h: u32,
) -> Option<Rect> {
    if filter.image.is_some_and(|f| !f.is_identity())
        || filter.backdrop.is_some()
        || !primitives.iter().all(boundable)
    {
        return None;
    }
    // A **transformed** layer's texture holds its content flat, where it was laid out, and
    // the composite moves it (milestone 831). The part of the flat content that can reach the
    // screen is what the transform sends into the clip: the clip on the target, taken back
    // through the inverse. That is where the texture has to be — and no more: a wheel's
    // rows, one transformed layer each, were each given a texture the size of the screen,
    // and a picker page on a phone drew forty-five of them, 434 MB, a quarter of a second a
    // frame. Its shader-coloured and passed layers keep the whole target: their own draws
    // read the region as the box they paint.
    let clip = match transform {
        None => clip,
        Some(t) => {
            if filter.shader.is_some() || filter.external.is_some() {
                return None;
            }
            let [a, b, c, d, ..] = t.affine.m;
            if (a * d - b * c).abs() < 1e-6 {
                return None;
            }
            let on_target = clip.intersect(Rect::new(0.0, 0.0, w as f32, h as f32));
            if on_target.width <= 0.0 || on_target.height <= 0.0 {
                // Nothing of it reaches the target: one pixel, which draws nothing.
                return Some(Rect::new(0.0, 0.0, 1.0, 1.0));
            }
            // A pixel more all round, so that the texels a sample at the clip's edge blends
            // with are the content's own rather than the texture's clamped border.
            let flat = bounds_under(t.affine.inverse(), on_target);
            Rect::new(
                flat.x - 2.0,
                flat.y - 2.0,
                flat.width + 4.0,
                flat.height + 4.0,
            )
        }
    };
    // No larger than what it holds (milestone 796): a layer's clip is often the screen's —
    // a group faded, a shader mask over a title — while what it draws is a line of text.
    // Its texture, its multisampled pass and its compositing draw were the screen's size;
    // the shimmering title of the shader gallery was a full-screen shader every frame.
    // What it holds is the batch planner's footprint, the one the draw order already trusts,
    // grown by a margin for an antialiased edge; a line of text, its whole width.
    let clip = match content_footprint(clip, filter, primitives) {
        Some(content) => clip.intersect(Rect::new(
            content.x - CONTENT_MARGIN,
            content.y - CONTENT_MARGIN,
            content.width + 2.0 * CONTENT_MARGIN,
            content.height + 2.0 * CONTENT_MARGIN,
        )),
        None => clip,
    };
    let x0 = clip.x.max(0.0).floor();
    let y0 = clip.y.max(0.0).floor();
    let x1 = (clip.x + clip.width).min(w as f32).ceil();
    let y1 = (clip.y + clip.height).min(h as f32).ceil();
    if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
        // Nothing of it is on the target: one pixel, which draws nothing.
        return Some(Rect::new(
            x0.min(w as f32 - 1.0).max(0.0),
            y0.min(h as f32 - 1.0).max(0.0),
            1.0,
            1.0,
        ));
    }
    // Nothing gained, and a texture of a different size, for a layer that covers it all. A
    // transformed one keeps its region all the same: its quad is where the transform sends
    // it, and a texture drawn at another scale than its own is placed by it (milestone 850).
    if x0 <= 0.0 && y0 <= 0.0 && x1 >= w as f32 && y1 >= h as f32 && transform.is_none() {
        return None;
    }
    Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// The box `rect` covers once moved by `affine`: all four corners, so that a rotation is
/// held as well as a scale.
fn bounds_under(affine: frus_core::Affine, rect: Rect) -> Rect {
    let corners = [
        (rect.x, rect.y),
        (rect.x + rect.width, rect.y),
        (rect.x, rect.y + rect.height),
        (rect.x + rect.width, rect.y + rect.height),
    ]
    .map(|(x, y)| affine.apply(Point::new(x, y)));
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in corners {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Where a layer's composite quad goes on the target, in whole pixels: `None` when it is
/// the texture's region, as it is for a layer that is not transformed. A transformed layer
/// paints where its transform sends the region, and only inside its clip (milestone 831).
fn layer_quad(
    region: Rect,
    clip: Rect,
    transform: &Option<frus_core::LayerTransform>,
    w: u32,
    h: u32,
) -> Option<[f32; 4]> {
    let t = transform.as_ref()?;
    let on = bounds_under(t.affine, region)
        .intersect(clip)
        .intersect(Rect::new(0.0, 0.0, w as f32, h as f32));
    let x0 = on.x.floor();
    let y0 = on.y.floor();
    let x1 = (on.x + on.width).ceil();
    let y1 = (on.y + on.height).ceil();
    if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
        // Nothing of it lands on the target: a quad of no size, which covers no pixel.
        return Some([0.0, 0.0, 0.0, 0.0]);
    }
    Some([x0, y0, x1 - x0, y1 - y0])
}

/// How far past its footprint a layer's content may paint, in pixels: an antialiased edge.
const CONTENT_MARGIN: f32 = 16.0;

/// Where a layer's content draws, inside `clip`: its primitives' footprints, and the box its
/// shader or GPU pass paints. `None` when it holds nothing with a footprint.
///
/// Text is trusted for its lines, not its width: a title laid out in a box narrower than
/// what it draws (a collapsing app bar's, mid-way) spills sideways, so a line of text counts
/// as the clip's whole width, and as much again as its own height above and below. A layer
/// inside counts as its own clip.
fn content_footprint(clip: Rect, filter: &LayerFilter, primitives: &[Primitive]) -> Option<Rect> {
    let own = filter
        .shader
        .as_ref()
        .map(|s| s.rect())
        .or(filter.external.as_ref().map(|e| e.rect()));
    primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::Text { bounds, .. } | Primitive::RichText { bounds, .. } => {
                let reach = bounds.height.max(CONTENT_MARGIN);
                Some(Rect::new(
                    clip.x,
                    bounds.y - reach,
                    clip.width,
                    bounds.height + 2.0 * reach,
                ))
            }
            Primitive::Layer { clip, .. } => Some(*clip),
            _ => batch::footprint(p).map(|(_, bounds)| bounds),
        })
        .chain(own)
        .reduce(|a, b| a.union(b))
}

/// Whether a layer is only an application's shader filling its box, or a GPU pass: it has
/// no content of its own to render before it is composited (milestone 792).
fn custom_only(filter: &LayerFilter, primitives: &[Primitive]) -> bool {
    filter.external.is_some() || (filter.shader.is_some() && primitives.is_empty())
}

/// **A clip around a shader or a GPU pass, folded into it** (milestone 796): the layer to
/// composite instead of `primitive`, when `primitive` is a layer that only clips — or fades —
/// a single shader filling a box, or a single GPU pass.
///
/// Such a layer has no content but the shader, and the shader changes every frame it
/// plays: the layer was rendered again every frame into a texture of its own — a
/// multisampled pass the size of the box — only to be composited with a rounded corner.
/// The compositing draw clips with a rounded rectangle, an oval or a rectangle as well as
/// the layer's draw would: the shader is composited once, straight onto the frame, clipped
/// to the outer layer's shape. A rounded card around an animated shader (the gallery's
/// plasma) costs one draw instead of two passes.
///
/// Only where the result is the same: the outer layer has no transform and no filter, its
/// shape is not a path; the inner layer is unclipped by a shape of its own and untransformed;
/// and its clip holds the outer one — or the outer one is a plain rectangle, and the two
/// rectangles meet in a rectangle.
fn folded_clip(primitive: &Primitive) -> Option<Primitive> {
    let Primitive::Layer {
        primitives,
        opacity,
        clip,
        clip_shape,
        transform: None,
        filter,
        ..
    } = primitive
    else {
        return None;
    };
    let [Primitive::Layer {
        primitives: inner,
        opacity: inner_opacity,
        clip: inner_clip,
        clip_shape: frus_core::ClipShape::Rect,
        transform: None,
        filter: inner_filter,
        owner,
    }] = primitives.as_slice()
    else {
        return None;
    };
    if *filter != LayerFilter::NONE
        || matches!(
            clip_shape,
            frus_core::ClipShape::Path(_) | frus_core::ClipShape::RSuperellipse(_)
        )
        || !custom_only(inner_filter, inner)
        || inner_filter.backdrop.is_some()
        || inner_filter.blend.is_some()
    {
        return None;
    }
    let (clip, clip_shape) = if matches!(clip_shape, frus_core::ClipShape::Rect) {
        (clip.intersect(*inner_clip), frus_core::ClipShape::Rect)
    } else if holds(*inner_clip, *clip) {
        (*clip, clip_shape.clone())
    } else {
        return None;
    };
    Some(Primitive::Layer {
        primitives: inner.clone(),
        opacity: opacity * inner_opacity,
        clip,
        clip_shape,
        transform: None,
        filter: inner_filter.clone(),
        owner: *owner,
    })
}

/// Whether `outer` holds all of `inner`, to a hundredth of a pixel.
fn holds(outer: Rect, inner: Rect) -> bool {
    const SLACK: f32 = 0.01;
    outer.x <= inner.x + SLACK
        && outer.y <= inner.y + SLACK
        && outer.x + outer.width >= inner.x + inner.width - SLACK
        && outer.y + outer.height >= inner.y + inner.height - SLACK
}

/// Whether a primitive can be drawn moved: everything but a layer that needs the whole
/// target, by [`layer_region`]'s rule.
fn boundable(primitive: &Primitive) -> bool {
    match primitive {
        Primitive::Layer {
            primitives,
            transform,
            filter,
            ..
        } => {
            transform.is_none()
                && filter.image.is_none_or(|f| f.is_identity())
                && filter.backdrop.is_none()
                && primitives.iter().all(boundable)
        }
        _ => true,
    }
}

/// `primitives` moved into a region's own frame, its corner at the origin.
fn into_region(
    primitives: &[Primitive],
    region: Option<Rect>,
) -> std::borrow::Cow<'_, [Primitive]> {
    match region {
        Some(r) => std::borrow::Cow::Owned(
            primitives
                .iter()
                .map(|p| p.translated(-r.x, -r.y))
                .collect(),
        ),
        None => std::borrow::Cow::Borrowed(primitives),
    }
}

/// A draw waiting for the frame underneath it to exist: a backdrop, or a layer that
/// blends with what is under it. The frame is drawn up to it, read, and the draw pointed
/// at what was read.
struct Cut {
    /// Its index in the composite draw list. Everything before it is what it reads.
    at: usize,
    /// The scene index of the layer it belongs to, which is how the frame is cut: the
    /// copy is taken just before the **batch** that draws that layer.
    scene: usize,
    kind: CutKind,
}

/// What a [`Cut`] does with the frame it reads.
enum CutKind {
    /// Filters it, and draws the result.
    Backdrop {
        filter: ImageFilter,
        /// `true` for [`frus_core::BlendMode::Src`]: the filtered copy **replaces** what
        /// it was copied from rather than being painted over it.
        replace: bool,
        /// The sharing key, when several backdrops are filtered once between them.
        key: Option<u64>,
    },
    /// Copies it as it is, for the layer to blend with (milestone 646).
    Blend,
}

/// A copy of `source`, `w × h`, to read while `source` is drawn on.
fn copy_of(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    source: &wgpu::Texture,
    w: u32,
    h: u32,
) -> wgpu::Texture {
    let size = wgpu::Extent3d {
        width: w.max(1),
        height: h.max(1),
        depth_or_array_layers: 1,
    };
    let copy = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("frus.under"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("frus.encoder.under"),
    });
    encoder.copy_texture_to_texture(source.as_image_copy(), copy.as_image_copy(), size);
    queue.submit(std::iter::once(encoder.finish()));
    copy
}

/// This frame's draws, prepared once and replayed by whichever pass draws them.
///
/// The batches are the **whole** order of the frame, layers included: a layer is one
/// batch of its own, holding the scene index of the group, and `layer_draws` says which
/// composite draws that batch issues — two when the layer takes a backdrop (the filtered
/// copy, then the layer over it), one otherwise.
struct ContentPlan<'a> {
    batches: &'a [batch::Batch],
    rect_ranges: &'a [std::ops::Range<u32>],
    image_ranges: &'a [std::ops::Range<u32>],
    path_ranges: &'a [std::ops::Range<u32>],
    decoration_ranges: &'a [std::ops::Range<u32>],
    decoration_base: u32,
    /// Scene index of a layer → the composite draws that put it on the screen.
    layer_draws: &'a HashMap<usize, std::ops::Range<usize>>,
    /// How many text batches precede each batch, so a pass over a *range* of batches
    /// still hands the text painter the right renderer.
    text_slots: &'a [usize],
}

/// A layer texture **kept across frames** — a repaint boundary on the GPU side —
/// together with a snapshot of its content and its dimensions: as long as those do
/// not change the texture is reused as is, and the pre-pass (submit, tessellation
/// and draw) is skipped entirely.
struct CachedLayer {
    /// What the layer draws, **in its own frame**: moved so that its region starts at
    /// the origin. A layer carried across the screen whole — a row scrolled — draws the
    /// same there, and is not rendered again (milestone 610).
    primitives: Vec<Primitive>,
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    /// The image filter already baked into `texture`. Part of the key: the same
    /// primitives blurred by a different amount are a different picture, and an
    /// animated blur would otherwise hold the first frame it drew for ever.
    image: Option<ImageFilter>,
    /// The scale its content was drawn at: other than one for a transformed layer drawn at
    /// the scale it is shown at (milestone 850). Its texture is `width`×`height` times this.
    scale: f32,
    /// Its transform the last frame it was drawn, to tell a scale at rest from one
    /// animating (milestone 850).
    affine: Option<frus_core::Affine>,
    /// How far into the texture its content was drawn, when drawn at another scale than its
    /// own: a fraction of a texel, so that its texels fall on the screen's pixels
    /// (milestone 850, see `raster::texel_offset`).
    offset: [f32; 2],
}

/// A layer's texture as [`Painters::layer_texture`] hands it back: its view, every mip level
/// included, the scale its content was drawn at, and its size in texels (milestone 850).
struct DrawnLayer {
    view: wgpu::TextureView,
    scale: f32,
    size: (u32, u32),
    offset: [f32; 2],
}

/// The scale a layer's texture is drawn at and its mip levels (milestone 850): one and one
/// for a layer that is not transformed. `filtered` when an image filter is baked into it —
/// its radius is in the content's units, so it is drawn at its own size and kept one level.
/// `whole` when its texture is the whole target (a backdrop, a path clip, a shader, a
/// transformed layer inside it): what it draws is placed in the target's own pixels, so it
/// is drawn at its own size too, with a chain when it is shown smaller.
#[allow(clippy::too_many_arguments)]
fn raster_plan(
    affine: Option<frus_core::Affine>,
    filtered: bool,
    whole: bool,
    rw: u32,
    rh: u32,
    w: u32,
    h: u32,
    max_dim: u32,
    kept: Option<crate::raster::Kept>,
) -> (f32, u32) {
    let Some(affine) = affine else {
        return (1.0, 1);
    };
    if filtered {
        return (1.0, 1);
    }
    let (most, least) = crate::raster::stretch(affine.m);
    let scale = if whole {
        1.0
    } else {
        let limit = crate::raster::scale_limit(rw, rh, w, h, max_dim);
        crate::raster::chosen_scale(most, limit, kept)
    };
    let levels = if crate::raster::needs_chain(least, scale) {
        let (tw, th) = crate::raster::scaled_size(rw, rh, scale, max_dim);
        crate::mipmap::level_count(tw, th)
    } else {
        1
    };
    (scale, levels)
}

/// Points a layer's composite draw at a texture drawn `scale` times larger than its region
/// (milestone 850): the inverse goes on to the texture's texels, and the region is measured
/// in them. The quad, where it lands on the screen, does not move.
fn drawn_at(entry: &mut LayerComposite, scale: f32, size: (u32, u32), offset: [f32; 2]) {
    if scale == 1.0 {
        return;
    }
    entry.inverse = crate::raster::scaled_inverse(entry.inverse, scale);
    if let Some(r) = entry.region.as_mut() {
        // Its content lies `offset` into the texture (see `raster::texel_offset`).
        *r = [
            r[0] * scale - offset[0],
            r[1] * scale - offset[1],
            size.0 as f32,
            size.1 as f32,
        ];
    }
}

/// What the painters keep for one surface from a frame to the next: the multisampled scratch
/// targets, the staging texture and the cached layers. The main surface's live in the painters;
/// each other window's in its own [`WindowSurface`](crate::WindowSurface) (milestone 827).
#[derive(Default)]
pub(crate) struct SurfaceTargets {
    msaa: Vec<MsaaScratch>,
    stage: Option<MsaaScratch>,
    layers: Vec<CachedLayer>,
    passes: std::collections::HashMap<u64, crate::custom::PassSlot>,
}

impl SurfaceTargets {
    /// Lets go of every target kept for the surface (milestone 840): its window is out of
    /// sight, and its next frame makes them again. The GPU passes stay, as the main window's do:
    /// what they keep is the application's.
    pub(crate) fn clear(&mut self) {
        *self = Self {
            passes: std::mem::take(&mut self.passes),
            ..Self::default()
        };
    }
}

/// An intermediate MSAA texture reused as a render target: painting happens there,
/// multisampled, then **resolves** to the single-sample target. One is enough — the
/// layer pre-passes and the main pass are all full-surface and take turns using it,
/// since their submits are sequential.
struct MsaaScratch {
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    texture: wgpu::Texture,
    /// Made with [`wgpu::TextureUsages::TRANSIENT_ATTACHMENT`]: on a tiled GPU it lives in
    /// the tile memory and takes no memory of its own (milestone 796). It can only be
    /// cleared at the start of a pass and is never stored, so only a draw done in **one**
    /// pass may use it.
    transient: bool,
    /// Whether this frame drew with it: what no draw of a frame used is let go at its end.
    used: bool,
}

/// What a texture takes in GPU memory, its samples and levels included. Every texture the
/// painters keep is four bytes a texel (the glyph atlases are counted on their own).
fn texture_bytes(texture: &wgpu::Texture) -> u64 {
    let mut texels = 0;
    for level in 0..texture.mip_level_count() {
        let w = (texture.width() >> level).max(1) as u64;
        let h = (texture.height() >> level).max(1) as u64;
        texels += w * h;
    }
    texels * 4 * texture.sample_count() as u64
}

/// The layer compositing pipeline.
struct CompositePainter {
    pipeline: wgpu::RenderPipeline,
    /// The same pipeline with blending off, so a draw can **replace** what is under
    /// it instead of painting over it. Only a backdrop asks for that
    /// ([`frus_core::BlendMode::Src`]).
    pipeline_src: wgpu::RenderPipeline,
    viewport_buffer: wgpu::Buffer,
    viewport_bind_group: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    quad_vertex_buffer: wgpu::Buffer,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    /// The bind groups for this frame's layer textures.
    bind_groups: Vec<wgpu::BindGroup>,
    /// The **neutral** mask, 1×1 opaque white: bound when a layer has no path clip,
    /// so alpha is multiplied by 1 and nothing changes.
    white_mask: wgpu::Texture,
    /// This frame's filter parameters, one aligned slot per layer.
    filter_buffer: wgpu::Buffer,
    filter_capacity: usize,
    /// The layers an application's shader or GPU pass colours (milestone 792).
    pub(crate) custom: crate::custom::CustomPainter,
}

impl CompositePainter {
    /// A view of the neutral mask, opaque white, bound to layers with no path clip.
    fn white_mask_view(&self) -> wgpu::TextureView {
        self.white_mask
            .create_view(&wgpu::TextureViewDescriptor::default())
    }
}

impl CompositePainter {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        sample_count: u32,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("frus.composite.shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/composite.wgsl").into()),
        });

        let viewport_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frus.composite.viewport"),
            size: std::mem::size_of::<Viewport>() as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let viewport_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frus.composite.viewport.bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                // The fragment also reads `viewport.size`, to counter-rotate a layer.
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let viewport_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frus.composite.viewport.bind_group"),
            layout: &viewport_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: viewport_buffer.as_entire_binding(),
            }],
        });

        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frus.composite.texture.bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // The path clip mask, sampled in the fragment shader.
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // The colour filter and mask.
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                // What is under a layer that blends with it (milestone 646).
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        // Linear: a layer that is scaled or turned falls between texels, and the nearest one
        // drops strokes from text and steps edges (milestone 732). A layer that is neither
        // samples texel centres, where linear reads exactly the texel.
        //
        // Trilinear: a layer shown smaller than its texture has a mip chain, and reads the
        // levels whose texels match the screen's (milestone 850). Every other texture bound
        // here has one level, which this reads as plain bilinear.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("frus.composite.sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("frus.composite.pipeline_layout"),
            bind_group_layouts: &[Some(&viewport_layout), Some(&texture_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("frus.composite.pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(QuadVertex::layout()), Some(comp_instance_layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // **Premultiplied**, unlike every other pipeline here, because
                    // what this one samples is a layer texture and a layer texture is
                    // premultiplied: it was painted over a transparent target. Passing
                    // it through the straight-alpha blend would multiply the colour by
                    // the coverage a second time, which is invisible on opaque content
                    // and wrong everywhere else — a mask fade would run to black
                    // instead of to the background.
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache,
        });

        let pipeline_src = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("frus.composite.pipeline.src"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(QuadVertex::layout()), Some(comp_instance_layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // No blending at all: the source is written as it stands.
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache,
        });

        let quad_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("frus.composite.quad_vertex_buffer"),
            contents: bytemuck::cast_slice(QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frus.composite.instance_buffer"),
            size: (8 * std::mem::size_of::<CompInstance>()) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let filter_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frus.composite.filter_buffer"),
            size: FilterParams::STRIDE * 8,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // The neutral mask: 1×1 opaque white, so alpha is 1 everywhere.
        let white = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("frus.composite.white_mask"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );

        let custom = crate::custom::CustomPainter::new(
            device,
            queue,
            format,
            sample_count,
            cache,
            &viewport_layout,
            &texture_layout,
        );
        Self {
            custom,
            pipeline,
            pipeline_src,
            viewport_buffer,
            viewport_bind_group,
            texture_layout,
            sampler,
            quad_vertex_buffer,
            instance_buffer,
            instance_capacity: 8,
            bind_groups: Vec::new(),
            white_mask: white,
            filter_buffer,
            filter_capacity: 8,
        }
    }

    /// Prepares the compositing of `layers`: instances and bind groups.
    fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layers: &[LayerComposite],
        w: f32,
        h: f32,
    ) {
        let viewport = Viewport {
            size: [w.max(1.0), h.max(1.0)],
            _pad: [0.0, 0.0],
        };
        queue.write_buffer(&self.viewport_buffer, 0, bytemuck::bytes_of(&viewport));

        self.bind_groups.clear();
        if layers.is_empty() {
            return;
        }
        let instances: Vec<CompInstance> = layers
            .iter()
            .map(|l| {
                let i = l.inverse;
                CompInstance {
                    clip: l.clip,
                    inv_lin: [i[0], i[1], i[2], i[3]],
                    inv_tr_opacity: [i[4], i[5], l.opacity, 0.0],
                    shape: l.shape,
                    radii: l.radii,
                    region: l.region.unwrap_or([0.0, 0.0, w.max(1.0), h.max(1.0)]),
                    quad: l
                        .quad
                        .or(l.region)
                        .unwrap_or([0.0, 0.0, w.max(1.0), h.max(1.0)]),
                    tile: l.tile.unwrap_or([0.0; 4]),
                }
            })
            .collect();
        if instances.len() > self.instance_capacity {
            let cap = instances.len().next_power_of_two();
            self.instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("frus.composite.instance_buffer"),
                size: (cap * std::mem::size_of::<CompInstance>()) as wgpu::BufferAddress,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.instance_capacity = cap;
        }
        queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(&instances));

        if layers.len() > self.filter_capacity {
            let cap = layers.len().next_power_of_two();
            self.filter_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("frus.composite.filter_buffer"),
                size: FilterParams::STRIDE * cap as wgpu::BufferAddress,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.filter_capacity = cap;
        }
        for (i, layer) in layers.iter().enumerate() {
            let params = FilterParams::new(&layer.filter);
            queue.write_buffer(
                &self.filter_buffer,
                i as wgpu::BufferAddress * FilterParams::STRIDE,
                bytemuck::bytes_of(&params),
            );
        }

        let white = self.white_mask_view();
        for (i, layer) in layers.iter().enumerate() {
            let group = self.bind_group(device, i, &layer.view, &layer.mask, &white);
            self.bind_groups.push(group);
        }
        let custom: Vec<_> = layers.iter().map(|l| l.custom.as_ref()).collect();
        self.custom.prepare(device, queue, &custom);
    }

    /// The bind group of draw `index`: its texture, its clip mask, its slot of the filter
    /// buffer, and what is under it — read only by a layer that blends with it.
    fn bind_group(
        &self,
        device: &wgpu::Device,
        index: usize,
        view: &wgpu::TextureView,
        mask: &wgpu::TextureView,
        under: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frus.composite.texture.bind_group"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(mask),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.filter_buffer,
                        offset: index as wgpu::BufferAddress * FilterParams::STRIDE,
                        size: wgpu::BufferSize::new(std::mem::size_of::<FilterParams>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(under),
                },
            ],
        })
    }

    /// Points draw `index` at a texture that did not exist when the frame was
    /// prepared — which is every backdrop, since what a backdrop filters is the frame
    /// itself and the frame is drawn after this. `mask` is the layer's coverage: a path's
    /// mask cuts the backdrop to the path (milestone 995; it was always white, so a
    /// backdrop under a path filled the box the path is in).
    fn rebind(
        &mut self,
        device: &wgpu::Device,
        index: usize,
        view: &wgpu::TextureView,
        mask: &wgpu::TextureView,
    ) {
        let white = self.white_mask_view();
        self.bind_groups[index] = self.bind_group(device, index, view, mask, &white);
    }

    /// Gives draw `index` — a layer that blends with what is under it — the copy of
    /// what is under it, which exists only once the frame has been drawn that far.
    fn rebind_under(
        &mut self,
        device: &wgpu::Device,
        index: usize,
        layer: &LayerComposite,
        under: &wgpu::TextureView,
    ) {
        self.bind_groups[index] = self.bind_group(device, index, &layer.view, &layer.mask, under);
    }

    /// Draws a **range** of the composite list. `replace_at` names the one draw that
    /// writes instead of blending, which only a backdrop asks for.
    fn draw_range<'pass>(
        &'pass self,
        pass: &mut wgpu::RenderPass<'pass>,
        range: std::ops::Range<usize>,
        replace_at: Option<usize>,
    ) {
        if range.is_empty() || self.bind_groups.is_empty() {
            return;
        }
        pass.set_bind_group(0, &self.viewport_bind_group, &[]);
        pass.set_vertex_buffer(0, self.quad_vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
        // `None` rather than `Some(false)`, so the first draw always sets a pipeline.
        let mut bound: Option<bool> = None;
        for i in range {
            if self.custom.takes(i) {
                // An application's shader: its own pipeline, the same quad and instance.
                if self.custom.bind(pass, i) {
                    pass.set_bind_group(1, &self.bind_groups[i], &[]);
                    let inst = i as u32;
                    pass.draw(0..QUAD_VERTEX_COUNT, inst..inst + 1);
                }
                bound = None;
                continue;
            }
            let replace = replace_at == Some(i);
            if bound != Some(replace) {
                pass.set_pipeline(if replace {
                    &self.pipeline_src
                } else {
                    &self.pipeline
                });
                bound = Some(replace);
            }
            pass.set_bind_group(1, &self.bind_groups[i], &[]);
            let inst = i as u32;
            pass.draw(0..QUAD_VERTEX_COUNT, inst..inst + 1);
        }
    }
}

pub(crate) fn comp_instance_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
        1 => Float32x4,
        2 => Float32x4,
        3 => Float32x4,
        4 => Float32x4,
        5 => Float32x4,
        6 => Float32x4,
        7 => Float32x4,
        8 => Float32x4,
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<CompInstance>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &ATTRS,
    }
}

/// The full set of content painters, plus layer compositing.
pub(crate) struct Painters {
    rect: Painter,
    image: ImagePainter,
    path: PathPainter,
    text: TextPainter,
    composite: CompositePainter,
    /// The separable image-filter pre-pass: blur, dilate, erode.
    filter: FilterPainter,
    /// The MSAA sample count; 1 means no multisampling.
    sample_count: u32,
    /// The intermediate MSAA texture, created on demand and recreated on resize.
    /// The multisampled scratch targets, one per size drawn at: the surface's, and each
    /// layer region's (milestone 610).
    msaa: Vec<MsaaScratch>,
    /// The staging texture a frame **with backdrops** is built in, so that a backdrop
    /// can read the frame so far. `None` until the first such frame.
    stage: Option<MsaaScratch>,
    /// Layer textures kept across frames, indexed by the layer's rank.
    layer_cache: Vec<CachedLayer>,
    /// Renders the mip chains of transformed layers shown smaller than they were drawn,
    /// made the first time one is (milestone 850).
    layer_mips: Option<crate::mipmap::MipGenerator>,
    /// Whether the multisampled scratch targets may be transient: the adapter says it saves
    /// memory there, a tiled GPU (milestone 796).
    transient: bool,
    /// How many layer pre-passes were actually rendered — the cache's proof.
    #[allow(dead_code)]
    layer_renders: u64,
    /// How many mip chains were rendered for layers (milestone 850).
    #[allow(dead_code)]
    layer_chains: u64,
}

impl Painters {
    /// `cache`, where the device keeps compiled pipelines between launches (Vulkan): the
    /// pipelines are built through it (milestone 685, #217).
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        sample_count: u32,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        Self {
            rect: Painter::new(device, format, sample_count, cache),
            image: ImagePainter::new(device, format, sample_count, cache),
            path: PathPainter::new(device, format, sample_count, cache),
            text: TextPainter::new(device, queue, format, sample_count),
            composite: CompositePainter::new(device, queue, format, sample_count, cache),
            filter: FilterPainter::new(device, format, cache),
            sample_count,
            msaa: Vec::new(),
            stage: None,
            layer_cache: Vec::new(),
            layer_mips: None,
            transient: false,
            layer_renders: 0,
            layer_chains: 0,
        }
    }

    /// Lets the multisampled scratch targets be transient, where the adapter says that saves
    /// memory (`AdapterInfo::transient_saves_memory`): a phone's GPU keeps them in its tile
    /// memory, and a full-screen one stops costing 40 MB (milestone 796).
    pub(crate) fn set_transient_scratch(&mut self, transient: bool) {
        self.transient = transient;
    }

    /// Trades the targets kept for one surface — its multisampled scratch, its staging
    /// texture, its cached layers and its GPU passes — with `other`'s: a renderer drawing into
    /// several windows keeps each window's apart, so that drawing one never lets the other's go (milestone
    /// 827). Swapped in before that window's frame, and back after it.
    pub(crate) fn swap_targets(&mut self, other: &mut SurfaceTargets) {
        std::mem::swap(&mut self.msaa, &mut other.msaa);
        std::mem::swap(&mut self.stage, &mut other.stage);
        std::mem::swap(&mut self.layer_cache, &mut other.layers);
        self.composite.custom.swap_passes(&mut other.passes);
    }

    /// Whether each GPU pass in `primitives` would draw what it drew last.
    pub(crate) fn passes_unchanged(&mut self, primitives: &[Primitive]) -> bool {
        self.composite.custom.passes_unchanged(primitives)
    }

    /// **Gives back GPU memory** the painters can rebuild, as much as `level` says
    /// (milestone 840). Called between frames.
    ///
    /// - `Moderate`: nothing. Between frames the painters hold what the last frame drew.
    /// - `Critical`: what the next frame does not need: the glyph atlas, which grows to the
    ///   most text a frame ever drew and never shrinks, back to its first size; the
    ///   rasterised glyphs; the triangles kept for paths.
    /// - `Hidden`: that, and every texture the next frame can make again: the cached layers,
    ///   the images' textures, the multisampled scratch targets, the staging texture. The
    ///   first frame back renders and uploads them again.
    pub(crate) fn trim(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        level: frus_core::TrimLevel,
    ) {
        use frus_core::TrimLevel;
        if level < TrimLevel::Critical {
            return;
        }
        self.text.trim(device, queue);
        self.path.trim();
        if level < TrimLevel::Hidden {
            return;
        }
        self.layer_cache.clear();
        self.msaa.clear();
        self.stage = None;
        self.image.trim();
    }

    /// The GPU memory the painters hold in textures of their own, at the end of the last
    /// frame: the layers kept, the multisampled scratch targets (a transient one counts for
    /// nothing), the staging texture, the images, the glyph atlases and the GPU passes'
    /// pictures (milestone 796).
    pub(crate) fn memory(&self) -> crate::GpuMemory {
        let mut memory = crate::GpuMemory::default();
        let mut add = |texture: &wgpu::Texture, counted: bool| {
            memory.textures += 1;
            if counted {
                memory.bytes += texture_bytes(texture);
            }
        };
        for layer in &self.layer_cache {
            add(&layer.texture, true);
        }
        for scratch in &self.msaa {
            add(&scratch.texture, !scratch.transient);
        }
        if let Some(stage) = &self.stage {
            add(&stage.texture, true);
        }
        self.image.each_texture(|t| add(t, true));
        self.composite.custom.each_texture(|t| add(t, true));
        // The two glyph atlases, mask and colour.
        memory.textures += 2;
        memory.bytes += self.text.atlas_bytes();
        memory
    }

    /// Layer pre-passes rendered since creation, for the cache test.
    #[cfg(test)]
    pub(crate) fn layer_render_count(&self) -> u64 {
        self.layer_renders
    }

    /// Returns a fresh view of the MSAA texture, recreating it when the size or the
    /// format changes, or `None` when MSAA is off (`sample_count == 1`). The view is
    /// created on the fly — it is cheap — and returned by value, which releases the
    /// borrow of `self` before the render pass opens.
    ///
    /// `one_pass` when the draw is done in a single pass that clears first: its scratch may
    /// then be transient. A draw cut into segments reloads it, and needs one that is kept.
    fn ensure_msaa(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        w: u32,
        h: u32,
        one_pass: bool,
    ) -> Option<wgpu::TextureView> {
        if self.sample_count == 1 {
            return None;
        }
        let transient = self.transient && one_pass;
        let at = self.msaa.iter().position(|s| {
            s.width == w && s.height == h && s.format == format && s.transient == transient
        });
        let at = match at {
            Some(at) => at,
            None => {
                // A handful of sizes are drawn at from one frame to the next; a list
                // that grows past that is regions that have changed, and is started
                // again rather than kept.
                if self.msaa.len() >= 16 {
                    self.msaa.clear();
                }
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("frus.msaa.scratch"),
                    size: wgpu::Extent3d {
                        width: w.max(1),
                        height: h.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: self.sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: if transient {
                        wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TRANSIENT_ATTACHMENT
                    } else {
                        wgpu::TextureUsages::RENDER_ATTACHMENT
                    },
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                self.msaa.push(MsaaScratch {
                    width: w,
                    height: h,
                    format,
                    texture,
                    transient,
                    used: false,
                });
                self.msaa.len() - 1
            }
        };
        self.msaa[at].used = true;
        Some(
            self.msaa[at]
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default()),
        )
    }

    /// Ends a frame: lets go of the scratch targets and the staging texture no draw of it
    /// used (milestone 796). A layer drawn once and then kept as it is no longer needs the
    /// multisampled target it was drawn in, four times its own size; a page that blurred
    /// what was under it and is gone no longer needs a copy of the screen. Kept, they were
    /// memory a page left behind it for as long as the application ran.
    fn end_frame(&mut self) {
        self.msaa.retain(|s| s.used);
        for scratch in &mut self.msaa {
            scratch.used = false;
        }
        if self.stage.as_ref().is_some_and(|s| !s.used) {
            self.stage = None;
        }
        if let Some(stage) = &mut self.stage {
            stage.used = false;
        }
    }

    fn set_viewport(&self, queue: &wgpu::Queue, w: f32, h: f32) {
        self.rect.set_viewport(queue, w, h);
        self.image.set_viewport(queue, w, h);
        self.path.set_viewport(queue, w, h);
    }

    /// Renders `scene`, layers included, into `target` of size `w×h`. `clear` is
    /// `Some(colour)` to clear the target, `None` to paint over it. **Submitted
    /// internally**: one pass per layer, plus the main pass — and, when a layer asks
    /// for a backdrop, one more pass per backdrop.
    ///
    /// Note: under MSAA, `clear == None` — painting over — is not supported, since
    /// the multisampled target does not hold `target`'s existing content. Every
    /// current caller passes `Some(_)`.
    // The device, the queue, the target and its size: a render call's irreducible
    // arguments.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        target: &wgpu::TextureView,
        w: u32,
        h: u32,
        scene: &Scene,
        clear: Option<wgpu::Color>,
    ) {
        self.text.begin_frame();
        self.render_frame(device, queue, format, target, w, h, scene, clear);
        self.end_frame();
    }

    /// [`Painters::render`]'s frame, between its start and its end.
    #[allow(clippy::too_many_arguments)]
    fn render_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        target: &wgpu::TextureView,
        w: u32,
        h: u32,
        scene: &Scene,
        clear: Option<wgpu::Color>,
    ) {
        self.set_viewport(queue, w as f32, h as f32);

        // Pre-passes: each layer into its own full-surface texture — but **reused**
        // as is when its content has not changed, which is the GPU-side cache.
        //
        // The result is a flat list of composite draws in the order they happen. A
        // layer that asks for a backdrop contributes **two** entries: the filtered
        // copy of what is underneath, and then the layer itself over it.
        let mut draws: Vec<LayerComposite> = Vec::new();
        let mut cuts: Vec<Cut> = Vec::new();
        // Which composite draws each layer issues, by its index in the scene. The batch
        // planner orders layers among the content, and this is how a layer batch finds
        // the draws that belong to it.
        let mut layer_draws: HashMap<usize, std::ops::Range<usize>> = HashMap::new();
        let mut layer_index = 0usize;
        for (scene_index, primitive) in scene.primitives().iter().enumerate() {
            let folded = folded_clip(primitive);
            let primitive = folded.as_ref().unwrap_or(primitive);
            if let Primitive::Layer {
                primitives,
                opacity,
                clip,
                clip_shape,
                transform,
                filter,
                ..
            } = primitive
            {
                if let Some(tile) = filter.tile {
                    let entry = self.tile_entry(
                        device, queue, format, primitives, *opacity, *clip, clip_shape, transform,
                        filter, tile, w, h,
                    );
                    layer_draws.insert(scene_index, draws.len()..draws.len() + 1);
                    draws.push(entry);
                    continue;
                }
                let region = layer_region(*clip, clip_shape, transform, filter, primitives, w, h);
                let (rw, rh) = region.map_or((w, h), |r| (r.width as u32, r.height as u32));
                // A shader filling a box and a GPU pass have no content to render first
                // (milestone 792); they take no slot of the layer cache either.
                let bare = custom_only(filter, primitives);
                let (view, scale, size, offset) = if bare {
                    (self.composite.white_mask_view(), 1.0, (rw, rh), [0.0; 2])
                } else {
                    let local = into_region(primitives, region);
                    let drawn = self.layer_texture(
                        device,
                        queue,
                        format,
                        layer_index,
                        &local,
                        filter.image.filter(|f| !f.is_identity()),
                        (rw, rh),
                        region.map(|r| (r.x, r.y)),
                        transform.map(|t| t.affine),
                        (w, h),
                    );
                    layer_index += 1;
                    (drawn.view, drawn.scale, drawn.size, drawn.offset)
                };
                let mut entry = self.layer_entry(
                    device, queue, format, view, *opacity, *clip, clip_shape, transform, filter, w,
                    h,
                );
                entry.region = region.map(|r| r.to_array());
                entry.quad = region.and_then(|r| layer_quad(r, *clip, transform, w, h));
                drawn_at(&mut entry, scale, size, offset);
                if !self.attach_custom(device, queue, &mut entry, filter, bare, w, h) {
                    continue;
                }
                let first_draw = draws.len();
                // The backdrop goes **first**: it is a picture of what was already
                // there, and the layer is painted over it. It borrows the layer's clip
                // and shape, which is the region it applies to.
                if let Some(backdrop) = filter.backdrop {
                    cuts.push(Cut {
                        at: draws.len(),
                        scene: scene_index,
                        kind: CutKind::Backdrop {
                            filter: backdrop.filter,
                            replace: backdrop.blend == frus_core::BlendMode::Src,
                            key: backdrop.key,
                        },
                    });
                    draws.push(LayerComposite {
                        // Filled in once the frame so far has actually been drawn;
                        // until then any texture will do, since nothing samples it.
                        view: self.composite.white_mask_view(),
                        // The layer's own coverage: a path's mask cuts the backdrop to
                        // the path, as its shape does a rounded one (milestone 995; it
                        // was white, so a backdrop under a path filled the clip's box).
                        mask: entry.mask.clone(),
                        opacity: 1.0,
                        clip: entry.clip,
                        shape: entry.shape,
                        radii: entry.radii,
                        // The copy is of the screen, at the screen's own coordinates.
                        inverse: frus_core::Affine::IDENTITY.m,
                        filter: LayerFilter::NONE,
                        region: None,
                        quad: None,
                        custom: None,
                        tile: None,
                    });
                } else if filter.blend.is_some() {
                    // A layer that blends reads what is under it: the frame is cut at it
                    // too, and the layer itself is the draw that reads.
                    cuts.push(Cut {
                        at: draws.len(),
                        scene: scene_index,
                        kind: CutKind::Blend,
                    });
                }
                draws.push(entry);
                layer_draws.insert(scene_index, first_draw..draws.len());
            }
        }
        // Forget vanished layers: the scene has fewer than it had last frame.
        self.layer_cache.truncate(layer_index);
        // Every GPU pass of the frame has run: the pictures of those gone go.
        self.composite.custom.end_frame();
        // Each layer set the painters to its own size: the frame is the surface's again.
        self.set_viewport(queue, w as f32, h as f32);

        self.composite
            .prepare(device, queue, &draws, w as f32, h as f32);
        // What may share a draw call, and in what order — see `batch`. The plan comes
        // first now: text is interleaved with the rest, so the text painter needs to
        // know the batches before it can prepare a renderer for each.
        let batches = batch::plan(scene);
        let (decorations, decoration_ranges) = self
            .text
            .prepare_frame(device, queue, scene, w, h, &batches);
        let (rect_ranges, decoration_base) =
            self.rect
                .prepare_frame(device, queue, scene, &decorations, &batches);
        let image_ranges = self.image.prepare_frame(device, queue, scene, &batches);
        let path_ranges = self.path.prepare_frame(device, queue, scene, &batches);
        // The frame's layers were prepared before it: the kept triangles may age now,
        // and the textures no draw used go.
        self.path.end_frame();
        self.image.end_frame();
        // The text painter keeps one renderer per text batch, in order; a pass drawing
        // batches `a..b` needs to know how many of them came before `a`.
        let mut text_slots = Vec::with_capacity(batches.len());
        let mut slots = 0usize;
        for batch in &batches {
            text_slots.push(slots);
            if batch.kind == batch::Kind::Text {
                slots += 1;
            }
        }
        let content = ContentPlan {
            batches: &batches,
            rect_ranges: &rect_ranges,
            image_ranges: &image_ranges,
            path_ranges: &path_ranges,
            decoration_ranges: &decoration_ranges,
            decoration_base: decoration_base.start,
            layer_draws: &layer_draws,
            text_slots: &text_slots,
        };

        // With MSAA we paint into the multisampled texture then resolve; without it
        // we paint straight into whatever the pass is aimed at.
        // One pass that clears: the scratch may be transient.
        let one_pass = cuts.is_empty() && clear.is_some();
        let msaa_view = self.ensure_msaa(device, format, w, h, one_pass);
        let load = match clear {
            Some(c) => wgpu::LoadOp::Clear(c),
            None => wgpu::LoadOp::Load,
        };

        if cuts.is_empty() {
            // The ordinary frame: one pass, straight into the target, exactly as it
            // was before backdrops existed.
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frus.encoder"),
            });
            self.pass(
                &mut encoder,
                msaa_view.as_ref(),
                false,
                target,
                load,
                &content,
                0..batches.len(),
                None,
            );
            queue.submit(std::iter::once(encoder.finish()));
            return;
        }

        // A backdrop is a filter of **what is already painted**, and a blended layer
        // meets it, so the frame has to be readable half-way through. It cannot be read
        // out of `target`: a surface texture is a render attachment and nothing else. So
        // the frame is built in a staging texture we own, cut into segments at each
        // backdrop and blend, and blitted to the target at the end.
        let stage = self.stage(device, format, w, h).clone();
        self.draw_segmented(
            device,
            queue,
            format,
            msaa_view.as_ref(),
            &stage,
            load,
            &content,
            &cuts,
            &draws,
        );
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frus.encoder.blit"),
        });
        // And the staged frame onto the target it was always meant for.
        let stage_view = stage.create_view(&wgpu::TextureViewDescriptor::default());
        self.filter
            .blit(device, queue, &mut encoder, &stage_view, target);
        queue.submit(std::iter::once(encoder.finish()));
    }

    /// Draws `content` into `target`, stopping at each **cut** to read what has been
    /// drawn so far: filtered for a backdrop, copied as it is for a layer that blends
    /// with it. The cut's draw is then pointed at what was read, and replaces what is
    /// under it rather than painting over it. With no cuts, one pass.
    ///
    /// The top of the frame does this in its staging texture; a group does it in its
    /// own, so a layer blending inside a group meets the group's own drawing.
    #[allow(clippy::too_many_arguments)]
    fn draw_segmented(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        msaa_view: Option<&wgpu::TextureView>,
        target: &wgpu::Texture,
        load: wgpu::LoadOp<wgpu::Color>,
        content: &ContentPlan,
        cuts: &[Cut],
        draws: &[LayerComposite],
    ) {
        let (w, h) = (target.width(), target.height());
        // Its first level: a layer with a mip chain is drawn there, and the chain made after.
        let view = target.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        // Backdrops sharing a key are filtered **once**: the copy is taken before the
        // first of them and every other one reads the same texture. That is what
        // turns a list of frosted rows from one full-surface blur per row into one.
        let mut shared: HashMap<u64, wgpu::Texture> = HashMap::new();
        // The frame is cut at the **batch** that draws the cut's layer, because that is
        // where "what is already painted" ends now that layers are ordered among the
        // content rather than after it.
        let batches = content.batches;
        let cut_at = |scene: usize| {
            batches
                .iter()
                .position(|b| b.kind == batch::Kind::Layer && b.members.first() == Some(&scene))
                .unwrap_or(batches.len())
        };
        let mut cursor = 0usize;
        let mut first = true;
        // Every segment after the first **starts** with a cut — that is what ends the
        // segment before it — so a segment has at most one draw that replaces, and this
        // is it.
        let mut replace_at: Option<usize> = None;
        for cut in cuts {
            {
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("frus.encoder.segment"),
                });
                // Kept: the next segment goes on drawing over it.
                self.pass(
                    &mut encoder,
                    msaa_view,
                    true,
                    &view,
                    if first { load } else { wgpu::LoadOp::Load },
                    content,
                    cursor..cut_at(cut.scene),
                    replace_at,
                );
                // Submitted here and not at the end: what follows reads the target, and
                // a command buffer still being recorded has not written it yet.
                queue.submit(std::iter::once(encoder.finish()));
            }
            first = false;
            match cut.kind {
                CutKind::Backdrop {
                    filter,
                    replace,
                    key,
                } => {
                    let reuse = key
                        .and_then(|k| shared.get(&k))
                        .map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()));
                    let filtered = match reuse {
                        Some(view) => view,
                        None => {
                            let filtered = self
                                .filter
                                .apply(device, queue, format, target, filter, w, h);
                            let view =
                                filtered.create_view(&wgpu::TextureViewDescriptor::default());
                            if let Some(k) = key {
                                shared.insert(k, filtered);
                            }
                            view
                        }
                    };
                    self.composite
                        .rebind(device, cut.at, &filtered, &draws[cut.at].mask);
                    replace_at = replace.then_some(cut.at);
                }
                CutKind::Blend => {
                    let under = copy_of(device, queue, format, target, w, h)
                        .create_view(&wgpu::TextureViewDescriptor::default());
                    self.composite
                        .rebind_under(device, cut.at, &draws[cut.at], &under);
                    replace_at = Some(cut.at);
                }
            }
            cursor = cut_at(cut.scene);
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frus.encoder.tail"),
        });
        self.pass(
            &mut encoder,
            msaa_view,
            false,
            &view,
            if first { load } else { wgpu::LoadOp::Load },
            content,
            cursor..batches.len(),
            replace_at,
        );
        queue.submit(std::iter::once(encoder.finish()));
    }

    /// **A pattern's tile, ready to be repeated** (milestone 978): its content drawn once into a
    /// texture a whole number of texels on each side, four to a pixel of the size the layer's
    /// transform shows the tile at, and the composite draw that repeats it across the clip.
    ///
    /// Whole texels so that the tile's edges are the texture's: a shape running to the edge
    /// of the tile covers the texels along it entirely, and the copies meet without a seam.
    /// The tile's content is stretched by at most half a texel on each axis to get there.
    #[allow(clippy::too_many_arguments)]
    fn tile_entry(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        primitives: &[Primitive],
        opacity: f32,
        clip: Rect,
        clip_shape: &frus_core::ClipShape,
        transform: &Option<frus_core::LayerTransform>,
        filter: &LayerFilter,
        tile: frus_core::LayerTile,
        w: u32,
        h: u32,
    ) -> LayerComposite {
        let affine = transform.map_or(frus_core::Affine::IDENTITY, |t| t.affine);
        let [a, b, c, d, ..] = affine.m;
        // How long the tile's sides are on the target, in pixels, four times over: the
        // composite averages four by four samples a pixel, each read from its own texel. A
        // tile too large for that is drawn at fewer texels a pixel.
        let max_dim = device.limits().max_texture_dimension_2d.min(4096) as f32;
        let r = tile.rect;
        let (on_x, on_y) = (r.width * a.hypot(b), r.height * c.hypot(d));
        let fine = [4.0_f32, 2.0, 1.0]
            .into_iter()
            .find(|f| on_x.max(on_y) * f <= max_dim)
            .unwrap_or(1.0);
        let side = |length: f32| (length * fine).round().clamp(1.0, max_dim);
        let (tw, th) = (side(on_x), side(on_y));
        let (kx, ky) = (tw / r.width.max(1e-6), th / r.height.max(1e-6));
        let local: Vec<Primitive> = primitives
            .iter()
            .map(|p| p.translated(-r.x, -r.y).scaled_xy(kx, ky))
            .collect();
        let texture =
            self.render_group_into(device, queue, format, &local, tw as u32, th as u32, None, 1);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut entry = self.layer_entry(
            device, queue, format, view, opacity, clip, clip_shape, transform, filter, w, h,
        );
        entry.tile = Some([r.x, r.y, r.width, r.height]);
        // The quad is the clip's box on the target: the tiles reach no further.
        let x0 = clip.x.max(0.0).floor();
        let y0 = clip.y.max(0.0).floor();
        let x1 = (clip.x + clip.width).min(w as f32).ceil();
        let y1 = (clip.y + clip.height).min(h as f32).ceil();
        entry.quad = Some([x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)]);
        entry
    }

    /// Turns one [`Primitive::Layer`] into the composite draw that puts it on the
    /// screen: its clip shape as an SDF kind plus radii, or a rendered coverage mask
    /// for a free path, and the **inverse** of its transform, since the fragment
    /// samples at the counter-transformed position.
    ///
    /// Shared by the top-level frame and by a group compositing the layers nested
    /// inside it: the two ask exactly the same question.
    #[allow(clippy::too_many_arguments)]
    fn layer_entry(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        view: wgpu::TextureView,
        opacity: f32,
        clip: Rect,
        clip_shape: &frus_core::ClipShape,
        transform: &Option<frus_core::LayerTransform>,
        filter: &LayerFilter,
        w: u32,
        h: u32,
    ) -> LayerComposite {
        let inverse = match transform {
            Some(t) => t.affine.inverse().m,
            None => frus_core::Affine::IDENTITY.m,
        };
        // Continuous corners are drawn as the path they are, inscribed in the clip.
        let continuous;
        let clip_shape = match clip_shape {
            frus_core::ClipShape::RSuperellipse(radius) => {
                continuous = frus_core::ClipShape::Path(frus_core::Path::rounded_superellipse(
                    clip, *radius,
                ));
                &continuous
            }
            other => other,
        };
        let (shape, mut radii) = match clip_shape {
            frus_core::ClipShape::Rect => ([0.0, 0.0, 0.0, 0.0], [0.0; 4]),
            frus_core::ClipShape::RRect(br) => ([1.0, 0.0, 0.0, 0.0], br.to_array()),
            frus_core::ClipShape::Oval => ([2.0, 0.0, 0.0, 0.0], [0.0; 4]),
            frus_core::ClipShape::Path(_) => ([3.0, 0.0, 0.0, 0.0], [0.0; 4]),
            frus_core::ClipShape::RSuperellipse(_) => unreachable!("lowered to a path above"),
        };
        let mask = match clip_shape {
            frus_core::ClipShape::Path(path) => {
                // The mask covers the clip, held to the target, in whole pixels: nothing of
                // the layer shows outside it. Its place goes where a path has no radii, and
                // the composite reads the mask there (milestone 980). It used to be the size
                // of the target, whatever the clip.
                let x0 = clip.x.max(0.0).floor();
                let y0 = clip.y.max(0.0).floor();
                let x1 = (clip.x + clip.width).min(w as f32).ceil().max(x0 + 1.0);
                let y1 = (clip.y + clip.height).min(h as f32).ceil().max(y0 + 1.0);
                radii = [x0, y0, x1 - x0, y1 - y0];
                let local = path.translated(-x0, -y0);
                self.render_mask(
                    device,
                    queue,
                    format,
                    &local,
                    (x1 - x0) as u32,
                    (y1 - y0) as u32,
                )
            }
            _ => self.composite.white_mask_view(),
        };
        LayerComposite {
            view,
            mask,
            opacity,
            clip: clip.to_array(),
            shape,
            radii,
            inverse,
            // The image filter has already been spent, in the pre-pass; the backdrop
            // is a draw of its own. A layer over a backdrop is painted over it: the
            // frame is cut once at a layer, for its backdrop.
            filter: LayerFilter {
                image: None,
                backdrop: None,
                blend: filter.blend.filter(|_| filter.backdrop.is_none()),
                ..filter.clone()
            },
            region: None,
            quad: None,
            custom: None,
            tile: None,
        }
    }

    /// One render pass: the content batches (when `content` is given — only the first
    /// pass of a frame draws them) followed by a range of composite draws.
    ///
    /// `replace_at` names a draw that **replaces** rather than paints over, which only
    /// a backdrop asks for.
    // A pass is its attachment, its load, and what to put in it; the arguments are the
    // pass.
    #[allow(clippy::too_many_arguments)]
    /// One render pass over a **range of batches**, in order.
    ///
    /// The order is the whole point. A layer is composited from a texture of its own,
    /// and for a long time every layer was composited after all of the content — so a
    /// group that something had covered came back on top of it. A device found it as the
    /// home screen's translucent square painted over the Kanban board (milestone 349).
    /// The batches now hold the layers too, in the order they must be drawn, and this
    /// walks them: content pipelines and composite draws interleaved.
    ///
    /// `keep_msaa` when a pass after this one goes on drawing in the same multisampled
    /// target: its samples are then stored. Otherwise only the resolved picture is written
    /// and the samples are discarded — on a phone's tiled GPU they never leave the tile
    /// memory, which saves writing four times the target's size every pass (milestone 796).
    fn pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        msaa_view: Option<&wgpu::TextureView>,
        keep_msaa: bool,
        target: &wgpu::TextureView,
        load: wgpu::LoadOp<wgpu::Color>,
        content: &ContentPlan,
        batches: std::ops::Range<usize>,
        replace_at: Option<usize>,
    ) {
        // An empty range still has to run when the pass is the one that clears: a frame
        // with nothing in it is a frame of the clear colour, not a frame of whatever was
        // in the buffer before.
        if batches.is_empty() && !matches!(load, wgpu::LoadOp::Clear(_)) {
            return;
        }
        let (view, resolve_target, store) = match msaa_view {
            Some(msaa) if !keep_msaa => (msaa, Some(target), wgpu::StoreOp::Discard),
            Some(msaa) => (msaa, Some(target), wgpu::StoreOp::Store),
            None => (target, None, wgpu::StoreOp::Store),
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("frus.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target,
                ops: wgpu::Operations { load, store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        for i in batches {
            let batch = &content.batches[i];
            match batch.kind {
                batch::Kind::Rect => self.rect.draw(&mut pass, content.rect_ranges[i].clone()),
                batch::Kind::Image => self.image.draw(&mut pass, content.image_ranges[i].clone()),
                batch::Kind::Path => self.path.draw(&mut pass, content.path_ranges[i].clone()),
                batch::Kind::Text => {
                    // The underlines first — they are rectangles, and they belong
                    // beneath the glyphs they decorate rather than in a batch of
                    // their own.
                    let base = content.decoration_base;
                    let d = &content.decoration_ranges[i];
                    self.rect.draw(&mut pass, base + d.start..base + d.end);
                    self.text.draw(&mut pass, content.text_slots[i]);
                }
                batch::Kind::Layer => {
                    // One member, always: the scene index of the group. Its draws are
                    // the layer itself, preceded by its backdrop when it takes one.
                    if let Some(range) = batch
                        .members
                        .first()
                        .and_then(|scene| content.layer_draws.get(scene))
                    {
                        self.composite
                            .draw_range(&mut pass, range.clone(), replace_at);
                    }
                }
            }
        }
    }

    /// Gives `entry` its custom draw when its layer is an application's shader or GPU pass
    /// (milestone 792): runs the pass, puts the paint's images on the GPU. `false` when
    /// the layer is to draw nothing — a pass with no picture — and is to be left out.
    #[allow(clippy::too_many_arguments)]
    fn attach_custom(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        entry: &mut LayerComposite,
        filter: &LayerFilter,
        bare: bool,
        w: u32,
        h: u32,
    ) -> bool {
        if let Some(pass) = &filter.external {
            return match self.composite.custom.run_pass(device, queue, pass) {
                Some(view) => {
                    entry.custom = Some(crate::custom::CustomDraw::external(pass, view));
                    true
                }
                None => false,
            };
        }
        let Some(paint) = &filter.shader else {
            return true;
        };
        let images = paint.images().each_ref().map(|i| {
            i.as_ref()
                .map(|img| self.image.texture_view(device, queue, img))
        });
        let region = entry
            .region
            .unwrap_or([0.0, 0.0, w.max(1) as f32, h.max(1) as f32]);
        entry.custom = Some(crate::custom::CustomDraw::shader(
            paint, !bare, region, images,
        ));
        true
    }

    /// Whether a custom pipeline was made since the last call, so that the pipeline cache
    /// is worth writing again (milestone 792).
    pub(crate) fn take_new_pipelines(&mut self) -> bool {
        self.composite.custom.take_new_pipelines()
    }

    /// Sends newly loaded shaders to be compiled ahead of their first frame (milestone 800).
    /// From then on, each shader starts compiling as it is loaded.
    pub(crate) fn warm_shaders(&mut self) {
        let _ = self.composite.custom.warm_shaders();
    }

    /// The custom shader painter, for its tests.
    #[cfg(test)]
    pub(crate) fn custom_mut(&mut self) -> &mut crate::custom::CustomPainter {
        &mut self.composite.custom
    }

    /// The staging texture a frame with backdrops is built in, created on demand and
    /// recreated on resize. It exists because a backdrop has to *read* the frame so
    /// far, and a surface texture cannot be read.
    fn stage(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        w: u32,
        h: u32,
    ) -> &wgpu::Texture {
        let stale = match &self.stage {
            Some(s) => s.width != w || s.height != h || s.format != format,
            None => true,
        };
        if stale {
            self.stage = Some(MsaaScratch {
                width: w,
                height: h,
                format,
                transient: false,
                used: false,
                texture: device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("frus.stage"),
                    size: wgpu::Extent3d {
                        width: w.max(1),
                        height: h.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    // Copied from, for a layer that blends with it.
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                }),
            });
        }
        let stage = self.stage.as_mut().expect("just created");
        stage.used = true;
        &stage.texture
    }

    /// Returns the view of a layer's texture: **reused** as is when its content and
    /// dimensions are unchanged since the previous frame, otherwise (re)rendered by
    /// [`Painters::render_group_into`] and, if the layer asks for one, put through the
    /// image-filter pre-pass. `index` is the layer's rank in the scene, a stable
    /// cache key; a key that slips — because layers were reordered — only misses the
    /// cache, which re-renders correctly and never wrongly.
    // Same as `render`, one layer at a time.
    ///
    /// `(w, h)` is the layer's region; `affine` its transform, and `target` the size of what
    /// it is composited onto. A transformed layer is drawn at the scale it is shown at, with a
    /// mip chain when it is shown smaller (milestone 850, see `raster.rs`); the cache keeps
    /// its texture while the scale moves, until the scale no longer suits it.
    #[allow(clippy::too_many_arguments)]
    fn layer_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        index: usize,
        primitives: &[Primitive],
        image: Option<ImageFilter>,
        (w, h): (u32, u32),
        origin: Option<(f32, f32)>,
        affine: Option<frus_core::Affine>,
        target: (u32, u32),
    ) -> DrawnLayer {
        let same = matches!(
            self.layer_cache.get(index),
            Some(c) if c.width == w && c.height == h && c.image == image
                && c.primitives.as_slice() == primitives
        ) && self.composite.custom.passes_unchanged(primitives);
        let kept = self.layer_cache.get(index).map(|c| crate::raster::Kept {
            scale: c.scale,
            settled: c.affine == affine,
        });
        let max_dim = device.limits().max_texture_dimension_2d;
        let (scale, levels) = raster_plan(
            affine,
            image.is_some(),
            origin.is_none(),
            w,
            h,
            target.0,
            target.1,
            max_dim,
            kept,
        );
        // Drawn at another scale, its content goes a fraction of a texel in, so that its texels
        // fall on the screen's pixels.
        let offset = match (affine, origin) {
            (Some(a), Some(o)) if scale != 1.0 => crate::raster::texel_offset(a.m, o),
            _ => [0.0; 2],
        };
        let (tw, th) = crate::raster::offset_size(w, h, scale, offset, max_dim);
        // A chain it no longer needs is kept: its first level reads as it always did. One it
        // lacks is made from the picture it has, copied into a texture with room for it: a
        // page that starts to shrink is not drawn again for it. At rest, a texture whose
        // texels no longer fall on the pixels (the layer moved by a fraction of one) is drawn
        // again; while it moves, it serves as it is.
        let unchanged = same
            && self
                .layer_cache
                .get(index)
                .is_some_and(|c| c.scale == scale && (c.offset == offset || c.affine != affine));
        if unchanged && levels > 1 {
            let lacking = &self.layer_cache[index];
            if lacking.texture.mip_level_count() == 1 && lacking.image.is_none() {
                let old = lacking.texture.clone();
                let texture = self.with_chain(device, queue, format, &old, levels);
                self.layer_cache[index].texture = texture;
            }
        }
        let hit = unchanged
            && (levels == 1 || self.layer_cache[index].texture.mip_level_count() == levels);
        if !hit {
            // The texture it had, when it is the same size and nothing was filtered into it:
            // drawn into again rather than made anew. A layer whose content moves every frame
            // (a page coming in while it animates) otherwise made a texture the size of the
            // screen every frame, which a phone's driver allocates and clears each time
            // (milestone 796).
            let reuse = match self.layer_cache.get(index) {
                Some(c)
                    if c.texture.width() == tw
                        && c.texture.height() == th
                        && c.texture.mip_level_count() == levels
                        && c.image.is_none() =>
                {
                    Some(c.texture.clone())
                }
                _ => None,
            };
            // Drawn at its scale: its content scaled first, so text is laid out and rasterised
            // at the size it is shown at.
            let scaled: std::borrow::Cow<'_, [Primitive]> = if scale == 1.0 {
                std::borrow::Cow::Borrowed(primitives)
            } else {
                std::borrow::Cow::Owned(
                    primitives
                        .iter()
                        .map(|p| p.scaled(scale).translated(offset[0], offset[1]))
                        .collect(),
                )
            };
            let mut texture =
                self.render_group_into(device, queue, format, &scaled, tw, th, reuse, levels);
            if let Some(f) = image {
                texture = self.filter.apply(device, queue, format, &texture, f, w, h);
            }
            let entry = CachedLayer {
                primitives: primitives.to_vec(),
                width: w,
                height: h,
                texture,
                image,
                scale,
                affine,
                offset,
            };
            if index < self.layer_cache.len() {
                self.layer_cache[index] = entry;
            } else {
                self.layer_cache.push(entry);
            }
        }
        let cached = &mut self.layer_cache[index];
        cached.affine = affine;
        DrawnLayer {
            view: cached
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default()),
            scale: cached.scale,
            size: (cached.texture.width(), cached.texture.height()),
            offset: cached.offset,
        }
    }

    /// Renders a **clip mask**: `path`, in absolute screen coordinates, filled with
    /// opaque white on a transparent background, at the surface's size. The returned
    /// view keeps the texture alive, since wgpu counts references.
    fn render_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        path: &frus_core::Path,
        w: u32,
        h: u32,
    ) -> wgpu::TextureView {
        let prim = Primitive::Path {
            path: path.clone(),
            fill: Some(frus_core::Color::WHITE),
            // A coverage mask is flat by definition.
            gradient: None,
            stroke: None,
            clip: frus_core::Rect::UNBOUNDED,
            owner: 0,
        };
        let tex = self.render_group_into(device, queue, format, &[prim], w, h, None, 1);
        tex.create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Renders a group of primitives into a full-surface texture with a transparent
    /// background, for later compositing.
    ///
    /// Into `reuse` when it is given — a texture of this size and format, the layer's own from
    /// an earlier frame — and into a new one otherwise.
    ///
    /// `levels` above one gives the texture a mip chain, rendered from what was drawn
    /// (milestone 850).
    #[allow(clippy::too_many_arguments)]
    fn render_group_into(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        primitives: &[Primitive],
        w: u32,
        h: u32,
        reuse: Option<wgpu::Texture>,
        levels: u32,
    ) -> wgpu::Texture {
        self.layer_renders += 1;

        // **Nested** layers first, depth-first: each rendered into a texture of its
        // own so that this group's pass can composite it. Without this a layer inside
        // a layer simply vanished — a rounded card around a fading group, a clip
        // around a transform — because a group's pass draws primitives and a layer is
        // not one.
        //
        // The recursion is safe to interleave with the shared instance buffers because
        // every level prepares, records and **submits** before returning: the deepest
        // group is on the queue before its parent writes a single instance.
        let mut nested: Vec<LayerComposite> = Vec::new();
        // Which nested composite belongs to which primitive, so the pass below can put
        // it back in scene order among this group's own drawing rather than after all
        // of it — the same ordering the top-level frame does.
        let mut nested_of: HashMap<usize, usize> = HashMap::new();
        // The nested layers that blend with this group's drawing under them.
        let mut cuts: Vec<Cut> = Vec::new();
        for (scene_index, primitive) in primitives.iter().enumerate() {
            let folded = folded_clip(primitive);
            let primitive = folded.as_ref().unwrap_or(primitive);
            if let Primitive::Layer {
                primitives: inner,
                opacity,
                clip,
                clip_shape,
                transform,
                filter,
                ..
            } = primitive
            {
                if let Some(tile) = filter.tile {
                    let entry = self.tile_entry(
                        device, queue, format, inner, *opacity, *clip, clip_shape, transform,
                        filter, tile, w, h,
                    );
                    nested_of.insert(scene_index, nested.len());
                    nested.push(entry);
                    continue;
                }
                let region = layer_region(*clip, clip_shape, transform, filter, inner, w, h);
                let (rw, rh) = region.map_or((w, h), |r| (r.width as u32, r.height as u32));
                let bare = custom_only(filter, inner);
                let image = filter.image.filter(|f| !f.is_identity());
                // Drawn at the scale it is shown at, with a chain when shrunk (milestone 850).
                // Nothing of it is kept from a frame to the next: it is drawn at its exact scale.
                let max_dim = device.limits().max_texture_dimension_2d;
                let (scale, levels) = raster_plan(
                    transform.map(|t| t.affine),
                    image.is_some(),
                    region.is_none(),
                    rw,
                    rh,
                    w,
                    h,
                    max_dim,
                    None,
                );
                let offset = match (transform, region) {
                    (Some(t), Some(r)) if scale != 1.0 => {
                        crate::raster::texel_offset(t.affine.m, (r.x, r.y))
                    }
                    _ => [0.0; 2],
                };
                let size = crate::raster::offset_size(rw, rh, scale, offset, max_dim);
                let view = if bare {
                    self.composite.white_mask_view()
                } else {
                    let local = into_region(inner, region);
                    let local = if scale == 1.0 {
                        local
                    } else {
                        std::borrow::Cow::Owned(
                            local
                                .iter()
                                .map(|p| p.scaled(scale).translated(offset[0], offset[1]))
                                .collect(),
                        )
                    };
                    let mut texture = self.render_group_into(
                        device, queue, format, &local, size.0, size.1, None, levels,
                    );
                    if let Some(f) = image {
                        texture = self
                            .filter
                            .apply(device, queue, format, &texture, f, rw, rh);
                    }
                    // The view holds a reference to its texture, so the texture outlives
                    // this loop without being named again.
                    texture.create_view(&wgpu::TextureViewDescriptor::default())
                };
                let mut entry = self.layer_entry(
                    device, queue, format, view, *opacity, *clip, clip_shape, transform, filter, w,
                    h,
                );
                entry.region = region.map(|r| r.to_array());
                entry.quad = region.and_then(|r| layer_quad(r, *clip, transform, w, h));
                if !bare {
                    drawn_at(&mut entry, scale, size, offset);
                }
                if !self.attach_custom(device, queue, &mut entry, filter, bare, w, h) {
                    continue;
                }
                nested_of.insert(scene_index, nested.len());
                if filter.blend.is_some() && filter.backdrop.is_none() {
                    cuts.push(Cut {
                        at: nested.len(),
                        scene: scene_index,
                        kind: CutKind::Blend,
                    });
                }
                nested.push(entry);
            }
        }

        let mut sub = Scene::new();
        for primitive in primitives {
            sub.push_primitive(primitive.clone());
        }

        let texture = reuse.unwrap_or_else(|| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("frus.layer.texture"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels.max(1),
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                // Copied from, for a nested layer that blends with it.
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        });

        // Its own size for the painters: a nested layer set them to its own.
        self.set_viewport(queue, w as f32, h as f32);
        let batches = batch::plan(&sub);
        let (decorations, decoration_ranges) =
            self.text.prepare_frame(device, queue, &sub, w, h, &batches);
        let (rect_ranges, decoration_base) =
            self.rect
                .prepare_frame(device, queue, &sub, &decorations, &batches);
        let image_ranges = self.image.prepare_frame(device, queue, &sub, &batches);
        let path_ranges = self.path.prepare_frame(device, queue, &sub, &batches);
        if !nested.is_empty() {
            self.composite
                .prepare(device, queue, &nested, w as f32, h as f32);
        }

        // With MSAA the layer is painted multisampled then resolved to its
        // single-sample texture, the one the compositor samples afterwards.
        let msaa_view = self.ensure_msaa(device, format, w, h, cuts.is_empty());

        // The same plan the top of the frame draws from: a nested layer in its place
        // among this group's own drawing.
        let mut text_slots = Vec::with_capacity(batches.len());
        let mut slots = 0usize;
        for batch in &batches {
            text_slots.push(slots);
            if batch.kind == batch::Kind::Text {
                slots += 1;
            }
        }
        let layer_draws: HashMap<usize, std::ops::Range<usize>> =
            nested_of.iter().map(|(&s, &n)| (s, n..n + 1)).collect();
        let content = ContentPlan {
            batches: &batches,
            rect_ranges: &rect_ranges,
            image_ranges: &image_ranges,
            path_ranges: &path_ranges,
            decoration_ranges: &decoration_ranges,
            decoration_base: decoration_base.start,
            layer_draws: &layer_draws,
            text_slots: &text_slots,
        };
        // Transparent background: a layer covers only its primitives.
        self.draw_segmented(
            device,
            queue,
            format,
            msaa_view.as_ref(),
            &texture,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            &content,
            &cuts,
            &nested,
        );
        if levels > 1 {
            // The chain, from what was just drawn: the queue runs the draw first.
            self.make_chain(device, queue, format, &texture, levels);
        }
        texture
    }

    /// Renders levels `1..levels` of a layer's `texture` from its first (milestone 850).
    fn make_chain(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        texture: &wgpu::Texture,
        levels: u32,
    ) {
        if self
            .layer_mips
            .as_ref()
            .is_none_or(|mips| mips.format() != format)
        {
            self.layer_mips = Some(crate::mipmap::MipGenerator::for_layers(device, format));
        }
        if let Some(mips) = &self.layer_mips {
            mips.generate(device, queue, texture, levels);
            self.layer_chains += 1;
        }
    }

    /// A copy of a layer's one-level `texture` with room for `levels`, its chain made: what a
    /// layer kept as it is gets when it starts to be shown smaller (milestone 850). A copy of
    /// its picture costs far less than drawing it again.
    fn with_chain(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        texture: &wgpu::Texture,
        levels: u32,
    ) -> wgpu::Texture {
        let size = texture.size();
        let chained = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frus.layer.texture"),
            size,
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: texture.usage() | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frus.encoder.layer_chain"),
        });
        encoder.copy_texture_to_texture(texture.as_image_copy(), chained.as_image_copy(), size);
        queue.submit(std::iter::once(encoder.finish()));
        self.make_chain(device, queue, format, &chained, levels);
        chained
    }

    /// **Warms up** every pipeline by rendering a small scene that exercises each
    /// render path — rectangle, image, path, text, layer → composite — so the first
    /// real frame compiles nothing.
    pub(crate) fn warm_up(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) {
        let mut scene = Scene::new();
        scene.fill_rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::WHITE);
        scene.fill_path(&Path::rect(Rect::new(0.0, 0.0, 2.0, 2.0)), Color::WHITE);
        let img = ImageData::from_rgba(1, 1, vec![255, 255, 255, 255]).into_handle();
        scene.image(&img, Rect::new(0.0, 0.0, 2.0, 2.0), BoxFit::Fill);
        scene.text(
            Point::new(0.0, 0.0),
            "x",
            &frus_core::ResolvedTextStyle::exact(8.0),
            Color::WHITE,
        );
        scene.layer(0.5, |inner| {
            inner.fill_rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::WHITE)
        });

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frus.warmup.texture"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.render(
            device,
            queue,
            format,
            &view,
            4,
            4,
            &scene,
            Some(wgpu::Color::BLACK),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headless() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::default(),
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("frus.compositor.test.device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults(),
            memory_hints: wgpu::MemoryHints::default(),
            ..Default::default()
        }))
        .ok()
    }

    fn target(device: &wgpu::Device, format: wgpu::TextureFormat, n: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frus.compositor.test.target"),
            size: wgpu::Extent3d {
                width: n,
                height: n,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    /// A **static** layer is rendered once: the second frame reuses its texture, with
    /// no new pre-pass. Changing its content forces a re-render; removing it purges
    /// the cache.
    #[test]
    fn static_layer_texture_is_reused_across_frames() {
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        // sample_count 1: the cache does not depend on MSAA.
        let mut painters = Painters::new(&device, &queue, format, 1, None);
        let tex = target(&device, format, 16);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let clear = Some(wgpu::Color::BLACK);

        let red =
            |s: &mut Scene| s.fill_rect(Rect::new(0.0, 0.0, 8.0, 8.0), Color::rgb(1.0, 0.0, 0.0));
        let mut scene = Scene::new();
        scene.layer(0.5, red);

        painters.render(&device, &queue, format, &view, 16, 16, &scene, clear);
        assert_eq!(
            painters.layer_render_count(),
            1,
            "first frame: layer rendered"
        );
        painters.render(&device, &queue, format, &view, 16, 16, &scene, clear);
        assert_eq!(
            painters.layer_render_count(),
            1,
            "layer unchanged: texture reused"
        );

        // Content changed → re-render.
        let mut scene2 = Scene::new();
        scene2.layer(0.5, |s| {
            s.fill_rect(Rect::new(0.0, 0.0, 8.0, 8.0), Color::rgb(0.0, 1.0, 0.0))
        });
        painters.render(&device, &queue, format, &view, 16, 16, &scene2, clear);
        assert_eq!(
            painters.layer_render_count(),
            2,
            "content changed: re-render"
        );

        // Layer gone → the cache is purged, with no pre-pass.
        painters.render(&device, &queue, format, &view, 16, 16, &Scene::new(), clear);
        assert_eq!(
            painters.layer_render_count(),
            2,
            "no layer left: nothing to render"
        );
        assert!(painters.layer_cache.is_empty(), "cache purged");
    }

    fn layer(
        clip: Rect,
        primitives: Vec<Primitive>,
    ) -> (
        Rect,
        frus_core::ClipShape,
        Option<frus_core::LayerTransform>,
        LayerFilter,
        Vec<Primitive>,
    ) {
        (
            clip,
            frus_core::ClipShape::Rect,
            None,
            LayerFilter::NONE,
            primitives,
        )
    }

    fn square() -> Primitive {
        let mut scene = Scene::new();
        scene.fill_rect(Rect::new(10.0, 10.0, 20.0, 20.0), frus_core::Color::WHITE);
        scene.primitives()[0].clone()
    }

    /// **A layer's region is its clip in whole pixels, held to the target** (milestone
    /// 610): a texture of that size, not the target's.
    #[test]
    fn a_layer_is_drawn_in_its_clip_and_no_more() {
        // Content over the whole target: the clip decides.
        let mut everywhere = Scene::new();
        everywhere.fill_rect(Rect::new(-100.0, -100.0, 3000.0, 3000.0), Color::WHITE);
        let (clip, shape, transform, filter, prims) = layer(
            Rect::new(10.5, 20.2, 56.0, 32.0),
            everywhere.primitives().to_vec(),
        );
        let region = layer_region(clip, &shape, &transform, &filter, &prims, 1080, 2340);
        assert_eq!(region, Some(Rect::new(10.0, 20.0, 57.0, 33.0)));
        // Partly off the target: what is on it.
        let region = layer_region(
            Rect::new(-30.0, 2300.0, 100.0, 100.0),
            &shape,
            &transform,
            &filter,
            &prims,
            1080,
            2340,
        );
        assert_eq!(region, Some(Rect::new(0.0, 2300.0, 70.0, 40.0)));
        // Wholly off it: a pixel, which draws nothing.
        let region = layer_region(
            Rect::new(2000.0, 10.0, 50.0, 50.0),
            &shape,
            &transform,
            &filter,
            &prims,
            1080,
            2340,
        );
        assert_eq!(region.map(|r| (r.width, r.height)), Some((1.0, 1.0)));
        // Covering it all, or unbounded: the target, as before.
        assert_eq!(
            layer_region(
                Rect::UNBOUNDED,
                &shape,
                &transform,
                &filter,
                &prims,
                1080,
                2340
            ),
            None
        );
    }

    /// **A layer's region is no larger than what it holds** (milestone 796): a group whose
    /// clip is the whole screen and which holds a 20 px square gets a texture around the
    /// square, with a margin, not one the size of the screen; and a shader's box counts as
    /// held.
    #[test]
    fn a_layer_is_drawn_around_what_it_holds() {
        let none = LayerFilter::NONE;
        let region = layer_region(
            Rect::UNBOUNDED,
            &frus_core::ClipShape::Rect,
            &None,
            &none,
            &[square()],
            1080,
            2340,
        );
        // The square is (10, 10, 20, 20); 16 px around it, held to the target.
        assert_eq!(region, Some(Rect::new(0.0, 0.0, 46.0, 46.0)));
        let shader = frus_core::Shader::from_wgsl(
            "fn shade(frag: Fragment) -> vec4<f32> {
    return vec4<f32>(1.0);
}
",
        )
        .expect("the test shader compiles");
        let masked = LayerFilter {
            shader: Some(Box::new(
                shader.paint().at(Rect::new(100.0, 200.0, 300.0, 50.0)),
            )),
            ..LayerFilter::NONE
        };
        let region = layer_region(
            Rect::UNBOUNDED,
            &frus_core::ClipShape::Rect,
            &None,
            &masked,
            &[square()],
            1080,
            2340,
        );
        assert_eq!(region, Some(Rect::new(0.0, 0.0, 416.0, 266.0)));
        // A line of text laid out in a box narrower than it draws: the whole width, and its
        // own height again above and below, plus the margin.
        let mut title = Scene::new();
        title.set_bounds(Rect::new(40.0, 400.0, 10.0, 30.0));
        title.text(
            frus_core::Point::new(40.0, 400.0),
            "Library",
            &frus_core::ResolvedTextStyle::exact(24.0),
            Color::WHITE,
        );
        let region = layer_region(
            Rect::new(0.0, 0.0, 1080.0, 2340.0),
            &frus_core::ClipShape::Rect,
            &None,
            &none,
            title.primitives(),
            1080,
            2340,
        );
        assert_eq!(region, Some(Rect::new(0.0, 354.0, 1080.0, 122.0)));
    }

    /// **A transformed layer is drawn around what it holds too** (milestone 831): a wheel's
    /// row, scaled about its centre and moved along the wheel, gets a texture around the
    /// row, not one the size of the screen — and its quad is where the transform sends it,
    /// held to its clip.
    #[test]
    fn a_transformed_layer_is_drawn_around_what_it_holds() {
        let none = LayerFilter::NONE;
        let rect = frus_core::ClipShape::Rect;
        // A row of a wheel: 300 × 100 at (100, 1000), in a viewport 500 tall.
        let mut row = Scene::new();
        row.fill_rect(Rect::new(100.0, 1000.0, 300.0, 100.0), Color::WHITE);
        let viewport = Rect::new(0.0, 800.0, 1080.0, 500.0);
        let turned = Some(frus_core::LayerTransform::new(
            frus_core::Affine::scale(0.9, 0.7)
                .about(frus_core::Point::new(540.0, 1050.0))
                .then(frus_core::Affine::translation(0.0, -30.0)),
        ));
        let region = layer_region(
            viewport,
            &rect,
            &turned,
            &none,
            row.primitives(),
            1080,
            2340,
        )
        .expect("a region, not the whole target");
        // The row and 16 px around it, in whole pixels.
        assert_eq!(region, Rect::new(84.0, 984.0, 332.0, 132.0));
        let quad = layer_quad(region, viewport, &turned, 1080, 2340).expect("a quad of its own");
        // The region scaled about (540, 1050) and moved up 30: x 129.6 .. 428.4,
        // y 973.8 .. 1066.2, in whole pixels.
        assert_eq!(quad, [129.0, 973.0, 300.0, 94.0]);
        // An untransformed layer's quad is its region.
        assert_eq!(layer_quad(region, viewport, &None, 1080, 2340), None);

        // A clip that cuts the row: only the part the transform sends into the clip is kept,
        // with two pixels to spare for the sampler.
        let cut = Rect::new(0.0, 800.0, 1080.0, 230.0);
        let region = layer_region(cut, &rect, &turned, &none, row.primitives(), 1080, 2340)
            .expect("a region");
        assert_eq!(region.y, 984.0, "from the top of the row");
        assert!(
            region.y + region.height < 1100.0,
            "but not past what reaches the clip: {region:?}"
        );
        let quad = layer_quad(region, cut, &turned, 1080, 2340).expect("a quad");
        assert!(quad[1] + quad[3] <= 1030.0, "held to the clip: {quad:?}");

        // A quarter turn about the row's centre still finds the row.
        let rotated = Some(frus_core::LayerTransform::rotation(
            std::f32::consts::FRAC_PI_2,
            frus_core::Point::new(250.0, 1050.0),
        ));
        let region = layer_region(
            Rect::UNBOUNDED,
            &rect,
            &rotated,
            &none,
            row.primitives(),
            1080,
            2340,
        )
        .expect("a region");
        assert_eq!(region, Rect::new(84.0, 984.0, 332.0, 132.0));
        let quad = layer_quad(region, Rect::UNBOUNDED, &rotated, 1080, 2340).expect("a quad");
        // Turned on its side: x 184 .. 316, y 884 .. 1216, give or take the pixel a
        // rotation's rounding may round out to.
        let side = [184.0, 884.0, 132.0, 332.0];
        assert!(
            quad.iter().zip(side).all(|(q, s)| (q - s).abs() <= 1.0),
            "turned on its side: {quad:?}"
        );

        // Moved wholly off the target: nothing to draw, and no texture worth the name.
        let away = Some(frus_core::LayerTransform::new(
            frus_core::Affine::translation(5000.0, 0.0),
        ));
        let region = layer_region(viewport, &rect, &away, &none, row.primitives(), 1080, 2340)
            .expect("a region");
        assert!(region.width * region.height <= 1.0, "{region:?}");
        assert_eq!(
            layer_quad(region, viewport, &away, 1080, 2340),
            Some([0.0, 0.0, 0.0, 0.0])
        );
    }

    /// **What may draw past its clip keeps the target**: an image filter, a backdrop, a
    /// shader or a pass under a transform, or such a layer anywhere inside.
    #[test]
    fn what_may_draw_anywhere_keeps_the_whole_target() {
        let clip = Rect::new(10.0, 10.0, 100.0, 100.0);
        let moved = Some(frus_core::LayerTransform::new(
            frus_core::Affine::translation(5.0, 0.0),
        ));
        let shader = frus_core::Shader::from_wgsl(
            "fn shade(frag: Fragment) -> vec4<f32> {
    return vec4<f32>(1.0);
}
",
        )
        .expect("the test shader compiles");
        let shaded = LayerFilter {
            shader: Some(Box::new(shader.paint().at(clip))),
            ..LayerFilter::NONE
        };
        assert_eq!(
            layer_region(
                clip,
                &frus_core::ClipShape::Rect,
                &moved,
                &shaded,
                &[square()],
                1080,
                2340
            ),
            None
        );
        let blurred = LayerFilter {
            image: Some(ImageFilter::Blur {
                sigma_x: 4.0,
                sigma_y: 4.0,
            }),
            ..LayerFilter::NONE
        };
        assert_eq!(
            layer_region(
                clip,
                &frus_core::ClipShape::Rect,
                &None,
                &blurred,
                &[square()],
                1080,
                2340
            ),
            None
        );
        // A plain layer inside a plain one is fine.
        assert!(boundable(&Primitive::Layer {
            primitives: vec![square()],
            opacity: 0.5,
            clip,
            clip_shape: frus_core::ClipShape::RRect(frus_core::BorderRadius::uniform(4.0)),
            transform: None,
            filter: LayerFilter::NONE,
            owner: 0,
        }));
    }

    /// **A layer clipped to a path has a region** (milestone 980), alone or inside another:
    /// its path moves with it, and its mask covers only its clip. A Lottie animation clips
    /// each of its layers to a path, and each used to take a texture the size of the screen.
    #[test]
    fn a_path_clipped_layer_has_a_region() {
        let clip = Rect::new(10.0, 10.0, 100.0, 100.0);
        let none = LayerFilter::NONE;
        let path = frus_core::ClipShape::Path(frus_core::Path::oval(clip));
        let alone =
            layer_region(clip, &path, &None, &none, &[square()], 1080, 2340).expect("a region");
        assert!(alone.width <= 102.0 && alone.height <= 102.0, "{alone:?}");
        let inner = vec![Primitive::Layer {
            primitives: vec![square()],
            opacity: 0.5,
            clip,
            clip_shape: path.clone(),
            transform: None,
            filter: LayerFilter::NONE,
            owner: 0,
        }];
        let outer = layer_region(
            clip,
            &frus_core::ClipShape::Rect,
            &None,
            &none,
            &inner,
            1080,
            2340,
        )
        .expect("a region");
        assert!(outer.width <= 102.0 && outer.height <= 102.0, "{outer:?}");
        // Moved into its parent's region, the path goes with it.
        let Primitive::Layer {
            clip_shape: frus_core::ClipShape::Path(moved),
            ..
        } = inner[0].translated(-10.0, -10.0)
        else {
            panic!("a path-clipped layer");
        };
        assert_eq!(moved, frus_core::Path::oval(clip).translated(-10.0, -10.0));
    }

    /// A shader that plays, filling a box, the way `AnimatedShader` paints it at `seconds`.
    fn playing_shader(rect: Rect, seconds: f32) -> Scene {
        let shader = frus_core::Shader::from_wgsl(
            "fn shade(frag: Fragment) -> vec4<f32> {\n    return vec4<f32>(frag.uv, 0.5, 1.0);\n}\n",
        )
        .expect("the test shader compiles");
        let mut scene = Scene::new();
        scene.shader_rect(rect, &shader.paint().time(seconds));
        scene
    }

    /// `content` inside a layer that clips it to a rounded rectangle, as `ClipRRect` does.
    fn rounded(clip: Rect, content: Scene) -> Primitive {
        Primitive::Layer {
            primitives: content.primitives().to_vec(),
            opacity: 1.0,
            clip,
            clip_shape: frus_core::ClipShape::RRect(frus_core::BorderRadius::from(8.0)),
            transform: None,
            filter: LayerFilter::NONE,
            owner: 0,
        }
    }

    /// **A rounded clip around a playing shader is not a layer of its own** (milestone 796).
    ///
    /// The gallery's plasma, in a rounded card: the shader changes every frame, and the clip
    /// around it was rendered again every frame into a multisampled texture of its own, only
    /// to be composited with its corners. Folded, the shader is composited straight onto the
    /// frame through the rounded clip, and no frame renders a layer — and the corner is still
    /// cut, the middle still painted.
    #[test]
    fn a_rounded_clip_around_a_playing_shader_renders_no_layer() {
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut painters = Painters::new(&device, &queue, format, 1, None);
        let tex = target(&device, format, 64);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let card = Rect::new(8.0, 8.0, 48.0, 48.0);
        for frame in 0..3 {
            let mut scene = Scene::new();
            scene.push_primitive(rounded(card, playing_shader(card, frame as f32 * 0.016)));
            painters.render(
                &device,
                &queue,
                format,
                &view,
                64,
                64,
                &scene,
                Some(wgpu::Color::BLACK),
            );
        }
        assert_eq!(
            painters.layer_render_count(),
            0,
            "the shader is composited through the clip, frame after frame"
        );
        let folded = folded_clip(&rounded(card, playing_shader(card, 0.0)));
        let Some(Primitive::Layer {
            clip,
            clip_shape,
            filter,
            ..
        }) = folded
        else {
            panic!("folded into the shader's layer");
        };
        assert_eq!(clip, card);
        assert!(matches!(clip_shape, frus_core::ClipShape::RRect(_)));
        assert!(filter.shader.is_some());
    }

    /// The fold is taken only where it draws the same: a rounded clip that cuts into the
    /// shader's box elsewhere than at its own edge, a clip that also fades through a filter,
    /// or anything but a lone shader inside, stays a layer.
    #[test]
    fn a_clip_is_folded_only_where_it_draws_the_same() {
        let card = Rect::new(8.0, 8.0, 48.0, 48.0);
        // The shader's box smaller than the rounded clip: the corners would land elsewhere.
        let inner = Rect::new(16.0, 16.0, 20.0, 20.0);
        assert!(folded_clip(&rounded(card, playing_shader(inner, 0.0))).is_none());
        // A plain rectangle: the two rectangles meet in one.
        let Some(Primitive::Layer { clip, .. }) = folded_clip(&Primitive::Layer {
            primitives: playing_shader(inner, 0.0).primitives().to_vec(),
            opacity: 0.5,
            clip: card,
            clip_shape: frus_core::ClipShape::Rect,
            transform: None,
            filter: LayerFilter::NONE,
            owner: 0,
        }) else {
            panic!("a rectangle folds")
        };
        assert_eq!(clip, inner);
        // A shape inside a clip: not a lone shader.
        let mut shape = Scene::new();
        shape.fill_rect(card, Color::WHITE);
        assert!(folded_clip(&rounded(card, shape)).is_none());
        // A filter on the clip.
        let Primitive::Layer {
            primitives, clip, ..
        } = rounded(card, playing_shader(card, 0.0))
        else {
            unreachable!()
        };
        let filtered = Primitive::Layer {
            primitives,
            opacity: 1.0,
            clip,
            clip_shape: frus_core::ClipShape::Rect,
            transform: None,
            filter: LayerFilter {
                color: Some(frus_core::ColorFilter::grayscale()),
                ..LayerFilter::NONE
            },
            owner: 0,
        };
        assert!(folded_clip(&filtered).is_none());
    }

    /// **Text under a playing shader mask is rendered once** (milestone 796): the mask's
    /// time is the compositing draw's, not the layer's content, so the text's texture is kept
    /// from frame to frame.
    #[test]
    fn a_playing_shader_mask_keeps_its_text() {
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut painters = Painters::new(&device, &queue, format, 1, None);
        let tex = target(&device, format, 64);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shader = frus_core::Shader::from_wgsl(
            "fn shade(frag: Fragment) -> vec4<f32> {\n    return vec4<f32>(1.0, 1.0, 1.0, fract(frag.time));\n}\n",
        )
        .expect("the test shader compiles");
        for frame in 0..3 {
            let mut scene = Scene::new();
            let rect = Rect::new(0.0, 0.0, 64.0, 32.0);
            scene.shaded(rect, &shader.paint().time(frame as f32 * 0.016), |inner| {
                inner.text(
                    frus_core::Point::new(2.0, 2.0),
                    "Shimmer",
                    &frus_core::ResolvedTextStyle::exact(14.0),
                    Color::WHITE,
                )
            });
            painters.render(
                &device,
                &queue,
                format,
                &view,
                64,
                64,
                &scene,
                Some(wgpu::Color::BLACK),
            );
        }
        assert_eq!(painters.layer_render_count(), 1, "rendered once, then kept");
    }

    /// **A page left leaves no GPU memory behind it** (milestone 796).
    ///
    /// A transition draws its pages into layers of their own, multisampled; once it has
    /// settled, the page is drawn straight onto the frame again. The layers' textures went,
    /// but the multisampled targets they were drawn in stayed — up to sixteen sizes of them,
    /// four times their layer each — and so did the staging copy of a page that blurred what
    /// was under it. The memory the painters hold after the page has gone must be what it
    /// was before it came.
    #[test]
    fn a_page_left_leaves_no_memory_behind() {
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut painters = Painters::new(&device, &queue, format, 4, None);
        let tex = target(&device, format, 128);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let render = |painters: &mut Painters, scene: &Scene| {
            painters.render(
                &device,
                &queue,
                format,
                &view,
                128,
                128,
                scene,
                Some(wgpu::Color::BLACK),
            )
        };
        let mut home = Scene::new();
        home.fill_rect(Rect::new(4.0, 4.0, 40.0, 40.0), Color::WHITE);
        render(&mut painters, &home);
        let before = painters.memory();

        // The page comes in: fading, growing, over a frosted backdrop, frame after frame.
        for frame in 0..12 {
            let mut page = home.clone();
            let size = 40.0 + frame as f32 * 6.0;
            page.layer(0.1 * frame as f32, |s| {
                s.fill_rect(Rect::new(10.0, 10.0, size, size), Color::rgb(1.0, 0.0, 0.0))
            });
            page.push_primitive(Primitive::Layer {
                primitives: Vec::new(),
                opacity: 1.0,
                clip: Rect::new(0.0, 0.0, size, size),
                clip_shape: frus_core::ClipShape::Rect,
                transform: None,
                filter: LayerFilter {
                    backdrop: Some(frus_core::Backdrop::blur(4.0)),
                    ..LayerFilter::NONE
                },
                owner: 0,
            });
            render(&mut painters, &page);
        }
        assert!(
            painters.memory().bytes > before.bytes,
            "the page held memory"
        );

        // And goes.
        render(&mut painters, &home);
        let after = painters.memory();
        assert_eq!(
            (after.textures, after.bytes),
            (before.textures, before.bytes),
            "home again holds what it held"
        );
    }

    /// **The glyph atlas reuses its room** (milestone 796): text of a new size every frame,
    /// for long enough that every glyph ever drawn could not fit in the first atlas, keeps the
    /// atlas at a size that holds one frame's glyphs. Never trimmed, every glyph stayed in
    /// use, the atlas could only double, and it never came back.
    #[test]
    fn the_glyph_atlas_reuses_its_room() {
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut painters = Painters::new(&device, &queue, format, 1, None);
        let tex = target(&device, format, 256);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let first = painters.text.atlas_bytes();
        for frame in 0..40 {
            let mut scene = Scene::new();
            scene.text(
                frus_core::Point::new(0.0, 0.0),
                "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
                &frus_core::ResolvedTextStyle::exact(30.0 + frame as f32),
                Color::WHITE,
            );
            painters.render(
                &device,
                &queue,
                format,
                &view,
                256,
                256,
                &scene,
                Some(wgpu::Color::BLACK),
            );
        }
        // 26 capitals at 30 to 70 px, every size: well over a 1024-texel atlas's room. One
        // frame's fits in 512.
        assert!(
            painters.text.atlas_bytes() <= first.max(512 * 512 + 256 * 256 * 4),
            "the atlas grew to {} bytes",
            painters.text.atlas_bytes()
        );
    }

    /// **A trim gives back what it says, and the next frame builds it again** (milestone
    /// 840). A frame with a photograph drawn small (a mip chain), a kept layer, a path and
    /// more text than the first glyph atlas holds leaves the painters holding all of it.
    /// `Moderate` keeps it; `Critical` brings the atlas back to its first size and drops the
    /// kept triangles; `Hidden` leaves the painters as they were made. The same frame drawn
    /// again holds what it held.
    #[test]
    fn a_trim_gives_back_gpu_memory_and_the_next_frame_rebuilds_it() {
        use frus_core::TrimLevel;
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut painters = Painters::new(&device, &queue, format, 1, None);
        let tex = target(&device, format, 512);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let photo = ImageData::from_rgba(256, 256, vec![200; 256 * 256 * 4]).into_handle();
        let mut scene = Scene::new();
        scene.draw_image(
            &photo,
            Rect::new(0.0, 0.0, 32.0, 32.0),
            Rect::new(0.0, 0.0, 1.0, 1.0),
            Color::WHITE,
        );
        scene.fill_path(
            &frus_core::Path::circle(frus_core::Point::new(100.0, 100.0), 30.0),
            Color::WHITE,
        );
        scene.layer(0.5, |s| {
            s.fill_rect(Rect::new(40.0, 40.0, 60.0, 60.0), Color::rgb(1.0, 0.0, 0.0))
        });
        for (row, line) in [
            "ABCDEFGHIJKLM",
            "NOPQRSTUVWXYZ",
            "abcdefghijklm",
            "nopqrstuvwxyz",
        ]
        .iter()
        .enumerate()
        {
            scene.text(
                frus_core::Point::new(0.0, 120.0 + row as f32 * 90.0),
                *line,
                &frus_core::ResolvedTextStyle::exact(72.0),
                Color::WHITE,
            );
        }
        let render = |painters: &mut Painters| {
            painters.render(
                &device,
                &queue,
                format,
                &view,
                512,
                512,
                &scene,
                Some(wgpu::Color::BLACK),
            )
        };
        let fresh = painters.memory();
        let first_atlas = painters.text.atlas_bytes();
        render(&mut painters);
        let full = painters.memory();
        assert!(
            painters.text.atlas_bytes() > first_atlas,
            "the frame's text grew the atlas"
        );
        assert!(
            painters.path.meshes_len() > 0,
            "the circle's triangles are kept"
        );
        assert!(!painters.layer_cache.is_empty(), "the layer is kept");

        painters.trim(&device, &queue, TrimLevel::Moderate);
        assert_eq!(
            painters.memory(),
            full,
            "a moderate trim leaves the GPU alone"
        );

        painters.trim(&device, &queue, TrimLevel::Critical);
        assert_eq!(
            painters.text.atlas_bytes(),
            first_atlas,
            "the atlas is back to its first size"
        );
        assert_eq!(painters.path.meshes_len(), 0, "the triangles went");
        assert!(!painters.layer_cache.is_empty(), "the layer is still kept");

        painters.trim(&device, &queue, TrimLevel::Hidden);
        assert_eq!(
            painters.memory(),
            fresh,
            "hidden: the painters hold what they held when made"
        );

        render(&mut painters);
        assert_eq!(
            painters.memory(),
            full,
            "the next frame builds it all again"
        );
    }

    /// **A layer drawn again is drawn into the texture it had** (milestone 796): a page that
    /// animates while it comes in changes every frame, and a texture the size of the screen
    /// made every frame is one a phone's driver allocates and clears every frame.
    #[test]
    fn a_layer_drawn_again_reuses_its_texture() {
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut painters = Painters::new(&device, &queue, format, 1, None);
        let tex = target(&device, format, 32);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mut kept = Vec::new();
        for frame in 0..3 {
            let mut scene = Scene::new();
            scene.layer(0.5, |s| {
                s.fill_rect(
                    Rect::new(4.0, 4.0, 8.0, 8.0),
                    Color::rgb(1.0, 0.1 * frame as f32, 0.0),
                )
            });
            painters.render(
                &device,
                &queue,
                format,
                &view,
                32,
                32,
                &scene,
                Some(wgpu::Color::BLACK),
            );
            kept.push(painters.layer_cache[0].texture.clone());
        }
        assert_eq!(painters.layer_render_count(), 3, "drawn again every frame");
        assert!(
            kept[0] == kept[1] && kept[1] == kept[2],
            "into the same texture"
        );
    }

    /// The texel at `(x, y)` of `level` of `texture`, an `Rgba8UnormSrgb` one that may be
    /// copied from.
    fn texel(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        level: u32,
        x: u32,
        y: u32,
    ) -> [u8; 4] {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frus.compositor.test.readback"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frus.compositor.test.readback"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: level,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let data = slice.get_mapped_range().expect("mapped");
        [data[0], data[1], data[2], data[3]]
    }

    /// The chain of a shrunk layer holds its picture, premultiplied, at every level; and the
    /// layer composited at a half shows it (milestone 850).
    #[test]
    fn a_shrunk_layer_s_chain_holds_its_picture() {
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        for samples in [1, 4] {
            chain_holds_its_picture(&device, &queue, format, samples);
            checkerboard_chain_is_grey(&device, &queue, format, samples);
        }
    }

    fn chain_holds_its_picture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        samples: u32,
    ) {
        let (device, queue) = (device.clone(), queue.clone());
        let mut painters = Painters::new(&device, &queue, format, samples, None);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frus.compositor.test.target"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        // At its own size, then shrinking: the scale moves, and the chain is made.
        for scene in [
            transformed(frus_core::Affine::IDENTITY),
            transformed(frus_core::Affine::scale(0.5, 0.5)),
        ] {
            painters.render(
                &device,
                &queue,
                format,
                &view,
                64,
                64,
                &scene,
                Some(wgpu::Color::BLACK),
            );
        }
        let layer = &painters.layer_cache[0].texture;
        assert!(layer.mip_level_count() > 2);
        // The square covers 8..40 of the flat content: its middle, 24, at every level.
        for level in 0..3 {
            let at = 24 >> level;
            let t = texel(&device, &queue, layer, level, at, at);
            assert!(
                t[0] > 240 && t[1] < 16 && t[3] > 240,
                "{samples}x, level {level}: {t:?}"
            );
        }
        // Shown at a half: the square covers 4..20 on the target.
        let p = texel(&device, &queue, &tex, 0, 12, 12);
        assert!(p[0] > 240 && p[1] < 16, "{samples}x, on the target: {p:?}");
    }

    /// A one-texel checkerboard image at its own size, in a layer shown at a quarter: its
    /// chain's third level, and the target, are the grey of linear 0.5. The picture lies
    /// flat on the target: a transformed layer holds what of its content lies there.
    fn checkerboard_chain_is_grey(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        samples: u32,
    ) {
        let (device, queue) = (device.clone(), queue.clone());
        let mut painters = Painters::new(&device, &queue, format, samples, None);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frus.compositor.test.target"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mut rgba = Vec::new();
        for y in 0..64u32 {
            for x in 0..64u32 {
                let v = if (x + y) % 2 == 0 { 255 } else { 0 };
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let image = frus_core::ImageData::from_rgba(64, 64, rgba).into_handle();
        let board = |scale: f32| {
            let mut scene = Scene::new();
            scene.transformed(
                frus_core::LayerTransform::new(frus_core::Affine::scale(scale, scale)),
                |s| {
                    s.draw_image_with(
                        &image,
                        Rect::new(0.0, 0.0, 64.0, 64.0),
                        Rect::new(0.0, 0.0, 1.0, 1.0),
                        Color::WHITE,
                        false,
                        frus_core::FilterQuality::Low,
                    );
                },
            );
            scene
        };
        // At its own size, then shrinking: the scale moves, and the chain is made.
        for scene in [board(1.0), board(0.25)] {
            painters.render(
                &device,
                &queue,
                format,
                &view,
                64,
                64,
                &scene,
                Some(wgpu::Color::BLACK),
            );
        }
        let layer = &painters.layer_cache[0].texture;
        let grey = |t: [u8; 4]| (180..=196).contains(&t[0]) && t[3] > 250;
        let l0 = texel(&device, &queue, layer, 0, 40, 40);
        let l2 = texel(&device, &queue, layer, 2, 8, 8);
        let p = texel(&device, &queue, &tex, 0, 8, 8);
        eprintln!("{samples}x: level 0 {l0:?}, level 2 {l2:?}, target {p:?}");
        assert!(grey(l2), "{samples}x, level 2: {l2:?}");
        assert!(grey(p), "{samples}x, on the target: {p:?}");
    }

    /// A text-free square in a layer transformed by `affine`, on a `side`-pixel target.
    fn transformed(affine: frus_core::Affine) -> Scene {
        let mut scene = Scene::new();
        scene.transformed(frus_core::LayerTransform::new(affine), |s| {
            s.fill_rect(Rect::new(8.0, 8.0, 32.0, 32.0), Color::rgb(1.0, 0.0, 0.0));
        });
        scene
    }

    /// A shrunk layer gets its chain once while its scale moves (milestone 850), copied from
    /// the picture it has. At rest it is drawn once more at its exact scale, with no chain, and
    /// then kept: an idle frame costs what it did. A layer at its own size gets none.
    #[test]
    fn a_shrunk_layer_gets_its_chain_once() {
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut painters = Painters::new(&device, &queue, format, 1, None);
        let tex = target(&device, format, 64);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let clear = Some(wgpu::Color::BLACK);
        let frame = |painters: &mut Painters, scene: &Scene| {
            painters.render(&device, &queue, format, &view, 64, 64, scene, clear);
        };

        frame(
            &mut painters,
            &transformed(frus_core::Affine::translation(3.0, 0.0)),
        );
        assert_eq!(painters.layer_chains, 0, "moved, not shrunk: no chain");
        assert_eq!(painters.layer_cache[0].texture.mip_level_count(), 1);
        let renders = painters.layer_render_count();

        let half = transformed(frus_core::Affine::scale(0.5, 0.5));
        frame(&mut painters, &half);
        assert_eq!(painters.layer_chains, 1, "shrinking: a chain");
        assert!(painters.layer_cache[0].texture.mip_level_count() > 1);
        assert_eq!(
            painters.layer_render_count(),
            renders,
            "not drawn again: its picture is copied"
        );
        let copied = texel(&device, &queue, &painters.layer_cache[0].texture, 1, 12, 12);
        assert!(copied[0] > 240 && copied[1] < 16, "its chain: {copied:?}");
        // At rest: drawn once more, at a half, with no chain.
        frame(&mut painters, &half);
        assert_eq!(painters.layer_render_count(), renders + 1, "at rest");
        let cached = &painters.layer_cache[0];
        assert_eq!(cached.scale, 0.5);
        assert_eq!(cached.texture.mip_level_count(), 1);
        // Its region, half the size, and a texel more where its content lies a fraction of
        // one in, to fall on the target's pixels.
        let (tw, th) = (cached.texture.width(), cached.texture.height());
        assert!(
            (cached.width / 2..=cached.width / 2 + 1).contains(&tw)
                && (cached.height / 2..=cached.height / 2 + 1).contains(&th),
            "its region, half the size: {tw}x{th} for {}x{}",
            cached.width,
            cached.height
        );
        // Idle: the same frame again draws nothing.
        frame(&mut painters, &half);
        frame(&mut painters, &half);
        assert_eq!(painters.layer_chains, 1, "kept");
        assert_eq!(painters.layer_render_count(), renders + 1, "kept");
        // Shrinking further: the texture drawn at a half serves, through a chain copied once.
        let mut s = 0.5;
        for _ in 1..10 {
            s -= 0.04;
            frame(&mut painters, &transformed(frus_core::Affine::scale(s, s)));
        }
        assert_eq!(
            painters.layer_chains, 2,
            "one chain for the whole animation"
        );
        assert_eq!(painters.layer_render_count(), renders + 1);
        // At rest again: drawn once at its exact scale.
        frame(&mut painters, &transformed(frus_core::Affine::scale(s, s)));
        assert_eq!(painters.layer_render_count(), renders + 2);
        assert!((painters.layer_cache[0].scale - s).abs() < 1e-6);
        // Growing back: drawn at its own size, not magnified.
        frame(&mut painters, &transformed(frus_core::Affine::IDENTITY));
        assert_eq!(painters.layer_render_count(), renders + 3);
        assert_eq!(painters.layer_cache[0].scale, 1.0);
    }

    /// A layer scaling up is drawn again a handful of times, ahead of its scale, not every
    /// frame; at rest it is drawn once more at its exact scale, and then kept (milestone 850).
    #[test]
    fn an_enlarging_layer_is_drawn_again_a_handful_of_times() {
        let Some((device, queue)) = headless() else {
            eprintln!("no GPU adapter available: test skipped");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut painters = Painters::new(&device, &queue, format, 1, None);
        let tex = target(&device, format, 256);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let clear = Some(wgpu::Color::BLACK);
        let frame = |painters: &mut Painters, scene: &Scene| {
            painters.render(&device, &queue, format, &view, 256, 256, scene, clear);
        };
        frame(&mut painters, &transformed(frus_core::Affine::IDENTITY));
        let renders = painters.layer_render_count();
        let frames = 30;
        for step in 1..=frames {
            let s = 1.0 + 2.0 * step as f32 / frames as f32;
            frame(&mut painters, &transformed(frus_core::Affine::scale(s, s)));
            let drawn = painters.layer_cache[0].scale;
            assert!(
                drawn >= s * 0.999,
                "step {step}: drawn at {drawn}, shown at {s}"
            );
        }
        let during = painters.layer_render_count() - renders;
        assert!(
            (1..=6).contains(&during),
            "drawn again {during} times over {frames} frames"
        );
        let at_rest = transformed(frus_core::Affine::scale(3.0, 3.0));
        frame(&mut painters, &at_rest);
        let settled = painters.layer_render_count();
        assert!((painters.layer_cache[0].scale - 3.0).abs() < 1e-3);
        let cached = &painters.layer_cache[0];
        assert_eq!(
            (cached.texture.width(), cached.texture.height()),
            (cached.width * 3, cached.height * 3),
            "its region, three times larger"
        );
        frame(&mut painters, &at_rest);
        frame(&mut painters, &at_rest);
        assert_eq!(
            painters.layer_render_count(),
            settled,
            "idle: nothing drawn"
        );
        assert_eq!(painters.layer_chains, 0, "enlarged: no chain");
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus-svg` — **SVG pictures drawn as frus's own vector paths**.
//!
//! An SVG file is parsed once ([`Svg::parse`]) into shapes in the picture's own
//! coordinates, and painted into a [`Scene`] at any size ([`Svg::paint`]). Nothing is
//! rasterised: every shape is a [`Path`] the renderer tessellates at the size it is shown,
//! so a picture stays sharp on any screen and at any zoom.
//!
//! What is drawn: paths, with their fill rule; strokes, with their width, caps, joins,
//! miter limit and dashes (expanded into outlines, which is also what lets a stroke take a
//! gradient); flat colours, linear and radial gradients with any number of stops, their
//! spread method and their own transform; **patterns**, their tile drawn again as vectors
//! wherever it repeats over the shape, in any units, `viewBox` and `patternTransform`, for
//! fills and strokes alike; group opacity; clip paths; masks, by luminance or by alpha;
//! groups blending with what is under them (`mix-blend-mode`); filters built from Gaussian
//! blurs, drop shadows, offsets, floods, merges, `over`, `in` and `out` composites, blends,
//! colour matrices and component transfers that are straight lines, dilations and erosions,
//! and every other filter — lighting, turbulence, convolutions, displacement maps,
//! arithmetic composites, colour operations in linear light — by drawing its group as a
//! bitmap (see below); embedded PNG and JPEG bitmaps, and GIF and WebP ones in a build with
//! the `gif` and `webp` features, decoded once, when the picture is parsed, and embedded SVG
//! pictures, drawn as vectors like the rest; and **text** — `<text>`, `<tspan>` and
//! `<textPath>`, their positions, anchors, fonts, turned glyphs (`rotate`), `textLength`,
//! decorations and vertical writing — shaped by frus's own text stack, with the fonts the
//! application has, and drawn as glyph outlines filled, stroked, transformed and clipped like
//! any other shape. What is not yet: a filter that needs a bitmap over text or over a
//! bitmap, a pattern so fine that one shape holds thousands of its tiles (a texture, better
//! drawn as a bitmap), and a `<textPath>` whose path cannot be found — each is skipped, and
//! named in [`Svg::unsupported`], so an application can say why a picture looks
//! incomplete.
//!
//! Masks and filters are layers of the scene: a mask is a layer meeting the masked group
//! with `DstIn`, a blur a blurred layer, and so on. Filters mix colours in linear light by
//! default and frus's colour matrix works on sRGB values, so a colour matrix is drawn when
//! the picture asks for sRGB, or when it only keeps channels, sets them to constants and
//! scales alpha — what design tools export for shadows; a component transfer likewise;
//! `atop`, `xor` and `lighter` composites and blends other than `normal` in sRGB only. A
//! group's `mix-blend-mode` is CSS's, always in sRGB, and drawn as such; a picture with one is
//! painted in a layer of its own, blending with nothing outside it.
//!
//! A filter with any other primitive, or one of those in linear light, works on the group's
//! pixels: the group is drawn once, when the picture is parsed, by the parser's own reference
//! renderer, and stands in the picture as a bitmap of a few pixels per unit (more for a small
//! picture, at most 2048 a side), with its opacity, clip and mask; this needs the
//! `bitmap-filters` feature, on by default, without which such a filter is left off and named
//! `"filter"`. The rest of the picture
//! stays vectors; that group does not take a `tint`, and looks soft when shown much larger
//! than its picture. A group holding text or a bitmap is not drawn that way, since the
//! reference renderer would draw those otherwise than frus: its filter is left off — the group
//! drawn unfiltered — and named `"filter"`.
//!
//! A bitmap is read only from the picture itself, as a `data:` address: a picture never
//! makes the application open a file it names.
//!
//! Parsing is [`usvg`]'s, which resolves CSS, `<use>`, units, `objectBoundingBox`
//! gradients and the rest into a simple tree.

#![deny(missing_docs)]

use std::fmt;
use std::sync::Arc;

use frus_core::{
    Affine, AlignmentGeometry, BlendMode, BoxFit, ClipShape, Color, ColorFilter, FillRule,
    GradientRamp, ImageFilter, ImageHandle, LayerFilter, Path, Point, Primitive, RampShape, Rect,
    Scene, Size, TextDirection, TileMode,
};
use usvg::tiny_skia_path;

mod effect;
#[cfg(feature = "bitmap-filters")]
mod raster;
mod text;

/// A parsing failure: the bytes are not an SVG this parser can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvgError(String);

impl SvgError {
    /// The underlying message.
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SvgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SVG parsing failed: {}", self.0)
    }
}

impl std::error::Error for SvgError {}

/// What a picture's conversion carries along: what is not drawn, and its text.
struct Cx {
    unsupported: Vec<&'static str>,
    /// The glyph outlines of each text placeholder ([`text::MARKER`]), in its text
    /// element's coordinates.
    text: Vec<Option<tiny_skia_path::Path>>,
    /// The picture's size, in its own units: how fine a group drawn as a bitmap is.
    picture: (f32, f32),
}

impl Cx {
    fn push(&mut self, what: &'static str) {
        self.unsupported.push(what);
    }

    /// The glyphs a placeholder stands for: `None` for any other shape.
    fn text_of(&self, path: &usvg::Path) -> Option<Option<tiny_skia_path::Path>> {
        let index: usize = path.id().strip_prefix(text::MARKER)?.parse().ok()?;
        Some(self.text.get(index).cloned().flatten())
    }
}

/// What a shape is filled with.
#[derive(Clone, Debug, PartialEq)]
enum Paint {
    Solid(Color),
    /// In the picture's coordinates.
    Ramp(GradientRamp),
}

/// One thing the picture draws, in order.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// A filled outline — a fill, or a stroke expanded into one.
    Shape {
        path: Path,
        paint: Paint,
        opacity: f32,
    },
    /// Items drawn together, as one layer: faded as one, clipped to an outline, filtered,
    /// or meeting what is under them by a blend mode — which is what a mask does.
    Group {
        opacity: f32,
        clip: Option<Path>,
        effect: Effect,
        items: Vec<Item>,
    },
    /// A bitmap, its pixels taken to the picture's coordinates by `transform`.
    Image {
        image: ImageHandle,
        transform: Affine,
    },
}

/// What a group's layer does to its pixels, beyond fading and clipping them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Effect {
    /// A blur, a dilate or an erode, its reach in the picture's units along its axes.
    image: Option<ImageFilter>,
    /// A function of each pixel, on straight sRGB-encoded values.
    color: Option<ColorFilter>,
    /// How the layer meets what is drawn under it in its parent: `DstIn` keeps the parent's
    /// pixels where this layer is opaque, which is what a mask is.
    blend: Option<BlendMode>,
    /// Pixels that only shape another group — a mask — and that a tint must not recolour,
    /// or the mask would change with the theme.
    untinted: bool,
    /// A rectangle, in the picture's coordinates, the group is cut to with a hard edge: a
    /// pattern's tile. Copies of a tile meet edge to edge, and two soft edges side by side
    /// would let what is under them show through as a thin seam.
    cut: Option<Rect>,
}

impl Effect {
    /// The effect carried into another picture by `map`: a filter's reach follows the scale.
    fn mapped(self, map: Affine) -> Effect {
        let (sx, sy) = axis_scales(map);
        Effect {
            image: self.image.map(|filter| filter.scaled_xy(sx, sy)),
            cut: self.cut.map(|cut| map.apply_rect(cut)),
            ..self
        }
    }
}

/// Whether `map` keeps rectangles rectangles along the axes: no turn, no shear.
fn axis_aligned(map: Affine) -> bool {
    let [_, b, c, _, _, _] = map.m;
    b.abs() < 1e-6 && c.abs() < 1e-6
}

/// A rectangle as a closed outline.
fn rect_outline(r: Rect) -> Path {
    Path::new()
        .with_fill_rule(FillRule::NonZero)
        .move_to(Point::new(r.x, r.y))
        .line_to(Point::new(r.x + r.width, r.y))
        .line_to(Point::new(r.x + r.width, r.y + r.height))
        .line_to(Point::new(r.x, r.y + r.height))
        .close()
}

/// How much `map` stretches lengths along each of its axes.
fn axis_scales(map: Affine) -> (f32, f32) {
    let [a, b, c, d, _, _] = map.m;
    (a.hypot(b), c.hypot(d))
}

impl Item {
    /// A layer holding `items`, unfaded: what a blend inside it needs, to meet only them.
    fn layer(effect: Effect, clip: Option<Path>, items: Vec<Item>) -> Item {
        Item::Group {
            opacity: 1.0,
            clip,
            effect,
            items,
        }
    }

    /// The item moved into another picture by `map` — an SVG drawn inside an SVG.
    fn mapped(self, map: Affine) -> Item {
        match self {
            Item::Shape {
                path,
                paint,
                opacity,
            } => Item::Shape {
                path: mapped(&path, map),
                paint: match paint {
                    Paint::Ramp(ramp) => Paint::Ramp(GradientRamp {
                        transform: ramp.transform.then(map),
                        ..ramp
                    }),
                    solid => solid,
                },
                opacity,
            },
            Item::Group {
                opacity,
                clip,
                mut effect,
                items,
            } => {
                // A turned rectangle is no longer one: cut along its outline instead.
                let mut clip = clip;
                if let (Some(cut), false) = (effect.cut, axis_aligned(map)) {
                    effect.cut = None;
                    if clip.is_none() {
                        clip = Some(rect_outline(cut));
                    }
                }
                Item::Group {
                    opacity,
                    clip: clip.map(|clip| mapped(&clip, map)),
                    effect: effect.mapped(map),
                    items: items.into_iter().map(|item| item.mapped(map)).collect(),
                }
            }
            Item::Image { image, transform } => Item::Image {
                image,
                transform: transform.then(map),
            },
        }
    }
}

/// **A parsed SVG picture**, ready to paint at any size.
///
/// ```
/// let svg = frus_svg::Svg::parse(br##"
///     <svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
///       <circle cx="12" cy="12" r="10" fill="#1e88e5"/>
///     </svg>"##).unwrap();
/// assert_eq!(svg.size(), frus_core::Size::new(24.0, 24.0));
/// assert!(svg.unsupported().is_empty());
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Svg {
    size: Size,
    items: Vec<Item>,
    unsupported: Vec<&'static str>,
    /// Whether a group meets what is under it by a blend mode: the picture is then painted
    /// in a layer of its own, so that it blends with nothing outside it.
    isolated: bool,
}

/// A parsed picture behind a shared handle, as the widget layer caches it.
pub type SvgHandle = Arc<Svg>;

impl Svg {
    /// Parses SVG source — bytes of an `.svg` file, UTF-8.
    pub fn parse(bytes: &[u8]) -> Result<Svg, SvgError> {
        let options = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
                // An address that is not `data:` would be read from the disk.
                resolve_string: Box::new(|_, _| None),
            },
            ..usvg::Options::default()
        };
        // Text is laid out first, by frus's own text stack, and stands in the source as
        // placeholders the parser resolves like any shape.
        let prepared = std::str::from_utf8(bytes).ok().and_then(text::prepare);
        let tree = match &prepared {
            Some(prepared) => usvg::Tree::from_str(&prepared.source, &options),
            None => usvg::Tree::from_data(bytes, &options),
        }
        .map_err(|e| SvgError(e.to_string()))?;
        let mut cx = Cx {
            unsupported: Vec::new(),
            text: Vec::new(),
            picture: (tree.size().width(), tree.size().height()),
        };
        if let Some(prepared) = prepared {
            cx.unsupported = prepared.notes;
            cx.text = prepared.spans.iter().map(skia_path).collect();
        }
        let items = group_items(tree.root(), &mut cx);
        let mut unsupported = cx.unsupported;
        unsupported.sort_unstable();
        unsupported.dedup();
        Ok(Svg {
            size: Size::new(tree.size().width(), tree.size().height()),
            isolated: blends(&items),
            items,
            unsupported,
        })
    }

    /// The picture's own size, in its own units — its `width` and `height`, or its
    /// `viewBox` when it gives none.
    pub fn size(&self) -> Size {
        self.size
    }

    /// The SVG features this picture uses that are not drawn yet, by name (`"filter"` — a
    /// filter that needs a bitmap over text or a bitmap, its group then drawn unfiltered —,
    /// `"pattern"` — a
    /// pattern whose tiles over one shape are too many to draw, the shape then left out —,
    /// `"image"` — a broken bitmap, or a GIF or WebP one in a build without its decoder —, and
    /// `"text on a path"` — a `<textPath>` whose path cannot be found, its words then left
    /// out, as a browser does): empty when the whole picture is drawn.
    pub fn unsupported(&self) -> &[&'static str] {
        &self.unsupported
    }

    /// How many shapes the picture draws — fills and strokes counted apart.
    pub fn shape_count(&self) -> usize {
        fn count(items: &[Item]) -> usize {
            items
                .iter()
                .map(|item| match item {
                    Item::Shape { .. } => 1,
                    Item::Group { items, .. } => count(items),
                    Item::Image { .. } => 0,
                })
                .sum()
        }
        count(&self.items)
    }

    /// **Paints the picture into `bounds`**, fitted by `fit` and placed by `alignment`
    /// as an image is, at `opacity`. With `tint`, every shape takes that colour, keeping
    /// its own transparency — a single-colour icon recoloured to the theme; a bitmap in
    /// the picture keeps its own colours.
    pub fn paint(
        &self,
        scene: &mut Scene,
        bounds: Rect,
        fit: BoxFit,
        alignment: AlignmentGeometry,
        tint: Option<Color>,
        opacity: f32,
    ) {
        if self.size.width <= 0.0 || self.size.height <= 0.0 || opacity <= 0.0 {
            return;
        }
        let (dst, uv) = fit.apply_aligned(self.size, bounds, alignment.resolve(TextDirection::Ltr));
        if dst.width <= 0.0 || dst.height <= 0.0 || uv.width <= 0.0 || uv.height <= 0.0 {
            return;
        }
        // The visible part of the picture (`uv`, a fraction of it) onto `dst`.
        let (w, h) = (self.size.width, self.size.height);
        let place = Affine::translation(-uv.x * w, -uv.y * h)
            .then(Affine::scale(
                dst.width / (uv.width * w),
                dst.height / (uv.height * h),
            ))
            .then(Affine::translation(dst.x, dst.y));
        // A cropped picture (`BoxFit::Cover`, `None`) must not spill out of its box.
        let outer = scene.current_clip();
        scene.set_clip(intersect(outer, dst));
        let start = scene.primitives().len();
        paint_items(scene, &self.items, place, tint);
        if opacity < 1.0 || self.isolated {
            wrap(scene, start, opacity, ClipShape::Rect, LayerFilter::NONE);
        }
        scene.set_clip(outer);
    }
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.width).min(b.x + b.width);
    let y1 = (a.y + a.height).min(b.y + b.height);
    Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

/// The primitives painted since `start`, moved into one layer.
///
/// A layer that blends with what is under it is kept even when it holds nothing: a mask
/// with nothing in it hides everything.
fn wrap(scene: &mut Scene, start: usize, opacity: f32, clip_shape: ClipShape, filter: LayerFilter) {
    let primitives = scene.split_off(start);
    if primitives.is_empty() && filter.blend.is_none() {
        return;
    }
    scene.push_primitive(Primitive::Layer {
        primitives,
        opacity,
        clip: scene.current_clip(),
        clip_shape,
        transform: None,
        filter,
        owner: scene.current_owner(),
    });
}

fn paint_items(scene: &mut Scene, items: &[Item], place: Affine, tint: Option<Color>) {
    for item in items {
        match item {
            Item::Shape {
                path,
                paint,
                opacity,
            } => {
                let path = mapped(path, place);
                match (paint, tint) {
                    (Paint::Solid(color), Some(tint)) => {
                        scene.fill_path(&path, tint.fade(color.a * opacity))
                    }
                    (Paint::Ramp(ramp), Some(tint)) => {
                        let alpha = ramp.stops.iter().map(|(_, c)| c.a).fold(0.0, f32::max);
                        scene.fill_path(&path, tint.fade(alpha * opacity))
                    }
                    (Paint::Solid(color), None) => scene.fill_path(&path, color.fade(*opacity)),
                    (Paint::Ramp(ramp), None) => {
                        let ramp = GradientRamp {
                            transform: ramp.transform.then(place),
                            ..ramp.clone()
                        };
                        scene.fill_path_ramp(&path, ramp, *opacity)
                    }
                }
            }
            Item::Group {
                opacity,
                clip,
                effect,
                items,
            } => {
                let start = scene.primitives().len();
                let tint = if effect.untinted { None } else { tint };
                // A hard-edged cut is the scene's clip rectangle while the group paints.
                let outer = scene.current_clip();
                if let Some(cut) = effect.cut {
                    scene.set_clip(intersect(outer, place.apply_rect(cut)));
                }
                paint_items(scene, items, place, tint);
                let clip_shape = match clip {
                    Some(clip) => ClipShape::Path(mapped(clip, place)),
                    None => ClipShape::Rect,
                };
                // `place` only moves and scales: a filter's reach scales with it, per axis.
                let (sx, sy) = axis_scales(place);
                let filter = LayerFilter {
                    image: effect.image.map(|filter| filter.scaled_xy(sx, sy)),
                    color: effect.color,
                    blend: effect.blend,
                    ..LayerFilter::NONE
                };
                wrap(scene, start, *opacity, clip_shape, filter);
                scene.set_clip(outer);
            }
            Item::Image { image, transform } => {
                scene.draw_image_mapped(image, transform.then(place), Color::WHITE)
            }
        }
    }
}

/// `path` with every point taken through `map` — an affine map of a Bézier's control
/// points is the same Bézier mapped.
fn mapped(path: &Path, map: Affine) -> Path {
    let mut out = Path::new().with_fill_rule(path.fill_rule());
    for verb in path.verbs() {
        out = match *verb {
            frus_core::PathVerb::MoveTo(p) => out.move_to(map.apply(p)),
            frus_core::PathVerb::LineTo(p) => out.line_to(map.apply(p)),
            frus_core::PathVerb::QuadTo { ctrl, to } => out.quad_to(map.apply(ctrl), map.apply(to)),
            frus_core::PathVerb::CubicTo { c1, c2, to } => {
                out.cubic_to(map.apply(c1), map.apply(c2), map.apply(to))
            }
            frus_core::PathVerb::Close => out.close(),
        };
    }
    out
}

/// A frus path as a tiny-skia one, for the stroker; `None` when it has no segment.
fn skia_path(path: &Path) -> Option<tiny_skia_path::Path> {
    let mut builder = tiny_skia_path::PathBuilder::new();
    for verb in path.verbs() {
        match *verb {
            frus_core::PathVerb::MoveTo(p) => builder.move_to(p.x, p.y),
            frus_core::PathVerb::LineTo(p) => builder.line_to(p.x, p.y),
            frus_core::PathVerb::QuadTo { ctrl, to } => builder.quad_to(ctrl.x, ctrl.y, to.x, to.y),
            frus_core::PathVerb::CubicTo { c1, c2, to } => {
                builder.cubic_to(c1.x, c1.y, c2.x, c2.y, to.x, to.y)
            }
            frus_core::PathVerb::Close => builder.close(),
        }
    }
    builder.finish()
}

/// usvg's transform as frus's: `x' = sx·x + kx·y + tx`, `y' = ky·x + sy·y + ty`.
fn affine(t: usvg::Transform) -> Affine {
    Affine {
        m: [t.sx, t.ky, t.kx, t.sy, t.tx, t.ty],
    }
}

/// A tiny-skia path in the picture's coordinates, through `to_root`.
fn converted(data: &tiny_skia_path::Path, to_root: Affine, rule: FillRule) -> Path {
    let p = |p: tiny_skia_path::Point| to_root.apply(Point::new(p.x, p.y));
    let mut out = Path::new().with_fill_rule(rule);
    for segment in data.segments() {
        out = match segment {
            tiny_skia_path::PathSegment::MoveTo(a) => out.move_to(p(a)),
            tiny_skia_path::PathSegment::LineTo(a) => out.line_to(p(a)),
            tiny_skia_path::PathSegment::QuadTo(c, a) => out.quad_to(p(c), p(a)),
            tiny_skia_path::PathSegment::CubicTo(c1, c2, a) => out.cubic_to(p(c1), p(c2), p(a)),
            tiny_skia_path::PathSegment::Close => out.close(),
        };
    }
    out
}

fn color(c: usvg::Color, alpha: f32) -> Color {
    Color::rgba8(
        c.red,
        c.green,
        c.blue,
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// A paint in the picture's coordinates, for a shape whose own space goes to the
/// picture's through `to_root`. `None` for what is not drawn.
fn paint(paint: &usvg::Paint, opacity: f32, to_root: Affine, cx: &mut Cx) -> Option<(Paint, f32)> {
    let ramp = |base: &usvg::BaseGradient, shape: RampShape| {
        let tile = match base.spread_method() {
            usvg::SpreadMethod::Pad => TileMode::Clamp,
            usvg::SpreadMethod::Reflect => TileMode::Mirror,
            usvg::SpreadMethod::Repeat => TileMode::Repeated,
        };
        let stops = base
            .stops()
            .iter()
            .map(|s| (s.offset().get(), color(s.color(), s.opacity().get())))
            .collect();
        Paint::Ramp(GradientRamp {
            shape,
            stops,
            tile,
            transform: affine(base.transform()).then(to_root),
        })
    };
    match paint {
        usvg::Paint::Color(c) => Some((Paint::Solid(color(*c, 1.0)), opacity)),
        usvg::Paint::LinearGradient(g) => Some((
            ramp(
                g,
                RampShape::Linear {
                    from: Point::new(g.x1(), g.y1()),
                    to: Point::new(g.x2(), g.y2()),
                },
            ),
            opacity,
        )),
        usvg::Paint::RadialGradient(g) => Some((
            ramp(
                g,
                RampShape::Radial {
                    center: Point::new(g.cx(), g.cy()),
                    radius: g.r().get(),
                    focal: Point::new(g.fx(), g.fy()),
                    focal_radius: g.fr().get(),
                },
            ),
            opacity,
        )),
        usvg::Paint::Pattern(_) => {
            cx.push("pattern");
            None
        }
    }
}

fn group_items(group: &usvg::Group, cx: &mut Cx) -> Vec<Item> {
    let mut items = Vec::new();
    for node in group.children() {
        match node {
            usvg::Node::Group(child) => {
                // `mix-blend-mode`: the group's layer meets what is under it by that mode.
                let blend = effect::blend_mode(child.blend_mode());
                let to_root = affine(child.abs_transform());
                let mut inner = group_items(child, cx);
                // In the reference renderer's order: the filters, then the clip and the
                // mask, then the opacity.
                if !child.filters().is_empty() {
                    match effect::filtered(child.filters(), inner.clone(), to_root) {
                        Some(output) => inner = output,
                        // A primitive no layer draws: the whole group as a bitmap, its
                        // opacity, clip and mask in it; only its blend is left to do.
                        None => match bitmap(node, cx.picture) {
                            Some(image) => {
                                match blend {
                                    Some(_) => items.push(Item::layer(
                                        Effect {
                                            blend,
                                            ..Effect::default()
                                        },
                                        None,
                                        vec![image],
                                    )),
                                    None => items.push(image),
                                }
                                continue;
                            }
                            // Drawn unfiltered, and said so.
                            None => cx.push("filter"),
                        },
                    }
                }
                let opacity = child.opacity().get();
                let clip = child
                    .clip_path()
                    .map(|clip| clip_outline(clip, to_root, cx));
                let mut masked = false;
                if let Some(mask) = child.mask() {
                    if !effect::mask_layers(mask, to_root, &mut inner, cx) {
                        // A mask with nothing in it hides the whole group.
                        continue;
                    }
                    masked = true;
                }
                if opacity >= 1.0 && clip.is_none() && !masked && blend.is_none() {
                    items.extend(inner);
                } else {
                    items.push(Item::Group {
                        opacity,
                        clip,
                        effect: Effect {
                            blend,
                            ..Effect::default()
                        },
                        items: inner,
                    });
                }
            }
            usvg::Node::Path(path) => path_items(path, &mut items, cx),
            usvg::Node::Image(image) => image_items(image, &mut items, cx),
            usvg::Node::Text(_) => cx.push("text"),
        }
    }
    items
}

/// A filtered group as a bitmap (`raster.rs`).
#[cfg(feature = "bitmap-filters")]
fn bitmap(node: &usvg::Node, picture: (f32, f32)) -> Option<Item> {
    raster::group(node, picture)
}

/// Without the `bitmap-filters` feature, no filtered group is drawn as a bitmap.
#[cfg(not(feature = "bitmap-filters"))]
fn bitmap(_: &usvg::Node, _: (f32, f32)) -> Option<Item> {
    None
}

/// An embedded picture: a bitmap decoded now, once, or an SVG drawn as vectors.
fn image_items(image: &usvg::Image, items: &mut Vec<Item>, cx: &mut Cx) {
    if !image.is_visible() {
        return;
    }
    // The picture fills `(0, 0)` to its size, in the space `abs_transform` takes to ours.
    let to_root = affine(image.abs_transform());
    let bytes = match image.kind() {
        // A GIF or a WebP decodes when the build carries its decoder (the `gif` and `webp`
        // features); otherwise `decode` refuses it and the picture is named unsupported.
        usvg::ImageKind::PNG(bytes)
        | usvg::ImageKind::JPEG(bytes)
        | usvg::ImageKind::GIF(bytes)
        | usvg::ImageKind::WEBP(bytes) => bytes,
        usvg::ImageKind::SVG(tree) => {
            let inner: Vec<Item> = group_items(tree.root(), cx)
                .into_iter()
                .map(|item| item.mapped(to_root))
                .collect();
            // A picture blends with nothing outside it.
            if blends(&inner) {
                items.push(Item::layer(Effect::default(), None, inner));
            } else {
                items.extend(inner);
            }
            return;
        }
    };
    let Ok(data) = frus_image::decode(bytes) else {
        cx.push("image");
        return;
    };
    let (pixels, size) = (data.size(), image.size());
    if pixels.width == 0.0 || pixels.height == 0.0 {
        return;
    }
    items.push(Item::Image {
        transform: Affine::scale(size.width() / pixels.width, size.height() / pixels.height)
            .then(to_root),
        image: data.into_handle(),
    });
}

/// A path's fill and stroke, in its paint order.
fn path_items(path: &usvg::Path, items: &mut Vec<Item>, cx: &mut Cx) {
    if !path.is_visible() {
        return;
    }
    let to_root = affine(path.abs_transform());
    // A text placeholder draws its glyphs, with the paint the parser resolved for it.
    let glyphs = cx.text_of(path);
    let data = match &glyphs {
        Some(Some(glyphs)) => glyphs,
        Some(None) => return,
        None => path.data(),
    };
    let glyphs = glyphs.is_some();
    // A line, horizontal or vertical, has no inside to fill: only its stroke draws.
    let bounds = data.bounds();
    let has_area = bounds.width() > 0.0 && bounds.height() > 0.0;
    let fill = path.fill().filter(|_| has_area).and_then(|fill| {
        let rule = match fill.rule() {
            // Glyphs are drawn non-zero, whatever `fill-rule` says: their contours wind
            // as their font made them.
            _ if glyphs => FillRule::NonZero,
            usvg::FillRule::NonZero => FillRule::NonZero,
            usvg::FillRule::EvenOdd => FillRule::EvenOdd,
        };
        let outline = converted(data, to_root, rule);
        if let usvg::Paint::Pattern(pattern) = fill.paint() {
            return pattern_fill(pattern, fill.opacity().get(), outline, data, to_root, cx);
        }
        let (paint, opacity) = paint(fill.paint(), fill.opacity().get(), to_root, cx)?;
        Some(Item::Shape {
            path: outline,
            paint,
            opacity,
        })
    });
    let stroke = path.stroke().and_then(|stroke| {
        let outline = stroke_outline(data, stroke)?;
        // An outline crosses itself where the line turns; non-zero fills it whole.
        let shape = converted(&outline, to_root, FillRule::NonZero);
        if let usvg::Paint::Pattern(pattern) = stroke.paint() {
            return pattern_fill(
                pattern,
                stroke.opacity().get(),
                shape,
                &outline,
                to_root,
                cx,
            );
        }
        let (paint, opacity) = paint(stroke.paint(), stroke.opacity().get(), to_root, cx)?;
        Some(Item::Shape {
            path: shape,
            paint,
            opacity,
        })
    });
    let (first, second) = match path.paint_order() {
        usvg::PaintOrder::FillAndStroke => (fill, stroke),
        usvg::PaintOrder::StrokeAndFill => (stroke, fill),
    };
    items.extend(first);
    items.extend(second);
}

/// The most copies of a pattern's tile one shape draws, and the most shapes all its copies
/// hold together: past either, the pattern is not drawn and is named `"pattern"`. A tile far
/// smaller than its shape is a texture, better drawn as a bitmap.
const PATTERN_TILES: usize = 4096;
const PATTERN_SHAPES: usize = 20_000;

/// A shape filled with a pattern: the pattern's tile, drawn again at every place it repeats
/// over the shape, the whole clipped to the shape's `outline` (in the picture's coordinates).
/// `data` is the shape in its own coordinates, which `to_root` takes to the picture's.
///
/// As the reference renderer does: the tile's content is in the tile's own coordinates, its
/// top left at the origin; the tile is placed at the pattern's `x` and `y` through
/// `patternTransform`, in the shape's coordinates, and repeats every `width` and `height`
/// along the tile's axes. What a tile draws past its own rectangle is cut off.
fn pattern_fill(
    pattern: &usvg::Pattern,
    opacity: f32,
    outline: Path,
    data: &tiny_skia_path::Path,
    to_root: Affine,
    cx: &mut Cx,
) -> Option<Item> {
    let tile = pattern_content(pattern, cx);
    if tile.is_empty() {
        return None;
    }
    let rect = pattern.rect();
    let (w, h) = (rect.width(), rect.height());
    let tile_to_shape = Affine::translation(rect.x(), rect.y()).then(affine(pattern.transform()));
    // The shape's extent in the tile's coordinates: the tiles that meet it.
    let to_tile = tile_to_shape.inverse();
    let b = data.bounds();
    let corners = [
        (b.left(), b.top()),
        (b.right(), b.top()),
        (b.left(), b.bottom()),
        (b.right(), b.bottom()),
    ]
    .map(|(x, y)| to_tile.apply(Point::new(x, y)));
    let fold = |f: fn(f32, f32) -> f32, axis: fn(&Point) -> f32, start: f32| {
        corners.iter().map(axis).fold(start, f)
    };
    let (x0, x1) = (
        fold(f32::min, |p| p.x, f32::MAX),
        fold(f32::max, |p| p.x, f32::MIN),
    );
    let (y0, y1) = (
        fold(f32::min, |p| p.y, f32::MAX),
        fold(f32::max, |p| p.y, f32::MIN),
    );
    let (i0, i1) = ((x0 / w).floor() as i64, (x1 / w).ceil() as i64);
    let (j0, j1) = ((y0 / h).floor() as i64, (y1 / h).ceil() as i64);
    let tiles = (i1 - i0).max(0) as usize * (j1 - j0).max(0) as usize;
    if tiles == 0 {
        return None;
    }
    let shapes = count_shapes(&tile).max(1);
    if tiles > PATTERN_TILES || tiles.saturating_mul(shapes) > PATTERN_SHAPES {
        cx.push("pattern");
        return None;
    }
    // A tile whose content stays inside its rectangle needs no cut of its own: its copies
    // go straight into the shape's layer, one layer for the lot.
    let reach = pattern.root().layer_bounding_box();
    const SLACK: f32 = 1e-3;
    let inside = reach.x() >= -SLACK
        && reach.y() >= -SLACK
        && reach.right() <= w + SLACK
        && reach.bottom() <= h + SLACK;
    let cell_rect = Rect::new(0.0, 0.0, w, h);
    let mut items = Vec::new();
    for j in j0..j1 {
        for i in i0..i1 {
            let cell = Affine::translation(i as f32 * w, j as f32 * h)
                .then(tile_to_shape)
                .then(to_root);
            let copies = tile.iter().cloned().map(|item| item.mapped(cell));
            if inside {
                items.extend(copies);
            } else if axis_aligned(cell) {
                let effect = Effect {
                    cut: Some(cell.apply_rect(cell_rect)),
                    ..Effect::default()
                };
                items.push(Item::layer(effect, None, copies.collect()));
            } else {
                // Turned, the copies' soft edges may show a seam where they meet.
                let outline = mapped(&rect_outline(cell_rect), cell);
                items.push(Item::layer(
                    Effect::default(),
                    Some(outline),
                    copies.collect(),
                ));
            }
        }
    }
    Some(Item::Group {
        opacity,
        clip: Some(outline),
        effect: Effect::default(),
        items,
    })
}

/// A pattern's tile content, in the tile's coordinates.
///
/// When the parser fits the content to the tile after the fact (a `viewBox`, or
/// `patternContentUnits="objectBoundingBox"` resolved against the shape), it wraps the content
/// in a group carrying that transform, but leaves the absolute transforms of what is inside as
/// they were, without it. Those are what this crate reads, so for such a wrapper the content is
/// converted from its own absolute transforms and then taken through the wrapper's.
fn pattern_content(pattern: &usvg::Pattern, cx: &mut Cx) -> Vec<Item> {
    let root = pattern.root();
    if let [usvg::Node::Group(wrapper)] = root.children() {
        if lacks_parent_transform(wrapper) {
            let fit = affine(wrapper.transform());
            return group_items(wrapper, cx)
                .into_iter()
                .map(|item| item.mapped(fit))
                .collect();
        }
    }
    group_items(root, cx)
}

/// Whether the children of `group` have absolute transforms that leave out the group's own:
/// the parser's wrapper around a pattern's content, fitted after its children were read.
fn lacks_parent_transform(group: &usvg::Group) -> bool {
    let Some(child) = group.children().first() else {
        return false;
    };
    let own = match child {
        usvg::Node::Group(g) => affine(g.transform()),
        _ => Affine::IDENTITY,
    };
    let expected = own.then(affine(group.abs_transform()));
    let actual = affine(child.abs_transform());
    expected
        .m
        .iter()
        .zip(actual.m.iter())
        .any(|(a, b)| (a - b).abs() > 1e-4)
}

/// Whether a group in `items` meets what is under it by a blend mode, beyond the
/// Porter-Duff ones masks and composites use inside layers of their own.
fn blends(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Group { effect, items, .. } => {
            matches!(
                effect.blend,
                Some(mode) if !matches!(
                    mode,
                    BlendMode::SrcOver
                        | BlendMode::SrcIn
                        | BlendMode::SrcOut
                        | BlendMode::DstIn
                        | BlendMode::DstOut
                )
            ) || blends(items)
        }
        _ => false,
    })
}

fn count_shapes(items: &[Item]) -> usize {
    items
        .iter()
        .map(|item| match item {
            Item::Shape { .. } | Item::Image { .. } => 1,
            Item::Group { items, .. } => count_shapes(items),
        })
        .sum()
}

/// How finely a stroke's curves are followed, as if drawn this many times larger than
/// the picture's units: an icon in a 24-unit box is shown at a hundred pixels and more.
const STROKE_RESOLUTION: f32 = 8.0;

/// A stroke as the outline it covers: dashed first if it is, then widened with its caps,
/// joins and miter limit.
fn stroke_outline(
    data: &tiny_skia_path::Path,
    stroke: &usvg::Stroke,
) -> Option<tiny_skia_path::Path> {
    let mut style = stroke.to_tiny_skia();
    let dashed;
    let source = match style.dash.take() {
        Some(dash) => {
            dashed = data.dash(&dash, STROKE_RESOLUTION)?;
            &dashed
        }
        None => data,
    };
    source.stroke(&style, STROKE_RESOLUTION)
}

/// A clip path as one outline in the picture's coordinates, `to_root` being the clipped
/// group's transform.
///
/// The outline is the union of the clip's shapes, filled non-zero. A shape with its own
/// `clip-rule="evenodd"` loses its holes, and a clip path that is itself clipped is drawn
/// unclipped: both rare, both noted.
fn clip_outline(clip: &usvg::ClipPath, to_root: Affine, cx: &mut Cx) -> Path {
    if clip.clip_path().is_some() {
        cx.push("nested clip path");
    }
    let to_root = affine(clip.transform()).then(to_root);
    let mut outline = Path::new().with_fill_rule(FillRule::NonZero);
    collect_clip(clip.root(), to_root, &mut outline, cx);
    outline
}

/// The shapes under `group`, a clip path's root or a group in it, appended to `outline`;
/// `to_root` takes the clip path's own space to the picture's.
///
/// The parser gives each shape in a clip path, as everywhere, an `abs_transform` that
/// already holds every group transform between it and the clip path's root (whose own is
/// the identity). So that transform alone places a shape in the clip's space: the groups
/// are walked, never applied again.
fn collect_clip(group: &usvg::Group, to_root: Affine, outline: &mut Path, cx: &mut Cx) {
    for node in group.children() {
        match node {
            usvg::Node::Path(path) if path.is_visible() => {
                let to_root = affine(path.abs_transform()).then(to_root);
                // Text in a clip path clips to its glyphs.
                let glyphs = cx.text_of(path);
                let data = match &glyphs {
                    Some(Some(glyphs)) => glyphs,
                    Some(None) => continue,
                    None => path.data(),
                };
                let shape = converted(data, to_root, FillRule::NonZero);
                *outline = std::mem::take(outline).append(shape);
            }
            usvg::Node::Group(child) => collect_clip(child, to_root, outline, cx),
            usvg::Node::Text(_) => cx.push("text"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> Svg {
        Svg::parse(source.as_bytes()).expect("parses")
    }

    fn painted(svg: &Svg, bounds: Rect, fit: BoxFit) -> Vec<Primitive> {
        let mut scene = Scene::new();
        scene.set_clip(Rect::new(-1000.0, -1000.0, 4000.0, 4000.0));
        svg.paint(
            &mut scene,
            bounds,
            fit,
            AlignmentGeometry::Physical(frus_core::Alignment::CENTER),
            None,
            1.0,
        );
        scene.primitives().to_vec()
    }

    fn first_point(p: &Primitive) -> Point {
        match p {
            Primitive::Path { path, .. } => match path.verbs()[0] {
                frus_core::PathVerb::MoveTo(p) => p,
                ref v => panic!("{v:?}"),
            },
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn a_rect_is_one_filled_path_at_the_size_shown() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <rect x="2" y="3" width="4" height="5" fill="#ff0000"/></svg>"##,
        );
        assert_eq!(svg.shape_count(), 1);
        let drawn = painted(&svg, Rect::new(100.0, 0.0, 100.0, 100.0), BoxFit::Contain);
        assert_eq!(drawn.len(), 1);
        // (2, 3) in a 10-unit picture shown 100 wide at x = 100.
        let p = first_point(&drawn[0]);
        assert!(
            (p.x - 120.0).abs() < 1e-3 && (p.y - 30.0).abs() < 1e-3,
            "{p:?}"
        );
        match &drawn[0] {
            Primitive::Path { fill, path, .. } => {
                assert_eq!(*fill, Some(Color::rgba8(255, 0, 0, 255)));
                assert_eq!(path.fill_rule(), FillRule::NonZero, "SVG's default");
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn transforms_reach_the_points() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <g transform="translate(5 0) scale(2)"><rect x="1" y="1" width="1" height="1"/></g></svg>"##,
        );
        let p = first_point(&painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill)[0]);
        assert!(
            (p.x - 7.0).abs() < 1e-3 && (p.y - 2.0).abs() < 1e-3,
            "{p:?}"
        );
    }

    #[test]
    fn a_stroke_becomes_a_non_zero_outline_around_its_line() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20">
            <line x1="2" y1="10" x2="18" y2="10" stroke="#00ff00" stroke-width="4"
                  stroke-linecap="round"/></svg>"##,
        );
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 20.0, 20.0), BoxFit::Fill);
        assert_eq!(drawn.len(), 1, "a line has no fill, only its stroke");
        let Primitive::Path { path, fill, .. } = &drawn[0] else {
            unreachable!()
        };
        assert_eq!(path.fill_rule(), FillRule::NonZero);
        assert_eq!(*fill, Some(Color::rgba8(0, 255, 0, 255)));
        // The round caps reach 2 past each end, the width 2 either side.
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for v in path.verbs() {
            if let frus_core::PathVerb::LineTo(p)
            | frus_core::PathVerb::MoveTo(p)
            | frus_core::PathVerb::QuadTo { to: p, .. }
            | frus_core::PathVerb::CubicTo { to: p, .. } = v
            {
                x0 = x0.min(p.x);
                x1 = x1.max(p.x);
                y0 = y0.min(p.y);
                y1 = y1.max(p.y);
            }
        }
        assert!(
            x0 < 1.0 && x1 > 19.0 && y0 < 9.0 && y1 > 11.0,
            "{x0} {x1} {y0} {y1}"
        );
    }

    #[test]
    fn a_dashed_stroke_is_several_pieces() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20">
            <line x1="0" y1="10" x2="20" y2="10" stroke="#000" stroke-width="2"
                  stroke-dasharray="4 4"/></svg>"##,
        );
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 20.0, 20.0), BoxFit::Fill);
        let Primitive::Path { path, .. } = &drawn[0] else {
            unreachable!()
        };
        let pieces = path
            .verbs()
            .iter()
            .filter(|v| matches!(v, frus_core::PathVerb::MoveTo(_)))
            .count();
        assert!(pieces >= 3, "dashes: {pieces}");
    }

    #[test]
    fn a_gradient_follows_the_picture_onto_the_screen() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><linearGradient id="g" x1="0" y1="0" x2="10" y2="0" gradientUnits="userSpaceOnUse">
              <stop offset="0" stop-color="#000"/><stop offset="0.5" stop-color="#f00"/>
              <stop offset="1" stop-color="#fff"/></linearGradient></defs>
            <rect width="10" height="10" fill="url(#g)"/></svg>"##,
        );
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 100.0, 100.0), BoxFit::Fill);
        let Primitive::Path {
            gradient: Some(frus_core::PathGradient::Ramp(ramp)),
            ..
        } = &drawn[0]
        else {
            panic!("a ramp: {:?}", drawn[0])
        };
        assert_eq!(ramp.stops.len(), 3);
        // A quarter of the way across the box is a quarter of the way through.
        let t = ramp.t_at(Point::new(25.0, 50.0)).unwrap();
        assert!((t - 0.25).abs() < 1e-3, "{t}");
    }

    #[test]
    fn an_object_bounding_box_gradient_spans_its_shape() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <defs><radialGradient id="g"><stop offset="0" stop-color="#fff"/>
              <stop offset="1" stop-color="#00f"/></radialGradient></defs>
            <rect x="20" y="40" width="60" height="20" fill="url(#g)"/></svg>"##,
        );
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 100.0, 100.0), BoxFit::Fill);
        let Primitive::Path {
            gradient: Some(frus_core::PathGradient::Ramp(ramp)),
            ..
        } = &drawn[0]
        else {
            panic!()
        };
        // The centre of the box is the start; its right and bottom edges, the end.
        assert!(ramp.t_at(Point::new(50.0, 50.0)).unwrap() < 1e-3);
        assert!((ramp.t_at(Point::new(80.0, 50.0)).unwrap() - 1.0).abs() < 1e-3);
        assert!((ramp.t_at(Point::new(50.0, 60.0)).unwrap() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn group_opacity_and_clip_paths_become_layers() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><clipPath id="c"><circle cx="5" cy="5" r="4"/></clipPath></defs>
            <g opacity="0.5"><rect width="5" height="5"/><rect x="3" y="3" width="5" height="5"/></g>
            <g clip-path="url(#c)"><rect width="10" height="10" fill="#f00"/></g></svg>"##,
        );
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        assert_eq!(drawn.len(), 2);
        assert!(
            matches!(&drawn[0], Primitive::Layer { opacity, primitives, .. }
            if (*opacity - 0.5).abs() < 1e-6 && primitives.len() == 2)
        );
        assert!(matches!(
            &drawn[1],
            Primitive::Layer {
                clip_shape: ClipShape::Path(_),
                ..
            }
        ));
    }

    #[test]
    fn a_clip_shapes_transform_is_applied_once() {
        // The parser wraps the transformed rect in a group whose transform is also in the
        // rect's own absolute one (milestone 740).
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20">
            <defs><clipPath id="c" transform="translate(1 0)">
              <rect width="2" height="2" transform="translate(5 2)"/></clipPath></defs>
            <g transform="translate(0 3)">
              <rect width="20" height="20" fill="#f00" clip-path="url(#c)"/></g></svg>"##,
        );
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 20.0, 20.0), BoxFit::Fill);
        let Primitive::Layer {
            clip_shape: ClipShape::Path(clip),
            ..
        } = &drawn[0]
        else {
            panic!("{drawn:?}")
        };
        let frus_core::PathVerb::MoveTo(p) = clip.verbs()[0] else {
            panic!("{clip:?}")
        };
        // The shape's, the clip's and the clipped element's transforms, each once.
        assert!(
            (p.x - 6.0).abs() < 1e-3 && (p.y - 5.0).abs() < 1e-3,
            "{p:?}"
        );
    }

    #[test]
    fn a_tint_recolours_every_shape_and_keeps_its_transparency() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <rect width="5" height="5" fill="#f00" fill-opacity="0.5"/></svg>"##,
        );
        let mut scene = Scene::new();
        let tint = Color::rgb(0.0, 0.0, 1.0);
        svg.paint(
            &mut scene,
            Rect::new(0.0, 0.0, 10.0, 10.0),
            BoxFit::Fill,
            AlignmentGeometry::Physical(frus_core::Alignment::CENTER),
            Some(tint),
            1.0,
        );
        let Primitive::Path {
            fill: Some(fill), ..
        } = &scene.primitives()[0]
        else {
            panic!()
        };
        assert_eq!((fill.r, fill.g, fill.b), (0.0, 0.0, 1.0));
        assert!((fill.a - 0.5).abs() < 0.01);
    }

    #[cfg(feature = "bitmap-filters")]
    #[test]
    fn what_is_not_drawn_is_named() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><filter id="f"><feTurbulence baseFrequency="0.1"/></filter>
              <pattern id="p" width="0.05" height="0.05" patternUnits="userSpaceOnUse">
                <rect width="0.02" height="0.02"/></pattern></defs>
            <rect width="5" height="5" filter="url(#f)"/>
            <rect x="5" width="5" height="5" fill="url(#p)"/></svg>"##,
        );
        assert_eq!(svg.unsupported(), &["pattern"]);
        // The turbulence is drawn as a bitmap (milestone 939); the pattern, ten thousand
        // tiles for one square, is not drawn.
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        assert_eq!(drawn.len(), 1);
        assert!(matches!(&drawn[0], Primitive::Image { .. }), "{drawn:?}");
    }

    #[cfg(feature = "bitmap-filters")]
    /// The filtered group as a bitmap, or a panic naming what was drawn instead.
    fn bitmap(svg: &Svg) -> (Rect, u32, u32) {
        let drawn = painted(svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        match drawn.as_slice() {
            [Primitive::Image { image, rect, .. }] => (*rect, image.width(), image.height()),
            _ => panic!("one bitmap: {drawn:?}"),
        }
    }

    #[cfg(feature = "bitmap-filters")]
    /// **A filter with a primitive no layer draws is drawn as a bitmap** (milestone 939),
    /// by the reference renderer: the group's pixels, filter region and all, where they stand
    /// in the picture, at the picture's fineness.
    #[test]
    fn a_filter_no_layer_draws_is_drawn_as_a_bitmap() {
        let filter = |inner: &str| {
            parse(&format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
                <defs><filter id="f" x="0" y="0" width="1" height="1">{inner}</filter></defs>
                <g transform="translate(2 3)">
                  <rect width="4" height="5" fill="#1e88e5" filter="url(#f)"/></g></svg>"##
            ))
        };
        for inner in [
            r#"<feTurbulence baseFrequency="0.5" numOctaves="2"/>"#,
            r#"<feConvolveMatrix order="3" kernelMatrix="0 -1 0 -1 5 -1 0 -1 0"/>"#,
            r#"<feDiffuseLighting><feDistantLight azimuth="45" elevation="45"/></feDiffuseLighting>"#,
            r#"<feTurbulence result="t" baseFrequency="0.3"/><feDisplacementMap in="SourceGraphic" in2="t" scale="1"/>"#,
            r#"<feFlood flood-color="red" result="r"/><feComposite in="SourceGraphic" in2="r" operator="arithmetic" k2="0.5" k3="0.5"/>"#,
            // A blend in linear light, which frus's layers would mix in sRGB.
            r#"<feFlood flood-color="red" result="r"/><feBlend in="SourceGraphic" in2="r" mode="multiply"/>"#,
        ] {
            let svg = filter(inner);
            assert!(
                svg.unsupported().is_empty(),
                "{inner}: {:?}",
                svg.unsupported()
            );
            let (dst, width, height) = bitmap(&svg);
            // The filter region is the rectangle, moved by the group around it.
            assert!(
                (dst.x - 2.0).abs() < 1e-3 && (dst.y - 3.0).abs() < 1e-3,
                "{dst:?}"
            );
            assert!(dst.width >= 4.0 && dst.width < 4.1, "{dst:?}");
            assert!(dst.height >= 5.0 && dst.height < 5.1, "{dst:?}");
            // A ten-unit picture is drawn at 51.2 pixels a unit.
            assert_eq!((width, height), (205, 256), "{inner}");
        }
    }

    #[cfg(feature = "bitmap-filters")]
    /// The bitmap is the reference renderer's pixels, made straight: a flood at half alpha
    /// keeps its colour, not the colour halved.
    #[test]
    fn a_bitmap_filter_keeps_straight_colours() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><filter id="f" x="0" y="0" width="1" height="1">
              <feFlood flood-color="#ff8000" flood-opacity="0.5" result="f"/>
              <feComposite in="f" in2="f" operator="arithmetic" k2="1"/></filter></defs>
            <rect width="10" height="10" filter="url(#f)"/></svg>"##,
        );
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        let Primitive::Image { image, .. } = &drawn[0] else {
            panic!("{drawn:?}")
        };
        let middle =
            (image.height() as usize / 2 * image.width() as usize + image.width() as usize / 2) * 4;
        let p = &image.rgba()[middle..middle + 4];
        assert!(
            p[0] >= 254 && (127..=129).contains(&p[1]) && p[2] == 0,
            "{p:?}"
        );
        assert!((127..=128).contains(&p[3]), "{p:?}");
    }

    /// Without the `bitmap-filters` feature, a filter no layer draws is left off and named.
    #[cfg(not(feature = "bitmap-filters"))]
    #[test]
    fn without_bitmaps_a_pixel_filter_is_named() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><filter id="f"><feTurbulence baseFrequency="0.1"/></filter></defs>
            <rect width="5" height="5" filter="url(#f)"/></svg>"##,
        );
        assert_eq!(svg.unsupported(), &["filter"]);
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        assert!(matches!(&drawn[..], [Primitive::Path { .. }]), "{drawn:?}");
    }

    /// Text is laid out by frus, which the reference renderer cannot see: a filter on it that
    /// no layer draws is left off and named.
    #[test]
    fn a_bitmap_filter_over_text_is_named() {
        let svg = text_svg(
            r##"<filter id="f"><feTurbulence baseFrequency="0.1"/></filter>
            <text x="10" y="80" font-size="40" filter="url(#f)">H</text>"##,
        );
        assert_eq!(svg.unsupported(), &["filter"]);
    }

    /// **A pattern repeats its tile over the shape** (milestone 930): one copy per place the
    /// tile meets the shape, each at its period, all in one layer cut to the shape.
    #[test]
    fn a_pattern_repeats_its_tile_over_the_shape() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><pattern id="p" width="2" height="2" patternUnits="userSpaceOnUse">
                <rect width="1" height="1" fill="#e53935"/></pattern></defs>
            <rect x="1" y="1" width="4" height="3" fill="url(#p)"/></svg>"##,
        );
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        // Columns 0 to 2 and rows 0 to 1 meet the rectangle from (1, 1) to (5, 4).
        assert_eq!(svg.shape_count(), 6);
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        assert_eq!(drawn.len(), 1, "one layer: {drawn:?}");
        let (_, clip, tiles) = layer(&drawn[0]);
        assert!(matches!(clip, ClipShape::Path(_)), "cut to the shape");
        let mut origins: Vec<(i32, i32)> = tiles
            .iter()
            .map(|p| match p {
                Primitive::Path { path, .. } => {
                    let first = match path.verbs()[0] {
                        frus_core::PathVerb::MoveTo(p) => p,
                        _ => panic!(),
                    };
                    (first.x.round() as i32, first.y.round() as i32)
                }
                p => panic!("a tile's square: {p:?}"),
            })
            .collect();
        origins.sort_unstable();
        assert_eq!(
            origins,
            [(0, 0), (0, 2), (2, 0), (2, 2), (4, 0), (4, 2)],
            "every 2 units, from the tile that holds the shape's corner"
        );
    }

    /// **The parser's late fit of a pattern's content** (`patternContentUnits` in the shape's
    /// box) leaves the absolute transforms inside without it; the content is taken through it
    /// all the same, so a square half the tile fills half the tile.
    #[test]
    fn content_in_the_shapes_box_is_fitted_to_it() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><pattern id="p" width="1" height="1" patternContentUnits="objectBoundingBox">
                <rect width="0.5" height="0.5" fill="#e53935"/></pattern></defs>
            <rect x="2" y="2" width="6" height="4" fill="url(#p)"/></svg>"##,
        );
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        let (_, _, tiles) = layer(&drawn[0]);
        let Primitive::Path { path, .. } = &tiles[0] else {
            panic!("{tiles:?}")
        };
        let points: Vec<Point> = path
            .verbs()
            .iter()
            .filter_map(|v| match *v {
                frus_core::PathVerb::MoveTo(p) | frus_core::PathVerb::LineTo(p) => Some(p),
                _ => None,
            })
            .collect();
        let (x0, x1) = points
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
        let (y0, y1) = points
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
        assert!(
            (x0 - 2.0).abs() < 1e-3 && (x1 - 5.0).abs() < 1e-3,
            "half the box's width: {x0}..{x1}"
        );
        assert!(
            (y0 - 2.0).abs() < 1e-3 && (y1 - 4.0).abs() < 1e-3,
            "half its height: {y0}..{y1}"
        );
    }

    /// **A group's blend mode** (milestone 932) is its layer's, and a picture with one is
    /// painted in a layer of its own, so it blends with nothing outside it.
    #[test]
    fn a_blended_group_is_a_layer_in_an_isolated_picture() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <rect width="10" height="10" fill="#1e88e5"/>
            <g style="mix-blend-mode:multiply"><rect width="5" height="5" fill="#e53935"/></g>
            </svg>"##,
        );
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        assert_eq!(drawn.len(), 1, "one layer around the picture: {drawn:?}");
        let (outer, _, inside) = layer(&drawn[0]);
        assert_eq!(outer.blend, None);
        assert_eq!(inside.len(), 2);
        let (group, _, _) = layer(&inside[1]);
        assert_eq!(group.blend, Some(BlendMode::Multiply));
        // Without one, nothing is added around the picture.
        let plain = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <rect width="10" height="10" fill="#1e88e5"/></svg>"##,
        );
        let drawn = painted(&plain, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        assert!(matches!(drawn[0], Primitive::Path { .. }), "{drawn:?}");
    }

    #[cfg(feature = "bitmap-filters")]
    /// **A blend or a transfer that would be drawn in the wrong space, or that is no straight
    /// line, is no layer**: frus's layers meet in sRGB, so a multiply asked of linear light,
    /// and a transfer by a power, are drawn as bitmaps.
    #[test]
    fn blends_in_linear_light_and_curved_transfers_are_bitmaps() {
        let filter = |inner: &str| {
            parse(&format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
                <defs><filter id="f">{inner}</filter></defs>
                <rect width="5" height="5" fill="#1e88e5" filter="url(#f)"/></svg>"##
            ))
        };
        let linear_multiply = filter(
            r#"<feFlood flood-color="red" result="r"/><feBlend in="SourceGraphic" in2="r" mode="multiply"/>"#,
        );
        assert!(linear_multiply.unsupported().is_empty());
        bitmap(&linear_multiply);
        let gamma = filter(
            r#"<feComponentTransfer><feFuncR type="gamma" exponent="2"/></feComponentTransfer>"#,
        );
        assert!(gamma.unsupported().is_empty());
        bitmap(&gamma);
        // An alpha scaled in linear light is the same in sRGB: a layer.
        let fade = filter(
            r#"<feComponentTransfer><feFuncA type="linear" slope="0.5"/></feComponentTransfer>"#,
        );
        assert!(fade.unsupported().is_empty(), "{:?}", fade.unsupported());
        let drawn = painted(&fade, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        assert!(matches!(drawn[0], Primitive::Layer { .. }), "{drawn:?}");
    }

    /// The layer's filter, or a panic naming what was found.
    fn layer(p: &Primitive) -> (&LayerFilter, &ClipShape, &[Primitive]) {
        match p {
            Primitive::Layer {
                filter,
                clip_shape,
                primitives,
                ..
            } => (filter, clip_shape, primitives),
            p => panic!("a layer: {p:?}"),
        }
    }

    #[test]
    fn an_alpha_mask_is_a_layer_meeting_the_group_with_dst_in() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><mask id="m" mask-type="alpha" maskUnits="userSpaceOnUse" x="0" y="0" width="10" height="5">
              <rect width="10" height="10" fill="#000" fill-opacity="0.5"/></mask></defs>
            <rect width="10" height="10" fill="#f00" mask="url(#m)"/></svg>"##,
        );
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 100.0, 100.0), BoxFit::Fill);
        assert_eq!(drawn.len(), 1, "one isolated group: {drawn:?}");
        let (group, _, inside) = layer(&drawn[0]);
        assert!(group.is_none());
        // The red square, then the mask over it.
        assert_eq!(inside.len(), 2, "{inside:?}");
        assert!(matches!(&inside[0], Primitive::Path { fill: Some(c), .. } if c.r == 1.0));
        let (mask, shape, coverage) = layer(&inside[1]);
        assert_eq!(mask.blend, Some(BlendMode::DstIn));
        assert_eq!(mask.color, None);
        // Unclipped itself — what it does not cover, it hides —, its content clipped to
        // the mask's region.
        assert!(matches!(shape, ClipShape::Rect));
        assert_eq!(coverage.len(), 1);
        let (_, region, content) = layer(&coverage[0]);
        assert!(matches!(region, ClipShape::Path(_)));
        assert!(matches!(&content[0], Primitive::Path { fill: Some(c), .. }
            if (c.a - 0.5).abs() < 0.01));
    }

    #[test]
    fn a_luminance_mask_keeps_the_content_by_its_luminance() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><mask id="m"><rect width="10" height="10" fill="#fff"/></mask></defs>
            <g mask="url(#m)"><rect width="10" height="10" fill="#00f"/></g></svg>"##,
        );
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        let (_, _, inside) = layer(&drawn[0]);
        let (mask, _, coverage) = layer(&inside[1]);
        assert_eq!(mask.blend, Some(BlendMode::DstIn));
        // The coverage, then its luminance kept of it.
        assert_eq!(coverage.len(), 2);
        let (luminance, _, _) = layer(&coverage[1]);
        assert_eq!(luminance.blend, Some(BlendMode::DstIn));
        let Some(ColorFilter::Matrix(m)) = luminance.color else {
            panic!("{luminance:?}")
        };
        // Alpha from the colour alone: white keeps everything, black nothing.
        assert!((m[15] + m[16] + m[17] - 1.0).abs() < 1e-4 && m[18] == 0.0);
    }

    #[test]
    fn an_empty_mask_hides_its_group_and_a_tint_spares_the_mask() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><mask id="empty"/><mask id="m"><rect width="10" height="10" fill="#fff"/></mask></defs>
            <rect width="10" height="10" fill="#f00" mask="url(#empty)"/>
            <rect width="10" height="10" fill="#f00" mask="url(#m)"/></svg>"##,
        );
        let mut scene = Scene::new();
        scene.set_clip(Rect::new(0.0, 0.0, 10.0, 10.0));
        svg.paint(
            &mut scene,
            Rect::new(0.0, 0.0, 10.0, 10.0),
            BoxFit::Fill,
            AlignmentGeometry::Physical(frus_core::Alignment::CENTER),
            Some(Color::rgb(0.0, 1.0, 0.0)),
            1.0,
        );
        // Only the second square.
        assert_eq!(scene.primitives().len(), 1);
        let (_, _, inside) = layer(&scene.primitives()[0]);
        assert!(matches!(&inside[0], Primitive::Path { fill: Some(c), .. } if c.g == 1.0));
        // The mask's white stays white: a tint recolouring it would change what it keeps.
        let (_, _, coverage) = layer(&inside[1]);
        let (_, _, content) = layer(&coverage[0]);
        assert!(matches!(&content[0], Primitive::Path { fill: Some(c), .. }
            if c.r == 1.0 && c.g == 1.0 && c.b == 1.0));
    }

    /// **A morphology is a dilated or an eroded layer** (milestone 939), its radii following
    /// the group and the screen.
    #[test]
    fn a_morphology_is_a_dilated_or_eroded_layer() {
        let filter = |inner: &str| {
            parse(&format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
                <defs><filter id="f" x="0" y="0" width="1" height="1">{inner}</filter></defs>
                <g transform="scale(2 1)"><rect width="4" height="5" filter="url(#f)"/></g></svg>"##
            ))
        };
        let dilate = filter(r#"<feMorphology operator="dilate" radius="0.5 1"/>"#);
        assert!(
            dilate.unsupported().is_empty(),
            "{:?}",
            dilate.unsupported()
        );
        let drawn = painted(&dilate, Rect::new(0.0, 0.0, 100.0, 100.0), BoxFit::Fill);
        let (_, _, inside) = layer(&drawn[0]);
        let (grown, _, content) = layer(&inside[0]);
        // 0.5 × 2 (the group) × 10 (the screen) across, 1 × 10 down.
        assert_eq!(
            grown.image,
            Some(ImageFilter::Dilate {
                radius_x: 10.0,
                radius_y: 10.0
            })
        );
        assert!(matches!(&content[0], Primitive::Path { .. }));
        let erode = filter(r#"<feMorphology operator="erode" radius="1"/>"#);
        let drawn = painted(&erode, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        let (_, _, inside) = layer(&drawn[0]);
        let (shrunk, _, _) = layer(&inside[0]);
        assert!(matches!(shrunk.image, Some(ImageFilter::Erode { .. })));
        // A radius of zero is not one: the parser reads the default, 1, as the reference
        // renderer does.
        let zero = filter(r#"<feMorphology operator="erode" radius="0"/>"#);
        let drawn = painted(&zero, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        let (_, _, inside) = layer(&drawn[0]);
        let (shrunk, _, _) = layer(&inside[0]);
        assert_eq!(
            shrunk.image,
            Some(ImageFilter::Erode {
                radius_x: 2.0,
                radius_y: 1.0
            })
        );
    }

    #[test]
    fn a_gaussian_blur_is_a_blurred_layer_clipped_to_the_filter_region() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><filter id="f"><feGaussianBlur stdDeviation="0.5 1"/></filter></defs>
            <g transform="scale(2 1)"><rect x="1" y="2" width="2" height="5" filter="url(#f)"/></g></svg>"##,
        );
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        // The picture shown ten times its size.
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 100.0, 100.0), BoxFit::Fill);
        let (region, shape, inside) = layer(&drawn[0]);
        assert!(region.is_none());
        let ClipShape::Path(region) = shape else {
            panic!("{shape:?}")
        };
        // The default region: the box grown by a tenth on each side — x 0.8..3.2 in the
        // group, 16..64 on the screen; y 1.5..7.5, 15..75.
        let first = match region.verbs()[0] {
            frus_core::PathVerb::MoveTo(p) => p,
            ref v => panic!("{v:?}"),
        };
        assert!(
            (first.x - 16.0).abs() < 1e-3 && (first.y - 15.0).abs() < 1e-3,
            "{first:?}"
        );
        let (blur, _, content) = layer(&inside[0]);
        // 0.5 × 2 (the group) × 10 (the screen) across, 1 × 10 down.
        assert_eq!(
            blur.image,
            Some(ImageFilter::Blur {
                sigma_x: 10.0,
                sigma_y: 10.0
            })
        );
        assert!(matches!(&content[0], Primitive::Path { .. }));
    }

    #[test]
    fn a_drop_shadow_is_the_silhouette_coloured_blurred_and_moved_under_the_source() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><filter id="f"><feDropShadow dx="1" dy="2" stdDeviation="0.5"
              flood-color="#00f" flood-opacity="0.5"/></filter></defs>
            <rect x="2" y="2" width="4" height="4" fill="#f00" filter="url(#f)"/></svg>"##,
        );
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        let (_, _, inside) = layer(&drawn[0]);
        assert_eq!(inside.len(), 2, "{inside:?}");
        let (shadow, _, moved) = layer(&inside[0]);
        assert_eq!(shadow.image, Some(ImageFilter::blur(0.5)));
        let Some(ColorFilter::Mode(c, BlendMode::SrcIn)) = shadow.color else {
            panic!("{shadow:?}")
        };
        assert!(c.b == 1.0 && (c.a - 0.5).abs() < 0.01);
        let p = first_point(&moved[0]);
        assert!(
            (p.x - 3.0).abs() < 1e-3 && (p.y - 4.0).abs() < 1e-3,
            "{p:?}"
        );
        // The source over it, where it was.
        let p = first_point(&inside[1]);
        assert!(
            (p.x - 2.0).abs() < 1e-3 && (p.y - 2.0).abs() < 1e-3,
            "{p:?}"
        );
    }

    #[test]
    fn a_graph_of_offset_flood_composite_and_merge_is_drawn() {
        // A design tool's drop shadow, spelled out.
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><filter id="f" x="0" y="0" width="10" height="10" filterUnits="userSpaceOnUse">
              <feFlood flood-opacity="0" result="BackgroundImageFix"/>
              <feColorMatrix in="SourceAlpha" type="matrix"
                values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0" result="hardAlpha"/>
              <feOffset dy="1"/>
              <feGaussianBlur stdDeviation="0.5"/>
              <feComposite in2="hardAlpha" operator="out"/>
              <feColorMatrix type="matrix" values="0 0 0 0 0.2 0 0 0 0 0.2 0 0 0 0 0.2 0 0 0 0.25 0"/>
              <feBlend mode="normal" in2="BackgroundImageFix" result="shadow"/>
              <feMerge><feMergeNode in="shadow"/><feMergeNode in="SourceGraphic"/></feMerge>
            </filter></defs>
            <rect x="2" y="2" width="4" height="4" fill="#f00" filter="url(#f)"/></svg>"##,
        );
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        let (_, _, inside) = layer(&drawn[0]);
        // The transparent flood, the tinted shadow, the source.
        assert_eq!(inside.len(), 3, "{inside:?}");
        let (tint, _, composite) = layer(&inside[1]);
        let Some(ColorFilter::Matrix(m)) = tint.color else {
            panic!("{tint:?}")
        };
        // The constant 0.2, given in linear light, re-encoded as sRGB.
        assert!((m[4] - 0.4845).abs() < 1e-3, "{}", m[4]);
        let (_, _, composite) = layer(&composite[0]);
        let (out, _, _) = layer(&composite[1]);
        assert_eq!(out.blend, Some(BlendMode::SrcOut));
    }

    #[cfg(feature = "bitmap-filters")]
    #[test]
    fn a_colour_matrix_mixing_channels_in_linear_light_is_a_bitmap() {
        let mixing = |space: &str| {
            parse(&format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
                <defs><filter id="f" color-interpolation-filters="{space}">
                  <feColorMatrix type="saturate" values="0"/></filter></defs>
                <rect width="5" height="5" fill="#f00" filter="url(#f)"/></svg>"##
            ))
        };
        let linear = mixing("linearRGB");
        assert!(linear.unsupported().is_empty());
        bitmap(&linear);
        let svg = mixing("sRGB");
        assert!(svg.unsupported().is_empty());
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill);
        let (_, _, inside) = layer(&drawn[0]);
        let (grey, _, _) = layer(&inside[0]);
        assert!(matches!(grey.color, Some(ColorFilter::Matrix(_))));
    }

    #[cfg(feature = "bitmap-filters")]
    #[test]
    fn a_blur_unlike_along_its_axes_on_a_turned_group_is_a_bitmap() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><filter id="f"><feGaussianBlur stdDeviation="1 0"/></filter></defs>
            <rect width="5" height="5" transform="rotate(30)" filter="url(#f)"/></svg>"##,
        );
        assert!(svg.unsupported().is_empty());
        bitmap(&svg);
    }

    #[test]
    fn a_cropped_picture_stays_in_its_box() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10">
            <rect width="20" height="10"/></svg>"##,
        );
        let mut scene = Scene::new();
        scene.set_clip(Rect::new(0.0, 0.0, 500.0, 500.0));
        svg.paint(
            &mut scene,
            Rect::new(0.0, 0.0, 50.0, 50.0),
            BoxFit::Cover,
            AlignmentGeometry::Physical(frus_core::Alignment::CENTER),
            None,
            1.0,
        );
        let Primitive::Path { clip, .. } = &scene.primitives()[0] else {
            panic!()
        };
        assert_eq!(*clip, Rect::new(0.0, 0.0, 50.0, 50.0));
        assert_eq!(
            scene.current_clip(),
            Rect::new(0.0, 0.0, 500.0, 500.0),
            "restored"
        );
    }

    /// A 2×1 PNG: a red pixel, then a blue one.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAADklEQVR4nGP4z8AAQv8BD/kD/YURmXYAAAAASUVORK5CYII=";

    #[test]
    fn an_embedded_png_is_decoded_once_and_drawn_where_the_picture_puts_it() {
        let svg = parse(&format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <image x="2" y="3" width="4" height="2" href="data:image/png;base64,{PNG}"/></svg>"##
        ));
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 100.0, 100.0), BoxFit::Fill);
        let Primitive::Image {
            image, rect, tint, ..
        } = &drawn[0]
        else {
            panic!("{drawn:?}")
        };
        assert_eq!((image.width(), image.height()), (2, 1));
        assert_eq!(&image.rgba()[..4], &[255, 0, 0, 255]);
        let near = |a: Rect, b: Rect| {
            (a.x - b.x).abs() < 1e-3
                && (a.y - b.y).abs() < 1e-3
                && (a.width - b.width).abs() < 1e-3
                && (a.height - b.height).abs() < 1e-3
        };
        assert!(near(*rect, Rect::new(20.0, 30.0, 40.0, 20.0)), "{rect:?}");
        assert_eq!(*tint, Color::WHITE);
        // Painted again, the same pixels: decoded once, when parsed.
        let again = painted(&svg, Rect::new(0.0, 0.0, 50.0, 50.0), BoxFit::Fill);
        let Primitive::Image { image: second, .. } = &again[0] else {
            panic!()
        };
        assert_eq!(second.id(), image.id());
    }

    #[test]
    fn a_turned_bitmap_is_turned_by_its_layer() {
        let svg = parse(&format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <image width="4" height="2" transform="rotate(30 5 5)"
                   href="data:image/png;base64,{PNG}"/></svg>"##
        ));
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 100.0, 100.0), BoxFit::Fill);
        let Primitive::Layer {
            transform: Some(_),
            primitives,
            ..
        } = &drawn[0]
        else {
            panic!("{drawn:?}")
        };
        assert!(matches!(&primitives[0], Primitive::Image { rect, .. }
            if (rect.width - 40.0).abs() < 1e-3 && (rect.height - 20.0).abs() < 1e-3));
    }

    #[test]
    fn an_embedded_svg_is_drawn_as_vectors_in_its_place() {
        let svg = parse(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10">
            <image x="10" width="10" height="10"
                   href="data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIxMCIgaGVpZ2h0PSIxMCIgdmlld0JveD0iMCAwIDEwIDEwIj48cmVjdCB4PSIwIiB5PSIwIiB3aWR0aD0iNSIgaGVpZ2h0PSIxMCIgZmlsbD0iI2YwMCIvPjwvc3ZnPg=="/></svg>"##,
        );
        assert_eq!(svg.shape_count(), 1);
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 200.0, 100.0), BoxFit::Fill);
        let p = first_point(&drawn[0]);
        assert!((p.x - 100.0).abs() < 1e-3 && p.y.abs() < 1e-3, "{p:?}");
    }

    #[test]
    fn a_picture_does_not_open_the_files_it_names() {
        let file = std::env::temp_dir().join("frus-svg-embedded.png");
        std::fs::write(&file, base64_decode(PNG)).unwrap();
        let svg = parse(&format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <image width="4" height="2" href="{}"/></svg>"##,
            file.display()
        ));
        let _ = std::fs::remove_file(&file);
        assert!(painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill).is_empty());
    }

    #[test]
    fn a_gif_is_drawn_with_its_decoder_and_named_without() {
        const GIF: &str = "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
        let svg = parse(&format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <image width="4" height="4" href="data:image/gif;base64,{GIF}"/></svg>"##
        ));
        // Whether this build reads GIF is frus-image's `gif` feature, which a workspace
        // build with every feature turns on: both answers are checked.
        let drawn = !painted(&svg, Rect::new(0.0, 0.0, 10.0, 10.0), BoxFit::Fill).is_empty();
        if frus_image::decode(&base64_decode(GIF)).is_ok() {
            assert!(svg.unsupported().is_empty());
            assert!(drawn);
        } else {
            assert_eq!(svg.unsupported(), &["image"]);
            assert!(!drawn);
        }
    }

    /// Standard base64, for writing the test PNG out as a file.
    fn base64_decode(text: &str) -> Vec<u8> {
        let value = |c: u8| match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            _ => 63,
        };
        let digits: Vec<u8> = text.bytes().filter(|&c| c != b'=').map(value).collect();
        let mut out = Vec::new();
        for chunk in digits.chunks(4) {
            let mut n = 0u32;
            for (i, d) in chunk.iter().enumerate() {
                n |= u32::from(*d) << (18 - 6 * i);
            }
            out.extend(&n.to_be_bytes()[1..chunk.len()]);
        }
        out
    }

    // --- Text ---

    /// Every shape the picture draws, in its own coordinates, flattened out of its layers,
    /// with its paint.
    fn shapes(items: &[Item]) -> Vec<(Path, Paint)> {
        let mut out = Vec::new();
        for item in items {
            match item {
                Item::Shape { path, paint, .. } => out.push((path.clone(), paint.clone())),
                Item::Group { items, .. } => out.extend(shapes(items)),
                Item::Image { .. } => {}
            }
        }
        out
    }

    /// `(left, top, right, bottom)` of a path's points.
    fn extent(path: &Path) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for verb in path.verbs() {
            let points = match *verb {
                frus_core::PathVerb::MoveTo(p) | frus_core::PathVerb::LineTo(p) => vec![p],
                frus_core::PathVerb::QuadTo { ctrl, to } => vec![ctrl, to],
                frus_core::PathVerb::CubicTo { c1, c2, to } => vec![c1, c2, to],
                frus_core::PathVerb::Close => vec![],
            };
            for p in points {
                b = (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y));
            }
        }
        b
    }

    fn text_svg(body: &str) -> Svg {
        parse(&format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200">{body}</svg>"#
        ))
    }

    /// **A `<text>` is drawn as its glyphs**, standing on the baseline `y` gives it from the
    /// `x` it gives, in its fill — shaped by frus's text stack, not left out.
    #[test]
    fn text_is_drawn_as_glyphs_on_its_baseline_in_its_fill() {
        let svg = text_svg(r##"<text x="10" y="80" font-size="40" fill="#ff0000">H</text>"##);
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let drawn = shapes(&svg.items);
        assert_eq!(drawn.len(), 1, "one shape: the glyphs");
        let (path, paint) = &drawn[0];
        assert_eq!(*paint, Paint::Solid(Color::rgba8(255, 0, 0, 255)));
        assert_eq!(path.fill_rule(), FillRule::NonZero);
        let (x0, y0, x1, y1) = extent(path);
        assert!((y1 - 80.0).abs() < 0.5, "on the baseline: {y1}");
        assert!((45.0..60.0).contains(&y0), "a cap height above it: {y0}");
        assert!((10.0..16.0).contains(&x0) && x1 < 45.0, "{x0}..{x1}");
        // And on the screen, through the picture's box.
        let drawn = painted(&svg, Rect::new(0.0, 0.0, 800.0, 400.0), BoxFit::Fill);
        assert_eq!(drawn.len(), 1);
        assert!(first_point(&drawn[0]).y > 80.0, "scaled twice");
    }

    /// **`text-anchor` moves each chunk by its own advance**: the middle of `middle` text and
    /// the end of `end` text are at their `x`.
    #[test]
    fn text_anchor_centres_or_ends_the_text_at_x() {
        let at = |anchor: &str| {
            let svg = text_svg(&format!(
                r#"<text x="200" y="100" font-size="30" text-anchor="{anchor}">Hello</text>"#
            ));
            extent(&shapes(&svg.items)[0].0)
        };
        let (s0, _, s1, _) = at("start");
        let (m0, _, m1, _) = at("middle");
        let (e0, _, e1, _) = at("end");
        let width = s1 - s0;
        assert!((200.0..205.0).contains(&s0), "{s0}");
        assert!(((m0 + m1) / 2.0 - 200.0).abs() < 3.0, "centred: {m0}..{m1}");
        assert!(e1 <= 200.0 && e1 > 195.0, "ends at x: {e1}");
        assert!(((m1 - m0) - width).abs() < 0.01 && ((e1 - e0) - width).abs() < 0.01);
    }

    /// **A `<tspan>` keeps its own paint, size and offsets**: `dx` and `dy` move it from where
    /// the text before it ended, an absolute `x` starts it afresh.
    #[test]
    fn a_tspan_has_its_own_paint_size_and_offsets() {
        let svg = text_svg(
            r##"<text x="10" y="100" font-size="20" fill="#000000">A<tspan dx="30" dy="-10" fill="#0000ff" font-size="40">B</tspan><tspan x="300" fill="#00ff00">C</tspan></text>"##,
        );
        let drawn = shapes(&svg.items);
        assert_eq!(drawn.len(), 3);
        let a = extent(&drawn[0].0);
        let b = extent(&drawn[1].0);
        let c = extent(&drawn[2].0);
        assert_eq!(drawn[1].1, Paint::Solid(Color::rgba8(0, 0, 255, 255)));
        assert_eq!(drawn[2].1, Paint::Solid(Color::rgba8(0, 255, 0, 255)));
        assert!(
            b.0 > a.2 + 25.0,
            "dx moved B: A ends {}, B starts {}",
            a.2,
            b.0
        );
        assert!((b.3 - 90.0).abs() < 0.5, "dy raised B's baseline: {}", b.3);
        assert!(b.3 - b.1 > (a.3 - a.1) * 1.7, "B is twice the size");
        assert!((300.0..305.0).contains(&c.0), "C starts at its x: {}", c.0);
        assert!(
            (c.3 - 90.0).abs() < 0.5,
            "and keeps the line B moved to: {}",
            c.3
        );
    }

    /// **A list of positions places each character**, and white space is collapsed as SVG
    /// says unless `xml:space` keeps it.
    #[test]
    fn position_lists_and_white_space() {
        let svg = text_svg(r#"<text x="10 100 200" y="50">abc</text>"#);
        let (x0, _, x1, _) = extent(&shapes(&svg.items)[0].0);
        assert!(x0 < 15.0 && (200.0..220.0).contains(&x1), "{x0}..{x1}");
        let advance = |body: &str| {
            let svg = text_svg(body);
            let (x0, _, x1, _) = extent(&shapes(&svg.items)[0].0);
            x1 - x0
        };
        let tight = advance(r#"<text x="0" y="50">a b</text>"#);
        let loose = advance("<text x=\"0\" y=\"50\">\n   a  \n   b   </text>");
        assert!((tight - loose).abs() < 0.01, "{tight} vs {loose}");
        let kept = advance(r#"<text x="0" y="50" xml:space="preserve">a     b</text>"#);
        assert!(kept > tight + 10.0, "{kept} vs {tight}");
    }

    /// **The font comes from attributes, `style` and style sheets**: bold is wider, a class
    /// sets the size, and an inherited `font-family` reaches a nested text.
    #[test]
    fn the_font_comes_from_attributes_styles_and_sheets() {
        let width = |body: &str| {
            let svg = text_svg(body);
            let (x0, y0, x1, y1) = extent(&shapes(&svg.items)[0].0);
            (x1 - x0, y1 - y0)
        };
        let regular = width(r#"<text y="50" font-size="30">Wide</text>"#);
        let bold = width(r#"<text y="50" style="font-size:30px; font-weight:bold">Wide</text>"#);
        assert!(bold.0 > regular.0 * 1.05, "{bold:?} vs {regular:?}");
        let sheet = width(
            r#"<style>.big { font-size: 60px }</style><text y="100" class="big">Wide</text>"#,
        );
        assert!(
            (sheet.0 / regular.0 - 2.0).abs() < 0.02,
            "{sheet:?} vs {regular:?}"
        );
        let mono = width(
            r#"<g font-family="'Nothing Here', monospace"><text y="50" font-size="30">iiii</text></g>"#,
        );
        let proportional = width(r#"<text y="50" font-size="30">iiii</text>"#);
        assert!(
            mono.0 > proportional.0 * 1.3,
            "{mono:?} vs {proportional:?}"
        );
    }

    /// **Text is a shape like any other**: its group's transform moves it, a gradient in
    /// `objectBoundingBox` units spans the whole text, it clips, and it keeps its place
    /// among the other shapes.
    #[test]
    fn text_is_transformed_painted_clipped_and_ordered_like_a_shape() {
        let svg = text_svg(
            r##"<defs><linearGradient id="g"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient>
              <clipPath id="c"><text x="0" y="40" font-size="40">Clip</text></clipPath></defs>
            <rect width="10" height="10" fill="#000"/>
            <g transform="translate(100 0) scale(2)"><text x="0" y="50" font-size="20" fill="url(#g)">Wide</text></g>
            <rect width="10" height="10" fill="#fff"/>
            <rect width="400" height="200" fill="#888" clip-path="url(#c)"/>"##,
        );
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let drawn = shapes(&svg.items);
        assert_eq!(drawn.len(), 4, "rect, text, rect, clipped rect");
        let (x0, _, x1, y1) = extent(&drawn[1].0);
        assert!(
            x0 >= 100.0 && (y1 - 100.0).abs() < 1.5,
            "moved and scaled: {x0} {y1}"
        );
        let Paint::Ramp(ramp) = &drawn[1].1 else {
            panic!("{:?}", drawn[1].1)
        };
        // The gradient runs from the text's left to its right.
        let RampShape::Linear { from, to } = ramp.shape else {
            panic!()
        };
        let (from, to) = (ramp.transform.apply(from), ramp.transform.apply(to));
        assert!(
            (from.x - x0).abs() < 2.0 && (to.x - x1).abs() < 2.0,
            "{from:?} {to:?} over {x0}..{x1}"
        );
        // The clip is the glyphs, not a placeholder box.
        let clip = svg
            .items
            .iter()
            .find_map(|item| match item {
                Item::Group {
                    clip: Some(clip), ..
                } => Some(clip.clone()),
                _ => None,
            })
            .expect("a clipped layer");
        let (cx0, cy0, cx1, cy1) = extent(&clip);
        assert!(
            cx0 >= 0.0 && cx1 < 120.0 && cy0 > 5.0 && (cy1 - 40.0).abs() < 12.0,
            "{cx0} {cy0} {cx1} {cy1}"
        );
        assert!(clip.verbs().len() > 20, "glyph outlines");
    }

    /// **A stroked text draws its glyphs' outlines widened**, and a text with neither fill
    /// nor stroke draws nothing.
    #[test]
    fn stroked_text_and_invisible_text() {
        let svg = text_svg(
            r##"<text x="10" y="80" font-size="40" fill="none" stroke="#00f" stroke-width="4">O</text>
            <text x="10" y="80" font-size="40" fill="none">O</text>"##,
        );
        let drawn = shapes(&svg.items);
        assert_eq!(drawn.len(), 1, "{drawn:?}");
        let filled = text_svg(r#"<text x="10" y="80" font-size="40">O</text>"#);
        let (f0, ..) = extent(&shapes(&filled.items)[0].0);
        let (s0, ..) = extent(&drawn[0].0);
        assert!(
            (f0 - s0 - 2.0).abs() < 0.5,
            "widened by half the width: {f0} {s0}"
        );
    }

    /// **A `<textPath>` whose path cannot be found is named, and draws nothing**, as in a
    /// browser; the text around it is still drawn.
    #[test]
    fn a_text_path_with_no_path_is_named() {
        let svg = text_svg(
            r##"<text x="10" y="80" font-size="30">A<textPath href="#nowhere">lost</textPath></text>"##,
        );
        assert_eq!(svg.unsupported(), &["text on a path"]);
        let drawn = shapes(&svg.items);
        assert_eq!(drawn.len(), 1, "only the A");
        let (x0, _, x1, _) = extent(&drawn[0].0);
        assert!(x1 - x0 < 25.0, "one letter wide: {x0}..{x1}");
    }

    /// **Text on a path follows it**: along a line going down, the glyphs stand on its right
    /// side, turned a quarter, from the path's start; `startOffset` moves them along it, and
    /// what runs past its end is not drawn.
    #[test]
    fn text_follows_its_path() {
        let on = |attrs: &str, words: &str| {
            let svg = text_svg(&format!(
                r##"<defs><path id="p" d="M100 20 V180"/></defs>
                <text font-size="30"><textPath href="#p" {attrs}>{words}</textPath></text>"##
            ));
            assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
            extent(&shapes(&svg.items)[0].0)
        };
        let (x0, y0, x1, y1) = on("", "HHH");
        assert!(
            (96.0..101.0).contains(&x0) && x1 < 130.0,
            "beside the line: {x0}..{x1}"
        );
        assert!((19.0..26.0).contains(&y0), "from its start: {y0}");
        assert!(y1 - y0 > 2.0 * (x1 - x0), "along it: {y0}..{y1}");
        let (_, moved, ..) = on(r#"startOffset="50%""#, "HHH");
        assert!((moved - 100.0).abs() < 6.0, "half way: {moved}");
        let (_, _, _, end) = on("", "HHHHHHHHHHHHHHHHHHHH");
        assert!(end <= 181.0, "nothing past the end: {end}");
    }

    /// **`rotate` turns each glyph about its own start**, and the last angle given turns
    /// every glyph after it.
    #[test]
    fn rotate_turns_each_glyph() {
        let glyphs = |rotate: &str| {
            let svg = text_svg(&format!(
                r#"<text x="100" y="100" font-size="40" rotate="{rotate}">II</text>"#
            ));
            assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
            extent(&shapes(&svg.items)[0].0)
        };
        let (x0, y0, x1, y1) = glyphs("0");
        assert!(y1 - y0 > x1 - x0, "standing: {x0}..{x1} {y0}..{y1}");
        let (x0, y0, x1, y1) = glyphs("90");
        assert!(x1 - x0 > y1 - y0, "both lying: {x0}..{x1} {y0}..{y1}");
        assert!(y0 > 98.0, "turned clockwise, below the baseline: {y0}");
        let (_, y0, _, y1) = glyphs("0 90");
        assert!(
            y0 < 80.0 && y1 > 105.0,
            "one standing, one lying: {y0}..{y1}"
        );
    }

    /// **`textLength` sets the text's length**: spread by spacing, or stretched with its
    /// glyphs, and what follows moves by the difference.
    #[test]
    fn text_length_spreads_or_stretches_the_text() {
        let laid = |attrs: &str| {
            let svg = text_svg(&format!(
                r#"<text x="10" y="100" font-size="20"><tspan textLength="300" {attrs}>abc</tspan>d</text>"#
            ));
            assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
            let drawn = shapes(&svg.items);
            (extent(&drawn[0].0), extent(&drawn[1].0))
        };
        let ((x0, _, x1, _), (d0, ..)) = laid("");
        assert!((290.0..311.0).contains(&(x1 - x0)), "spread: {x0}..{x1}");
        assert!((309.0..316.0).contains(&d0), "d after the 300: {d0}");
        let ((x0, y0, x1, y1), (d0, ..)) = laid(r#"lengthAdjust="spacingAndGlyphs""#);
        // The side bearings are stretched with the glyphs.
        assert!(
            x0 < 30.0 && (290.0..311.0).contains(&x1),
            "stretched: {x0}..{x1}"
        );
        assert!(y1 - y0 < 20.0, "only wider: {y0}..{y1}");
        assert!((309.0..316.0).contains(&d0), "{d0}");
    }

    /// **Decorations are drawn in the paint of the element that asks for them**: an
    /// underline beneath the text, below its baseline; a line through it above, at its
    /// middle; across the room between letters.
    #[test]
    fn decorations_are_drawn_in_the_decorating_paint() {
        let svg = text_svg(
            r##"<text x="10" y="100" font-size="40" fill="#ff0000" text-decoration="underline line-through">H<tspan fill="#0000ff">I</tspan></text>"##,
        );
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let drawn = shapes(&svg.items);
        assert_eq!(drawn.len(), 4, "underline, H, I, line through");
        let red = Paint::Solid(Color::rgba8(255, 0, 0, 255));
        let blue = Paint::Solid(Color::rgba8(0, 0, 255, 255));
        assert_eq!(drawn[0].1, red, "the text's underline");
        assert_eq!(drawn[2].1, blue);
        assert_eq!(drawn[3].1, red, "the text's line through");
        let (u0, uy0, u1, uy1) = extent(&drawn[0].0);
        let (_, _, i1, _) = extent(&drawn[2].0);
        // The font puts the stroke's middle below the baseline; its top may touch it.
        let middle = (uy0 + uy1) / 2.0;
        assert!(
            middle > 100.0 && uy1 < 110.0 && uy1 - uy0 < 5.0,
            "under: {uy0}..{uy1}"
        );
        assert!(
            u0 <= 11.0 && u1 >= i1 - 1.0,
            "under both letters: {u0}..{u1}"
        );
        let (_, sy0, _, sy1) = extent(&drawn[3].0);
        assert!(sy0 > 80.0 && sy1 < 97.0, "through the middle: {sy0}..{sy1}");
    }

    /// **Vertical text runs down from its position**, centred on its `x`, its letters on
    /// their side.
    #[test]
    fn vertical_text_runs_down_centred_on_x() {
        let svg = text_svg(r#"<text x="100" y="20" font-size="30" writing-mode="tb">HHHH</text>"#);
        assert!(svg.unsupported().is_empty(), "{:?}", svg.unsupported());
        let (x0, y0, x1, y1) = extent(&shapes(&svg.items)[0].0);
        assert!((19.0..25.0).contains(&y0), "from y: {y0}");
        assert!(y1 - y0 > 3.0 * (x1 - x0), "down: {x0}..{x1} {y0}..{y1}");
        assert!(
            ((x0 + x1) / 2.0 - 100.0).abs() < 6.0,
            "centred on x: {x0}..{x1}"
        );
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(Svg::parse(b"not svg").is_err());
    }
}

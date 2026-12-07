// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The text magnifier** (milestone 910): the loupe a touch screen shows above the finger
//! while a selection handle is dragged, so the text under the finger can be read.
//!
//! Two pieces, both pure: [`place_magnifier`] decides where the lens goes and which point it
//! shows, by the reference's rule, and [`paint_magnifier`] draws it over a finished frame —
//! the frame's own primitives again, enlarged about that point, under a rounded clip. The
//! shell calls both while a handle is held.

use frus_core::{
    Affine, BorderRadius, BoxShadow, ClipShape, Color, LayerFilter, LayerTransform, Point,
    Primitive, Rect, Scene, Size, TargetPlatform,
};

/// How a text magnifier looks: the lens's size, shape, enlargement, and what is drawn around
/// it. [`MagnifierStyle::material`] and [`MagnifierStyle::cupertino`] are the two platform
/// looks; every field can be changed, and [`TextSelectionTheme::magnifier`] puts the result in
/// a theme.
///
/// [`TextSelectionTheme::magnifier`]: crate::TextSelectionTheme::magnifier
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MagnifierStyle {
    /// The lens's size, in logical pixels.
    pub size: Size,
    /// Its corner radius.
    pub radius: f32,
    /// How much it enlarges: `1.25` shows the text a quarter larger.
    pub scale: f32,
    /// How far above the point it shows the lens's bottom edge sits.
    pub gap: f32,
    /// A tint over the enlarged picture, which tells it apart from the page around it.
    pub film: Color,
    /// The shadow under the lens.
    pub shadow: Option<BoxShadow>,
    /// A ring around the lens, as `(width, colour)`; `None` for none. Unset colour is the
    /// scheme's primary when the theme resolves it.
    pub border: Option<(f32, Option<Color>)>,
}

impl MagnifierStyle {
    /// The Android look: a pill 77 × 38, enlarging by a quarter, 22 above the text, with a
    /// faint grey film and a soft shadow.
    pub const fn material() -> Self {
        Self {
            size: Size::new(77.37, 37.9),
            radius: 40.0,
            scale: 1.25,
            gap: 22.0,
            film: Color::rgba8(158, 158, 158, 8),
            shadow: Some(BoxShadow::new(0.0, 2.0, 1.5, Color::rgba8(0, 0, 0, 25)).spread(0.75)),
            border: None,
        }
    }

    /// The iOS look: a rounded lens 80 × 47.5, 26 above the text, ringed in the primary
    /// colour, showing the text at its own size.
    pub const fn cupertino() -> Self {
        Self {
            size: Size::new(80.0, 47.5),
            radius: 24.0,
            scale: 1.0,
            gap: 26.0,
            film: Color::TRANSPARENT,
            shadow: Some(BoxShadow::new(0.0, 0.0, 11.0, Color::rgba8(0, 0, 0, 25)).spread(0.2)),
            border: Some((2.0, None)),
        }
    }

    /// The platform's own look: the iOS one on Apple platforms, the Android one elsewhere.
    pub fn for_platform(platform: TargetPlatform) -> Self {
        if platform.is_apple() {
            Self::cupertino()
        } else {
            Self::material()
        }
    }
}

/// Whether and how text magnifiers show: part of
/// [`TextSelectionTheme`](crate::TextSelectionTheme).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MagnifierTheme {
    /// Whether a magnifier shows while a handle is dragged. Unset, it shows on Android and
    /// iOS, as on those platforms, and nowhere else.
    pub enabled: Option<bool>,
    /// How it looks. Unset, [`MagnifierStyle::for_platform`].
    pub style: Option<MagnifierStyle>,
}

impl MagnifierTheme {
    /// Whether it shows on `platform`.
    pub fn enabled_on(&self, platform: TargetPlatform) -> bool {
        self.enabled.unwrap_or(matches!(
            platform,
            TargetPlatform::Android | TargetPlatform::Ios
        ))
    }

    /// The look on `platform`.
    pub fn style_on(&self, platform: TargetPlatform) -> MagnifierStyle {
        self.style
            .unwrap_or_else(|| MagnifierStyle::for_platform(platform))
    }
}

/// What a magnifier is placed from, all in logical surface pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MagnifierTarget {
    /// Where the finger is.
    pub gesture: Point,
    /// The middle of the line the dragged end of the selection is on: the lens shows the text
    /// at this height.
    pub line_center: Point,
    /// The text the selection is in — a field, or a selection area. The lens follows the
    /// finger across but not past it, and shows nothing outside it when it can help it.
    pub bounds: Rect,
    /// The surface; the lens stays on it.
    pub screen: Size,
}

/// Where the lens goes, and the point it shows enlarged at its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MagnifierPlacement {
    /// The lens, on the surface.
    pub lens: Rect,
    /// The point drawn at the lens's centre.
    pub focal: Point,
}

/// **Where a magnifier goes**, by the reference's rule: centred across on the finger but kept
/// within the text's bounds, its bottom `gap` above the line, moved down onto the surface
/// when the line is near its top. The point it shows is the line under the finger, kept far
/// enough inside the text that the lens does not show what is beside it.
pub fn place_magnifier(target: MagnifierTarget, style: &MagnifierStyle) -> MagnifierPlacement {
    let MagnifierStyle {
        size, gap, scale, ..
    } = *style;
    let bounds = target.bounds;
    let x = target
        .gesture
        .x
        .clamp(bounds.x, (bounds.x + bounds.width).max(bounds.x));
    let natural = Rect::new(
        x - size.width / 2.0,
        target.line_center.y - size.height - gap,
        size.width,
        size.height,
    );
    let lens = Rect::new(
        natural
            .x
            .clamp(0.0, (target.screen.width - size.width).max(0.0)),
        natural
            .y
            .clamp(0.0, (target.screen.height - size.height).max(0.0)),
        size.width,
        size.height,
    );
    // From either edge, how far in the point must stay for the lens to show only the text.
    let inset = size.width / 2.0 / scale.max(f32::EPSILON);
    let focal_x = if bounds.width < inset * 2.0 {
        bounds.x + bounds.width / 2.0
    } else {
        (lens.x + lens.width / 2.0).clamp(bounds.x + inset, bounds.x + bounds.width - inset)
    };
    MagnifierPlacement {
        lens,
        focal: Point::new(focal_x, target.line_center.y),
    }
}

/// **Draws a magnifier** over `scene`: what the scene already holds, enlarged by the style's
/// scale about `placement.focal` into `placement.lens`, on `background` (what shows where the
/// page painted nothing), with the style's shadow, film and ring. `primary` colours a ring
/// whose colour is unset.
pub fn paint_magnifier(
    scene: &mut Scene,
    placement: MagnifierPlacement,
    style: &MagnifierStyle,
    background: Color,
    primary: Color,
) {
    let MagnifierPlacement { lens, focal } = placement;
    let radius = BorderRadius::from(style.radius.min(lens.width / 2.0).min(lens.height / 2.0));
    let content: Vec<Primitive> = scene.primitives().to_vec();
    let clip = scene.current_clip();
    scene.set_clip(Rect::new(-1.0e6, -1.0e6, 2.0e6, 2.0e6));
    if let Some(shadow) = style.shadow {
        let (dx, dy) = shadow.offset;
        let reach = shadow.spread + shadow.blur;
        let rect = Rect::new(
            lens.x + dx - reach,
            lens.y + dy - reach,
            lens.width + 2.0 * reach,
            lens.height + 2.0 * reach,
        );
        scene.shadow(rect, shadow.color, radius, shadow.blur);
    }
    scene.draw_rect(lens, background, radius, 0.0, Color::TRANSPARENT);
    // The page's point `focal` lands on the lens's centre, everything around it `scale` times
    // as far from it.
    let center = Point::new(lens.x + lens.width / 2.0, lens.y + lens.height / 2.0);
    let affine = Affine::translation(-focal.x, -focal.y)
        .then(Affine::scale(style.scale, style.scale))
        .then(Affine::translation(center.x, center.y));
    scene.push_primitive(Primitive::Layer {
        primitives: content,
        opacity: 1.0,
        // On the surface, as a transformed layer's clip is.
        clip: lens,
        clip_shape: ClipShape::RRect(radius),
        transform: Some(LayerTransform::new(affine)),
        filter: LayerFilter::NONE,
        owner: 0,
    });
    if style.film.a > 0.0 {
        scene.draw_rect(lens, style.film, radius, 0.0, Color::TRANSPARENT);
    }
    if let Some((width, color)) = style.border {
        scene.draw_rect(
            lens,
            Color::TRANSPARENT,
            radius,
            width,
            color.unwrap_or(primary),
        );
    }
    scene.set_clip(clip);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(gesture: Point, line_y: f32) -> MagnifierTarget {
        MagnifierTarget {
            gesture,
            line_center: Point::new(gesture.x, line_y),
            bounds: Rect::new(20.0, 300.0, 300.0, 40.0),
            screen: Size::new(393.0, 852.0),
        }
    }

    #[test]
    fn the_lens_sits_above_the_line_centred_on_the_finger() {
        let style = MagnifierStyle::material();
        let placed = place_magnifier(target(Point::new(150.0, 330.0), 320.0), &style);
        assert!((placed.lens.x + placed.lens.width / 2.0 - 150.0).abs() < 1e-4);
        // Its bottom edge 22 above the line's middle.
        assert!((placed.lens.y + placed.lens.height - (320.0 - 22.0)).abs() < 1e-4);
        assert_eq!(placed.focal, Point::new(150.0, 320.0));
    }

    #[test]
    fn it_follows_the_finger_across_but_not_past_the_text() {
        let style = MagnifierStyle::material();
        let past = place_magnifier(target(Point::new(380.0, 330.0), 320.0), &style);
        // Centred on the text's right edge, not on the finger.
        assert!((past.lens.x + past.lens.width / 2.0 - 320.0).abs() < 1e-4);
        // And the point shown kept far enough in that the lens shows only text.
        let inset = style.size.width / 2.0 / style.scale;
        assert!((past.focal.x - (320.0 - inset)).abs() < 1e-4);
    }

    #[test]
    fn near_the_top_it_moves_down_onto_the_surface() {
        let style = MagnifierStyle::material();
        let placed = place_magnifier(target(Point::new(150.0, 20.0), 10.0), &style);
        assert_eq!(placed.lens.y, 0.0);
        // It still shows the line.
        assert_eq!(placed.focal.y, 10.0);
    }

    #[test]
    fn a_narrow_field_is_shown_from_its_middle() {
        let style = MagnifierStyle::material();
        let mut narrow = target(Point::new(40.0, 330.0), 320.0);
        narrow.bounds = Rect::new(20.0, 300.0, 40.0, 40.0);
        assert_eq!(place_magnifier(narrow, &style).focal.x, 40.0);
    }

    #[test]
    fn the_platform_picks_the_look_and_whether_it_shows() {
        let theme = MagnifierTheme::default();
        assert!(theme.enabled_on(TargetPlatform::Android));
        assert!(theme.enabled_on(TargetPlatform::Ios));
        assert!(!theme.enabled_on(TargetPlatform::Windows));
        assert_eq!(
            theme.style_on(TargetPlatform::Ios),
            MagnifierStyle::cupertino()
        );
        assert_eq!(
            theme.style_on(TargetPlatform::Android),
            MagnifierStyle::material()
        );
        let off = MagnifierTheme {
            enabled: Some(false),
            ..Default::default()
        };
        assert!(!off.enabled_on(TargetPlatform::Android));
    }

    #[test]
    fn the_page_is_drawn_again_enlarged_about_the_point() {
        let mut scene = Scene::new();
        scene.fill_rect(Rect::new(100.0, 310.0, 20.0, 20.0), Color::rgb8(200, 0, 0));
        let style = MagnifierStyle::material();
        let placed = place_magnifier(target(Point::new(110.0, 330.0), 320.0), &style);
        paint_magnifier(
            &mut scene,
            placed,
            &style,
            Color::WHITE,
            Color::rgb8(0, 0, 255),
        );
        let layer = scene
            .primitives()
            .iter()
            .find_map(|p| match p {
                Primitive::Layer {
                    primitives,
                    clip,
                    transform,
                    clip_shape,
                    ..
                } => Some((primitives.len(), *clip, *transform, clip_shape.clone())),
                _ => None,
            })
            .expect("the lens is a layer");
        assert_eq!(layer.0, 1, "the page's own primitives, again");
        assert_eq!(layer.1, placed.lens);
        assert!(matches!(layer.3, ClipShape::RRect(_)));
        let affine = layer.2.unwrap().affine;
        // The point shown lands on the lens's centre…
        let center = affine.apply(placed.focal);
        assert!((center.x - (placed.lens.x + placed.lens.width / 2.0)).abs() < 1e-3);
        assert!((center.y - (placed.lens.y + placed.lens.height / 2.0)).abs() < 1e-3);
        // …and ten pixels beside it, a quarter further.
        let beside = affine.apply(Point::new(placed.focal.x + 10.0, placed.focal.y));
        assert!((beside.x - center.x - 12.5).abs() < 1e-3);
    }

    #[test]
    fn the_ring_takes_the_primary_colour_when_unset() {
        let mut scene = Scene::new();
        let style = MagnifierStyle::cupertino();
        let placed = place_magnifier(target(Point::new(110.0, 330.0), 320.0), &style);
        let primary = Color::rgb8(0, 0, 255);
        paint_magnifier(&mut scene, placed, &style, Color::WHITE, primary);
        let ringed = scene.primitives().iter().any(|p| {
            matches!(p, Primitive::Rect { border_width, border_color, .. }
                if *border_width == 2.0 && *border_color == primary)
        });
        assert!(ringed);
    }
}

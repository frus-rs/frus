// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`Banner`]: a **diagonal ribbon across a corner** of a widget, saying something about
//! it, such as "BETA", "NEW" or "DEBUG" (milestone 1000).
//!
//! Not to be confused with [`MaterialBanner`](crate::MaterialBanner), which is a message
//! with actions across the top of a screen. This one is the reference's `Banner`: a band
//! 12 points tall turned by 45°, its lower edge crossing the corner 40 points in, drawn
//! over the child and its shadow. It takes no taps and no room: the child is laid out as
//! if it were not there.
//!
//! ```
//! use frus_widgets::{text, Banner, BannerLocation};
//! let _beta: Banner = Banner::new("BETA", BannerLocation::TopEnd, text("A new screen"));
//! ```

use frus_core::{
    ClipShape, Color, FontWeight, LayerFilter, LayerTransform, Point, Primitive, Rect, Scene,
    TextStyle,
};
use frus_layout::Style;

use crate::interaction::Status;
use crate::theme::Theme;
use crate::widget::Widget;

/// How far in from the corner the band's lower edge crosses it.
const OFFSET: f32 = 40.0;
/// The band's height.
const HEIGHT: f32 = 12.0;
/// Where a bottom corner's band is centred, so that it reads the same way up.
const BOTTOM_OFFSET: f32 = OFFSET + std::f32::consts::FRAC_1_SQRT_2 * HEIGHT;
/// The reference's ribbon red, translucent.
const COLOR: Color = Color::rgba8(0xB7, 0x1C, 0x1C, 0xA0);
/// Its shadow.
const SHADOW: Color = Color::rgba8(0, 0, 0, 0x7F);
/// The shadow's blur.
const SHADOW_BLUR: f32 = 6.0;

/// Which corner a [`Banner`] crosses. Start and end follow the reading direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerLocation {
    /// The corner where a line starts, at the top.
    TopStart,
    /// The corner where a line ends, at the top.
    TopEnd,
    /// The corner where a line starts, at the bottom.
    BottomStart,
    /// The corner where a line ends, at the bottom.
    BottomEnd,
}

/// A diagonal ribbon across a corner of `child`.
pub struct Banner<Msg = crate::callback::Callback> {
    message: String,
    location: BannerLocation,
    color: Color,
    text_style: Option<TextStyle>,
    child: [Box<dyn Widget<Msg>>; 1],
}

impl<Msg> Banner<Msg> {
    /// `message` on a ribbon across the `location` corner of `child`.
    pub fn new(
        message: impl Into<String>,
        location: BannerLocation,
        child: impl Widget<Msg> + 'static,
    ) -> Self {
        Self {
            message: message.into(),
            location,
            color: COLOR,
            text_style: None,
            child: [Box::new(child)],
        }
    }

    /// The ribbon's colour; a translucent red by default.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// The message's type; white, heavy and 10.2 points by default, to fit the band.
    #[must_use]
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.text_style = Some(style);
        self
    }
}

/// Where the band is pinned in a box of `size` and how far it turns: the reference's
/// `_translationX`, `_translationY` and `_rotation`.
fn placement(location: BannerLocation, rtl: bool, width: f32, height: f32) -> (Point, f32) {
    use BannerLocation as L;
    let x = match (rtl, location) {
        (true, L::TopStart) | (false, L::TopEnd) => width,
        (true, L::TopEnd) | (false, L::TopStart) => 0.0,
        (true, L::BottomStart) | (false, L::BottomEnd) => width - BOTTOM_OFFSET,
        (true, L::BottomEnd) | (false, L::BottomStart) => BOTTOM_OFFSET,
    };
    let y = match location {
        L::BottomStart | L::BottomEnd => height - BOTTOM_OFFSET,
        L::TopStart | L::TopEnd => 0.0,
    };
    let turn = match (rtl, location) {
        (true, L::TopStart | L::BottomEnd) | (false, L::BottomStart | L::TopEnd) => 1.0,
        (true, L::BottomStart | L::TopEnd) | (false, L::TopStart | L::BottomEnd) => -1.0,
    };
    (Point::new(x, y), turn * std::f32::consts::FRAC_PI_4)
}

impl<Msg> Widget<Msg> for Banner<Msg> {
    fn style(&self) -> Style {
        Style::default()
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.child
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn paints_over(&self) -> bool {
        true
    }

    /// The band and its shadow, flat around the pin, then turned about it in one layer.
    fn paint_over(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let rtl = theme.direction == frus_core::TextDirection::Rtl;
        let (pin, angle) = placement(self.location, rtl, bounds.width, bounds.height);
        let pin = Point::new(bounds.x + pin.x, bounds.y + pin.y);
        let band = Rect::new(
            pin.x - OFFSET,
            pin.y + OFFSET - HEIGHT,
            OFFSET * 2.0,
            HEIGHT,
        );
        let o = status.opacity;

        let start = scene.primitives().len();
        scene.shadow(
            Rect::new(
                band.x - SHADOW_BLUR,
                band.y - SHADOW_BLUR,
                band.width + 2.0 * SHADOW_BLUR,
                band.height + 2.0 * SHADOW_BLUR,
            ),
            SHADOW.fade(o),
            0.0,
            SHADOW_BLUR,
        );
        scene.draw_rect(band, self.color.fade(o), 0.0, 0.0, Color::TRANSPARENT);
        let style = self
            .text_style
            .unwrap_or_else(|| {
                TextStyle::new(HEIGHT * 0.85)
                    .weight(FontWeight::Bold)
                    .height(1.0)
                    .color(Color::WHITE)
            })
            .resolved();
        let width = frus_text::measure_resolved(&self.message, &style).width;
        scene.text(
            Point::new(
                band.x + (band.width - width) * 0.5,
                band.y + (band.height - style.line_height()) * 0.5,
            ),
            self.message.clone(),
            &style,
            style.color.unwrap_or(Color::WHITE).fade(o),
        );
        let primitives = scene.split_off(start);
        // On the surface, as a transformed layer's clip is: all the band can reach once
        // turned, which is never more than its half length plus its height from the pin.
        let reach = OFFSET + HEIGHT + 2.0 * SHADOW_BLUR;
        scene.push_primitive(Primitive::Layer {
            primitives,
            opacity: 1.0,
            clip: Rect::new(pin.x - reach, pin.y - reach, reach * 2.0, reach * 2.0),
            clip_shape: ClipShape::Rect,
            transform: Some(LayerTransform::rotation(angle, pin)),
            filter: LayerFilter::NONE,
            owner: 0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference's table, both ways round.
    #[test]
    fn each_corner_is_pinned_and_turned_as_the_reference_does() {
        use BannerLocation as L;
        let quarter = std::f32::consts::FRAC_PI_4;
        assert_eq!(
            placement(L::TopStart, false, 200.0, 100.0),
            (Point::new(0.0, 0.0), -quarter)
        );
        assert_eq!(
            placement(L::TopEnd, false, 200.0, 100.0),
            (Point::new(200.0, 0.0), quarter)
        );
        assert_eq!(
            placement(L::BottomEnd, false, 200.0, 100.0),
            (
                Point::new(200.0 - BOTTOM_OFFSET, 100.0 - BOTTOM_OFFSET),
                -quarter
            )
        );
        assert_eq!(
            placement(L::TopStart, true, 200.0, 100.0),
            (Point::new(200.0, 0.0), quarter),
            "right to left, the start is the right"
        );
    }

    /// Drawn over the child in one turned layer, taking no room of its own.
    #[test]
    fn the_ribbon_is_one_turned_layer_over_the_child() {
        let banner = Banner::<()>::new(
            "BETA",
            BannerLocation::TopEnd,
            crate::Container::new().width(200.0).height(100.0),
        );
        let ui = crate::build_ui(
            &banner,
            frus_core::Size::new(400.0, 400.0),
            &crate::Runtime::default(),
            &Theme::default(),
        );
        let layer = ui
            .scene()
            .primitives()
            .iter()
            .find_map(|p| match p {
                Primitive::Layer {
                    transform: Some(t),
                    primitives,
                    ..
                } => Some((*t, primitives.clone())),
                _ => None,
            })
            .expect("a turned layer");
        assert_eq!(
            layer.0,
            LayerTransform::rotation(std::f32::consts::FRAC_PI_4, Point::new(200.0, 0.0))
        );
        assert!(layer
            .1
            .iter()
            .any(|p| matches!(p, Primitive::Text { text, .. } if text == "BETA")));
    }
}

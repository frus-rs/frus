// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoRadio`]: the Apple-style radio button, a 14-pixel disc, blue with a white dot
//! when chosen, or a blue tick in the checkmark style (milestone 990). And
//! [`Radio::adaptive`], which is this radio under an Apple platform's theme and the other one
//! everywhere else.

use std::cell::{OnceCell, RefCell};

use frus_core::{BorderSide, Color, Path, Point, Rect, Scene, Stroke, StrokeCap};
use frus_layout::{Dimension, Style};

use crate::cupertinocheckbox::{
    fill_shape, is_dark, AppleToggleColors, DARK_GRADIENT, DISABLED_DARK_GRADIENT,
};
use crate::cupertinocolors::CupertinoColors;
use crate::interaction::Status;
use crate::radio::Radio;
use crate::theme::Theme;
use crate::widget::Widget;

/// The radio's box (`cupertino/radio.dart:25`).
const SIZE: f32 = 18.0;
/// The disc's radius (`:26`).
const OUTER: f32 = 7.0;
/// The dot's radius (`:27`).
const INNER: f32 = 2.975;
/// The checkmark's stroke (`:52`).
const CHECKMARK: f32 = 2.0;
/// The focus ring's stroke, centred a stroke's half outside the disc (`:53`).
const FOCUS_WIDTH: f32 = 3.0;
/// The hairline round a disc that is not chosen (`:54`).
const HAIRLINE: f32 = 0.3;

/// An Apple-style radio button.
///
/// The disc is the reference's: 14 pixels across in an 18-pixel box, white with a grey
/// hairline when not chosen, the system blue with a white dot when chosen. In the
/// [checkmark style](Self::checkmark_style) a chosen radio is a blue tick and one that is not
/// is nothing at all, as in an Apple list. In the dark a disc that is not chosen is a faint
/// white gradient and the blue is deeper. A finger on it darkens it, and the keyboard on it
/// draws Apple's focus ring.
///
/// Like [`Radio`], it does not know how to turn itself off: pressing it sends
/// [`on_select`](Self::on_select), and turning it off is choosing another. Without that
/// message, or [`enabled(false)`](Self::enabled), it is drawn as unavailable and does
/// nothing.
pub struct CupertinoRadio<Msg = crate::callback::Callback> {
    selected: bool,
    enabled: bool,
    checkmark_style: bool,
    active_color: Option<Color>,
    inactive_color: Option<Color>,
    fill_color: Option<Color>,
    focus_color: Option<Color>,
    semantic_label: Option<String>,
    on_select: Option<Msg>,
}

impl<Msg> CupertinoRadio<Msg> {
    /// A radio, chosen or not.
    pub fn new(selected: bool) -> Self {
        Self {
            selected,
            enabled: true,
            checkmark_style: false,
            active_color: None,
            inactive_color: None,
            fill_color: None,
            focus_color: None,
            semantic_label: None,
            on_select: None,
        }
    }

    /// What pressing it sends.
    pub fn on_select(mut self, message: impl Into<Msg>) -> Self {
        self.on_select = Some(message.into());
        self
    }

    /// Whether it can be pressed. Disabled, it is drawn faded, out of the tab order and
    /// announced as unavailable.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// **A tick in place of a disc**: chosen, a blue tick; not chosen, nothing. Apple's
    /// lists mark the one answer of several this way.
    pub fn checkmark_style(mut self, checkmark: bool) -> Self {
        self.checkmark_style = checkmark;
        self
    }

    /// The disc when chosen, and the tick; the system blue (deeper in the dark) by default.
    pub fn active_color(mut self, color: Color) -> Self {
        self.active_color = Some(color);
        self
    }

    /// The disc when not chosen; white by default.
    pub fn inactive_color(mut self, color: Color) -> Self {
        self.inactive_color = Some(color);
        self
    }

    /// The dot in a chosen disc; white (a pale blue in the dark) by default.
    pub fn fill_color(mut self, color: Color) -> Self {
        self.fill_color = Some(color);
        self
    }

    /// The ring round the disc while the keyboard is on it; Apple's, made from the disc's
    /// colour, by default.
    pub fn focus_color(mut self, color: Color) -> Self {
        self.focus_color = Some(color);
        self
    }

    /// What a screen reader calls it.
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    fn is_enabled(&self) -> bool {
        self.enabled && self.on_select.is_some()
    }

    /// The disc when chosen (`:355`).
    fn outer_on(&self, dark: bool) -> Color {
        if !self.is_enabled() {
            AppleToggleColors::disabled_fill()
        } else {
            self.active_color
                .unwrap_or_else(|| AppleToggleColors::active(dark))
        }
    }

    /// The disc when not chosen.
    fn outer_off(&self) -> Color {
        if !self.is_enabled() {
            AppleToggleColors::disabled_fill()
        } else {
            self.inactive_color.unwrap_or(CupertinoColors::WHITE)
        }
    }

    /// The dot (`:367`).
    fn dot(&self, dark: bool) -> Color {
        if !self.is_enabled() {
            self.fill_color
                .unwrap_or_else(|| AppleToggleColors::disabled_mark(dark))
        } else {
            self.fill_color
                .unwrap_or_else(|| AppleToggleColors::mark(dark))
        }
    }

    /// The hairline (`:379`): none on a usable radio that is chosen or has the keyboard.
    fn hairline(&self, dark: bool, focused: bool) -> Color {
        if self.is_enabled() && (self.selected || focused) {
            Color::TRANSPARENT
        } else if !self.is_enabled() || dark {
            Color::rgba8(0, 0, 0, 64)
        } else {
            Color::rgba8(209, 209, 214, 255)
        }
    }
}

/// The square of a circle of `radius` round `c`.
fn disc(c: Point, radius: f32) -> Rect {
    Rect::new(c.x - radius, c.y - radius, 2.0 * radius, 2.0 * radius)
}

impl<Msg: Clone> Widget<Msg> for CupertinoRadio<Msg> {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(SIZE),
            height: Dimension::Length(SIZE),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let o = status.opacity;
        let dark = is_dark(theme);
        let active = self.is_enabled();
        let focused = active && status.focus_progress > 0.0;
        let pressed = active && status.press_progress > 0.0;
        let c = Point::new(
            bounds.x + bounds.width * 0.5,
            bounds.y + bounds.height * 0.5,
        );
        let gradient = if active {
            DARK_GRADIENT
        } else {
            DISABLED_DARK_GRADIENT
        };
        let pressed_overlay = |scene: &mut Scene| {
            scene.draw_rect(
                disc(c, OUTER),
                AppleToggleColors::pressed(dark).fade(o),
                OUTER,
                0.0,
                Color::TRANSPARENT,
            );
        };
        // The hairline, a 0.3-pixel stroke centred on the disc's edge (`:514`).
        let hairline = |scene: &mut Scene| {
            let r = OUTER + HAIRLINE * 0.5;
            scene.draw_rect(
                disc(c, r),
                Color::TRANSPARENT,
                r,
                HAIRLINE,
                self.hairline(dark, focused).fade(o),
            );
        };

        if self.checkmark_style {
            // Chosen, a round-ended tick through the reference's points (`:526`).
            if self.selected {
                let origin = Point::new(c.x - SIZE * 0.5, c.y - SIZE * 0.5);
                let at = |x: f32, y: f32| Point::new(origin.x + SIZE * x, origin.y + SIZE * y);
                let (start, mid, end) = (at(0.25, 0.52), at(0.46, 0.75), at(0.85, 0.29));
                let path = Path::new()
                    .move_to(start)
                    .line_to(mid)
                    .move_to(mid)
                    .line_to(end);
                let stroke =
                    Stroke::new(self.outer_on(dark).fade(o), CHECKMARK).with_cap(StrokeCap::Round);
                scene.paint_path(&path, None, Some(stroke));
            }
        } else if self.selected {
            // The disc, faded in the dark when unavailable, the finger's shade, the dot, and
            // the hairline when unavailable (`:547`).
            fill_shape(
                scene,
                disc(c, OUTER),
                self.outer_on(dark),
                (dark && !active).then_some(gradient),
                OUTER,
                None,
                o,
            );
            if pressed {
                pressed_overlay(scene);
            }
            scene.draw_rect(
                disc(c, INNER),
                self.dot(dark).fade(o),
                INNER,
                0.0,
                Color::TRANSPARENT,
            );
            if !active {
                hairline(scene);
            }
        } else {
            // The plain disc, a gradient in the dark, the finger's shade, the hairline
            // (`:575`).
            fill_shape(
                scene,
                disc(c, OUTER),
                self.outer_off(),
                dark.then_some(gradient),
                OUTER,
                None::<BorderSide>,
                o,
            );
            if pressed {
                pressed_overlay(scene);
            }
            hairline(scene);
        }

        // The keyboard on it: a 3-pixel ring centred 1.5 pixels outside the disc (`:600`).
        if focused {
            let ring = self
                .focus_color
                .unwrap_or_else(|| crate::cupertinobutton::focus_ring_color(self.outer_on(dark)));
            let r = OUTER + FOCUS_WIDTH;
            scene.draw_rect(
                disc(c, r),
                Color::TRANSPARENT,
                r,
                FOCUS_WIDTH,
                ring.fade(o * status.focus_progress),
            );
        }
    }

    fn on_click(&self) -> Option<Msg> {
        if !self.enabled {
            return None;
        }
        self.on_select.clone()
    }

    fn focusable(&self) -> bool {
        self.is_enabled()
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        let mut s = frus_core::SemanticsProperties::new(frus_core::Role::RadioButton)
            .toggled(self.selected);
        s = if self.is_enabled() {
            s.clickable()
        } else {
            s.disabled(true)
        };
        if let Some(label) = &self.semantic_label {
            s = s.label(label.clone());
        }
        Some(s)
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoRadio"
    }
}

/// What an [`AdaptiveRadio`] was told, until it knows its platform.
struct AdaptiveParts<Msg> {
    selected: bool,
    enabled: bool,
    active_color: Option<Color>,
    on_select: Option<Msg>,
}

/// **A radio that looks like its platform's**: the Apple-style [`CupertinoRadio`] under a
/// theme whose platform is iOS or macOS, the [`Radio`] everywhere else. Made by
/// [`Radio::adaptive`].
pub struct AdaptiveRadio<Msg = crate::callback::Callback> {
    parts: RefCell<Option<AdaptiveParts<Msg>>>,
    built: OnceCell<Vec<Box<dyn Widget<Msg>>>>,
}

impl<Msg> Radio<Msg> {
    /// **A radio in its platform's style**: the Apple-style one under a theme whose platform
    /// is iOS or macOS, this one everywhere else. Only what both share can be set on it.
    pub fn adaptive(selected: bool) -> AdaptiveRadio<Msg> {
        AdaptiveRadio {
            parts: RefCell::new(Some(AdaptiveParts {
                selected,
                enabled: true,
                active_color: None,
                on_select: None,
            })),
            built: OnceCell::new(),
        }
    }
}

impl<Msg> AdaptiveRadio<Msg> {
    fn with(self, f: impl FnOnce(&mut AdaptiveParts<Msg>)) -> Self {
        if let Some(parts) = self.parts.borrow_mut().as_mut() {
            f(parts);
        }
        self
    }

    /// What pressing it sends.
    pub fn on_select(self, message: impl Into<Msg>) -> Self {
        let message = message.into();
        self.with(|p| p.on_select = Some(message))
    }

    /// Whether it can be pressed.
    pub fn enabled(self, enabled: bool) -> Self {
        self.with(|p| p.enabled = enabled)
    }

    /// The colour of a chosen radio.
    pub fn active_color(self, color: Color) -> Self {
        self.with(|p| p.active_color = Some(color))
    }
}

/// The radio an adaptive one stands for under `theme`.
fn adaptive_radio<Msg: Clone + 'static>(
    p: &AdaptiveParts<Msg>,
    theme: &Theme,
) -> Box<dyn Widget<Msg>> {
    if theme.platform.is_apple() {
        let mut r = CupertinoRadio::new(p.selected).enabled(p.enabled);
        r.on_select = p.on_select.clone();
        r.active_color = p.active_color;
        Box::new(r)
    } else {
        let mut r = Radio::new(p.selected).enabled(p.enabled);
        if let Some(message) = p.on_select.clone() {
            r = r.on_select(message);
        }
        if let Some(colour) = p.active_color {
            r = r.selected_color(colour);
        }
        Box::new(r)
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for AdaptiveRadio<Msg> {
    fn style(&self) -> Style {
        Style::default()
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        self.built.get_or_init(|| {
            let Some(parts) = self.parts.borrow_mut().take() else {
                return Vec::new();
            };
            vec![Box::new(crate::themebuilder::ThemeBuilder::boxed(
                move |theme| adaptive_radio(&parts, theme),
            ))]
        })
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "AdaptiveRadio"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frus_core::{PathVerb, Primitive, TargetPlatform};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Pick,
    }

    fn at_rest() -> Status {
        Status {
            opacity: 1.0,
            ..Default::default()
        }
    }

    fn apple(dark: bool) -> Theme {
        let theme = if dark { Theme::dark() } else { Theme::light() };
        theme.with_platform(TargetPlatform::Ios)
    }

    fn painted(r: &CupertinoRadio<Msg>, status: Status, theme: &Theme) -> Vec<Primitive> {
        let mut scene = Scene::new();
        Widget::<Msg>::paint(
            r,
            Rect::new(0.0, 0.0, SIZE, SIZE),
            status,
            theme,
            &mut scene,
        );
        scene.primitives().to_vec()
    }

    /// Every rectangle: its box, its two colours, its outline's width and colour.
    fn rects(prims: &[Primitive]) -> Vec<(Rect, Color, Color, f32, Color)> {
        prims
            .iter()
            .filter_map(|p| match p {
                Primitive::Rect {
                    rect,
                    color,
                    color2,
                    border_width,
                    border_color,
                    ..
                } => Some((*rect, *color, *color2, *border_width, *border_color)),
                _ => None,
            })
            .collect()
    }

    fn close(a: Color, b: Color) -> bool {
        (a.r - b.r).abs() < 1e-3
            && (a.g - b.g).abs() < 1e-3
            && (a.b - b.b).abs() < 1e-3
            && (a.a - b.a).abs() < 1e-3
    }

    /// **Not chosen, it is a white 14-pixel disc with a grey hairline** in an 18-pixel box.
    #[test]
    fn an_unchosen_radio_is_a_white_disc_with_a_hairline() {
        let r = CupertinoRadio::new(false).on_select(Msg::Pick);
        let style = Widget::<Msg>::style(&r);
        assert_eq!(style.width, Dimension::Length(18.0));
        let shapes = rects(&painted(&r, at_rest(), &apple(false)));
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0].0, Rect::new(2.0, 2.0, 14.0, 14.0));
        assert_eq!(shapes[0].1, CupertinoColors::WHITE);
        let (ring, _, _, width, colour) = shapes[1];
        let want = Rect::new(1.85, 1.85, 14.3, 14.3);
        assert!(
            (ring.x - want.x).abs() < 1e-5 && (ring.width - want.width).abs() < 1e-5,
            "{ring:?}"
        );
        assert_eq!((width, colour), (0.3, Color::rgba8(209, 209, 214, 255)));
    }

    /// **Chosen, the disc is blue with a white dot** 2.975 pixels in radius, and no
    /// hairline.
    #[test]
    fn a_chosen_radio_is_blue_with_a_white_dot() {
        let r = CupertinoRadio::new(true).on_select(Msg::Pick);
        let shapes = rects(&painted(&r, at_rest(), &apple(false)));
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0].1, Color::rgba8(0, 122, 255, 255));
        let dot = shapes[1];
        assert!((dot.0.width - 5.95).abs() < 1e-5);
        assert_eq!(dot.1, CupertinoColors::WHITE);
    }

    /// **In the checkmark style a chosen radio is a blue round-ended tick**, and one that
    /// is not chosen is nothing.
    #[test]
    fn the_checkmark_style_ticks() {
        let theme = apple(false);
        let on = CupertinoRadio::new(true)
            .on_select(Msg::Pick)
            .checkmark_style(true);
        let prims = painted(&on, at_rest(), &theme);
        let (verbs, stroke) = prims
            .iter()
            .find_map(|p| match p {
                Primitive::Path {
                    path,
                    stroke: Some(s),
                    ..
                } => Some((path.verbs().to_vec(), *s)),
                _ => None,
            })
            .expect("a tick");
        assert_eq!(stroke.color, Color::rgba8(0, 122, 255, 255));
        assert_eq!((stroke.width, stroke.cap), (2.0, StrokeCap::Round));
        let p = |x: f32, y: f32| Point::new(18.0 * x, 18.0 * y);
        assert_eq!(verbs[0], PathVerb::MoveTo(p(0.25, 0.52)));
        assert_eq!(verbs[3], PathVerb::LineTo(p(0.85, 0.29)));
        let off = CupertinoRadio::new(false)
            .on_select(Msg::Pick)
            .checkmark_style(true);
        assert!(painted(&off, at_rest(), &theme).is_empty());
    }

    /// **In the dark** a chosen disc is deeper blue with a pale dot, and one not chosen a
    /// white gradient, 14 % at the top and 29 % at the bottom, under a dark hairline.
    #[test]
    fn the_dark_look_is_apple_s() {
        let theme = apple(true);
        let on = CupertinoRadio::new(true).on_select(Msg::Pick);
        let shapes = rects(&painted(&on, at_rest(), &theme));
        assert_eq!(shapes[0].1, Color::rgba8(50, 100, 215, 255));
        assert_eq!(shapes[1].1, Color::rgba8(222, 232, 248, 255));
        let off = CupertinoRadio::new(false).on_select(Msg::Pick);
        let shapes = rects(&painted(&off, at_rest(), &theme));
        assert!(close(shapes[0].1, CupertinoColors::WHITE.with_alpha(0.14)));
        assert!(close(shapes[0].2, CupertinoColors::WHITE.with_alpha(0.29)));
        assert_eq!(shapes[1].4, Color::rgba8(0, 0, 0, 64));
    }

    /// **Unavailable**, a chosen radio is a faded disc with a grey dot and a hairline; it
    /// sends nothing, leaves the tab order, and a reader still hears it is chosen.
    #[test]
    fn a_disabled_radio_is_faded_and_still_announced() {
        let r = CupertinoRadio::new(true)
            .on_select(Msg::Pick)
            .enabled(false);
        let shapes = rects(&painted(&r, at_rest(), &apple(false)));
        assert_eq!(shapes.len(), 3);
        assert_eq!(shapes[0].1, CupertinoColors::WHITE.with_alpha(0.5));
        assert_eq!(shapes[1].1, Color::rgba8(0, 0, 0, 64));
        assert_eq!(shapes[2].4, Color::rgba8(0, 0, 0, 64));
        assert_eq!(Widget::<Msg>::on_click(&r), None);
        assert!(!Widget::<Msg>::focusable(&r));
        let s = Widget::<Msg>::semantics(&r).unwrap();
        assert_eq!(s.toggled, frus_core::Toggled::True);
        assert!(s.disabled);
    }

    /// **A finger darkens the disc by 15 %**, under the dot; **the keyboard draws Apple's
    /// ring**, 3 pixels wide and centred 1.5 pixels outside the disc.
    #[test]
    fn pressed_and_focused_radios_are_marked() {
        let theme = apple(false);
        let r = CupertinoRadio::new(true).on_select(Msg::Pick);
        let pressed = Status {
            press_progress: 1.0,
            ..at_rest()
        };
        let shapes = rects(&painted(&r, pressed, &theme));
        assert_eq!(shapes[1].1, CupertinoColors::BLACK.with_alpha(0.15));
        assert_eq!(
            shapes[2].1,
            CupertinoColors::WHITE,
            "the dot over the shade"
        );

        let off = CupertinoRadio::new(false).on_select(Msg::Pick);
        let focused = Status {
            focus_progress: 1.0,
            ..at_rest()
        };
        let shapes = rects(&painted(&off, focused, &theme));
        assert_eq!(
            shapes[1].4,
            Color::TRANSPARENT,
            "no hairline with the keyboard"
        );
        let (ring, _, _, width, colour) = *shapes.last().unwrap();
        assert_eq!(ring, Rect::new(-1.0, -1.0, 20.0, 20.0));
        assert_eq!(width, 3.0);
        assert_eq!(
            colour,
            crate::cupertinobutton::focus_ring_color(Color::rgba8(0, 122, 255, 255))
        );
        assert_eq!(Widget::<Msg>::on_click(&off), Some(Msg::Pick));
    }

    /// **The adaptive radio is Apple's on Apple's platforms and the other one elsewhere**,
    /// and pressing either sends the same message.
    #[test]
    fn the_adaptive_radio_follows_the_platform() {
        use crate::cupertinobutton::AllPrimitives;
        use crate::{build_ui, Runtime};
        use frus_core::Size;
        let first_width = |platform: TargetPlatform| {
            let theme = Theme::light().with_platform(platform);
            let r: AdaptiveRadio<Msg> = Radio::adaptive(false).on_select(Msg::Pick);
            let ui = build_ui(&r, Size::new(200.0, 100.0), &Runtime::default(), &theme);
            let id = ui.hit(Point::new(9.0, 9.0)).expect("it is pressable");
            assert_eq!(ui.msg_for(id), Some(Msg::Pick));
            let all: Vec<Primitive> = ui.scene().all().into_iter().cloned().collect();
            rects(&all)
                .iter()
                .find(|r| r.3 > 0.0)
                .expect("a ring")
                .0
                .width
        };
        assert!((first_width(TargetPlatform::Ios) - 14.3).abs() < 1e-4);
        assert!((first_width(TargetPlatform::MacOs) - 14.3).abs() < 1e-4);
        assert_eq!(first_width(TargetPlatform::Android), 18.0);
        assert_eq!(first_width(TargetPlatform::Windows), 18.0);
    }
}

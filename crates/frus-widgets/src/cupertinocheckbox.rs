// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoCheckbox`]: the Apple-style checkbox, a 14-pixel square with a 4-pixel corner,
//! blue and ticked in white when on, a dash when partly on (milestone 990). And
//! [`Checkbox::adaptive`], which is this checkbox under an Apple platform's theme and the
//! other one everywhere else.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use frus_core::{BorderSide, Color, Path, Point, Rect, Scene, Stroke, StrokeCap, TargetPlatform};
use frus_layout::{Dimension, Style};

use crate::checkbox::Checkbox;
use crate::cupertinocolors::CupertinoColors;
use crate::cupertinotheme::CupertinoTheme;
use crate::interaction::Status;
use crate::media::Brightness;
use crate::theme::Theme;
use crate::widget::Widget;

/// The box's side (`cupertino/checkbox.dart:CupertinoCheckbox.width`).
pub(crate) const EDGE: f32 = 14.0;
/// The box's corner (`:475`).
const CORNER: f32 = 4.0;
/// The tick's and the dash's stroke (`:561`).
const MARK: f32 = 2.0;
/// The square a finger gets on a touch platform (`kMinInteractiveDimensionCupertino`).
pub(crate) const TOUCH_TARGET: f32 = 44.0;
/// How dark a pressed box goes (`:43`).
pub(crate) const PRESSED_OPACITY: f32 = 0.15;
/// The focus ring's stroke, round the box grown by a pixel (`:657`).
const FOCUS_WIDTH: f32 = 3.5;
/// In the dark, a box that is not filled is its colour faded from top to bottom (`:46`),
/// fainter when it cannot be used.
pub(crate) const DARK_GRADIENT: [f32; 2] = [0.14, 0.29];
pub(crate) const DISABLED_DARK_GRADIENT: [f32; 2] = [0.08, 0.14];

/// The colours the Apple-style checkbox and radio share (`:23`), light and dark.
pub(crate) struct AppleToggleColors;

impl AppleToggleColors {
    /// The fill of a ticked box or a chosen radio.
    pub(crate) fn active(dark: bool) -> Color {
        if dark {
            Color::rgba8(50, 100, 215, 255)
        } else {
            CupertinoColors::ACTIVE_BLUE.color
        }
    }

    /// The tick, or a chosen radio's dot.
    pub(crate) fn mark(dark: bool) -> Color {
        if dark {
            Color::rgba8(222, 232, 248, 255)
        } else {
            CupertinoColors::WHITE
        }
    }

    /// The tick, or the dot, of a control that cannot be used.
    pub(crate) fn disabled_mark(dark: bool) -> Color {
        if dark {
            Color::rgba8(255, 255, 255, 64)
        } else {
            Color::rgba8(0, 0, 0, 64)
        }
    }

    /// Any part of a control that cannot be used: white at half strength.
    pub(crate) fn disabled_fill() -> Color {
        CupertinoColors::WHITE.with_alpha(0.5)
    }

    /// What lies over a control while a finger is on it.
    pub(crate) fn pressed(dark: bool) -> Color {
        let base = if dark {
            CupertinoColors::WHITE
        } else {
            CupertinoColors::BLACK
        };
        base.with_alpha(PRESSED_OPACITY)
    }
}

/// Whether the Apple-style widgets under `theme` are dark.
pub(crate) fn is_dark(theme: &Theme) -> bool {
    CupertinoTheme::brightness_of(theme) == Brightness::Dark
}

/// The square a control of side `edge` reserves: a finger's on a touch platform, its own
/// on a desktop (`:440`).
pub(crate) fn tap_square(platform: TargetPlatform, edge: f32) -> f32 {
    if platform.is_mobile() {
        TOUCH_TARGET
    } else {
        edge
    }
}

/// An Apple-style checkbox: on, off, or partly on.
///
/// The box is the reference's: 14 pixels with a 4-pixel corner, white with a grey outline
/// when off, filled in the system blue with a white tick drawn as a round-ended stroke when
/// on, a dash when partly on. In the dark a box that is not filled is a faint white
/// gradient, and the blue is deeper. A finger on it darkens it, and the keyboard on it
/// draws Apple's focus ring. It does not animate: Apple's boxes tick at once.
///
/// It reserves 44 pixels for a finger on a touch platform and only its own 14 on a desktop,
/// as the reference does; [`tap_size`](Self::tap_size) says otherwise. Without
/// [`on_toggle`](Self::on_toggle) or [`on_change`](Self::on_change), or
/// [`enabled(false)`](Self::enabled), it is drawn as unavailable and does nothing, and it
/// still shows its answer.
pub struct CupertinoCheckbox<Msg = crate::callback::Callback> {
    value: Option<bool>,
    tristate: bool,
    enabled: bool,
    active_color: Option<Color>,
    inactive_color: Option<Color>,
    check_color: Option<Color>,
    focus_color: Option<Color>,
    side: Option<BorderSide>,
    tap_size: Option<f32>,
    semantic_label: Option<String>,
    on_toggle: Option<Rc<dyn Fn(bool) -> Msg>>,
    on_change: Option<Rc<dyn Fn(Option<bool>) -> Msg>>,
}

impl<Msg> CupertinoCheckbox<Msg> {
    /// A checkbox, ticked or not.
    pub fn new(checked: bool) -> Self {
        Self {
            value: Some(checked),
            tristate: false,
            enabled: true,
            active_color: None,
            inactive_color: None,
            check_color: None,
            focus_color: None,
            side: None,
            tap_size: None,
            semantic_label: None,
            on_toggle: None,
            on_change: None,
        }
    }

    /// A checkbox with **three** answers: on, off, and partly on (`None`, drawn as a dash).
    /// A click cycles off → on → partly on → off; pair it with
    /// [`on_change`](Self::on_change), which can say the third answer.
    pub fn maybe(value: Option<bool>) -> Self {
        let mut checkbox = Self::new(false);
        checkbox.value = value;
        checkbox.tristate = true;
        checkbox
    }

    /// What a click sends, made from the answer it asks for, ticked or not.
    pub fn on_toggle<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_toggle: impl Fn(bool) -> R + 'static,
    ) -> Self {
        self.on_toggle = Some(Rc::new(crate::callback::handler1(on_toggle)));
        self
    }

    /// What a click sends, made from the answer it asks for, partly on included.
    pub fn on_change<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_change: impl Fn(Option<bool>) -> R + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(crate::callback::handler1(on_change)));
        self
    }

    /// Whether it can be clicked. Disabled, it is drawn faded, out of the tab order and
    /// announced as unavailable.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// The fill of a ticked box; the system blue (deeper in the dark) by default.
    pub fn active_color(mut self, color: Color) -> Self {
        self.active_color = Some(color);
        self
    }

    /// The fill of a box that is not ticked; white by default.
    pub fn inactive_color(mut self, color: Color) -> Self {
        self.inactive_color = Some(color);
        self
    }

    /// The tick and the dash; white (a pale blue in the dark) by default.
    pub fn check_color(mut self, color: Color) -> Self {
        self.check_color = Some(color);
        self
    }

    /// The ring round the box while the keyboard is on it; Apple's, made from the fill, by
    /// default.
    pub fn focus_color(mut self, color: Color) -> Self {
        self.focus_color = Some(color);
        self
    }

    /// The outline of a box that is not ticked; a light grey by default. A ticked box, or
    /// one the keyboard is on, has none.
    pub fn side(mut self, side: BorderSide) -> Self {
        self.side = Some(side);
        self
    }

    /// The square it reserves for a pointer: 44 pixels on a touch platform and 14 on a
    /// desktop by default. The box stays 14 pixels in its middle.
    pub fn tap_size(mut self, size: f32) -> Self {
        self.tap_size = Some(size);
        self
    }

    /// What a screen reader calls it.
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    fn is_enabled(&self) -> bool {
        self.enabled && (self.on_toggle.is_some() || self.on_change.is_some())
    }

    /// The answer a click asks for (`toggleable.dart`'s order).
    fn next(&self) -> Option<bool> {
        if self.tristate {
            match self.value {
                Some(false) => Some(true),
                Some(true) => None,
                None => Some(false),
            }
        } else {
            Some(!self.value.unwrap_or(false))
        }
    }

    fn square(&self, theme: &Theme) -> f32 {
        self.tap_size
            .unwrap_or_else(|| tap_square(theme.platform, EDGE))
            .max(EDGE)
    }

    /// The fill of a ticked box (`:358`).
    fn fill_on(&self, dark: bool) -> Color {
        if !self.is_enabled() {
            AppleToggleColors::disabled_fill()
        } else {
            self.active_color
                .unwrap_or_else(|| AppleToggleColors::active(dark))
        }
    }

    /// The fill of a box that is not ticked.
    fn fill_off(&self) -> Color {
        if !self.is_enabled() {
            AppleToggleColors::disabled_fill()
        } else {
            self.inactive_color.unwrap_or(CupertinoColors::WHITE)
        }
    }

    /// The tick or the dash (`:370`).
    fn mark(&self, dark: bool) -> Color {
        if !self.is_enabled() {
            self.check_color
                .unwrap_or_else(|| AppleToggleColors::disabled_mark(dark))
        } else {
            self.check_color
                .unwrap_or_else(|| AppleToggleColors::mark(dark))
        }
    }

    /// The outline (`:382`): none on a usable box that is ticked or has the keyboard.
    fn outline(&self, dark: bool, focused: bool) -> Option<BorderSide> {
        let ticked = self.value != Some(false);
        if self.is_enabled() && (ticked || focused) {
            return None;
        }
        // A side set by hand is the outline of an unticked box (`:395`).
        if let Some(side) = self.side {
            return (!ticked).then_some(side);
        }
        let colour = if !self.is_enabled() {
            Color::rgba8(0, 0, 0, 13)
        } else if dark {
            Color::rgba8(128, 128, 128, 50)
        } else {
            Color::rgba8(209, 209, 214, 255)
        };
        Some(BorderSide::new(colour, 1.0))
    }
}

/// Draws a box, a faded gradient top to bottom when `gradient` holds its two strengths
/// (`:566`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_shape(
    scene: &mut Scene,
    rect: Rect,
    colour: Color,
    gradient: Option<[f32; 2]>,
    corner: f32,
    side: Option<BorderSide>,
    o: f32,
) {
    let (width, edge) = side.map_or((0.0, Color::TRANSPARENT), |s| (s.width, s.color.fade(o)));
    match gradient {
        Some([top, bottom]) => scene.gradient_rect(
            rect,
            colour.with_alpha(top).fade(o),
            colour.with_alpha(bottom).fade(o),
            [0.0, 1.0],
            corner,
            width,
            edge,
        ),
        None => scene.draw_rect(rect, colour.fade(o), corner, width, edge),
    }
}

/// The tick, two round-ended strokes through the reference's points (`:604`).
fn tick(origin: Point) -> Path {
    let at = |x: f32, y: f32| Point::new(origin.x + EDGE * x, origin.y + EDGE * y);
    let (start, mid, end) = (at(0.22, 0.54), at(0.40, 0.75), at(0.78, 0.25));
    Path::new()
        .move_to(start)
        .line_to(mid)
        .move_to(mid)
        .line_to(end)
}

/// The dash, half the box wide across its middle (`:619`).
fn dash(origin: Point) -> Path {
    let y = origin.y + EDGE * 0.5;
    Path::new()
        .move_to(Point::new(origin.x + EDGE * 0.25, y))
        .line_to(Point::new(origin.x + EDGE * 0.75, y))
}

impl<Msg> Widget<Msg> for CupertinoCheckbox<Msg> {
    fn style(&self) -> Style {
        Widget::<Msg>::style_themed(self, &Theme::default())
    }

    fn style_themed(&self, theme: &Theme) -> Style {
        let side = self.square(theme);
        Style {
            width: Dimension::Length(side),
            height: Dimension::Length(side),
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
        let ticked = self.value != Some(false);
        let focused = active && status.focus_progress > 0.0;
        let origin = Point::new(
            bounds.x + (bounds.width - EDGE) * 0.5,
            bounds.y + (bounds.height - EDGE) * 0.5,
        );
        let outer = Rect::new(origin.x, origin.y, EDGE, EDGE);

        // The box (`:581`): filled when usable and ticked, else its plain colour, which in
        // the dark is a faded gradient.
        let colour = if ticked && active {
            self.fill_on(dark)
        } else {
            self.fill_off()
        };
        let gradient = (dark && !(active && ticked)).then_some(if active {
            DARK_GRADIENT
        } else {
            DISABLED_DARK_GRADIENT
        });
        fill_shape(
            scene,
            outer,
            colour,
            gradient,
            CORNER,
            self.outline(dark, focused),
            o,
        );

        let stroke = Stroke::new(self.mark(dark).fade(o), MARK).with_cap(StrokeCap::Round);
        match self.value {
            Some(true) => scene.paint_path(&tick(origin), None, Some(stroke)),
            None => scene.paint_path(&dash(origin), None, Some(stroke)),
            Some(false) => {}
        }

        // A finger on it darkens it (`:645`).
        if active && status.press_progress > 0.0 {
            scene.draw_rect(
                outer,
                AppleToggleColors::pressed(dark).fade(o),
                CORNER,
                0.0,
                Color::TRANSPARENT,
            );
        }

        // The keyboard on it: a 3.5-pixel ring centred on the box grown by a pixel (`:656`).
        if focused {
            let ring = self
                .focus_color
                .unwrap_or_else(|| crate::cupertinobutton::focus_ring_color(self.fill_on(dark)));
            let grow = 1.0 + FOCUS_WIDTH * 0.5;
            scene.draw_rect(
                Rect::new(
                    outer.x - grow,
                    outer.y - grow,
                    outer.width + 2.0 * grow,
                    outer.height + 2.0 * grow,
                ),
                Color::TRANSPARENT,
                CORNER + FOCUS_WIDTH * 0.5,
                FOCUS_WIDTH,
                ring.fade(o * status.focus_progress),
            );
        }
    }

    fn on_click(&self) -> Option<Msg> {
        if !self.is_enabled() {
            return None;
        }
        let next = self.next();
        if let Some(make) = self.on_change.as_ref() {
            return Some(make(next));
        }
        self.on_toggle
            .as_ref()
            .map(|make| make(next.unwrap_or(true)))
    }

    fn focusable(&self) -> bool {
        self.is_enabled()
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        let mut s = frus_core::SemanticsProperties::new(frus_core::Role::CheckBox)
            .maybe_toggled(self.value);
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
        "CupertinoCheckbox"
    }
}

/// What an [`AdaptiveCheckbox`] was told, until it knows its platform.
struct AdaptiveParts<Msg> {
    value: Option<bool>,
    tristate: bool,
    enabled: bool,
    active_color: Option<Color>,
    check_color: Option<Color>,
    semantic_label: Option<String>,
    on_toggle: Option<Rc<dyn Fn(bool) -> Msg>>,
    on_change: Option<Rc<dyn Fn(Option<bool>) -> Msg>>,
}

/// **A checkbox that looks like its platform's**: the Apple-style [`CupertinoCheckbox`]
/// under a theme whose platform is iOS or macOS, the [`Checkbox`] everywhere else. Made by
/// [`Checkbox::adaptive`] or [`Checkbox::adaptive_maybe`].
pub struct AdaptiveCheckbox<Msg = crate::callback::Callback> {
    parts: RefCell<Option<AdaptiveParts<Msg>>>,
    built: OnceCell<Vec<Box<dyn Widget<Msg>>>>,
}

impl<Msg> Checkbox<Msg> {
    /// **A checkbox in its platform's style**: the Apple-style one under a theme whose
    /// platform is iOS or macOS, this one everywhere else. Only what both share can be set
    /// on it.
    pub fn adaptive(checked: bool) -> AdaptiveCheckbox<Msg> {
        AdaptiveCheckbox::from_value(Some(checked), false)
    }

    /// [`adaptive`](Self::adaptive) with three answers, as [`Checkbox::maybe`] has.
    pub fn adaptive_maybe(value: Option<bool>) -> AdaptiveCheckbox<Msg> {
        AdaptiveCheckbox::from_value(value, true)
    }
}

impl<Msg> AdaptiveCheckbox<Msg> {
    fn from_value(value: Option<bool>, tristate: bool) -> Self {
        Self {
            parts: RefCell::new(Some(AdaptiveParts {
                value,
                tristate,
                enabled: true,
                active_color: None,
                check_color: None,
                semantic_label: None,
                on_toggle: None,
                on_change: None,
            })),
            built: OnceCell::new(),
        }
    }

    fn with(self, f: impl FnOnce(&mut AdaptiveParts<Msg>)) -> Self {
        if let Some(parts) = self.parts.borrow_mut().as_mut() {
            f(parts);
        }
        self
    }

    /// What a click sends, made from the answer it asks for, ticked or not.
    pub fn on_toggle<R: crate::callback::IntoMsg<Msg>>(
        self,
        on_toggle: impl Fn(bool) -> R + 'static,
    ) -> Self {
        let f: Rc<dyn Fn(bool) -> Msg> = Rc::new(crate::callback::handler1(on_toggle));
        self.with(|p| p.on_toggle = Some(f))
    }

    /// What a click sends, made from the answer it asks for, partly on included.
    pub fn on_change<R: crate::callback::IntoMsg<Msg>>(
        self,
        on_change: impl Fn(Option<bool>) -> R + 'static,
    ) -> Self {
        let f: Rc<dyn Fn(Option<bool>) -> Msg> = Rc::new(crate::callback::handler1(on_change));
        self.with(|p| p.on_change = Some(f))
    }

    /// Whether it can be clicked.
    pub fn enabled(self, enabled: bool) -> Self {
        self.with(|p| p.enabled = enabled)
    }

    /// The fill of a ticked box.
    pub fn active_color(self, color: Color) -> Self {
        self.with(|p| p.active_color = Some(color))
    }

    /// The tick and the dash.
    pub fn check_color(self, color: Color) -> Self {
        self.with(|p| p.check_color = Some(color))
    }

    /// What a screen reader calls it.
    pub fn semantic_label(self, label: impl Into<String>) -> Self {
        let label = label.into();
        self.with(|p| p.semantic_label = Some(label))
    }
}

/// The checkbox an adaptive one stands for under `theme`.
fn adaptive_checkbox<Msg: 'static>(p: &AdaptiveParts<Msg>, theme: &Theme) -> Box<dyn Widget<Msg>> {
    if theme.platform.is_apple() {
        let mut c = if p.tristate {
            CupertinoCheckbox::maybe(p.value)
        } else {
            CupertinoCheckbox::new(p.value.unwrap_or(false))
        }
        .enabled(p.enabled);
        c.on_toggle = p.on_toggle.clone();
        c.on_change = p.on_change.clone();
        c.active_color = p.active_color;
        c.check_color = p.check_color;
        c.semantic_label = p.semantic_label.clone();
        Box::new(c)
    } else {
        let mut c = if p.tristate {
            Checkbox::maybe(p.value)
        } else {
            Checkbox::new(p.value.unwrap_or(false))
        }
        .enabled(p.enabled);
        if let Some(f) = p.on_toggle.clone() {
            c = c.on_toggle(move |v| f(v));
        }
        if let Some(f) = p.on_change.clone() {
            c = c.on_change(move |v| f(v));
        }
        if let Some(colour) = p.active_color {
            c = c.fill_color(colour);
        }
        if let Some(colour) = p.check_color {
            c = c.check_color(colour);
        }
        if let Some(label) = &p.semantic_label {
            c = c.semantic_label(label.clone());
        }
        Box::new(c)
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for AdaptiveCheckbox<Msg> {
    fn style(&self) -> Style {
        Style::default()
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        self.built.get_or_init(|| {
            let Some(parts) = self.parts.borrow_mut().take() else {
                return Vec::new();
            };
            vec![Box::new(crate::themebuilder::ThemeBuilder::boxed(
                move |theme| adaptive_checkbox(&parts, theme),
            ))]
        })
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "AdaptiveCheckbox"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frus_core::{PathVerb, Primitive};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Set(bool),
        Maybe(Option<bool>),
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

    fn painted(c: &CupertinoCheckbox<Msg>, status: Status, theme: &Theme) -> Vec<Primitive> {
        let side = c.square(theme);
        let mut scene = Scene::new();
        Widget::<Msg>::paint(
            c,
            Rect::new(0.0, 0.0, side, side),
            status,
            theme,
            &mut scene,
        );
        scene.primitives().to_vec()
    }

    /// Every rectangle: its box, its two colours, its outline's width and colour, its corner.
    fn rects(prims: &[Primitive]) -> Vec<(Rect, Color, Color, f32, Color, f32)> {
        prims
            .iter()
            .filter_map(|p| match p {
                Primitive::Rect {
                    rect,
                    color,
                    color2,
                    border_width,
                    border_color,
                    radius,
                    ..
                } => Some((
                    *rect,
                    *color,
                    *color2,
                    *border_width,
                    *border_color,
                    radius.top_left,
                )),
                _ => None,
            })
            .collect()
    }

    /// Every stroked path: its points and its stroke.
    fn strokes(prims: &[Primitive]) -> Vec<(Vec<PathVerb>, Stroke)> {
        prims
            .iter()
            .filter_map(|p| match p {
                Primitive::Path {
                    path,
                    stroke: Some(s),
                    ..
                } => Some((path.verbs().to_vec(), *s)),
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

    /// **The box is Apple's**: 14 pixels with a 4-pixel corner, white with a light grey
    /// outline when off, in the middle of a 44-pixel square on a phone and of its own 14 on
    /// a desktop.
    #[test]
    fn the_box_is_apple_s_size_and_colours() {
        let theme = apple(false);
        let c = CupertinoCheckbox::new(false).on_toggle(Msg::Set);
        assert_eq!(c.square(&theme), 44.0);
        let mac = Theme::light().with_platform(TargetPlatform::MacOs);
        assert_eq!(c.square(&mac), 14.0);
        assert_eq!(
            CupertinoCheckbox::<Msg>::new(false)
                .tap_size(30.0)
                .square(&mac),
            30.0
        );

        let boxes = rects(&painted(&c, at_rest(), &theme));
        assert_eq!(boxes.len(), 1);
        let (rect, fill, _, width, outline, corner) = boxes[0];
        assert_eq!(rect, Rect::new(15.0, 15.0, 14.0, 14.0));
        assert_eq!(corner, 4.0);
        assert_eq!(fill, CupertinoColors::WHITE);
        assert_eq!(width, 1.0);
        assert_eq!(outline, Color::rgba8(209, 209, 214, 255));
        assert!(strokes(&painted(&c, at_rest(), &theme)).is_empty());
    }

    /// **Ticked, the box is blue with no outline and a white round-ended tick** through
    /// the reference's three points.
    #[test]
    fn ticked_it_is_blue_with_a_white_tick() {
        let theme = apple(false);
        let c = CupertinoCheckbox::new(true).on_toggle(Msg::Set);
        let prims = painted(&c, at_rest(), &theme);
        let (_, fill, _, width, _, _) = rects(&prims)[0];
        assert_eq!(fill, Color::rgba8(0, 122, 255, 255));
        assert_eq!(width, 0.0);
        let marks = strokes(&prims);
        assert_eq!(marks.len(), 1);
        let (verbs, stroke) = &marks[0];
        assert_eq!(stroke.color, CupertinoColors::WHITE);
        assert_eq!(stroke.width, 2.0);
        assert_eq!(stroke.cap, StrokeCap::Round);
        let o = 15.0;
        let p = |x: f32, y: f32| Point::new(o + 14.0 * x, o + 14.0 * y);
        assert_eq!(
            verbs,
            &vec![
                PathVerb::MoveTo(p(0.22, 0.54)),
                PathVerb::LineTo(p(0.40, 0.75)),
                PathVerb::MoveTo(p(0.40, 0.75)),
                PathVerb::LineTo(p(0.78, 0.25)),
            ]
        );
    }

    /// **Partly on, it is a dash** half the box wide across its middle.
    #[test]
    fn partly_on_it_is_a_dash() {
        let theme = apple(false);
        let c = CupertinoCheckbox::maybe(None).on_change(Msg::Maybe);
        let (verbs, _) = strokes(&painted(&c, at_rest(), &theme)).remove(0);
        assert_eq!(
            verbs,
            vec![
                PathVerb::MoveTo(Point::new(15.0 + 3.5, 22.0)),
                PathVerb::LineTo(Point::new(15.0 + 10.5, 22.0)),
            ]
        );
    }

    /// **In the dark** the blue is deeper and the tick pale blue; a box that is off is a
    /// white gradient, 14 % at the top and 29 % at the bottom.
    #[test]
    fn the_dark_look_is_apple_s() {
        let theme = apple(true);
        let on = CupertinoCheckbox::new(true).on_toggle(Msg::Set);
        let prims = painted(&on, at_rest(), &theme);
        assert_eq!(rects(&prims)[0].1, Color::rgba8(50, 100, 215, 255));
        assert_eq!(strokes(&prims)[0].1.color, Color::rgba8(222, 232, 248, 255));

        let off = CupertinoCheckbox::new(false).on_toggle(Msg::Set);
        let (_, top, bottom, _, outline, _) = rects(&painted(&off, at_rest(), &theme))[0];
        assert!(close(top, CupertinoColors::WHITE.with_alpha(0.14)));
        assert!(close(bottom, CupertinoColors::WHITE.with_alpha(0.29)));
        assert_eq!(outline, Color::rgba8(128, 128, 128, 50));
    }

    /// **Unavailable**, the box is white at half strength with a faint outline and a grey
    /// tick, clicks do nothing, it leaves the tab order, and a reader still hears its answer.
    #[test]
    fn a_disabled_box_is_faded_and_still_announced() {
        let theme = apple(false);
        let c = CupertinoCheckbox::new(true)
            .on_toggle(Msg::Set)
            .enabled(false);
        let prims = painted(&c, at_rest(), &theme);
        let (_, fill, _, width, outline, _) = rects(&prims)[0];
        assert_eq!(fill, CupertinoColors::WHITE.with_alpha(0.5));
        assert_eq!((width, outline), (1.0, Color::rgba8(0, 0, 0, 13)));
        assert_eq!(strokes(&prims)[0].1.color, Color::rgba8(0, 0, 0, 64));
        assert_eq!(Widget::<Msg>::on_click(&c), None);
        assert!(!Widget::<Msg>::focusable(&c));
        let s = Widget::<Msg>::semantics(&c).unwrap();
        assert_eq!(s.toggled, frus_core::Toggled::True);
        assert!(s.disabled);
        // No message at all is unavailable too.
        assert!(!Widget::<Msg>::focusable(&CupertinoCheckbox::<Msg>::new(
            false
        )));
    }

    /// **A finger darkens the box by 15 %**, and **the keyboard draws Apple's ring** round
    /// it, 3.5 pixels wide on the box grown by a pixel, the outline gone.
    #[test]
    fn pressed_and_focused_boxes_are_marked() {
        let theme = apple(false);
        let c = CupertinoCheckbox::new(false).on_toggle(Msg::Set);
        let pressed = Status {
            press_progress: 1.0,
            ..at_rest()
        };
        let boxes = rects(&painted(&c, pressed, &theme));
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[1].1, CupertinoColors::BLACK.with_alpha(0.15));

        let focused = Status {
            focus_progress: 1.0,
            ..at_rest()
        };
        let boxes = rects(&painted(&c, focused, &theme));
        assert_eq!(boxes[0].3, 0.0, "the keyboard's box has no outline");
        let (ring, fill, _, width, colour, corner) = boxes[1];
        assert_eq!(ring, Rect::new(12.25, 12.25, 19.5, 19.5));
        assert_eq!((fill, width, corner), (Color::TRANSPARENT, 3.5, 5.75));
        assert_eq!(
            colour,
            crate::cupertinobutton::focus_ring_color(Color::rgba8(0, 122, 255, 255))
        );
    }

    /// **Clicks ask for the next answer**: off → on, and with three answers on → partly on
    /// → off; a reader hears `mixed` for partly on.
    #[test]
    fn clicks_cycle_the_answers() {
        let c = CupertinoCheckbox::new(false).on_toggle(Msg::Set);
        assert_eq!(Widget::<Msg>::on_click(&c), Some(Msg::Set(true)));
        let c = CupertinoCheckbox::maybe(Some(true)).on_change(Msg::Maybe);
        assert_eq!(Widget::<Msg>::on_click(&c), Some(Msg::Maybe(None)));
        let c = CupertinoCheckbox::maybe(None).on_change(Msg::Maybe);
        assert_eq!(Widget::<Msg>::on_click(&c), Some(Msg::Maybe(Some(false))));
        let s = Widget::<Msg>::semantics(&c).unwrap();
        assert_eq!(s.role, frus_core::Role::CheckBox);
        assert_eq!(s.toggled, frus_core::Toggled::Mixed);
    }

    /// **The adaptive checkbox is Apple's on Apple's platforms and the other one
    /// elsewhere**, and a click on either sends the same message.
    #[test]
    fn the_adaptive_checkbox_follows_the_platform() {
        use crate::cupertinobutton::AllPrimitives;
        use crate::{build_ui, Runtime};
        use frus_core::Size;
        let box_side = |platform: TargetPlatform| {
            let theme = Theme::light().with_platform(platform);
            let c: AdaptiveCheckbox<Msg> = Checkbox::adaptive(false).on_toggle(Msg::Set);
            let ui = build_ui(&c, Size::new(200.0, 100.0), &Runtime::default(), &theme);
            let id = ui.hit(Point::new(7.0, 7.0)).expect("it is pressable");
            assert_eq!(ui.msg_for(id), Some(Msg::Set(true)));
            let all: Vec<Primitive> = ui.scene().all().into_iter().cloned().collect();
            rects(&all)
                .iter()
                .find(|r| r.3 > 0.0)
                .expect("an outlined box")
                .0
                .width
        };
        assert_eq!(box_side(TargetPlatform::Ios), EDGE);
        assert_eq!(box_side(TargetPlatform::MacOs), EDGE);
        assert_eq!(box_side(TargetPlatform::Android), 18.0);
        assert_eq!(box_side(TargetPlatform::Windows), 18.0);
    }
}

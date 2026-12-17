// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoSlider`]: the Apple-style slider (milestone 913). It has a hairline track,
//! two pixels high, coloured up to a white 28-pixel thumb. Only the thumb can be dragged:
//! a press elsewhere on the track does nothing, as on the platform.

use std::rc::Rc;

use frus_core::{BorderRadius, Color, Curve, Rect, Scene};
use frus_layout::{Dimension, Style};

use crate::cupertinocolors::CupertinoColors;
use crate::cupertinotheme::CupertinoTheme;
use crate::interaction::{Key, KeyResponse, Status};
use crate::theme::Theme;
use crate::widget::Widget;

/// The room left at each end of the track (`cupertino/slider.dart:352`).
const PADDING: f32 = 8.0;
/// The thumb's radius (`cupertino/thumb_painter.dart`).
const THUMB_R: f32 = 14.0;
/// The slider's box: as tall as the thumb and its room, 176 wide by default (`:353`).
const HEIGHT: f32 = 2.0 * (THUMB_R + PADDING);
const DEFAULT_WIDTH: f32 = 176.0;
/// The track: two pixels high, rounded by one.
const TRACK_H: f32 = 2.0;
/// How long a slider with divisions takes to move its thumb to a new value (`:355`).
const DISCRETE_SECONDS: f32 = 0.5;
/// One arrow's step without divisions, a tenth of the travel (`:357`).
const ADJUSTMENT_UNIT: f32 = 0.1;
/// The thin ring drawn half a pixel outside the thumb (`thumb_painter.dart`).
const THUMB_BORDER: Color = Color::rgba(0.0, 0.0, 0.0, 0x0A as f32 / 255.0);

/// The reference's `Curves.fastOutSlowIn`.
const FAST_OUT_SLOW_IN: Curve = Curve::Cubic {
    x1: 0.4,
    y1: 0.0,
    x2: 0.2,
    y2: 1.0,
};

/// The thumb's three shadows, `(alpha, dy, blur)`, from `CupertinoThumbPainter`.
const THUMB_SHADOWS: [(f32, f32, f32); 3] = [
    (0x26 as f32 / 255.0, 3.0, 8.0),
    (0x29 as f32 / 255.0, 1.0, 1.0),
    (0x1A as f32 / 255.0, 3.0, 1.0),
];

/// **An Apple-style slider** over a range, controlled: it shows the value it is given and
/// reports the value a drag asks for.
///
/// ```
/// use frus_widgets::CupertinoSlider;
///
/// #[derive(Clone)]
/// enum Msg { Volume(f32) }
/// let _volume: CupertinoSlider<Msg> = CupertinoSlider::new(0.4).on_change(Msg::Volume);
/// ```
///
/// The track is the system fill, and the part the thumb has covered takes the Apple-style
/// theme's primary colour. The thumb is white, with a soft shadow. A drag must start on the
/// thumb, and it moves the value by the distance dragged, so the thumb does not jump to the
/// finger. With [`divisions`](Self::divisions), the value snaps to steps and the thumb eases
/// to each one. Focused, the left and right arrows move it one step.
///
/// Without [`on_change`](Self::on_change), or with [`enabled(false)`](Self::enabled), it
/// still shows its value and does nothing.
pub struct CupertinoSlider<Msg = crate::callback::Callback> {
    value: f32,
    min: f32,
    max: f32,
    divisions: Option<usize>,
    width: f32,
    enabled: bool,
    active_color: Option<Color>,
    track_color: Option<Color>,
    thumb_color: Option<Color>,
    on_change: Option<Rc<dyn Fn(f32) -> Msg>>,
    on_change_start: Option<Rc<dyn Fn(f32) -> Msg>>,
    on_change_end: Option<Rc<dyn Fn(f32) -> Msg>>,
}

impl<Msg> CupertinoSlider<Msg> {
    /// A slider at `value`, over `0.0..=1.0` until [`range`](Self::range) says otherwise.
    pub fn new(value: f32) -> Self {
        Self {
            value,
            min: 0.0,
            max: 1.0,
            divisions: None,
            width: DEFAULT_WIDTH,
            enabled: true,
            active_color: None,
            track_color: None,
            thumb_color: None,
            on_change: None,
            on_change_start: None,
            on_change_end: None,
        }
    }

    /// The values at the two ends. The value given is held between them.
    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    /// Steps the value snaps to: `n` equal steps between the ends. The thumb eases to each
    /// new value instead of jumping.
    pub fn divisions(mut self, n: usize) -> Self {
        self.divisions = Some(n);
        self
    }

    /// The slider's width, 176 by default. The track runs inside it, 8 pixels in from each
    /// end.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(0.0);
        self
    }

    /// Whether it can be moved. Disabled, it still shows its value, is left out of the tab
    /// order and is announced as unavailable.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// The colour of the track the thumb has covered. The Apple-style theme's primary
    /// colour by default.
    pub fn active_color(mut self, color: Color) -> Self {
        self.active_color = Some(color);
        self
    }

    /// The colour of the rest of the track. The system fill by default.
    pub fn track_color(mut self, color: Color) -> Self {
        self.track_color = Some(color);
        self
    }

    /// The thumb's colour, white by default.
    pub fn thumb_color(mut self, color: Color) -> Self {
        self.thumb_color = Some(color);
        self
    }

    /// What each move sends, made from the value it asks for.
    pub fn on_change<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_change: impl Fn(f32) -> R + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(crate::callback::handler1(on_change)));
        self
    }

    /// What a drag sends when it starts, made from the value as it was.
    pub fn on_change_start<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_change_start: impl Fn(f32) -> R + 'static,
    ) -> Self {
        self.on_change_start = Some(Rc::new(crate::callback::handler1(on_change_start)));
        self
    }

    /// What a drag sends when it is let go, made from the value it ended on.
    pub fn on_change_end<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_change_end: impl Fn(f32) -> R + 'static,
    ) -> Self {
        self.on_change_end = Some(Rc::new(crate::callback::handler1(on_change_end)));
        self
    }

    fn is_enabled(&self) -> bool {
        self.enabled && self.on_change.is_some()
    }

    fn discrete(&self) -> bool {
        self.divisions.is_some_and(|n| n > 0)
    }

    /// Where the value sits along the travel, `0..=1`. An empty range pins it at the start.
    fn fraction(&self) -> f32 {
        let span = self.max - self.min;
        if span <= 0.0 {
            0.0
        } else {
            ((self.value.clamp(self.min, self.max) - self.min) / span).clamp(0.0, 1.0)
        }
    }

    /// Snaps a fraction to the nearest step, if there are steps.
    fn snap(&self, fraction: f32) -> f32 {
        match self.divisions {
            Some(n) if n > 0 => (fraction * n as f32).round() / n as f32,
            _ => fraction,
        }
    }

    /// The value a fraction of the travel stands for, snapped.
    fn at(&self, fraction: f32) -> f32 {
        let f = self.snap(fraction.clamp(0.0, 1.0));
        if f >= 1.0 {
            self.max
        } else {
            self.min + f * (self.max - self.min)
        }
    }

    /// One arrow's step, as a fraction of the travel.
    fn step(&self) -> f32 {
        match self.divisions {
            Some(n) if n > 0 => 1.0 / n as f32,
            _ => ADJUSTMENT_UNIT,
        }
    }

    fn active(&self, theme: &Theme) -> Color {
        self.active_color
            .unwrap_or_else(|| CupertinoTheme::of(theme).primary_color)
    }

    fn track(&self, theme: &Theme) -> Color {
        self.track_color
            .unwrap_or_else(|| CupertinoColors::SYSTEM_FILL.resolve(theme))
    }
}

/// The thumb's centre for a slider painted in `bounds`, `place` of the way along from the
/// start edge: from 22 pixels in at one end to 22 in at the other.
fn thumb_centre(bounds: Rect, place: f32, rtl: bool) -> f32 {
    let visual = if rtl { 1.0 - place } else { place };
    let from = bounds.x + PADDING + THUMB_R;
    let to = bounds.x + bounds.width - PADDING - THUMB_R;
    from + (to - from) * visual.clamp(0.0, 1.0)
}

impl<Msg> Widget<Msg> for CupertinoSlider<Msg> {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(self.width),
            height: Dimension::Length(HEIGHT),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoSlider"
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let o = status.opacity;
        let rtl = theme.direction.is_rtl();
        let place = status.value.clamp(0.0, 1.0);
        let cx = thumb_centre(bounds, place, rtl);
        let cy = bounds.y + bounds.height * 0.5;
        let left = bounds.x + PADDING;
        let right = bounds.x + bounds.width - PADDING;
        let top = cy - TRACK_H * 0.5;

        // The covered part runs from the start edge to the thumb: from the left, or from the
        // right when the text reads right to left.
        let (left_colour, right_colour) = if rtl {
            (self.track(theme), self.active(theme))
        } else {
            (self.active(theme), self.track(theme))
        };
        if cx > left {
            scene.draw_rect(
                Rect::new(left, top, cx - left, TRACK_H),
                left_colour.fade(o),
                TRACK_H * 0.5,
                0.0,
                Color::TRANSPARENT,
            );
        }
        if right > cx {
            scene.draw_rect(
                Rect::new(cx, top, right - cx, TRACK_H),
                right_colour.fade(o),
                TRACK_H * 0.5,
                0.0,
                Color::TRANSPARENT,
            );
        }

        // The thumb: its three shadows, a hairline ring, then the thumb itself.
        let thumb = Rect::new(cx - THUMB_R, cy - THUMB_R, 2.0 * THUMB_R, 2.0 * THUMB_R);
        for (alpha, dy, blur) in THUMB_SHADOWS {
            scene.shadow(
                Rect::new(
                    thumb.x - blur,
                    thumb.y + dy - blur,
                    thumb.width + 2.0 * blur,
                    thumb.height + 2.0 * blur,
                ),
                Color::rgba(0.0, 0.0, 0.0, alpha * o),
                BorderRadius::uniform(THUMB_R + blur),
                blur,
            );
        }
        scene.draw_rect(
            Rect::new(
                thumb.x - 0.5,
                thumb.y - 0.5,
                thumb.width + 1.0,
                thumb.height + 1.0,
            ),
            THUMB_BORDER.fade(o),
            THUMB_R + 0.5,
            0.0,
            Color::TRANSPARENT,
        );
        scene.draw_rect(
            thumb,
            self.thumb_color.unwrap_or(CupertinoColors::WHITE).fade(o),
            THUMB_R,
            0.0,
            Color::TRANSPARENT,
        );
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// The value, as a percentage of the travel, which is what the platform's reader says.
    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        let held = self.value.clamp(self.min, self.max);
        let semantics = frus_core::SemanticsProperties::new(frus_core::Role::Slider)
            .value(format!("{}%", (self.fraction() * 100.0).round()))
            .range(self.min, held, self.max);
        Some(if self.is_enabled() {
            semantics
        } else {
            semantics.disabled(true)
        })
    }

    /// Where the thumb is drawn: straight at the value, or eased to it over half a second
    /// when the slider has divisions.
    fn anim_target(&self) -> Option<f32> {
        Some(self.fraction())
    }

    fn anim_duration(&self) -> f32 {
        if self.discrete() {
            DISCRETE_SECONDS
        } else {
            0.0
        }
    }

    fn anim_curve(&self) -> Curve {
        FAST_OUT_SLOW_IN
    }

    fn draggable(&self) -> bool {
        self.is_enabled()
    }

    /// The travel runs between the thumb's two end places, 22 pixels in from each end, and
    /// from the right in a right-to-left reading direction. A drag must start within 22
    /// pixels of the thumb's centre, and moves the value by the distance dragged.
    fn drag_track(&self) -> crate::widget::DragTrack {
        crate::widget::DragTrack {
            inset: PADDING + THUMB_R,
            mirrored: true,
            mode: crate::widget::DragMode::SlideThumb {
                origin: self.fraction(),
                radius: PADDING + THUMB_R,
            },
        }
    }

    fn on_drag(&self, fraction: f32) -> Option<Msg> {
        if !self.is_enabled() {
            return None;
        }
        self.on_change.as_ref().map(|make| make(self.at(fraction)))
    }

    fn on_drag_start(&self, _fraction: f32) -> Option<Msg> {
        if !self.is_enabled() {
            return None;
        }
        let before = self.at(self.fraction());
        self.on_change_start.as_ref().map(|make| make(before))
    }

    fn on_drag_end(&self, fraction: f32) -> Option<Msg> {
        if !self.is_enabled() {
            return None;
        }
        self.on_change_end
            .as_ref()
            .map(|make| make(self.at(fraction)))
    }

    fn focusable(&self) -> bool {
        self.is_enabled()
    }

    /// Left and right move it one step (a division, or a tenth of the travel); Home and End
    /// take it to the ends.
    fn on_key(&self, key: &Key) -> KeyResponse<Msg> {
        if !self.is_enabled() {
            return KeyResponse::Ignored;
        }
        let delta = match key {
            Key::Left { .. } => -self.step(),
            Key::Right { .. } => self.step(),
            Key::Home { .. } => -2.0,
            Key::End { .. } => 2.0,
            _ => return KeyResponse::Ignored,
        };
        let moved = self.at(self.fraction() + delta);
        KeyResponse::Handled(self.on_change.as_ref().map(|make| make(moved)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cupertinobutton::AllPrimitives;
    use crate::{build_ui, Runtime, Ui};
    use frus_core::{Primitive, Size, TextDirection};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Value(f32),
        Start(f32),
        End(f32),
    }

    fn lay(root: &dyn Widget<Msg>, theme: &Theme) -> Ui<Msg> {
        build_ui(root, Size::new(400.0, 200.0), &Runtime::default(), theme)
    }

    /// Where the track ends on the right.
    fn track_end(ui: &Ui<Msg>) -> f32 {
        rects(ui)
            .into_iter()
            .filter(|(r, _)| r.height == TRACK_H)
            .map(|(r, _)| r.x + r.width)
            .fold(0.0, f32::max)
    }

    /// Every sharp rectangle painted, with its colour.
    fn rects(ui: &Ui<Msg>) -> Vec<(Rect, Color)> {
        ui.scene()
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Rect {
                    rect, color, blur, ..
                } if *blur == 0.0 => Some((*rect, *color)),
                _ => None,
            })
            .collect()
    }

    fn thumb(ui: &Ui<Msg>) -> Rect {
        rects(ui)
            .into_iter()
            .find(|(r, _)| r.width == 2.0 * THUMB_R)
            .map(|(r, _)| r)
            .expect("a thumb")
    }

    #[test]
    fn the_slider_is_the_platform_s_size() {
        let theme = Theme::light();
        let s: CupertinoSlider<Msg> = CupertinoSlider::new(0.5);
        let ui = lay(&s, &theme);
        // A 176 × 44 box: the track ends 8 in from its right, the thumb is centred
        // vertically, half way along a travel from 22 to 154.
        assert_eq!(track_end(&ui), 168.0);
        let t = thumb(&ui);
        assert_eq!((t.x + THUMB_R, t.y + THUMB_R), (88.0, 22.0));

        let wide: CupertinoSlider<Msg> = CupertinoSlider::new(0.0).width(300.0);
        let ui = lay(&wide, &theme);
        assert_eq!(track_end(&ui), 292.0);
        assert_eq!(thumb(&ui).x + THUMB_R, 22.0);
    }

    #[test]
    fn the_track_is_coloured_up_to_the_thumb() {
        let theme = Theme::light();
        let s: CupertinoSlider<Msg> = CupertinoSlider::new(0.25);
        let ui = lay(&s, &theme);
        let primary = CupertinoTheme::of(&theme).primary_color;
        let fill = CupertinoColors::SYSTEM_FILL.resolve(&theme);
        let track: Vec<_> = rects(&ui)
            .into_iter()
            .filter(|(r, _)| r.height == TRACK_H)
            .collect();
        assert_eq!(track.len(), 2, "{track:?}");
        // 22 + 0.25 * 132 = 55.
        assert_eq!(track[0], (Rect::new(8.0, 21.0, 47.0, 2.0), primary));
        assert_eq!(track[1], (Rect::new(55.0, 21.0, 113.0, 2.0), fill));

        // At the start, no covered part at all is drawn past the padding.
        let custom: CupertinoSlider<Msg> = CupertinoSlider::new(0.25)
            .active_color(Color::rgb(1.0, 0.0, 0.0))
            .track_color(Color::rgb(0.0, 0.0, 1.0))
            .thumb_color(Color::rgb(0.0, 1.0, 0.0));
        let ui = lay(&custom, &theme);
        let all = rects(&ui);
        assert!(all.contains(&(Rect::new(8.0, 21.0, 47.0, 2.0), Color::rgb(1.0, 0.0, 0.0))));
        assert!(all.contains(&(Rect::new(55.0, 21.0, 113.0, 2.0), Color::rgb(0.0, 0.0, 1.0))));
        assert!(all.contains(&(thumb(&ui), Color::rgb(0.0, 1.0, 0.0))));
    }

    #[test]
    fn right_to_left_runs_from_the_right() {
        let mut theme = Theme::light();
        theme.direction = TextDirection::Rtl;
        let s: CupertinoSlider<Msg> = CupertinoSlider::new(0.25);
        let ui = lay(&s, &theme);
        assert_eq!(thumb(&ui).x + THUMB_R, 154.0 - 33.0);
        let primary = CupertinoTheme::of(&theme).primary_color;
        let covered = rects(&ui)
            .into_iter()
            .find(|(r, c)| r.height == TRACK_H && *c == primary)
            .expect("the covered part");
        assert_eq!(covered.0.x + covered.0.width, 168.0);
    }

    #[test]
    fn the_thumb_has_its_shadows_and_ring() {
        let theme = Theme::light();
        let s: CupertinoSlider<Msg> = CupertinoSlider::new(0.5);
        let ui = lay(&s, &theme);
        let shadows = ui
            .scene()
            .all()
            .into_iter()
            .filter(|p| matches!(p, Primitive::Rect { blur, .. } if *blur > 0.0))
            .count();
        assert_eq!(shadows, 3);
        let t = thumb(&ui);
        assert!(rects(&ui).contains(&(
            Rect::new(t.x - 0.5, t.y - 0.5, t.width + 1.0, t.height + 1.0),
            THUMB_BORDER
        )));
        assert!(rects(&ui).contains(&(t, CupertinoColors::WHITE)));
    }

    #[test]
    fn a_drag_starts_only_on_the_thumb_and_moves_by_its_length() {
        let s: CupertinoSlider<Msg> = CupertinoSlider::new(0.5).on_change(Msg::Value);
        let track = s.drag_track();
        let rect = Rect::new(0.0, 0.0, 176.0, 44.0);
        // The thumb is at 88: a press 20 off still takes it, 30 off does not.
        assert!(track.engages(rect, 108.0, false));
        assert!(!track.engages(rect, 118.0, false));
        assert!(!track.engages(rect, 20.0, false));
        // Pressed 10 right of the centre and moved 33 right: a quarter of the 132 travel.
        assert_eq!(track.value_at(rect, 98.0, 98.0, false, false), None);
        let moved = track.value_at(rect, 98.0, 131.0, true, false).unwrap();
        assert!((moved - 0.75).abs() < 1e-5, "{moved}");
        // Mirrored in right to left: the same movement goes down.
        let moved = track.value_at(rect, 78.0, 111.0, true, true).unwrap();
        assert!((moved - 0.25).abs() < 1e-5, "{moved}");
    }

    #[test]
    fn values_are_in_the_range_and_snap_to_divisions() {
        let s: CupertinoSlider<Msg> = CupertinoSlider::new(30.0)
            .range(10.0, 50.0)
            .divisions(4)
            .on_change(Msg::Value)
            .on_change_start(Msg::Start)
            .on_change_end(Msg::End);
        assert_eq!(Widget::on_drag(&s, 0.6), Some(Msg::Value(30.0)));
        assert_eq!(Widget::on_drag(&s, 0.65), Some(Msg::Value(40.0)));
        assert_eq!(Widget::on_drag(&s, 1.4), Some(Msg::Value(50.0)));
        assert_eq!(Widget::on_drag_start(&s, 0.9), Some(Msg::Start(30.0)));
        assert_eq!(Widget::on_drag_end(&s, 0.1), Some(Msg::End(10.0)));
        // The thumb eases to a division's value; a continuous slider jumps.
        assert_eq!(Widget::<Msg>::anim_target(&s), Some(0.5));
        assert_eq!(Widget::<Msg>::anim_duration(&s), DISCRETE_SECONDS);
        let continuous: CupertinoSlider<Msg> = CupertinoSlider::new(0.3);
        assert_eq!(Widget::<Msg>::anim_duration(&continuous), 0.0);
    }

    #[test]
    fn arrows_move_it_a_step() {
        let s: CupertinoSlider<Msg> = CupertinoSlider::new(0.5).on_change(Msg::Value);
        let right = Key::Right {
            shift: false,
            word: false,
        };
        let KeyResponse::Handled(Some(Msg::Value(v))) = s.on_key(&right) else {
            panic!("not handled");
        };
        assert!((v - 0.6).abs() < 1e-5);
        let stepped: CupertinoSlider<Msg> =
            CupertinoSlider::new(0.5).divisions(4).on_change(Msg::Value);
        assert_eq!(
            stepped.on_key(&Key::End {
                shift: false,
                doc: false
            }),
            KeyResponse::Handled(Some(Msg::Value(1.0)))
        );
    }

    #[test]
    fn without_a_handler_it_shows_its_value_and_does_nothing() {
        let theme = Theme::light();
        let dead: CupertinoSlider<Msg> = CupertinoSlider::new(0.5);
        assert!(!Widget::<Msg>::draggable(&dead));
        assert!(!Widget::<Msg>::focusable(&dead));
        let sem = Widget::<Msg>::semantics(&dead).unwrap();
        assert!(sem.disabled);
        assert_eq!(sem.value.as_deref(), Some("50%"));
        let off: CupertinoSlider<Msg> = CupertinoSlider::new(0.5)
            .on_change(Msg::Value)
            .enabled(false);
        assert!(!Widget::<Msg>::draggable(&off));
        assert_eq!(Widget::on_drag(&off, 0.2), None);
        // Still drawn in full.
        let ui = lay(&off, &theme);
        assert!(rects(&ui).contains(&(thumb(&ui), CupertinoColors::WHITE)));
    }
}

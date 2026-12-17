// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoSlidingSegmentedControl`]: the Apple-style segmented control (milestone 920) —
//! a grey rounded track with a white thumb under the chosen segment, which slides to the
//! next one chosen and can be dragged along the track.

use std::cell::Cell;
use std::rc::Rc;

use frus_core::{
    BorderRadius, Color, Curve, FontWeight, Insets, Rect, Scene, TextAlign, TextStyle,
};
use frus_layout::{Align, Dimension, FlexDirection, Justify, Style};

use crate::cupertinocolors::{CupertinoColors, CupertinoDynamicColor};
use crate::interaction::Status;
use crate::lazy::Lazy;
use crate::theme::Theme;
use crate::widget::Widget;
use crate::widgettheme::DefaultTextStyle;

/// The room between the track's edge and the segments (`sliding_segmented_control.dart:384`).
const PADDING: Insets = Insets::symmetric(3.0, 2.0);
/// The track's corners (`:28`) and the thumb's (`:31`).
const CORNER_RADIUS: f32 = 9.0;
const THUMB_RADIUS: f32 = 7.0;
/// How far the thumb reaches past its segment on either side (`:34`).
const THUMB_INSET: f32 = 1.0;
/// The shortest a segment is (`:37`).
const MIN_HEIGHT: f32 = 28.0;
/// The hairlines between segments: their colour, width, and how far short of the top and
/// the bottom they stop (`:39`, `:47`, `:48`).
const SEPARATOR_COLOR: Color = Color::from_argb_u32(0x4D8E8E93);
const SEPARATOR_WIDTH: f32 = 1.0;
const SEPARATOR_INSET: f32 = 5.0;
/// The least room either side of a segment's content (`:61`).
const SEGMENT_PADDING: f32 = 10.0;
/// A pressed segment's content fades to this (`:74`).
const PRESSED_OPACITY: f32 = 0.2;
/// The labels' type: 13 points, medium, and semibold on the chosen segment (`:64-71`).
const FONT_SIZE: f32 = 13.0;
/// A disabled segment's label (`:77`).
const DISABLED_COLOR: Color = Color::from_argb_u32(0x737A7A7A);
/// The thumb shrinks to this while a finger holds it (`:80`).
const HELD_THUMB_SCALE: f32 = 0.95;
/// The thumb: white, and a dark grey in the dark (`:87`).
const THUMB_COLOR: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0xFFFFFFFF),
    Color::from_argb_u32(0xFF636366),
);
/// The thumb's two shadows, 3 points down, and the faint outline round it (`:1486-1500`).
const THUMB_SHADOWS: [(u32, f32); 2] = [(0x1F, 8.0), (0x0A, 1.0)];
const THUMB_SHADOW_DY: f32 = 3.0;
const THUMB_OUTLINE: Color = Color::from_argb_u32(0x0A000000);

/// The thumb's spring (`:93`): a mass of 1, a stiffness of 503.551 and a damping of
/// 44.8799 — critically damped, with a natural frequency of √503.551 ≈ 22.44 per second.
/// Run over [`SLIDE_SECONDS`], that is a critical spring of 22.44 × 0.35.
const SPRING_OMEGA: f32 = 22.44;
const SLIDE_SECONDS: f32 = 0.35;

/// What a [`CupertinoSlidingSegmentedControl`] was told, until it is laid out.
struct Parts<Msg> {
    selected: Option<usize>,
    labels: Vec<Box<dyn Widget<Msg>>>,
    disabled: Vec<usize>,
    on_changed: Option<Rc<dyn Fn(usize) -> Msg>>,
    thumb_color: Option<Color>,
    background_color: Option<Color>,
    padding: Insets,
    momentary: bool,
}

/// **An Apple-style segmented control**, controlled: a grey rounded track whose segments sit
/// side by side, equally wide, a white thumb under the chosen one.
///
/// ```
/// use frus_widgets::{CupertinoSlidingSegmentedControl, Text};
///
/// #[derive(Clone)]
/// enum Msg { Sky(usize) }
/// let _sky: CupertinoSlidingSegmentedControl<Msg> =
///     CupertinoSlidingSegmentedControl::new(Some(0))
///         .segment(Text::new("Midnight"))
///         .segment(Text::new("Viridian"))
///         .segment(Text::new("Cerulean"))
///         .on_value_changed(Msg::Sky);
/// ```
///
/// A tap on another segment sends its index; the thumb slides there on a spring once the
/// application passes the index back. A drag carries the thumb from segment to segment
/// under the finger — shrunk a little while it is held — and letting go sends the segment
/// it rests on. The hairlines between segments fade out beside the thumb.
///
/// Every segment is as wide as the widest one's content and 10 points either side, and at
/// least 28 tall; handed a width, the control spreads its segments across it. The labels
/// are 13 points, medium, semibold on the chosen one.
pub struct CupertinoSlidingSegmentedControl<Msg = crate::callback::Callback> {
    inner: Lazy<Parts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoSlidingSegmentedControl<Msg> {
    /// A control whose thumb is under the segment `selected` — none when `None`. Segments
    /// are counted from 0, in the order [`segment`](Self::segment) adds them.
    pub fn new(selected: Option<usize>) -> Self {
        Self {
            inner: Lazy::new(
                Parts {
                    selected,
                    labels: Vec::new(),
                    disabled: Vec::new(),
                    on_changed: None,
                    thumb_color: None,
                    background_color: None,
                    padding: PADDING,
                    momentary: false,
                },
                build,
            ),
        }
    }

    /// Adds a segment showing `label` — a text, an icon, a row of both. A control has at
    /// least two.
    pub fn segment(mut self, label: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().labels.push(Box::new(label));
        self
    }

    /// What choosing a segment sends, made from its index. Without it the control shows its
    /// choice and takes none.
    pub fn on_value_changed<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_changed: impl Fn(usize) -> R + 'static,
    ) -> Self {
        self.inner.parts_mut().on_changed = Some(Rc::new(crate::callback::handler1(on_changed)));
        self
    }

    /// The segments that cannot be chosen: their labels greyed, a tap or a drag onto them
    /// ignored.
    pub fn disabled_segments(mut self, segments: impl IntoIterator<Item = usize>) -> Self {
        self.inner.parts_mut().disabled.extend(segments);
        self
    }

    /// The thumb's colour. White, and a dark grey in the dark, by default.
    pub fn thumb_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().thumb_color = Some(color);
        self
    }

    /// The track's colour. The tertiary system fill by default.
    pub fn background_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().background_color = Some(color);
        self
    }

    /// The room between the track's edge and the segments: 3 points either side and 2
    /// above and below by default.
    pub fn padding(mut self, padding: Insets) -> Self {
        self.inner.parts_mut().padding = padding;
        self
    }

    /// Whether the control is **momentary**: a tap sends its segment and no thumb stays
    /// under it, for segments that are actions rather than a choice.
    pub fn momentary(mut self, momentary: bool) -> Self {
        self.inner.parts_mut().momentary = momentary;
        self
    }
}

crate::composite::composite_widget!(CupertinoSlidingSegmentedControl);

fn build<Msg: Clone + 'static>(parts: Parts<Msg>) -> Box<dyn Widget<Msg>> {
    let count = parts.labels.len();
    let shown = if parts.momentary {
        None
    } else {
        parts.selected
    };
    let disabled: Vec<bool> = (0..count).map(|i| parts.disabled.contains(&i)).collect();
    let segments = parts
        .labels
        .into_iter()
        .enumerate()
        .map(|(index, label)| {
            let enabled = !disabled[index];
            let chosen = shown == Some(index);
            let label = Label {
                enabled,
                chosen,
                children: vec![label],
            };
            Box::new(Segment {
                index,
                count,
                enabled,
                chosen,
                on_changed: parts.on_changed.clone(),
                children: vec![Box::new(label) as Box<dyn Widget<Msg>>],
            }) as Box<dyn Widget<Msg>>
        })
        .collect();
    Box::new(Track {
        selected: shown,
        disabled,
        on_changed: parts.on_changed,
        thumb_color: parts.thumb_color,
        background_color: parts.background_color,
        padding: parts.padding,
        children: segments,
        width: Cell::new(0.0),
    })
}

/// Where the segments lie across a track painted `width` wide: the first one's left edge
/// and the distance from one segment's left edge to the next's.
fn pitch(width: f32, padding: Insets, count: usize) -> (f32, f32, f32) {
    let n = count.max(1) as f32;
    let inner = (width - padding.left - padding.right).max(0.0);
    let segment = ((inner - SEPARATOR_WIDTH * (n - 1.0)) / n).max(0.0);
    (padding.left, segment, segment + SEPARATOR_WIDTH)
}

/// A segment's label: laid out **semibold** whether it is chosen or not, and painted
/// medium, centred in that room, when it is not (`:224-232`). Its box is then the same
/// chosen or not, so choosing another segment never widens the control or moves what is
/// beside it.
struct Label<Msg> {
    enabled: bool,
    chosen: bool,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> Label<Msg> {
    /// The inherited theme with the labels' type over it, in `weight`.
    fn typed(&self, inherited: &Theme, weight: FontWeight, align: Option<TextAlign>) -> Theme {
        let mut t = inherited.clone();
        let color = if self.enabled {
            CupertinoColors::LABEL.resolve(&t)
        } else {
            DISABLED_COLOR
        };
        let style = TextStyle::NONE.size(FONT_SIZE).weight(weight).color(color);
        let mut text = DefaultTextStyle::from_text_style(style);
        text.align = align.or(text.align);
        t.widgets.text = t.widgets.text.merge(text);
        t
    }
}

impl<Msg> Widget<Msg> for Label<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Row,
            justify: Justify::Center,
            align: Align::Center,
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn theme_override(&self, inherited: &Theme) -> Option<Box<Theme>> {
        Some(Box::new(self.typed(inherited, FontWeight::SemiBold, None)))
    }

    fn paint_theme_override(&self, laid_out: &Theme) -> Option<Box<Theme>> {
        (!self.chosen)
            .then(|| Box::new(self.typed(laid_out, FontWeight::Medium, Some(TextAlign::Center))))
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoSlidingSegmentLabel"
    }
}

/// The track: the grey fill, the hairlines and the thumb, under its segments.
struct Track<Msg> {
    selected: Option<usize>,
    disabled: Vec<bool>,
    on_changed: Option<Rc<dyn Fn(usize) -> Msg>>,
    thumb_color: Option<Color>,
    background_color: Option<Color>,
    padding: Insets,
    children: Vec<Box<dyn Widget<Msg>>>,
    /// How wide the track's last paint found it: a drag reports where the finger is, and
    /// only the width says which segment that is.
    width: Cell<f32>,
}

impl<Msg> Track<Msg> {
    fn count(&self) -> usize {
        self.children.len()
    }

    /// The segment nearest `x`, in the track's own coordinates: counted from the right in
    /// a right-to-left reading direction.
    fn segment_at(&self, x: f32, rtl: bool) -> usize {
        let count = self.count();
        let (start, _, step) = pitch(self.width.get(), self.padding, count);
        let visual = if step > 0.0 {
            ((x - start + SEPARATOR_WIDTH * 0.5) / step).floor()
        } else {
            0.0
        };
        let visual = (visual.max(0.0) as usize).min(count.saturating_sub(1));
        if rtl {
            count - 1 - visual
        } else {
            visual
        }
    }

    fn takes(&self, segment: usize) -> bool {
        self.on_changed.is_some() && !self.disabled.get(segment).copied().unwrap_or(true)
    }

    /// The thumb's box, `place` segments along (fractional while it slides), `scale` of its
    /// size; the end segments shrink towards the track's edge.
    fn thumb(&self, bounds: Rect, place: f32, scale: f32) -> Rect {
        let count = self.count();
        let (start, segment, step) = pitch(bounds.width, self.padding, count);
        let x = bounds.x + start + place * step - THUMB_INSET;
        let y = bounds.y + self.padding.top;
        let height = (bounds.height - self.padding.top - self.padding.bottom).max(0.0);
        let width = segment + 2.0 * THUMB_INSET;
        let nearest = place.round() as usize;
        let shift = if nearest == 0 {
            -(width - width * scale) * 0.5
        } else if nearest + 1 == count {
            (width - width * scale) * 0.5
        } else {
            0.0
        };
        let (w, h) = (width * scale, height * scale);
        let (cx, cy) = (x + width * 0.5 + shift, y + height * 0.5);
        Rect::new(cx - w * 0.5, cy - h * 0.5, w, h)
    }
}

impl<Msg> Widget<Msg> for Track<Msg> {
    fn style(&self) -> Style {
        Style {
            grid_columns: Some(self.count().max(1)),
            column_gap: Some(SEPARATOR_WIDTH),
            padding: self.padding,
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        self.width.set(bounds.width);
        let o = status.opacity;
        let count = self.count();
        let rtl = theme.direction == frus_core::TextDirection::Rtl;
        let background = self
            .background_color
            .unwrap_or_else(|| CupertinoColors::TERTIARY_SYSTEM_FILL.resolve(theme));
        scene.draw_rect(
            bounds,
            background.fade(o),
            CORNER_RADIUS,
            0.0,
            Color::TRANSPARENT,
        );

        // Where the thumb is, in segments from the left edge: the animated value, which a
        // drag holds where the finger puts it.
        let last = count.saturating_sub(1) as f32;
        let place = self.selected.map(|_| {
            let p = status.value.clamp(0.0, last);
            if rtl {
                last - p
            } else {
                p
            }
        });

        // The hairlines, faded out beside the thumb.
        let (start, segment, step) = pitch(bounds.width, self.padding, count);
        let top = bounds.y + self.padding.top + SEPARATOR_INSET;
        let height =
            (bounds.height - self.padding.top - self.padding.bottom - 2.0 * SEPARATOR_INSET)
                .max(0.0);
        for k in 1..count {
            let shown = match place {
                Some(p) => ((p - (k - 1) as f32).abs())
                    .min((p - k as f32).abs())
                    .clamp(0.0, 1.0),
                None => 1.0,
            };
            if shown <= 0.0 {
                continue;
            }
            let x = bounds.x + start + (k - 1) as f32 * step + segment;
            scene.draw_rect(
                Rect::new(x, top, SEPARATOR_WIDTH, height),
                SEPARATOR_COLOR.fade(o * shown),
                0.0,
                0.0,
                Color::TRANSPARENT,
            );
        }

        let Some(place) = place else {
            return;
        };
        let scale = if status.value_placed {
            HELD_THUMB_SCALE
        } else {
            1.0
        };
        let thumb = self.thumb(bounds, place, scale);
        for (alpha, blur) in THUMB_SHADOWS {
            let shape = Rect::new(
                thumb.x,
                thumb.y + THUMB_SHADOW_DY,
                thumb.width,
                thumb.height,
            );
            scene.shadow(
                Rect::new(
                    shape.x - blur,
                    shape.y - blur,
                    shape.width + 2.0 * blur,
                    shape.height + 2.0 * blur,
                ),
                Color::rgba(0.0, 0.0, 0.0, alpha as f32 / 255.0 * o),
                BorderRadius::uniform(THUMB_RADIUS + blur),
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
            THUMB_OUTLINE.fade(o),
            THUMB_RADIUS + 0.5,
            0.0,
            Color::TRANSPARENT,
        );
        let fill = self
            .thumb_color
            .unwrap_or_else(|| THUMB_COLOR.resolve(theme));
        scene.draw_rect(thumb, fill.fade(o), THUMB_RADIUS, 0.0, Color::TRANSPARENT);
    }

    /// The segments take the taps.
    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// A drag moves the thumb, so only a control with a thumb and somewhere to send the
    /// choice takes one.
    fn pan_axis(&self) -> Option<crate::PanAxis> {
        (self.on_changed.is_some() && self.selected.is_some()).then_some(crate::PanAxis::Horizontal)
    }

    /// The thumb goes to the segment under the finger, and stays where it is over a
    /// disabled one.
    fn pan_value(&self, event: crate::PanEvent, value: f32, rtl: bool) -> Option<f32> {
        let at = match event {
            crate::PanEvent::Start { local } | crate::PanEvent::Update { local, .. } => local,
            crate::PanEvent::End { .. } => return None,
        };
        let segment = self.segment_at(at.x, rtl);
        Some(if self.takes(segment) {
            segment as f32
        } else {
            value
        })
    }

    /// Let go, the thumb's segment is the choice.
    fn on_value_release(&self, value: f32) -> Option<Msg> {
        let segment = value.round().max(0.0) as usize;
        if Some(segment) == self.selected || !self.takes(segment) {
            return None;
        }
        self.on_changed.as_ref().map(|make| make(segment))
    }

    /// A group of choices: each segment answers for itself.
    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        Some(frus_core::SemanticsProperties::new(frus_core::Role::Group))
    }

    fn anim_target(&self) -> Option<f32> {
        Some(self.selected.unwrap_or(0) as f32)
    }

    fn anim_duration(&self) -> f32 {
        SLIDE_SECONDS
    }

    fn anim_curve(&self) -> Curve {
        Curve::CriticalSpring {
            omega: SPRING_OMEGA * SLIDE_SECONDS,
        }
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoSlidingSegmentedControl"
    }
}

/// One segment: its label in the middle, at least 10 points either side and 28 tall.
struct Segment<Msg> {
    index: usize,
    count: usize,
    enabled: bool,
    chosen: bool,
    on_changed: Option<Rc<dyn Fn(usize) -> Msg>>,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> Segment<Msg> {
    fn live(&self) -> bool {
        self.enabled && self.on_changed.is_some()
    }
}

impl<Msg> Widget<Msg> for Segment<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Row,
            justify: Justify::Center,
            align: Align::Center,
            min_height: Dimension::Length(MIN_HEIGHT),
            padding: Insets::symmetric(SEGMENT_PADDING, 0.0),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    /// A tap on another segment chooses it; one on the chosen segment says nothing.
    fn on_click(&self) -> Option<Msg> {
        if !self.enabled || self.chosen {
            return None;
        }
        self.on_changed.as_ref().map(|make| make(self.index))
    }

    /// Held, another segment's label fades, as the reference's does.
    fn pressed_opacity(&self) -> Option<f32> {
        (self.live() && !self.chosen).then_some(PRESSED_OPACITY)
    }

    fn focusable(&self) -> bool {
        self.enabled && self.on_changed.is_some()
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        let semantics = frus_core::SemanticsProperties::new(frus_core::Role::RadioButton)
            .toggled(self.chosen)
            .position(self.index + 1, self.count);
        Some(if self.enabled && self.on_changed.is_some() {
            semantics.clickable()
        } else {
            semantics.disabled(true)
        })
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoSlidingSegment"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cupertinobutton::AllPrimitives;
    use crate::{build_ui, Runtime, Text, Ui};
    use frus_core::{Point, Primitive, Size};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Pick(usize),
    }

    const W: f32 = 300.0;
    const H: f32 = 32.0;

    fn control(selected: Option<usize>) -> CupertinoSlidingSegmentedControl<Msg> {
        CupertinoSlidingSegmentedControl::new(selected)
            .segment(Text::new("Day"))
            .segment(Text::new("Week"))
            .segment(Text::new("Month"))
            .on_value_changed(Msg::Pick)
    }

    /// The control stretched across a 300-point column, as a column that stretches its
    /// children hands it the width.
    fn lay(root: CupertinoSlidingSegmentedControl<Msg>, theme: &Theme) -> Ui<Msg> {
        let sized = crate::Flex::column()
            .width(W)
            .height(H)
            .align(Align::Stretch)
            .child(root);
        build_ui(&sized, Size::new(W, H), &Runtime::default(), theme)
    }

    /// Every sharp rectangle painted, with its colour: the shadows left out.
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

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    /// The segments' width on a 300-point track: 294 inside the padding, two hairlines.
    const SEGMENT: f32 = (W - 6.0 - 2.0) / 3.0;

    /// **The thumb sits under the chosen segment, a point wider either side**, as tall as
    /// the segments, white on the tertiary fill, with the faint outline under it.
    #[test]
    fn the_thumb_sits_under_the_chosen_segment() {
        let theme = Theme::light();
        let painted = rects(&lay(control(Some(1)), &theme));
        let (track, fill) = painted[0];
        assert_eq!(track, Rect::new(0.0, 0.0, W, H));
        assert_eq!(fill, CupertinoColors::TERTIARY_SYSTEM_FILL.resolve(&theme));
        let (thumb, white) = *painted.last().expect("the thumb");
        assert_eq!(white, CupertinoColors::WHITE);
        assert!(close(thumb.x, 3.0 + SEGMENT + 1.0 - 1.0), "{thumb:?}");
        assert!(close(thumb.width, SEGMENT + 2.0), "{thumb:?}");
        assert_eq!((thumb.y, thumb.height), (2.0, 28.0));
        let outline = painted[painted.len() - 2];
        assert_eq!(outline.1, THUMB_OUTLINE);
        assert!(close(outline.0.width, thumb.width + 1.0));
        // In the dark, the thumb is dark grey.
        let dark = rects(&lay(control(Some(1)), &Theme::dark()));
        assert_eq!(
            dark.last().expect("the thumb").1,
            Color::from_argb_u32(0xFF636366)
        );
    }

    /// **The hairlines fade out beside the thumb**: with the first segment chosen only the
    /// second hairline shows; with the middle one, neither; with none, both.
    #[test]
    fn the_hairlines_fade_beside_the_thumb() {
        let theme = Theme::light();
        let hairlines = |selected| {
            rects(&lay(control(selected), &theme))
                .into_iter()
                .filter(|(r, _)| r.width == SEPARATOR_WIDTH)
                .collect::<Vec<_>>()
        };
        let first = hairlines(Some(0));
        assert_eq!(first.len(), 1);
        let (line, colour) = first[0];
        assert!(close(line.x, 3.0 + 2.0 * SEGMENT + 1.0), "{line:?}");
        assert_eq!((line.y, line.height), (7.0, 18.0));
        assert_eq!(colour, SEPARATOR_COLOR);
        assert!(hairlines(Some(1)).is_empty());
        assert_eq!(hairlines(None).len(), 2);
    }

    /// **Right to left, the first segment is at the right.**
    #[test]
    fn right_to_left_the_first_segment_is_at_the_right() {
        let theme = Theme::light().rtl();
        let thumb = rects(&lay(control(Some(0)), &theme))
            .last()
            .expect("the thumb")
            .0;
        assert!(close(thumb.x + thumb.width, W - 3.0 + 1.0), "{thumb:?}");
    }

    /// **The segments share the track equally and are at least 28 tall**, the labels in
    /// their middles.
    #[test]
    fn the_segments_share_the_track_and_centre_their_labels() {
        let theme = Theme::light();
        let ui = lay(control(None), &theme);
        let texts: Vec<(String, Point)> = ui
            .scene()
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Text { text, position, .. } => Some((text.clone(), *position)),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 3, "{texts:?}");
        // Each label starts inside its own third, past the 10 points of room.
        for (i, (text, at)) in texts.iter().enumerate() {
            let left = 3.0 + i as f32 * (SEGMENT + 1.0);
            assert!(
                at.x > left + SEGMENT_PADDING && at.x < left + SEGMENT * 0.5,
                "{text} at {at:?}"
            );
        }
        // Unsized, the control is 28 tall and the padding.
        let free = crate::Aligned::new(
            crate::AlignmentGeometry::Physical(crate::Alignment::CENTER),
            control(None),
        );
        let ui = build_ui(&free, Size::new(W, 200.0), &Runtime::default(), &theme);
        let track = rects(&ui)[0].0;
        assert_eq!(track.height, MIN_HEIGHT + 4.0);
        assert!(track.width < W, "it hugs its labels: {track:?}");
    }

    /// **The labels are 13 points, semibold on the chosen segment and medium elsewhere**, a
    /// disabled one greyed.
    #[test]
    fn the_labels_are_thirteen_points_semibold_when_chosen() {
        let theme = Theme::light();
        let ui = lay(control(Some(0)).disabled_segments([2]), &theme);
        let all = ui.scene().all();
        let texts: Vec<_> = all
            .iter()
            .filter_map(|p| match p {
                Primitive::Text {
                    text,
                    size,
                    color,
                    weight,
                    ..
                } => Some((text.clone(), *size, *color, *weight)),
                _ => None,
            })
            .collect();
        for (_, size, _, _) in &texts {
            assert_eq!(*size, FONT_SIZE);
        }
        assert_eq!(texts[0].2, CupertinoColors::LABEL.resolve(&theme));
        assert_eq!(texts[2].2, DISABLED_COLOR);
        // The weights the words are drawn in.
        assert_eq!(texts[0].3, FontWeight::SemiBold);
        assert_eq!(texts[1].3, FontWeight::Medium);
        assert_eq!(texts[2].3, FontWeight::Medium);
    }

    /// **Choosing a segment never changes the control's width** (`:224-232`): every label
    /// is measured semibold, chosen or not, so the bolder word of the chosen segment takes
    /// no more room than it was given. Unsized, the control hugs its labels; it hugs them
    /// the same whichever is chosen, and so does every segment.
    #[test]
    fn choosing_a_segment_never_changes_the_width() {
        let theme = Theme::light();
        let laid = |selected: Option<usize>| {
            let free = crate::Aligned::new(
                crate::AlignmentGeometry::Physical(crate::Alignment::CENTER),
                CupertinoSlidingSegmentedControl::<Msg>::new(selected)
                    .segment(Text::new("Time"))
                    .segment(Text::new("Both"))
                    .segment(Text::new("Timer"))
                    .segment(Text::new("Pulse"))
                    .on_value_changed(Msg::Pick),
            );
            let ui = build_ui(&free, Size::new(W, 200.0), &Runtime::default(), &theme);
            let track = rects(&ui)[0].0;
            let words: Vec<(String, Point, Option<f32>)> = ui
                .scene()
                .all()
                .into_iter()
                .filter_map(|p| match p {
                    Primitive::Text {
                        text,
                        position,
                        max_width,
                        ..
                    } => Some((text.clone(), *position, *max_width)),
                    _ => None,
                })
                .collect();
            (track, words)
        };
        let (none, _) = laid(None);
        for chosen in 0..4 {
            let (track, words) = laid(Some(chosen));
            assert_eq!(track, none, "with segment {chosen} chosen");
            // A medium word sits centred in the room its semibold self takes: its box
            // starts where the semibold one does and is as wide.
            let (_, at, width) = &words[(chosen + 1) % 4];
            let (_, bold_at, bold_width) = &laid(Some((chosen + 1) % 4)).1[(chosen + 1) % 4];
            assert_eq!(
                (at, width),
                (bold_at, bold_width),
                "segment {}",
                (chosen + 1) % 4
            );
        }
    }

    /// **A tap on another segment sends it**; one on the chosen segment, a disabled one or
    /// a control with nowhere to send says nothing — and those are announced as such.
    #[test]
    fn a_tap_on_another_segment_sends_it() {
        let root = control(Some(0)).disabled_segments([2]);
        let segments = Widget::<Msg>::children(&root);
        assert_eq!(segments[1].on_click(), Some(Msg::Pick(1)));
        assert_eq!(segments[0].on_click(), None);
        assert_eq!(segments[2].on_click(), None);
        assert!(segments[1].focusable());
        assert!(!segments[2].focusable());
        assert_eq!(segments[1].pressed_opacity(), Some(PRESSED_OPACITY));
        assert_eq!(segments[0].pressed_opacity(), None);
        let chosen = segments[0].semantics().expect("announced");
        assert_eq!(chosen.role, frus_core::Role::RadioButton);
        assert_eq!(chosen.toggled, frus_core::Toggled::True);
        assert_eq!(chosen.position, Some((1, 3)));
        assert!(segments[2].semantics().expect("announced").disabled);
        let mute = CupertinoSlidingSegmentedControl::<Msg>::new(Some(0))
            .segment(Text::new("A"))
            .segment(Text::new("B"));
        let segments = Widget::<Msg>::children(&mute);
        assert_eq!(segments[1].on_click(), None);
        assert!(!segments[1].focusable());
        assert_eq!(Widget::<Msg>::pan_axis(&mute), None);
    }

    /// **A drag carries the thumb to the segment under the finger**, past a disabled one
    /// without stopping on it, and letting go sends where it rests.
    #[test]
    fn a_drag_carries_the_thumb_and_letting_go_sends_it() {
        let theme = Theme::light();
        let root = control(Some(0)).disabled_segments([1]);
        // A paint tells the track how wide it is.
        Widget::<Msg>::paint(
            &root,
            Rect::new(0.0, 0.0, W, H),
            Status::default(),
            &theme,
            &mut Scene::new(),
        );
        assert_eq!(
            Widget::<Msg>::pan_axis(&root),
            Some(crate::PanAxis::Horizontal)
        );
        let at = |x: f32, value: f32, rtl: bool| {
            Widget::<Msg>::pan_value(
                &root,
                crate::PanEvent::Update {
                    local: Point::new(x, 10.0),
                    delta: Point::new(4.0, 0.0),
                },
                value,
                rtl,
            )
        };
        assert_eq!(at(20.0, 0.0, false), Some(0.0));
        // Over the disabled middle segment the thumb stays put.
        assert_eq!(at(150.0, 0.0, false), Some(0.0));
        assert_eq!(at(280.0, 0.0, false), Some(2.0));
        // Right to left, the right end is the first segment.
        assert_eq!(at(280.0, 2.0, true), Some(0.0));
        assert_eq!(
            Widget::<Msg>::on_value_release(&root, 2.0),
            Some(Msg::Pick(2))
        );
        assert_eq!(Widget::<Msg>::on_value_release(&root, 0.0), None);
        assert_eq!(Widget::<Msg>::on_value_release(&root, 1.0), None);
    }

    /// **The thumb slides on the reference's spring, and shrinks while it is held**, towards
    /// the track's edge at either end.
    #[test]
    fn the_thumb_springs_and_shrinks_while_held() {
        let root = control(Some(2));
        assert_eq!(Widget::<Msg>::anim_target(&root), Some(2.0));
        assert_eq!(Widget::<Msg>::anim_duration(&root), SLIDE_SECONDS);
        let theme = Theme::light();
        let mut scene = Scene::new();
        let held = Status {
            value: 2.0,
            value_placed: true,
            opacity: 1.0,
            ..Default::default()
        };
        Widget::<Msg>::paint(&root, Rect::new(0.0, 0.0, W, H), held, &theme, &mut scene);
        let painted: Vec<(Rect, Color)> = scene
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Rect {
                    rect, color, blur, ..
                } if *blur == 0.0 => Some((*rect, *color)),
                _ => None,
            })
            .collect();
        let thumb = painted.last().expect("the thumb").0;
        let full = SEGMENT + 2.0;
        assert!(close(thumb.width, full * HELD_THUMB_SCALE), "{thumb:?}");
        // The last segment's thumb keeps its right edge.
        assert!(close(thumb.x + thumb.width, W - 3.0 + 1.0), "{thumb:?}");
    }

    /// **Momentary, no thumb stays and every hairline shows.**
    #[test]
    fn a_momentary_control_keeps_no_thumb() {
        let theme = Theme::light();
        let root = control(Some(1)).momentary(true);
        let painted = rects(&lay(control(Some(1)).momentary(true), &theme));
        assert!(painted.iter().all(|(_, c)| *c != CupertinoColors::WHITE));
        assert_eq!(
            painted
                .iter()
                .filter(|(r, _)| r.width == SEPARATOR_WIDTH)
                .count(),
            2
        );
        let segments = Widget::<Msg>::children(&root);
        assert_eq!(segments[1].on_click(), Some(Msg::Pick(1)));
    }
}

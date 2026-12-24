// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoSegmentedControl`]: the Apple-style segmented control of before the sliding
//! one (milestone 1002) — segments side by side in outlined boxes, the chosen one filled
//! with the primary colour, its label in the colour behind the others.

use std::rc::Rc;

use frus_core::{BorderRadius, Color, Curve, Insets, Rect, Scene, TextStyle};
use frus_layout::{Align, Dimension, FlexDirection, Justify, Style};

use crate::cupertinotheme::CupertinoTheme;
use crate::interaction::{Interaction, Status};
use crate::lazy::Lazy;
use crate::theme::Theme;
use crate::widget::Widget;
use crate::widgettheme::DefaultTextStyle;

/// The room either side of the control unless told (`segmented_control.dart:19`).
const PADDING: Insets = Insets::symmetric(16.0, 0.0);
/// The shortest the control is (`:22`).
const MIN_HEIGHT: f32 = 28.0;
/// A disabled segment's label unless told (`:25`).
const DISABLED_TEXT_COLOR: Color = Color::from_argb_u32(0x737A7A7A);
/// How long a segment's fill takes to turn (`:29`).
const FADE_SECONDS: f32 = 0.165;
/// The rounding of the control's two outer ends (`:739`).
const END_RADIUS: f32 = 3.0;
/// The outline round every segment (`:849`).
const BORDER_WIDTH: f32 = 1.0;
/// A held segment's fill, as a share of the primary colour (`:331`).
const PRESSED_ALPHA: f32 = 0.2;
/// A disabled chosen segment's fill, as a share of the chosen colour (`:317`).
const DISABLED_ALPHA: f32 = 0.5;

/// The colours the caller named; the rest come from the Apple-style theme.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Colors {
    unselected: Option<Color>,
    selected: Option<Color>,
    border: Option<Color>,
    pressed: Option<Color>,
    disabled: Option<Color>,
    disabled_text: Option<Color>,
}

/// [`Colors`] with the theme's in the gaps (`:298-341`).
struct Resolved {
    selected: Color,
    unselected: Color,
    border: Color,
    pressed: Color,
    selected_disabled: Color,
    unselected_disabled: Color,
    disabled_text: Color,
}

impl Colors {
    fn resolve(&self, theme: &Theme) -> Resolved {
        let cupertino = CupertinoTheme::of(theme);
        let selected = self.selected.unwrap_or(cupertino.primary_color);
        let unselected = self
            .unselected
            .unwrap_or(cupertino.primary_contrasting_color);
        let primary = cupertino.primary_color;
        Resolved {
            selected,
            unselected,
            border: self.border.unwrap_or(primary),
            pressed: self
                .pressed
                .unwrap_or_else(|| primary.with_alpha(primary.a * PRESSED_ALPHA)),
            selected_disabled: self
                .disabled
                .unwrap_or_else(|| selected.with_alpha(selected.a * DISABLED_ALPHA)),
            unselected_disabled: self.disabled.unwrap_or(unselected),
            disabled_text: self.disabled_text.unwrap_or(DISABLED_TEXT_COLOR),
        }
    }
}

/// What a [`CupertinoSegmentedControl`] was told, until it is laid out.
struct Parts<Msg> {
    selected: Option<usize>,
    labels: Vec<Box<dyn Widget<Msg>>>,
    disabled: Vec<usize>,
    on_changed: Option<Rc<dyn Fn(usize) -> Msg>>,
    colors: Colors,
    padding: Insets,
}

/// **An Apple-style segmented control in the style of before the sliding one**: segments
/// side by side, each outlined in the primary colour, the chosen one filled with it.
///
/// ```
/// use frus_widgets::{CupertinoSegmentedControl, Text};
///
/// #[derive(Clone)]
/// enum Msg { Sky(usize) }
/// let _sky: CupertinoSegmentedControl<Msg> = CupertinoSegmentedControl::new(Some(0))
///     .segment(Text::new("Midnight"))
///     .segment(Text::new("Viridian"))
///     .segment(Text::new("Cerulean"))
///     .on_value_changed(Msg::Sky);
/// ```
///
/// A tap on another segment sends its index; the control changes once the application
/// passes the index back, the fill turning in 165 ms. While a finger holds a segment that
/// is not chosen, it takes the pressed colour.
///
/// Every segment is as wide as the widest one's content, and at least 28 tall; handed a
/// width, the control spreads its segments across it. The outer ends are rounded by 3
/// points. A chosen segment's label takes the unselected colour, the others' the selected
/// one, so a label always stands out from its fill. The labels keep the type around them.
///
/// Its colours default to the [Apple-style theme](crate::CupertinoTheme)'s: the primary
/// colour for the chosen fill, the outline and, at 20%, the pressed fill; the primary
/// contrasting colour for the others.
pub struct CupertinoSegmentedControl<Msg = crate::callback::Callback> {
    inner: Lazy<Parts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoSegmentedControl<Msg> {
    /// A control whose segment `selected` is chosen — none when `None`. Segments are
    /// counted from 0, in the order [`segment`](Self::segment) adds them.
    pub fn new(selected: Option<usize>) -> Self {
        Self {
            inner: Lazy::new(
                Parts {
                    selected,
                    labels: Vec::new(),
                    disabled: Vec::new(),
                    on_changed: None,
                    colors: Colors::default(),
                    padding: PADDING,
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

    /// The segments that cannot be chosen: their labels greyed, a tap on them ignored.
    pub fn disabled_segments(mut self, segments: impl IntoIterator<Item = usize>) -> Self {
        self.inner.parts_mut().disabled.extend(segments);
        self
    }

    /// The fill of the segments not chosen, and the label of the chosen one. The theme's
    /// primary contrasting colour by default.
    pub fn unselected_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().colors.unselected = Some(color);
        self
    }

    /// The fill of the chosen segment, and the labels of the others. The theme's primary
    /// colour by default.
    pub fn selected_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().colors.selected = Some(color);
        self
    }

    /// The outline round every segment. The theme's primary colour by default.
    pub fn border_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().colors.border = Some(color);
        self
    }

    /// The fill of a segment a finger holds. The primary colour at 20% by default.
    pub fn pressed_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().colors.pressed = Some(color);
        self
    }

    /// The fill of a disabled segment. By default, the chosen colour at half its opacity
    /// when it is chosen, and the unselected colour when it is not.
    pub fn disabled_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().colors.disabled = Some(color);
        self
    }

    /// The label of a disabled segment. A translucent grey by default.
    pub fn disabled_text_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().colors.disabled_text = Some(color);
        self
    }

    /// The room around the control: 16 points either side by default.
    pub fn padding(mut self, padding: Insets) -> Self {
        self.inner.parts_mut().padding = padding;
        self
    }
}

crate::composite::composite_widget!(CupertinoSegmentedControl);

fn build<Msg: Clone + 'static>(parts: Parts<Msg>) -> Box<dyn Widget<Msg>> {
    let count = parts.labels.len();
    let segments = parts
        .labels
        .into_iter()
        .enumerate()
        .map(|(index, label)| {
            Box::new(Segment {
                index,
                count,
                enabled: !parts.disabled.contains(&index),
                chosen: parts.selected == Some(index),
                colors: parts.colors,
                on_changed: parts.on_changed.clone(),
                children: vec![label],
            }) as Box<dyn Widget<Msg>>
        })
        .collect();
    Box::new(Strip {
        padding: parts.padding,
        children: segments,
    })
}

/// The row of segments, equally wide, inside the control's padding.
struct Strip<Msg> {
    padding: Insets,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> Widget<Msg> for Strip<Msg> {
    fn style(&self) -> Style {
        Style {
            grid_columns: Some(self.children.len().max(1)),
            padding: self.padding,
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    /// The segments take the taps.
    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// A group of choices: each segment answers for itself.
    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        Some(frus_core::SemanticsProperties::new(frus_core::Role::Group))
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoSegmentedControl"
    }
}

/// One segment: its fill and outline, its label in the middle.
struct Segment<Msg> {
    index: usize,
    count: usize,
    enabled: bool,
    chosen: bool,
    colors: Colors,
    on_changed: Option<Rc<dyn Fn(usize) -> Msg>>,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> Segment<Msg> {
    /// The fill, `value` of the way from not chosen (0) to chosen (1) (`:446-460`): a
    /// segment being chosen turns from the pressed colour, one being left from the
    /// unselected one, as the reference's two tweens do.
    fn fill(&self, c: &Resolved, value: f32, held: bool) -> Color {
        if !self.enabled {
            return if self.chosen {
                c.selected_disabled
            } else {
                c.unselected_disabled
            };
        }
        if self.chosen {
            return if value < 1.0 {
                c.pressed.lerp(c.selected, value)
            } else {
                c.selected
            };
        }
        if value > 0.0 {
            return c.unselected.lerp(c.selected, value);
        }
        if held {
            c.pressed
        } else {
            c.unselected
        }
    }

    /// The label's colour (`:433-444`).
    fn label_color(&self, c: &Resolved) -> Color {
        if !self.enabled {
            c.disabled_text
        } else if self.chosen {
            c.unselected
        } else {
            c.selected
        }
    }

    /// The outer ends' rounding: the left end's two corners on the segment drawn leftmost,
    /// the right end's on the one drawn rightmost (`:727-755`).
    fn radius(&self, rtl: bool) -> BorderRadius {
        let last = self.count.saturating_sub(1);
        let visual = if rtl { last - self.index } else { self.index };
        match (visual == 0, visual == last) {
            (true, true) => BorderRadius::uniform(END_RADIUS),
            (true, false) => BorderRadius::left(END_RADIUS),
            (false, true) => BorderRadius::right(END_RADIUS),
            (false, false) => BorderRadius::uniform(0.0),
        }
    }
}

impl<Msg> Widget<Msg> for Segment<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Row,
            justify: Justify::Center,
            align: Align::Center,
            min_height: Dimension::Length(MIN_HEIGHT),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    /// The label takes the colour that stands out from the fill, text and icons alike.
    fn theme_override(&self, inherited: &Theme) -> Option<Box<Theme>> {
        let color = self.label_color(&self.colors.resolve(inherited));
        let mut t = inherited.clone();
        let text = DefaultTextStyle::from_text_style(TextStyle::NONE.color(color));
        t.widgets.text = t.widgets.text.merge(text);
        t.widgets.icon.color = Some(color);
        Some(Box::new(t))
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let o = status.opacity;
        let c = self.colors.resolve(theme);
        let held = status.interaction == Interaction::Pressed;
        let fill = self.fill(&c, status.value, held);
        let rtl = theme.direction == frus_core::TextDirection::Rtl;
        scene.draw_rect(
            bounds,
            fill.fade(o),
            self.radius(rtl),
            BORDER_WIDTH,
            c.border.fade(o),
        );
    }

    /// A tap on another enabled segment chooses it; one on the chosen segment says nothing.
    fn on_click(&self) -> Option<Msg> {
        if !self.enabled || self.chosen {
            return None;
        }
        self.on_changed.as_ref().map(|make| make(self.index))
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

    fn anim_target(&self) -> Option<f32> {
        Some(if self.chosen { 1.0 } else { 0.0 })
    }

    fn anim_duration(&self) -> f32 {
        FADE_SECONDS
    }

    fn anim_curve(&self) -> Curve {
        Curve::Linear
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoSegment"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cupertinobutton::AllPrimitives;
    use crate::cupertinocolors::CupertinoColors;
    use crate::{build_ui, Runtime, Text, Ui};
    use frus_core::{Primitive, Size};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Pick(usize),
    }

    const W: f32 = 300.0;

    fn control(selected: Option<usize>) -> CupertinoSegmentedControl<Msg> {
        CupertinoSegmentedControl::new(selected)
            .segment(Text::new("Day"))
            .segment(Text::new("Week"))
            .segment(Text::new("Month"))
            .on_value_changed(Msg::Pick)
    }

    /// The control stretched across a 300-point column.
    fn lay(root: CupertinoSegmentedControl<Msg>, theme: &Theme) -> Ui<Msg> {
        let sized = crate::Flex::column()
            .width(W)
            .align(Align::Stretch)
            .child(root);
        build_ui(&sized, Size::new(W, 200.0), &Runtime::default(), theme)
    }

    /// Every rectangle painted: its box, fill, outline colour and corners.
    fn rects(ui: &Ui<Msg>) -> Vec<(Rect, Color, Color, BorderRadius)> {
        ui.scene()
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Rect {
                    rect,
                    color,
                    border_color,
                    radius,
                    ..
                } => Some((*rect, *color, *border_color, *radius)),
                _ => None,
            })
            .collect()
    }

    fn texts(ui: &Ui<Msg>) -> Vec<(String, Color)> {
        ui.scene()
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Text { text, color, .. } => Some((text.clone(), *color)),
                _ => None,
            })
            .collect()
    }

    /// **Three equal outlined boxes inside 16 points either side, at least 28 tall**, the
    /// chosen one filled with the primary colour, the others with its contrasting colour,
    /// the outer ends rounded by 3.
    #[test]
    fn the_segments_are_equal_outlined_boxes() {
        let theme = Theme::light();
        let cupertino = CupertinoTheme::of(&theme);
        let painted = rects(&lay(control(Some(1)), &theme));
        assert_eq!(painted.len(), 3, "{painted:?}");
        // A third each of the 268 inside the padding, on whole logical pixels.
        let width = (W - 32.0) / 3.0;
        assert_eq!(painted[0].0.x, 16.0);
        for (i, (rect, fill, border, _)) in painted.iter().enumerate() {
            assert!((rect.width - width).abs() < 1.0, "{rect:?}");
            if i > 0 {
                let before = painted[i - 1].0;
                assert!(
                    (rect.x - (before.x + before.width)).abs() < 0.01,
                    "{rect:?}"
                );
            }
            assert_eq!(rect.height, MIN_HEIGHT);
            assert_eq!(*border, cupertino.primary_color);
            let expected = if i == 1 {
                cupertino.primary_color
            } else {
                cupertino.primary_contrasting_color
            };
            assert_eq!(*fill, expected, "segment {i}");
        }
        assert_eq!(painted[0].3, BorderRadius::left(END_RADIUS));
        assert_eq!(painted[1].3, BorderRadius::uniform(0.0));
        assert_eq!(painted[2].3, BorderRadius::right(END_RADIUS));
    }

    /// **Right to left, the first segment is at the right**, and its rounded end with it.
    #[test]
    fn right_to_left_the_first_segment_is_at_the_right() {
        let theme = Theme::light().rtl();
        let painted = rects(&lay(control(Some(0)), &theme));
        let first = painted[0];
        assert!(first.0.x > painted[2].0.x, "{painted:?}");
        assert_eq!(first.3, BorderRadius::right(END_RADIUS));
    }

    /// **A label stands out from its fill**: the chosen one in the contrasting colour, the
    /// others in the primary one, a disabled one greyed.
    #[test]
    fn a_label_stands_out_from_its_fill() {
        let theme = Theme::light();
        let cupertino = CupertinoTheme::of(&theme);
        let words = texts(&lay(control(Some(0)).disabled_segments([2]), &theme));
        assert_eq!(words.len(), 3);
        assert_eq!(words[0].1, cupertino.primary_contrasting_color);
        assert_eq!(words[1].1, cupertino.primary_color);
        assert_eq!(words[2].1, DISABLED_TEXT_COLOR);
    }

    /// **A tap on another enabled segment sends it**; one on the chosen or a disabled
    /// segment sends nothing.
    #[test]
    fn a_tap_on_another_segment_sends_it() {
        let root = control(Some(0)).disabled_segments([2]);
        let segments = Widget::<Msg>::children(&root);
        assert_eq!(segments[1].on_click(), Some(Msg::Pick(1)));
        assert_eq!(segments[0].on_click(), None);
        assert_eq!(segments[2].on_click(), None);
        let s = segments[0].semantics().unwrap();
        assert_eq!(s.role, frus_core::Role::RadioButton);
        assert!(segments[2].semantics().unwrap().disabled);
    }

    /// **The fills turn in 165 ms**: a segment being chosen from the pressed colour, one
    /// being left towards the unselected one; held, a segment not chosen takes the pressed
    /// colour; a disabled one is half the chosen colour when chosen.
    #[test]
    fn the_fills_turn_as_the_reference_does() {
        let theme = Theme::light();
        let c = Colors::default().resolve(&theme);
        let root = control(Some(1)).disabled_segments([2]);
        let segments = Widget::<Msg>::children(&root);
        assert_eq!(segments[1].anim_target(), Some(1.0));
        assert_eq!(segments[0].anim_target(), Some(0.0));
        assert_eq!(segments[1].anim_duration(), FADE_SECONDS);

        let painted = |segment: &dyn Widget<Msg>, value: f32, held: bool| {
            let mut scene = Scene::new();
            let status = Status {
                value,
                opacity: 1.0,
                interaction: if held {
                    Interaction::Pressed
                } else {
                    Interaction::None
                },
                ..Default::default()
            };
            segment.paint(Rect::new(0.0, 0.0, 80.0, 28.0), status, &theme, &mut scene);
            match scene.all()[0] {
                Primitive::Rect { color, .. } => *color,
                _ => panic!("a rectangle"),
            }
        };
        assert_eq!(
            painted(segments[1].as_ref(), 0.0, false),
            c.pressed,
            "being chosen starts at the pressed colour"
        );
        assert_eq!(painted(segments[1].as_ref(), 1.0, false), c.selected);
        assert_eq!(
            painted(segments[0].as_ref(), 0.5, false),
            c.unselected.lerp(c.selected, 0.5),
            "being left turns back from the chosen colour"
        );
        assert_eq!(painted(segments[0].as_ref(), 0.0, true), c.pressed);
        assert_eq!(painted(segments[2].as_ref(), 0.0, true), c.unselected);

        let chosen_disabled = control(Some(2)).disabled_segments([2]);
        let segments = Widget::<Msg>::children(&chosen_disabled);
        let primary = CupertinoTheme::of(&theme).primary_color;
        assert_eq!(
            painted(segments[2].as_ref(), 1.0, false),
            primary.with_alpha(primary.a * 0.5)
        );
    }

    /// **Colours of the caller's replace the theme's.**
    #[test]
    fn colours_of_the_callers_replace_the_themes() {
        let theme = Theme::light();
        let red = CupertinoColors::SYSTEM_RED.resolve(&theme);
        let green = CupertinoColors::SYSTEM_GREEN.resolve(&theme);
        let painted = rects(&lay(
            control(Some(0)).selected_color(red).border_color(green),
            &theme,
        ));
        assert_eq!(painted[0].1, red);
        assert!(painted.iter().all(|(_, _, border, _)| *border == green));
    }
}

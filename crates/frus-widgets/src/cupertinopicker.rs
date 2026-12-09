// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoPicker`]: the iOS wheel of choices (milestone 916).
//!
//! A [`ListWheel`] with the platform's look: rows in the picker type (21 pixels, drawn a
//! little tight), packed round a cylinder a little wider than the picker is tall, the ones
//! outside the middle dimmed to 44.7 %, and a rounded grey band across the middle row. A
//! tapped row is chosen, and the wheel glides to it.

use std::cell::RefCell;
use std::rc::Rc;

use frus_core::{BorderRadius, Color, Rect, Scene, TextDirection};
use frus_layout::{Dimension, Style};

use crate::cupertinocolors::{CupertinoColors, CupertinoDynamicColor};
use crate::cupertinotheme::CupertinoTheme;
use crate::interaction::Status;
use crate::lazy::Lazy;
use crate::stack::Stack;
use crate::theme::Theme;
use crate::themebuilder::ThemeBuilder;
use crate::wheel::ListWheel;
use crate::widget::Widget;
use crate::{Center, Container, DefaultTextStyleTransition, GestureDetector, Positioned};

/// The cylinder's diameter as a multiple of the picker's height, as the platform's.
pub const CUPERTINO_PICKER_DIAMETER_RATIO: f32 = 1.07;

/// How tightly the rows are packed round the cylinder, as the platform's.
pub const CUPERTINO_PICKER_SQUEEZE: f32 = 1.45;

/// The opacity of the rows above and below the middle one, as the platform's.
pub const CUPERTINO_PICKER_OFF_CENTRE_OPACITY: f32 = 0.447;

/// The picker's height unless it is given one: the platform's pickers' (216).
pub const CUPERTINO_PICKER_HEIGHT: f32 = 216.0;

/// The band's margin from a capped end.
const BAND_MARGIN: f32 = 9.0;

/// The band's corners at a capped end.
const BAND_RADIUS: f32 = 8.0;

type Build<Msg> = Rc<dyn Fn(usize) -> Box<dyn Widget<Msg>>>;

/// What is drawn over the middle row.
enum Overlay<Msg> {
    /// The default band.
    Band(CupertinoPickerDefaultSelectionOverlay),
    /// Nothing.
    Nothing,
    /// The caller's.
    Own(RefCell<Option<Box<dyn Widget<Msg>>>>),
}

struct Parts<Msg> {
    count: usize,
    item_extent: f32,
    build: Build<Msg>,
    selected: usize,
    on_selected: Option<Rc<dyn Fn(usize) -> Option<Msg>>>,
    label: Option<Rc<dyn Fn(usize) -> String>>,
    looping: bool,
    background: Option<Color>,
    diameter_ratio: f32,
    squeeze: f32,
    off_centre_opacity: f32,
    overlay: Overlay<Msg>,
    height: f32,
    width: Option<f32>,
    haptic_ticks: bool,
    centred: bool,
    off_axis_fraction: f32,
    magnification: f32,
    rest: Option<(usize, usize)>,
}

/// **A wheel of choices**, styled for iOS.
///
/// ```
/// use frus_widgets::{CupertinoPicker, Text};
///
/// #[derive(Clone)]
/// enum Msg { Fruit(usize) }
///
/// const FRUITS: [&str; 4] = ["Apple", "Mango", "Banana", "Orange"];
/// let chosen = 1;
/// let _picker: CupertinoPicker<Msg> =
///     CupertinoPicker::new(FRUITS.len(), 32.0, |i| Text::new(FRUITS[i]))
///         .selected(chosen)
///         .on_selected(Msg::Fruit)
///         .label(|i| FRUITS[i].to_string());
/// ```
///
/// - Each row is built by index, `item_extent` tall, centred, in the theme's picker type
///   ([`CupertinoTextTheme::picker_text_style`](crate::CupertinoTextTheme)).
/// - The rows lie on a cylinder 1.07 times the picker's height across, packed 1.45 times
///   tighter than a plain wheel; outside the middle row's band they are dimmed to 44.7 %.
/// - A grey band with rounded ends marks the middle row
///   ([`CupertinoPickerDefaultSelectionOverlay`]); it can be replaced or left out.
/// - It is **controlled**: it rests on [`selected`](Self::selected) and sends
///   [`on_selected`](Self::on_selected) as each row reaches the middle, while it still
///   turns. A tapped row sends it too, and the wheel glides there once the application
///   selects it.
/// - A spin settles on a row, a tick is felt as each passes the middle, and a screen reader
///   hears an adjustable control saying the [`label`](Self::label) of the chosen row.
pub struct CupertinoPicker<Msg = crate::callback::Callback> {
    inner: Lazy<Parts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoPicker<Msg> {
    /// A picker of `count` rows, each `item_extent` tall, `build` making the row at an
    /// index.
    pub fn new<W: Widget<Msg> + 'static>(
        count: usize,
        item_extent: f32,
        build: impl Fn(usize) -> W + 'static,
    ) -> Self {
        Self {
            inner: Lazy::new(
                Parts {
                    count,
                    item_extent: item_extent.max(1.0),
                    build: Rc::new(move |i| Box::new(build(i)) as Box<dyn Widget<Msg>>),
                    selected: 0,
                    on_selected: None,
                    label: None,
                    looping: false,
                    background: None,
                    diameter_ratio: CUPERTINO_PICKER_DIAMETER_RATIO,
                    squeeze: CUPERTINO_PICKER_SQUEEZE,
                    off_centre_opacity: CUPERTINO_PICKER_OFF_CENTRE_OPACITY,
                    overlay: Overlay::Band(CupertinoPickerDefaultSelectionOverlay::new()),
                    height: CUPERTINO_PICKER_HEIGHT,
                    width: None,
                    haptic_ticks: true,
                    centred: true,
                    off_axis_fraction: 0.0,
                    magnification: 1.0,
                    rest: None,
                },
                assemble::<Msg>,
            ),
        }
    }

    fn p(&mut self) -> &mut Parts<Msg> {
        self.inner.parts_mut()
    }

    /// The row the picker rests on.
    #[must_use]
    pub fn selected(mut self, index: usize) -> Self {
        self.p().selected = index;
        self
    }

    /// What to send as a row reaches the middle, or is tapped.
    #[must_use]
    pub fn on_selected<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        message: impl Fn(usize) -> R + 'static,
    ) -> Self {
        let message = crate::callback::handler1(message);
        self.p().on_selected = Some(Rc::new(move |i| Some(message(i))));
        self
    }

    /// What to send as a row reaches the middle or is tapped, if anything (milestone 917).
    #[must_use]
    pub(crate) fn on_selected_if(
        mut self,
        message: impl Fn(usize) -> Option<Msg> + 'static,
    ) -> Self {
        self.p().on_selected = Some(Rc::new(message));
        self
    }

    /// What a screen reader calls the row at an index. Unset, its position.
    #[must_use]
    pub fn label(mut self, label: impl Fn(usize) -> String + 'static) -> Self {
        self.p().label = Some(Rc::new(label));
        self
    }

    /// The rows go round: after the last comes the first.
    #[must_use]
    pub fn looping(mut self, looping: bool) -> Self {
        self.p().looping = looping;
        self
    }

    /// A fill behind the wheel. Unset, none.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.p().background = Some(color);
        self
    }

    /// The cylinder's diameter as a multiple of the height. Larger is flatter.
    #[must_use]
    pub fn diameter_ratio(mut self, ratio: f32) -> Self {
        self.p().diameter_ratio = ratio.max(0.1);
        self
    }

    /// How tightly the rows are packed: larger shows more of them. 1.45 by default.
    #[must_use]
    pub fn squeeze(mut self, squeeze: f32) -> Self {
        self.p().squeeze = squeeze.max(0.01);
        self
    }

    /// The opacity of the rows outside the middle band. 0.447 by default; `1.0` dims none.
    #[must_use]
    pub fn off_centre_opacity(mut self, opacity: f32) -> Self {
        self.p().off_centre_opacity = opacity.clamp(0.0, 1.0);
        self
    }

    /// A widget over the middle row in place of the grey band, sized to the row and
    /// letting taps through.
    #[must_use]
    pub fn selection_overlay(mut self, overlay: impl Widget<Msg> + 'static) -> Self {
        self.p().overlay = Overlay::Own(RefCell::new(Some(Box::new(overlay))));
        self
    }

    /// The default band, configured: its colour or its ends (see
    /// [`CupertinoPickerDefaultSelectionOverlay`]).
    #[must_use]
    pub fn band(mut self, band: CupertinoPickerDefaultSelectionOverlay) -> Self {
        self.p().overlay = Overlay::Band(band);
        self
    }

    /// Nothing over the middle row.
    #[must_use]
    pub fn no_selection_overlay(mut self) -> Self {
        self.p().overlay = Overlay::Nothing;
        self
    }

    /// Its height. [`CUPERTINO_PICKER_HEIGHT`] by default.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.p().height = height.max(1.0);
        self
    }

    /// A fixed width. Unset, the room on offer.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.p().width = Some(width);
        self
    }

    /// A tick under the finger as each row passes the middle. On by default; the theme's
    /// `enable_feedback` turns it off for every widget.
    #[must_use]
    pub fn haptic_ticks(mut self, ticks: bool) -> Self {
        self.p().haptic_ticks = ticks;
        self
    }

    /// Moves the cylinder's axis across the picker by a fraction of its width, so the rows
    /// recede towards it (milestone 917): the columns of a date picker lean towards its
    /// centre. `0.0` by default.
    #[must_use]
    pub fn off_axis_fraction(mut self, fraction: f32) -> Self {
        self.p().off_axis_fraction = fraction;
        self
    }

    /// Draws the middle row larger by `magnification`, the band growing with it
    /// (milestone 917). `1.0`, not magnified, by default; a date picker's is `2.35 / 2.1`.
    #[must_use]
    pub fn magnification(mut self, magnification: f32) -> Self {
        self.p().magnification = magnification.max(0.1);
        self
    }

    /// Comes to rest only on the rows `first..=last` (milestone 917): the others can be
    /// turned past but not stopped on. See [`ListWheel::rest_rows`].
    #[must_use]
    pub fn rest_rows(mut self, first: usize, last: usize) -> Self {
        self.p().rest = Some((first, last));
        self
    }

    /// Whether each row is centred in its slot. On by default; off, a row is given the
    /// whole slot and places itself.
    #[must_use]
    pub fn centred(mut self, centred: bool) -> Self {
        self.p().centred = centred;
        self
    }
}

crate::composite::composite_widget!(CupertinoPicker);

fn assemble<Msg: Clone + 'static>(p: Parts<Msg>) -> Box<dyn Widget<Msg>> {
    Box::new(ThemeBuilder::boxed(move |theme: &Theme| {
        let extent = p.item_extent;
        let height = p.height;
        let rows = p.build.clone();
        let tap = p.on_selected.clone();
        let centred = p.centred;
        let mut wheel = ListWheel::new(p.count, extent, move |i| {
            let row: Box<dyn Widget<Msg>> = if centred {
                Box::new(Center::new(rows(i)))
            } else {
                rows(i)
            };
            match tap.as_ref().and_then(|f| f(i)) {
                // A tapped row is chosen, as the platform's is; the application selecting
                // it is what brings it to the middle.
                Some(message) => {
                    Box::new(GestureDetector::new(row).on_tap(message)) as Box<dyn Widget<Msg>>
                }
                None => row,
            }
        })
        .height(height)
        .selected(p.selected)
        .looping(p.looping)
        .diameter_ratio(p.diameter_ratio)
        .squeeze(p.squeeze)
        .off_centre_opacity(p.off_centre_opacity)
        .off_axis_fraction(p.off_axis_fraction)
        .magnification(p.magnification)
        .haptic_ticks(p.haptic_ticks);
        if let Some((first, last)) = p.rest {
            wheel = wheel.rest_rows(first, last);
        }
        if let Some(f) = p.on_selected.clone() {
            wheel = wheel.on_selected_if(move |i| f(i));
        }
        if let Some(label) = p.label.clone() {
            wheel = wheel.label(move |i| label(i));
        }
        if let Some(width) = p.width {
            wheel = wheel.width(width);
        }
        let style = CupertinoTheme::of(theme).text_theme.picker_text_style;

        let mut stack = Stack::new().fit(crate::StackFit::Expand).height(height);
        if let Some(width) = p.width {
            stack = stack.width(width);
        }
        if let Some(color) = p.background {
            stack = stack.layer(Container::new().color(color));
        }
        stack = stack.layer(DefaultTextStyleTransition::new(style, wheel));
        let overlay: Option<Box<dyn Widget<Msg>>> = match &p.overlay {
            Overlay::Band(band) => Some(Box::new(*band)),
            Overlay::Nothing => None,
            Overlay::Own(own) => own.borrow_mut().take(),
        };
        if let Some(overlay) = overlay {
            // As tall as the magnified row it marks.
            let tall = extent * p.magnification;
            stack = stack.layer(
                Positioned::new(crate::IgnorePointer::new(overlay))
                    .left(0.0)
                    .right(0.0)
                    .top((height - tall) / 2.0)
                    .height(tall),
            );
        }
        let picker: Box<dyn Widget<Msg>> = Box::new(stack);
        picker
    }))
}

/// **The grey band across a picker's middle row**, as the platform draws it: the tertiary
/// system fill, inset 9 from each capped end, with 8-pixel corners there.
///
/// Pickers side by side (a date's day, month and year) leave the ends between them
/// uncapped, so the bands join into one:
///
/// ```
/// use frus_widgets::CupertinoPickerDefaultSelectionOverlay;
///
/// let _middle_column = CupertinoPickerDefaultSelectionOverlay::new()
///     .cap_start_edge(false)
///     .cap_end_edge(false);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CupertinoPickerDefaultSelectionOverlay {
    background: Option<Color>,
    themed: CupertinoDynamicColor,
    cap_start: bool,
    cap_end: bool,
}

impl Default for CupertinoPickerDefaultSelectionOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl CupertinoPickerDefaultSelectionOverlay {
    /// The band with both ends capped, in the tertiary system fill.
    pub fn new() -> Self {
        Self {
            background: None,
            themed: CupertinoColors::TERTIARY_SYSTEM_FILL,
            cap_start: true,
            cap_end: true,
        }
    }

    /// Its fill, in place of the tertiary system fill.
    #[must_use]
    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    /// Its fill as a colour that follows the theme's brightness.
    #[must_use]
    pub fn dynamic_background(mut self, color: CupertinoDynamicColor) -> Self {
        self.background = None;
        self.themed = color;
        self
    }

    /// Whether the band's start (its left, in a left-to-right interface) is inset and
    /// rounded. On by default.
    #[must_use]
    pub fn cap_start_edge(mut self, cap: bool) -> Self {
        self.cap_start = cap;
        self
    }

    /// Whether the band's end is inset and rounded. On by default.
    #[must_use]
    pub fn cap_end_edge(mut self, cap: bool) -> Self {
        self.cap_end = cap;
        self
    }

    /// The band within `bounds`, and its corners, in the reading direction `direction`.
    fn shape(&self, bounds: Rect, direction: TextDirection) -> (Rect, BorderRadius) {
        let (left, right) = match direction {
            TextDirection::Rtl => (self.cap_end, self.cap_start),
            _ => (self.cap_start, self.cap_end),
        };
        let inset = |cap: bool| if cap { BAND_MARGIN } else { 0.0 };
        let round = |cap: bool| if cap { BAND_RADIUS } else { 0.0 };
        let x = bounds.x + inset(left);
        let width = (bounds.width - inset(left) - inset(right)).max(0.0);
        (
            Rect::new(x, bounds.y, width, bounds.height),
            BorderRadius {
                top_left: round(left),
                bottom_left: round(left),
                top_right: round(right),
                bottom_right: round(right),
            },
        )
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for CupertinoPickerDefaultSelectionOverlay {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Percent(1.0),
            height: Dimension::Percent(1.0),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let color = self
            .background
            .unwrap_or_else(|| self.themed.resolve(theme));
        let (rect, radius) = self.shape(bounds, theme.direction);
        scene.draw_rect(
            rect,
            color.fade(status.opacity),
            radius,
            0.0,
            Color::TRANSPARENT,
        );
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoPickerDefaultSelectionOverlay"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Runtime, Text, Ui};
    use frus_core::{Primitive, Size};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Pick(usize),
    }

    const FRUITS: [&str; 6] = ["Apple", "Mango", "Banana", "Orange", "Pear", "Plum"];

    fn picker() -> CupertinoPicker<Msg> {
        CupertinoPicker::new(FRUITS.len(), 32.0, |i| Text::new(FRUITS[i]))
            .selected(2)
            .on_selected(Msg::Pick)
            .label(|i| FRUITS[i].to_string())
    }

    fn lay(root: &dyn Widget<Msg>, theme: &Theme) -> Ui<Msg> {
        build_ui(root, Size::new(320.0, 400.0), &Runtime::default(), theme)
    }

    /// Every primitive, layers opened up, with the opacity of the layers it sits in.
    fn flat(primitives: &[Primitive], opacity: f32, out: &mut Vec<(Primitive, f32)>) {
        for p in primitives {
            match p {
                Primitive::Layer {
                    primitives,
                    opacity: o,
                    ..
                } => flat(primitives, opacity * o, out),
                other => out.push((other.clone(), opacity)),
            }
        }
    }

    fn drawn(ui: &Ui<Msg>) -> Vec<(Primitive, f32)> {
        let mut out = Vec::new();
        flat(ui.scene().primitives(), 1.0, &mut out);
        out
    }

    #[test]
    fn the_band_is_grey_rounded_and_inset_across_the_middle() {
        let ui = lay(&picker(), &Theme::light());
        let band = drawn(&ui)
            .into_iter()
            .find_map(|(p, _)| match p {
                Primitive::Rect {
                    rect,
                    color,
                    radius,
                    ..
                } => Some((rect, color, radius)),
                _ => None,
            })
            .expect("a band");
        let (rect, color, radius) = band;
        assert_eq!(color, Color::rgba8(118, 118, 128, 30));
        assert_eq!(radius.top_left, 8.0);
        assert_eq!(radius.bottom_right, 8.0);
        assert_eq!((rect.x, rect.width), (9.0, 320.0 - 18.0));
        assert_eq!(rect.height, 32.0);
        assert_eq!(rect.y, (CUPERTINO_PICKER_HEIGHT - 32.0) / 2.0);

        let dark = lay(&picker(), &Theme::dark());
        let fill = drawn(&dark).into_iter().find_map(|(p, _)| match p {
            Primitive::Rect { color, .. } => Some(color),
            _ => None,
        });
        assert_eq!(fill, Some(Color::rgba8(118, 118, 128, 61)));
    }

    #[test]
    fn an_uncapped_end_meets_the_edge_square() {
        let band = CupertinoPickerDefaultSelectionOverlay::new().cap_end_edge(false);
        let bounds = Rect::new(0.0, 0.0, 100.0, 32.0);
        let (rect, radius) = band.shape(bounds, TextDirection::Ltr);
        assert_eq!((rect.x, rect.width), (9.0, 91.0));
        assert_eq!((radius.top_left, radius.top_right), (8.0, 0.0));
        // In a right-to-left interface the end is the left.
        let (rect, radius) = band.shape(bounds, TextDirection::Rtl);
        assert_eq!((rect.x, rect.width), (0.0, 91.0));
        assert_eq!((radius.top_left, radius.top_right), (0.0, 8.0));
    }

    #[test]
    fn rows_are_in_the_picker_type_and_dimmed_outside_the_band() {
        let ui = lay(&picker(), &Theme::light());
        let texts: Vec<(String, f32, f32, Color)> = drawn(&ui)
            .into_iter()
            .filter_map(|(p, opacity)| match p {
                Primitive::Text {
                    text, size, color, ..
                } => Some((text.to_string(), opacity, size, color)),
                _ => None,
            })
            .collect();
        let chosen: Vec<_> = texts.iter().filter(|t| t.0 == "Banana").collect();
        assert!(!chosen.is_empty(), "{texts:?}");
        // The chosen row is drawn whole inside the band.
        assert!(
            chosen.iter().any(|t| (t.1 - 1.0).abs() < 1e-5),
            "{chosen:?}"
        );
        for t in &texts {
            assert_eq!(t.2, 21.0, "the picker type: {t:?}");
            assert_eq!(t.3, CupertinoColors::LABEL.resolve(&Theme::light()));
        }
        let dim = |t: &&(String, f32, f32, Color)| {
            (t.1 - CUPERTINO_PICKER_OFF_CENTRE_OPACITY).abs() < 1e-5
        };
        // Its neighbours touch the band: whole within it, dimmed past it.
        for neighbour in ["Mango", "Orange"] {
            let seen: Vec<_> = texts.iter().filter(|t| t.0 == neighbour).collect();
            assert!(seen.iter().any(dim), "{neighbour}: {seen:?}");
        }
        // The rows beyond are dimmed to 44.7 %, and nothing more: no fade on top.
        for beyond in ["Apple", "Pear"] {
            let seen: Vec<_> = texts.iter().filter(|t| t.0 == beyond).collect();
            assert!(!seen.is_empty(), "{beyond} is in front: {texts:?}");
            assert!(seen.iter().all(dim), "{seen:?}");
        }
    }

    #[test]
    fn it_reads_as_one_adjustable_control() {
        let p = picker();
        let ui = lay(&p, &Theme::light());
        let (_, _, props) = ui
            .semantics()
            .iter()
            .find(|(_, _, s)| s.role == frus_core::Role::Slider)
            .expect("an adjustable control");
        assert_eq!(props.value.as_deref(), Some("Banana"));
        assert_eq!(props.range, Some((0.0, 2.0, 5.0)));
    }

    #[test]
    fn the_band_can_be_replaced_or_left_out() {
        let red = Color::rgb(1.0, 0.0, 0.0);
        let own = picker().band(CupertinoPickerDefaultSelectionOverlay::new().background(red));
        let fills: Vec<Color> = drawn(&lay(&own, &Theme::light()))
            .into_iter()
            .filter_map(|(p, _)| match p {
                Primitive::Rect { color, .. } => Some(color),
                _ => None,
            })
            .collect();
        assert_eq!(fills, vec![red]);

        let none = picker().no_selection_overlay();
        assert!(drawn(&lay(&none, &Theme::light()))
            .iter()
            .all(|(p, _)| !matches!(p, Primitive::Rect { .. })));

        let tinted = picker().no_selection_overlay().background_color(red);
        let first = drawn(&lay(&tinted, &Theme::light()))
            .into_iter()
            .find_map(|(p, _)| match p {
                Primitive::Rect { rect, color, .. } => Some((rect, color)),
                _ => None,
            });
        assert_eq!(
            first,
            Some((Rect::new(0.0, 0.0, 320.0, CUPERTINO_PICKER_HEIGHT), red)),
            "a fill behind the whole wheel"
        );
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoTextField`]: the Apple-style text field (milestone 914). A white box with
//! 5-pixel corners and a hairline border holds a borderless [`TextField`] padded by 7, with
//! a widget before it and after it, and a clear button. Each of the three is shown always,
//! never, only while there is text or only while there is none
//! ([`OverlayVisibilityMode`]).

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use frus_core::{Color, FillRule, Path, Point, Rect, Scene, TextStyle};
use frus_layout::{Align, Dimension, Style};

use crate::cupertinocolors::{CupertinoColors, CupertinoDynamicColor};
use crate::cupertinotheme::CupertinoTheme;
use crate::flex::Flex;
use crate::interaction::Status;
use crate::textinput::{TextField, TextFieldStyle};
use crate::theme::Theme;
use crate::widget::Widget;

/// The room round the text (`cupertino/text_field.dart:235`).
const PADDING: f32 = 7.0;
/// The box's corners (`:56`).
const RADIUS: f32 = 5.0;
/// The box's fill: white, or black in the dark (`:51`).
const BACKGROUND: CupertinoDynamicColor =
    CupertinoDynamicColor::with_brightness(CupertinoColors::WHITE, CupertinoColors::BLACK);
/// A disabled box's fill (`:59`).
const DISABLED_BACKGROUND: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0xFFFAFAFA),
    Color::from_argb_u32(0xFF050505),
);
/// The hairline round the box (`:36`).
const BORDER: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0x33000000),
    Color::from_argb_u32(0x33FFFFFF),
);
/// The clear button's colour (`:66`).
const CLEAR_COLOR: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0x33000000),
    Color::from_argb_u32(0x33FFFFFF),
);
/// The clear button: an 18-pixel glyph with 6 pixels either side (`:1315`).
const CLEAR_SIZE: f32 = 18.0;
const CLEAR_PADDING: f32 = 6.0;
/// The caret: 2 wide, rounded by 2 (`:282`).
const CURSOR_WIDTH: f32 = 2.0;
const CURSOR_RADIUS: f32 = 2.0;

/// **When a field's prefix, suffix or clear button shows**, by whether the field has text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OverlayVisibilityMode {
    /// Never.
    Never,
    /// Only while the field has text, typed or given.
    Editing,
    /// Only while the field is empty. A placeholder does not count as text.
    NotEditing,
    /// Always. The default for the prefix and the suffix.
    #[default]
    Always,
}

impl OverlayVisibilityMode {
    /// Whether something in this mode shows, the field having text or not.
    pub fn shows(self, has_text: bool) -> bool {
        match self {
            Self::Never => false,
            Self::Always => true,
            Self::Editing => has_text,
            Self::NotEditing => !has_text,
        }
    }
}

/// **An Apple-style text field**, controlled: it shows the value it is given and reports
/// what is typed.
///
/// ```
/// use frus_widgets::{CupertinoTextField, OverlayVisibilityMode};
///
/// #[derive(Clone)]
/// enum Msg { Name(String) }
/// let _name: CupertinoTextField<Msg> = CupertinoTextField::new("Ada")
///     .placeholder("Name")
///     .clear_button_mode(OverlayVisibilityMode::Editing)
///     .on_input(Msg::Name);
/// ```
///
/// The text is the Apple-style theme's (17 pixels, the label colour), the placeholder the
/// placeholder grey, the caret the theme's primary colour. The box, its border, its corners
/// and the padding can each be changed, or the box left out with
/// [`borderless`](Self::borderless). Anything else the field can do (obscured text, a
/// keyboard type, several lines, a length limit) is set on it through
/// [`field`](Self::field).
pub struct CupertinoTextField<Msg = crate::callback::Callback> {
    value: String,
    field: RefCell<Option<TextField<Msg>>>,
    on_input: Option<Rc<dyn Fn(String) -> Msg>>,
    enabled: bool,
    placeholder: Option<String>,
    prefix: RefCell<Option<Box<dyn Widget<Msg>>>>,
    suffix: RefCell<Option<Box<dyn Widget<Msg>>>>,
    prefix_mode: OverlayVisibilityMode,
    suffix_mode: OverlayVisibilityMode,
    clear_button_mode: OverlayVisibilityMode,
    clear_label: Option<String>,
    padding_x: f32,
    padding_y: f32,
    decorated: bool,
    background: Option<Color>,
    /// The fill when none was given, enabled or not, in place of the white box's: a
    /// widget built on this one (the search field) has its own.
    default_background: Option<CupertinoDynamicColor>,
    border: Option<Option<Color>>,
    radius: f32,
    text_style: Option<TextStyle>,
    placeholder_style: Option<TextStyle>,
    cursor_color: Option<Color>,
    width: Option<f32>,
    built: OnceCell<Vec<Box<dyn Widget<Msg>>>>,
}

impl CupertinoTextField<crate::callback::Callback> {
    /// Drives the field from `controller`: it shows the controller's text, and what is typed
    /// in it, or cleared, is written to the controller. This replaces the text and
    /// `on_input`.
    pub fn controller(mut self, controller: &crate::TextEditingController) -> Self {
        self.value = controller.text();
        if let Some(field) = self.field.get_mut() {
            field.value = controller.text();
        }
        let write = controller.clone();
        self.on_input(move |text| write.set_text(text))
    }
}

impl<Msg: Clone + 'static> CupertinoTextField<Msg> {
    /// A field showing `value`, in its rounded box.
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        Self {
            field: RefCell::new(Some(TextField::new(value.clone()))),
            value,
            on_input: None,
            enabled: true,
            placeholder: None,
            prefix: RefCell::new(None),
            suffix: RefCell::new(None),
            prefix_mode: OverlayVisibilityMode::Always,
            suffix_mode: OverlayVisibilityMode::Always,
            clear_button_mode: OverlayVisibilityMode::Never,
            clear_label: None,
            padding_x: PADDING,
            padding_y: PADDING,
            decorated: true,
            background: None,
            default_background: None,
            border: None,
            radius: RADIUS,
            text_style: None,
            placeholder_style: None,
            cursor_color: None,
            width: None,
            built: OnceCell::new(),
        }
    }

    /// A field with no box: no fill, no border, no corners. The reference's
    /// `CupertinoTextField.borderless`.
    pub fn borderless(value: impl Into<String>) -> Self {
        let mut field = Self::new(value);
        field.decorated = false;
        field
    }

    /// Changes the inner [`TextField`]: obscured text, a keyboard type, an input action,
    /// several lines, a length limit, autofill, and the rest of what a field can do. Its
    /// colours, type, padding and border are this widget's, and set here instead.
    pub fn field(mut self, change: impl FnOnce(TextField<Msg>) -> TextField<Msg>) -> Self {
        let field = self.field.get_mut().take().map(change);
        *self.field.get_mut() = field;
        self.rebuild();
        self
    }

    /// What each keystroke sends, made from the new text. The clear button sends it too,
    /// with the empty text.
    pub fn on_input<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_input: impl Fn(String) -> R + 'static,
    ) -> Self {
        let on_input: Rc<dyn Fn(String) -> Msg> = Rc::new(crate::callback::handler1(on_input));
        self.on_input = Some(on_input.clone());
        self.field(move |f| f.on_input(move |text| on_input(text)))
    }

    /// What pressing the keyboard's action key sends.
    pub fn on_submit(self, message: impl Into<Msg>) -> Self {
        let message = message.into();
        self.field(move |f| f.on_submit(message))
    }

    /// Whether it can be edited. Disabled, its box is greyed (unless its fill was set), and
    /// it neither takes focus nor answers a tap.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self.field(move |f| f.enabled(enabled))
    }

    /// What it shows while it is empty, in the placeholder grey.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self.rebuild();
        self
    }

    /// A widget before the text, inside the box, shown as
    /// [`prefix_mode`](Self::prefix_mode) says.
    pub fn prefix(mut self, prefix: impl Widget<Msg> + 'static) -> Self {
        *self.prefix.get_mut() = Some(Box::new(prefix));
        self.rebuild();
        self
    }

    /// A widget after the text, inside the box, shown as
    /// [`suffix_mode`](Self::suffix_mode) says. When it shows, it takes the clear button's
    /// place.
    pub fn suffix(mut self, suffix: impl Widget<Msg> + 'static) -> Self {
        *self.suffix.get_mut() = Some(Box::new(suffix));
        self.rebuild();
        self
    }

    /// When the prefix shows. Always by default.
    pub fn prefix_mode(mut self, mode: OverlayVisibilityMode) -> Self {
        self.prefix_mode = mode;
        self.rebuild();
        self
    }

    /// When the suffix shows. Always by default.
    pub fn suffix_mode(mut self, mode: OverlayVisibilityMode) -> Self {
        self.suffix_mode = mode;
        self.rebuild();
        self
    }

    /// When the clear button (a grey circle with a cross, after the text) shows. Never by
    /// default; `Editing` shows it while there is text to clear.
    pub fn clear_button_mode(mut self, mode: OverlayVisibilityMode) -> Self {
        self.clear_button_mode = mode;
        self.rebuild();
        self
    }

    /// What a screen reader calls the clear button. The localized "Clear" by default.
    pub fn clear_button_semantic_label(mut self, label: impl Into<String>) -> Self {
        self.clear_label = Some(label.into());
        self.rebuild();
        self
    }

    /// The room round the text, 7 by default. The prefix and the suffix sit outside it.
    pub fn padding(self, padding: f32) -> Self {
        self.padding_symmetric(padding, padding)
    }

    /// The room either side of the text and above and below it.
    pub fn padding_symmetric(mut self, horizontal: f32, vertical: f32) -> Self {
        self.padding_x = horizontal.max(0.0);
        self.padding_y = vertical.max(0.0);
        self.rebuild();
        self
    }

    /// The box's fill. White, or black in the dark, by default.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    /// The fill used when `background_color` is not given, resolved against the theme at
    /// paint, enabled or not.
    pub(crate) fn default_background(mut self, color: CupertinoDynamicColor) -> Self {
        self.default_background = Some(color);
        self
    }

    /// The hairline round the box: a colour, or `None` for no border.
    pub fn border(mut self, color: Option<Color>) -> Self {
        self.border = Some(color);
        self
    }

    /// The box's corners, 5 by default.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius.max(0.0);
        self
    }

    /// The text's type. Unset parts come from the Apple-style theme's text style.
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.text_style = Some(style);
        self.rebuild();
        self
    }

    /// The placeholder's type. Unset parts come from the text's, its colour from the
    /// placeholder grey.
    pub fn placeholder_style(mut self, style: TextStyle) -> Self {
        self.placeholder_style = Some(style);
        self.rebuild();
        self
    }

    /// The caret's colour. The Apple-style theme's primary colour by default.
    pub fn cursor_color(mut self, color: Color) -> Self {
        self.cursor_color = Some(color);
        self.rebuild();
        self
    }

    /// Its width. Unset, it takes the width on offer.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width.max(0.0));
        self
    }

    fn rebuild(&mut self) {
        self.built.take();
    }

    fn has_text(&self) -> bool {
        !self.value.is_empty()
    }

    fn fill(&self, theme: &Theme) -> Option<Color> {
        if !self.decorated {
            return None;
        }
        Some(match (self.background, self.default_background) {
            (Some(color), _) => color,
            (None, Some(own)) => own.resolve(theme),
            (None, None) if !self.enabled => DISABLED_BACKGROUND.resolve(theme),
            (None, None) => BACKGROUND.resolve(theme),
        })
    }

    fn border_color(&self, theme: &Theme) -> Option<Color> {
        if !self.decorated {
            return None;
        }
        self.border.unwrap_or_else(|| Some(BORDER.resolve(theme)))
    }

    /// The text's type: the caller's over the theme's.
    fn resolved_text_style(&self, theme: &Theme) -> TextStyle {
        let base = CupertinoTheme::of(theme).text_theme.text_style;
        match self.text_style {
            Some(own) => base.merge(own),
            None => base,
        }
    }

    /// The box's contents: the prefix, the field, the suffix or the clear button.
    fn assemble(&self, theme: &Theme) -> Vec<Box<dyn Widget<Msg>>> {
        let Some(field) = self.field.borrow_mut().take() else {
            return Vec::new();
        };
        let text = self.resolved_text_style(theme);
        let placeholder_colour = self
            .placeholder_style
            .and_then(|s| s.color)
            .unwrap_or_else(|| CupertinoColors::PLACEHOLDER_TEXT.resolve(theme));
        let cursor = self
            .cursor_color
            .unwrap_or_else(|| CupertinoTheme::of(theme).primary_color);
        let mut field = field
            .borderless()
            .style(TextFieldStyle {
                text_color: text
                    .color
                    .or_else(|| Some(CupertinoColors::LABEL.resolve(theme))),
                label_color: Some(placeholder_colour),
                hint_color: Some(placeholder_colour),
                cursor_color: Some(cursor),
                padding_x: Some(self.padding_x),
                padding_y: Some(self.padding_y),
                ..Default::default()
            })
            .cursor_width(CURSOR_WIDTH)
            .cursor_radius(CURSOR_RADIUS);
        if let Some(size) = text.size {
            field = field.size(size);
        }
        if let Some(placeholder) = &self.placeholder {
            field = field.placeholder(placeholder.clone());
        }

        let has_text = self.has_text();
        let mut row = Flex::<Msg>::row().align(Align::Center);
        if let Some(prefix) = self.prefix.borrow_mut().take() {
            if self.prefix_mode.shows(has_text) {
                row = row.child_boxed(prefix);
            }
        }
        row = row.child(crate::Expanded::new(field));
        let suffix = self.suffix.borrow_mut().take();
        let show_suffix = suffix.is_some() && self.suffix_mode.shows(has_text);
        if let (Some(suffix), true) = (suffix, show_suffix) {
            row = row.child_boxed(suffix);
        } else if self.clear_button_mode.shows(has_text) {
            let label = self
                .clear_label
                .clone()
                .unwrap_or_else(|| crate::localizations::of().clear_button_label().to_string());
            row = row.child(ClearButton {
                enabled: self.enabled && has_text,
                on_tap: self.on_input.as_ref().map(|f| f(String::new())),
                color: CLEAR_COLOR.resolve(theme),
                label,
            });
        }
        vec![Box::new(row)]
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for CupertinoTextField<Msg> {
    /// The whole box is the field's, as the reference's tap region makes it: a tap on the
    /// clear button, a prefix or the padding leaves the field focused and its keyboard up
    /// (milestone 959).
    fn tap_region(&self) -> bool {
        true
    }

    fn style(&self) -> Style {
        Style {
            width: self.width.map_or(Dimension::Auto, Dimension::Length),
            ..Default::default()
        }
    }

    /// The width on offer, as the reference's takes, unless a width was given.
    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        crate::widget::FillAxes {
            horizontal: self.width.is_none(),
            vertical: false,
        }
    }

    fn soft_extent(&self) -> crate::widget::FillAxes {
        crate::widget::FillAxes {
            horizontal: self.width.is_none(),
            vertical: false,
        }
    }

    fn build_themed(&self, theme: &Theme) {
        let _ = self.built.set(self.assemble(theme));
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        self.built.get_or_init(|| self.assemble(&Theme::default()))
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let o = status.opacity;
        let Some(fill) = self.fill(theme) else {
            return;
        };
        let (width, colour) = match self.border_color(theme) {
            Some(colour) => {
                // A hairline: one device pixel, as the reference's zero-width side is.
                let hairline = 1.0 / crate::MediaQuery::of().device_pixel_ratio.max(1.0);
                (hairline, colour.fade(o))
            }
            None => (0.0, Color::TRANSPARENT),
        };
        scene.draw_rect(bounds, fill.fade(o), self.radius, width, colour);
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoTextField"
    }
}

/// The clear button: a grey circle with a cross cut out of it, which sends the empty text.
struct ClearButton<Msg> {
    /// Whether it can be pressed: the field is enabled and has text to clear.
    enabled: bool,
    on_tap: Option<Msg>,
    color: Color,
    label: String,
}

/// The `clear_thick_circled` glyph in a `size`-pixel box at `centre`: a circle with a thick
/// cross cut out, the cut showing whatever is behind.
pub(crate) fn clear_glyph(centre: Point, size: f32) -> Path {
    // The circle fills most of the glyph's box; in an 18-pixel box the cross's arms are 3.4
    // from the middle and 1.8 thick, as the platform's.
    let k = size / CLEAR_SIZE;
    let (r, arm, half) = (size * 0.43, 3.4 * k, 0.9 * k);
    let (cx, cy) = (centre.x, centre.y);
    let cross = [
        (half, arm),
        (half, half),
        (arm, half),
        (arm, -half),
        (half, -half),
        (half, -arm),
        (-half, -arm),
        (-half, -half),
        (-arm, -half),
        (-arm, half),
        (-half, half),
        (-half, arm),
    ];
    let mut plus = Path::new().move_to(Point::new(cx + cross[0].0, cy + cross[0].1));
    for (dx, dy) in &cross[1..] {
        plus = plus.line_to(Point::new(cx + dx, cy + dy));
    }
    let plus = plus.close().rotated(centre, std::f32::consts::FRAC_PI_4);
    Path::circle(centre, r)
        .append(plus)
        .with_fill_rule(FillRule::EvenOdd)
}

impl<Msg: Clone> Widget<Msg> for ClearButton<Msg> {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(CLEAR_SIZE + 2.0 * CLEAR_PADDING),
            height: Dimension::Length(CLEAR_SIZE),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, _theme: &Theme, scene: &mut Scene) {
        let centre = Point::new(
            bounds.x + bounds.width * 0.5,
            bounds.y + bounds.height * 0.5,
        );
        scene.fill_path(
            &clear_glyph(centre, CLEAR_SIZE),
            self.color.fade(status.opacity),
        );
    }

    fn on_click(&self) -> Option<Msg> {
        if !self.enabled {
            return None;
        }
        self.on_tap.clone()
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        let props =
            frus_core::SemanticsProperties::new(frus_core::Role::Button).label(self.label.clone());
        Some(if self.enabled && self.on_tap.is_some() {
            props.clickable()
        } else {
            props.disabled(true)
        })
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoTextField clear button"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Runtime, Ui};
    use frus_core::{Primitive, Size};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Text(String),
        Go,
    }

    fn lay(root: &dyn Widget<Msg>, theme: &Theme) -> Ui<Msg> {
        build_ui(root, Size::new(300.0, 200.0), &Runtime::default(), theme)
    }

    /// The box: the first rounded rectangle painted.
    fn decoration(ui: &Ui<Msg>) -> Option<(Rect, Color, f32, Color)> {
        ui.scene().primitives().iter().find_map(|p| match p {
            Primitive::Rect {
                rect,
                color,
                border_width,
                border_color,
                ..
            } => Some((*rect, *color, *border_width, *border_color)),
            _ => None,
        })
    }

    fn texts(ui: &Ui<Msg>) -> Vec<String> {
        ui.scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Text { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_overlay_modes_follow_the_text() {
        use OverlayVisibilityMode::*;
        assert!(!Never.shows(true) && !Never.shows(false));
        assert!(Always.shows(true) && Always.shows(false));
        assert!(Editing.shows(true) && !Editing.shows(false));
        assert!(!NotEditing.shows(true) && NotEditing.shows(false));
    }

    #[test]
    fn the_box_is_white_rounded_and_hairlined() {
        let theme = Theme::light();
        let field: CupertinoTextField<Msg> = CupertinoTextField::new("Ada").on_input(Msg::Text);
        let ui = lay(&field, &theme);
        let (rect, fill, width, border) = decoration(&ui).expect("a box");
        assert_eq!(fill, CupertinoColors::WHITE);
        assert_eq!(border, Color::from_argb_u32(0x33000000));
        assert!(width > 0.0 && width <= 1.0);
        // The whole width; as tall as a 17-pixel line and 7 above and below.
        assert_eq!(rect.width, 300.0);
        let line = TextStyle::new(17.0).resolved().line_height();
        assert_eq!(rect.height, (line + 14.0).ceil());
        assert_eq!(texts(&ui), vec!["Ada".to_string()]);

        let dark = Theme::dark();
        let ui = lay(&field, &dark);
        let (_, fill, _, border) = decoration(&ui).unwrap();
        assert_eq!(fill, CupertinoColors::BLACK);
        assert_eq!(border, Color::from_argb_u32(0x33FFFFFF));
    }

    #[test]
    fn a_disabled_box_is_greyed_unless_its_fill_was_set() {
        let theme = Theme::light();
        let off: CupertinoTextField<Msg> = CupertinoTextField::new("").enabled(false);
        assert_eq!(
            decoration(&lay(&off, &theme)).unwrap().1,
            Color::from_argb_u32(0xFFFAFAFA)
        );
        let tinted: CupertinoTextField<Msg> = CupertinoTextField::new("")
            .enabled(false)
            .background_color(Color::rgb(1.0, 0.0, 0.0));
        assert_eq!(
            decoration(&lay(&tinted, &theme)).unwrap().1,
            Color::rgb(1.0, 0.0, 0.0)
        );
    }

    #[test]
    fn the_box_can_be_changed_or_left_out() {
        let theme = Theme::light();
        let custom: CupertinoTextField<Msg> = CupertinoTextField::new("x")
            .background_color(Color::rgb(0.0, 0.0, 1.0))
            .border(None)
            .radius(12.0)
            .width(200.0);
        let ui = lay(&custom, &theme);
        let (rect, fill, width, _) = decoration(&ui).unwrap();
        assert_eq!(
            (rect.width, fill, width),
            (200.0, Color::rgb(0.0, 0.0, 1.0), 0.0)
        );

        let bare: CupertinoTextField<Msg> = CupertinoTextField::borderless("x");
        let ui = lay(&bare, &theme);
        assert!(
            !ui.scene().primitives().iter().any(|p| matches!(
                p,
                Primitive::Rect { color, .. } if *color == CupertinoColors::WHITE
            )),
            "a borderless field paints no box"
        );
    }

    #[test]
    fn the_placeholder_shows_while_empty() {
        let theme = Theme::light();
        let empty: CupertinoTextField<Msg> = CupertinoTextField::new("").placeholder("Name");
        assert_eq!(texts(&lay(&empty, &theme)), vec!["Name".to_string()]);
        // In the placeholder grey, or the colour its style gives.
        let colour = |field: &CupertinoTextField<Msg>| {
            lay(field, &theme)
                .scene()
                .primitives()
                .iter()
                .find_map(|p| match p {
                    Primitive::Text { color, .. } => Some(*color),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(
            colour(&empty),
            CupertinoColors::PLACEHOLDER_TEXT.resolve(&theme)
        );
        let red = Color::rgb(1.0, 0.0, 0.0);
        let styled: CupertinoTextField<Msg> = CupertinoTextField::new("")
            .placeholder("Name")
            .placeholder_style(TextStyle::default().color(red));
        assert_eq!(colour(&styled), red);
        let filled: CupertinoTextField<Msg> = CupertinoTextField::new("Ada").placeholder("Name");
        assert_eq!(texts(&lay(&filled, &theme)), vec!["Ada".to_string()]);
    }

    #[test]
    fn the_clear_button_shows_as_told_and_sends_the_empty_text() {
        let theme = Theme::light();
        let with = |value: &str, mode| -> Ui<Msg> {
            let field: CupertinoTextField<Msg> = CupertinoTextField::new(value)
                .clear_button_mode(mode)
                .on_input(Msg::Text);
            lay(&field, &theme)
        };
        let glyphs = |ui: &Ui<Msg>| {
            ui.scene()
                .primitives()
                .iter()
                .filter(|p| matches!(p, Primitive::Path { .. }))
                .count()
        };
        assert_eq!(glyphs(&with("Ada", OverlayVisibilityMode::Editing)), 1);
        assert_eq!(glyphs(&with("", OverlayVisibilityMode::Editing)), 0);
        assert_eq!(glyphs(&with("Ada", OverlayVisibilityMode::Never)), 0);

        let field: CupertinoTextField<Msg> = CupertinoTextField::new("Ada")
            .clear_button_mode(OverlayVisibilityMode::Always)
            .on_input(Msg::Text);
        let rows = Widget::<Msg>::children(&field);
        let clear = rows[0].children().last().expect("the clear button");
        assert_eq!(clear.on_click(), Some(Msg::Text(String::new())));
        let sem = clear.semantics().unwrap();
        assert_eq!(sem.role, frus_core::Role::Button);
        assert_eq!(sem.label.as_deref(), Some("Clear"));

        // An empty field has nothing to clear: the button says so.
        let empty: CupertinoTextField<Msg> = CupertinoTextField::new("")
            .clear_button_mode(OverlayVisibilityMode::Always)
            .on_input(Msg::Text);
        let clear = Widget::<Msg>::children(&empty)[0]
            .children()
            .last()
            .unwrap();
        assert_eq!(clear.on_click(), None);
    }

    #[test]
    fn a_suffix_takes_the_clear_button_s_place() {
        let field: CupertinoTextField<Msg> = CupertinoTextField::new("Ada")
            .prefix(crate::Text::new("@"))
            .suffix(crate::Text::new("kg"))
            .clear_button_mode(OverlayVisibilityMode::Always)
            .on_input(Msg::Text);
        let theme = Theme::light();
        let ui = lay(&field, &theme);
        assert_eq!(texts(&ui), vec!["@".to_string(), "Ada".into(), "kg".into()]);

        // Hidden while there is text, the suffix gives the place back to the button.
        let field: CupertinoTextField<Msg> = CupertinoTextField::new("Ada")
            .prefix(crate::Text::new("@"))
            .prefix_mode(OverlayVisibilityMode::NotEditing)
            .suffix(crate::Text::new("kg"))
            .suffix_mode(OverlayVisibilityMode::NotEditing)
            .clear_button_mode(OverlayVisibilityMode::Always)
            .on_input(Msg::Text);
        let ui = lay(&field, &theme);
        assert_eq!(texts(&ui), vec!["Ada".to_string()]);
        assert!(ui
            .scene()
            .primitives()
            .iter()
            .any(|p| matches!(p, Primitive::Path { .. })));
    }

    #[test]
    fn the_inner_field_takes_what_it_is_told() {
        let field: CupertinoTextField<Msg> = CupertinoTextField::new("secret")
            .field(|f| f.obscure(true))
            .on_submit(Msg::Go);
        let ui = lay(&field, &Theme::light());
        assert!(
            !texts(&ui).iter().any(|t| t.contains("secret")),
            "{:?}",
            texts(&ui)
        );
    }

    #[test]
    fn the_clear_glyph_cuts_its_cross_out() {
        let glyph = clear_glyph(Point::new(9.0, 9.0), CLEAR_SIZE);
        assert_eq!(glyph.fill_rule(), FillRule::EvenOdd);
        assert!(!glyph.is_empty());
    }
}

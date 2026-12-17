// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoSearchTextField`]: the Apple-style search field (milestone 915). A
//! [`CupertinoTextField`] in a grey pill with 9-pixel corners and no border, a magnifier before
//! the text, a filled clear circle after it while there is text, the localized "Search" as its
//! placeholder, and the keyboard's action key reading *Search*.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use frus_core::{Color, FillRule, InsetsDirectional, Path, Point, Rect, Scene, TextStyle};
use frus_layout::{Dimension, Style};

use crate::boxes::Padding;
use crate::cupertinocolors::CupertinoColors;
use crate::cupertinotextfield::{clear_glyph, CupertinoTextField, OverlayVisibilityMode};
use crate::ime::TextInputAction;
use crate::interaction::Status;
use crate::textinput::TextField;
use crate::theme::Theme;
use crate::widget::Widget;

/// The corners (`cupertino/search_field.dart:369`).
const RADIUS: f32 = 9.0;
/// The room either side of the text and above and below it (`:126`).
const PADDING_X: f32 = 5.5;
const PADDING_Y: f32 = 8.0;
/// The icons' size before the text scale (`:128`).
const ITEM_SIZE: f32 = 20.0;
/// Round the magnifier: 6 before it, 8 above and below (`:129`).
const PREFIX_INSETS: InsetsDirectional = InsetsDirectional::new(8.0, 0.0, 8.0, 6.0);
/// Round the clear circle: 5 after it, 8 above and below (`:131`).
const SUFFIX_INSETS: InsetsDirectional = InsetsDirectional::new(8.0, 5.0, 8.0, 0.0);

/// **An Apple-style search field**, controlled: it shows the query it is given and reports
/// what is typed.
///
/// ```
/// use frus_widgets::CupertinoSearchTextField;
///
/// #[derive(Clone)]
/// enum Msg { Query(String), Search }
/// let _search: CupertinoSearchTextField<Msg> = CupertinoSearchTextField::new("")
///     .on_input(Msg::Query)
///     .on_submit(Msg::Search);
/// ```
///
/// The pill is the tertiary system fill, the icons and the placeholder the secondary label
/// colour, all of which follow the dark theme. The clear circle sends the empty query through
/// `on_input`, unless [`on_suffix_tap`](Self::on_suffix_tap) says otherwise. Each icon, its
/// insets, its colour and size, the fill, the corners and the padding can be changed, and
/// anything else a field can do is set through [`field`](Self::field).
pub struct CupertinoSearchTextField<Msg = crate::callback::Callback> {
    value: String,
    inner: RefCell<Option<CupertinoTextField<Msg>>>,
    on_input: Option<Rc<dyn Fn(String) -> Msg>>,
    on_suffix_tap: Option<Msg>,
    enabled: bool,
    placeholder: Option<String>,
    placeholder_style: Option<TextStyle>,
    background: Option<Color>,
    radius: f32,
    padding: (f32, f32),
    item_color: Option<Color>,
    item_size: f32,
    prefix_icon: RefCell<Option<Box<dyn Widget<Msg>>>>,
    suffix_icon: RefCell<Option<Box<dyn Widget<Msg>>>>,
    prefix_insets: InsetsDirectional,
    suffix_insets: InsetsDirectional,
    suffix_mode: OverlayVisibilityMode,
    suffix_label: Option<String>,
    built: OnceCell<CupertinoTextField<Msg>>,
}

impl CupertinoSearchTextField<crate::callback::Callback> {
    /// Drives the field from `controller`: it shows the controller's text, and what is typed
    /// in it, or cleared, is written to the controller. This replaces the query and
    /// `on_input`.
    pub fn controller(mut self, controller: &crate::TextEditingController) -> Self {
        self.value = controller.text();
        self.change(|inner| inner.controller(controller));
        let write = controller.clone();
        self.on_input(move |text| write.set_text(text))
    }
}

impl<Msg: Clone + 'static> CupertinoSearchTextField<Msg> {
    /// A search field showing `query`.
    pub fn new(query: impl Into<String>) -> Self {
        let value = query.into();
        let inner = CupertinoTextField::new(value.clone())
            .border(None)
            .field(|f| f.action(TextInputAction::Search));
        Self {
            value,
            inner: RefCell::new(Some(inner)),
            on_input: None,
            on_suffix_tap: None,
            enabled: true,
            placeholder: None,
            placeholder_style: None,
            background: None,
            radius: RADIUS,
            padding: (PADDING_X, PADDING_Y),
            item_color: None,
            item_size: ITEM_SIZE,
            prefix_icon: RefCell::new(None),
            suffix_icon: RefCell::new(None),
            prefix_insets: PREFIX_INSETS,
            suffix_insets: SUFFIX_INSETS,
            suffix_mode: OverlayVisibilityMode::Editing,
            suffix_label: None,
            built: OnceCell::new(),
        }
    }

    fn change(&mut self, change: impl FnOnce(CupertinoTextField<Msg>) -> CupertinoTextField<Msg>) {
        let inner = self.inner.get_mut().take().map(change);
        *self.inner.get_mut() = inner;
        self.built.take();
    }

    fn rebuild(mut self) -> Self {
        self.built.take();
        self
    }

    /// Changes the inner [`TextField`]: a keyboard type, autofill, a length limit, and the
    /// rest of what a field can do. Its action key reads *Search* unless changed here.
    pub fn field(mut self, change: impl FnOnce(TextField<Msg>) -> TextField<Msg>) -> Self {
        self.change(|inner| inner.field(change));
        self
    }

    /// What each keystroke sends, made from the new query. The clear circle sends it too,
    /// with the empty query.
    pub fn on_input<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_input: impl Fn(String) -> R + 'static,
    ) -> Self {
        let on_input: Rc<dyn Fn(String) -> Msg> = Rc::new(crate::callback::handler1(on_input));
        self.on_input = Some(on_input.clone());
        self.change(|inner| inner.on_input(move |text| on_input(text)));
        self
    }

    /// What pressing the keyboard's *Search* key sends.
    pub fn on_submit(mut self, message: impl Into<Msg>) -> Self {
        let message = message.into();
        self.change(|inner| inner.on_submit(message));
        self
    }

    /// What tapping the clear circle sends, in place of the empty query through `on_input`.
    pub fn on_suffix_tap(mut self, message: impl Into<Msg>) -> Self {
        self.on_suffix_tap = Some(message.into());
        self.rebuild()
    }

    /// Whether it can be edited. Disabled, it neither takes focus nor answers a tap; its
    /// pill keeps its fill.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self.change(|inner| inner.enabled(enabled));
        self
    }

    /// What it shows while empty. The localized "Search" by default.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self.rebuild()
    }

    /// The placeholder's type. Its colour is the secondary label colour unless set here.
    pub fn placeholder_style(mut self, style: TextStyle) -> Self {
        self.placeholder_style = Some(style);
        self.rebuild()
    }

    /// The query's type. Unset parts come from the Apple-style theme's text style.
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.change(|inner| inner.text_style(style));
        self
    }

    /// The caret's colour. The Apple-style theme's primary colour by default.
    pub fn cursor_color(mut self, color: Color) -> Self {
        self.change(|inner| inner.cursor_color(color));
        self
    }

    /// The pill's fill. The tertiary system fill by default.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background = Some(color);
        self.rebuild()
    }

    /// The pill's corners, 9 by default.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius.max(0.0);
        self.rebuild()
    }

    /// The room either side of the query and above and below it: 5.5 and 8 by default.
    pub fn padding(mut self, horizontal: f32, vertical: f32) -> Self {
        self.padding = (horizontal.max(0.0), vertical.max(0.0));
        self.rebuild()
    }

    /// The icons' colour. The secondary label colour by default.
    pub fn item_color(mut self, color: Color) -> Self {
        self.item_color = Some(color);
        self.rebuild()
    }

    /// The icons' size before the text scale, 20 by default. Like the platform's, they grow
    /// with the reader's text size.
    pub fn item_size(mut self, size: f32) -> Self {
        self.item_size = size.max(0.0);
        self.rebuild()
    }

    /// A widget in place of the magnifier.
    pub fn prefix_icon(mut self, icon: impl Widget<Msg> + 'static) -> Self {
        *self.prefix_icon.get_mut() = Some(Box::new(icon));
        self.rebuild()
    }

    /// A widget in place of the clear circle. Tapping it does what tapping the circle does.
    pub fn suffix_icon(mut self, icon: impl Widget<Msg> + 'static) -> Self {
        *self.suffix_icon.get_mut() = Some(Box::new(icon));
        self.rebuild()
    }

    /// The room round the magnifier: 6 before it and 8 above and below by default.
    pub fn prefix_insets(mut self, insets: InsetsDirectional) -> Self {
        self.prefix_insets = insets;
        self.rebuild()
    }

    /// The room round the clear circle: 5 after it and 8 above and below by default.
    pub fn suffix_insets(mut self, insets: InsetsDirectional) -> Self {
        self.suffix_insets = insets;
        self.rebuild()
    }

    /// When the clear circle shows. Only while there is a query, by default.
    pub fn suffix_mode(mut self, mode: OverlayVisibilityMode) -> Self {
        self.suffix_mode = mode;
        self.rebuild()
    }

    /// What a screen reader calls the clear circle. The localized "Clear" by default.
    pub fn suffix_semantic_label(mut self, label: impl Into<String>) -> Self {
        self.suffix_label = Some(label.into());
        self.rebuild()
    }

    /// Its width. Unset, it takes the width on offer.
    pub fn width(mut self, width: f32) -> Self {
        self.change(|inner| inner.width(width));
        self
    }

    /// The configured text field, its theme-dependent parts resolved against `theme`.
    fn assemble(&self, theme: &Theme) -> CupertinoTextField<Msg> {
        let Some(inner) = self.inner.borrow_mut().take() else {
            return CupertinoTextField::new(self.value.clone());
        };
        let has_text = !self.value.is_empty();
        let item_color = self
            .item_color
            .unwrap_or_else(|| CupertinoColors::SECONDARY_LABEL.resolve(theme));
        // The icons follow the reader's text size, as the platform's do.
        let size = crate::MediaQuery::of().scaled(self.item_size);
        let placeholder = self
            .placeholder
            .clone()
            .unwrap_or_else(|| crate::localizations::of().search_field_label().to_string());
        let placeholder_style = self.placeholder_style.unwrap_or_default();
        let placeholder_style = TextStyle {
            color: placeholder_style
                .color
                .or_else(|| Some(CupertinoColors::SECONDARY_LABEL.resolve(theme))),
            ..placeholder_style
        };

        let prefix: Box<dyn Widget<Msg>> = match self.prefix_icon.borrow_mut().take() {
            Some(icon) => icon,
            None => Box::new(SearchGlyph {
                size,
                color: item_color,
            }),
        };
        let on_tap = match &self.on_suffix_tap {
            Some(message) => Some(message.clone()),
            // Clearing an empty query changes nothing, so it sends nothing.
            None if has_text => self.on_input.as_ref().map(|f| f(String::new())),
            None => None,
        };
        let suffix = SuffixButton {
            enabled: self.enabled && on_tap.is_some(),
            on_tap,
            size,
            color: item_color,
            label: self
                .suffix_label
                .clone()
                .unwrap_or_else(|| crate::localizations::of().clear_button_label().to_string()),
            icon: self.suffix_icon.borrow_mut().take().into_iter().collect(),
        };
        // The fill is resolved when painted, against the theme of that frame.
        let inner = match self.background {
            Some(color) => inner.background_color(color),
            None => inner.default_background(CupertinoColors::TERTIARY_SYSTEM_FILL),
        };
        inner
            .radius(self.radius)
            .padding_symmetric(self.padding.0, self.padding.1)
            .placeholder(placeholder)
            .placeholder_style(placeholder_style)
            .prefix(Padding::new(self.prefix_insets, prefix))
            .suffix(Padding::new(self.suffix_insets, suffix))
            .suffix_mode(self.suffix_mode)
    }

    fn built(&self) -> &CupertinoTextField<Msg> {
        self.built.get_or_init(|| {
            let theme = Theme::default();
            let field = self.assemble(&theme);
            field.build_themed(&theme);
            field
        })
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for CupertinoSearchTextField<Msg> {
    /// The pill is the field's, as the text field's box is: its magnifier and its clear
    /// circle leave the field focused (milestone 959).
    fn tap_region(&self) -> bool {
        self.built().tap_region()
    }

    fn style(&self) -> Style {
        self.built().style()
    }

    fn fill_axes(&self, theme: &Theme) -> crate::widget::FillAxes {
        self.built().fill_axes(theme)
    }

    fn soft_extent(&self) -> crate::widget::FillAxes {
        self.built().soft_extent()
    }

    fn build_themed(&self, theme: &Theme) {
        if self.built.get().is_none() {
            let field = self.assemble(theme);
            field.build_themed(theme);
            let _ = self.built.set(field);
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        self.built().children()
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        self.built().paint(bounds, status, theme, scene);
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoSearchTextField"
    }
}

/// The magnifier: a ring with a handle down to the right, in a `size`-pixel box.
struct SearchGlyph {
    size: f32,
    color: Color,
}

/// The magnifier's two parts in a `size`-pixel box at `origin`: the ring (even-odd, so its
/// middle shows through) and the handle. In a 20-pixel box the ring is 7 round and 1.6
/// thick, centred 8.6 in, and the handle 2.2 thick, running 45 degrees out from it.
fn search_glyph(origin: Point, size: f32) -> (Path, Path) {
    let k = size / ITEM_SIZE;
    let centre = Point::new(origin.x + 8.6 * k, origin.y + 8.6 * k);
    let ring = Path::circle(centre, 7.0 * k)
        .append(Path::circle(centre, 5.4 * k))
        .with_fill_rule(FillRule::EvenOdd);
    // The handle, drawn along the x axis from the ring's inside edge, then turned 45 degrees.
    let (from, to, half) = (5.6 * k, 13.2 * k, 1.1 * k);
    let handle = Path::new()
        .move_to(Point::new(centre.x + from, centre.y - half))
        .line_to(Point::new(centre.x + to, centre.y - half))
        .line_to(Point::new(centre.x + to, centre.y + half))
        .line_to(Point::new(centre.x + from, centre.y + half))
        .close()
        .rotated(centre, std::f32::consts::FRAC_PI_4);
    (ring, handle)
}

impl<Msg: Clone> Widget<Msg> for SearchGlyph {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(self.size),
            height: Dimension::Length(self.size),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, _theme: &Theme, scene: &mut Scene) {
        let (ring, handle) = search_glyph(Point::new(bounds.x, bounds.y), self.size);
        let color = self.color.fade(status.opacity);
        scene.fill_path(&ring, color);
        scene.fill_path(&handle, color);
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoSearchTextField magnifier"
    }
}

/// The clear circle, or the widget given in its place, which sends what clearing sends.
struct SuffixButton<Msg> {
    /// Whether it can be pressed: the field is enabled and a tap has something to send.
    enabled: bool,
    on_tap: Option<Msg>,
    size: f32,
    color: Color,
    label: String,
    icon: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for SuffixButton<Msg> {
    fn style(&self) -> Style {
        if !self.icon.is_empty() {
            return Style::default();
        }
        Style {
            width: Dimension::Length(self.size),
            height: Dimension::Length(self.size),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.icon
    }

    fn paint(&self, bounds: Rect, status: Status, _theme: &Theme, scene: &mut Scene) {
        if !self.icon.is_empty() {
            return;
        }
        let centre = Point::new(
            bounds.x + bounds.width * 0.5,
            bounds.y + bounds.height * 0.5,
        );
        scene.fill_path(
            &clear_glyph(centre, self.size),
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
        "CupertinoSearchTextField clear button"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Runtime, Ui};
    use frus_core::{Primitive, Size};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Query(String),
        Cancel,
    }

    fn lay(root: &dyn Widget<Msg>, theme: &Theme) -> Ui<Msg> {
        build_ui(root, Size::new(300.0, 200.0), &Runtime::default(), theme)
    }

    fn pill(ui: &Ui<Msg>) -> (Rect, Color, f32, f32) {
        ui.scene()
            .primitives()
            .iter()
            .find_map(|p| match p {
                Primitive::Rect {
                    rect,
                    color,
                    radius,
                    border_width,
                    ..
                } => Some((*rect, *color, radius.top_left, *border_width)),
                _ => None,
            })
            .expect("a pill")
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

    fn paths(ui: &Ui<Msg>) -> usize {
        ui.scene()
            .primitives()
            .iter()
            .filter(|p| matches!(p, Primitive::Path { .. }))
            .count()
    }

    /// The node holding the clear circle, found by its debug name.
    fn suffix(field: &CupertinoSearchTextField<Msg>) -> Option<&dyn Widget<Msg>> {
        fn find(w: &dyn Widget<Msg>) -> Option<&dyn Widget<Msg>> {
            if w.debug_name() == "CupertinoSearchTextField clear button" {
                return Some(w);
            }
            w.children().iter().find_map(|c| find(c.as_ref()))
        }
        field.children().iter().find_map(|c| find(c.as_ref()))
    }

    #[test]
    fn the_pill_is_grey_rounded_and_borderless() {
        let field: CupertinoSearchTextField<Msg> = CupertinoSearchTextField::new("");
        let ui = lay(&field, &Theme::light());
        let (rect, fill, radius, border) = pill(&ui);
        assert_eq!(fill, Color::rgba8(118, 118, 128, 30));
        assert_eq!((radius, border), (9.0, 0.0));
        assert_eq!(rect.width, 300.0);
        // Its height is the taller of the line with 8 above and below and the icons with
        // theirs: 20 + 16.
        let line = TextStyle::new(17.0).resolved().line_height();
        assert_eq!(rect.height, (line + 16.0).max(36.0).ceil());

        let ui = lay(&field, &Theme::dark());
        assert_eq!(pill(&ui).1, Color::rgba8(118, 118, 128, 61));
    }

    #[test]
    fn it_says_search_and_shows_a_magnifier() {
        let field: CupertinoSearchTextField<Msg> = CupertinoSearchTextField::new("");
        let ui = lay(&field, &Theme::light());
        assert_eq!(texts(&ui), vec!["Search".to_string()]);
        // The magnifier's ring and handle; no clear circle while empty.
        assert_eq!(paths(&ui), 2);
        let placeholder = ui
            .scene()
            .primitives()
            .iter()
            .find_map(|p| match p {
                Primitive::Text { color, .. } => Some(*color),
                _ => None,
            })
            .unwrap();
        assert_eq!(placeholder, Color::rgba8(60, 60, 67, 153));

        let own: CupertinoSearchTextField<Msg> =
            CupertinoSearchTextField::new("").placeholder("Find a city");
        assert_eq!(texts(&lay(&own, &Theme::light())), vec!["Find a city"]);
    }

    #[test]
    fn the_clear_circle_shows_with_a_query_and_clears_it() {
        let field: CupertinoSearchTextField<Msg> =
            CupertinoSearchTextField::new("rust").on_input(Msg::Query);
        let ui = lay(&field, &Theme::light());
        assert_eq!(texts(&ui), vec!["rust".to_string()]);
        assert_eq!(paths(&ui), 3, "the magnifier's two parts and the circle");
        let clear = suffix(&field).expect("the clear circle");
        assert_eq!(clear.on_click(), Some(Msg::Query(String::new())));
        let sem = clear.semantics().unwrap();
        assert_eq!(sem.label.as_deref(), Some("Clear"));

        // An empty query shows no circle by default; shown anyway, it has nothing to send.
        let always: CupertinoSearchTextField<Msg> = CupertinoSearchTextField::new("")
            .suffix_mode(OverlayVisibilityMode::Always)
            .on_input(Msg::Query);
        assert_eq!(suffix(&always).unwrap().on_click(), None);
    }

    #[test]
    fn the_suffix_tap_can_be_replaced_and_a_disabled_field_ignores_it() {
        let field: CupertinoSearchTextField<Msg> = CupertinoSearchTextField::new("rust")
            .on_input(Msg::Query)
            .on_suffix_tap(Msg::Cancel);
        assert_eq!(suffix(&field).unwrap().on_click(), Some(Msg::Cancel));

        let off: CupertinoSearchTextField<Msg> = CupertinoSearchTextField::new("rust")
            .on_input(Msg::Query)
            .enabled(false);
        let clear = suffix(&off).unwrap();
        assert_eq!(clear.on_click(), None);
        assert!(clear.semantics().unwrap().disabled);
        // The pill keeps its fill when disabled.
        assert_eq!(
            pill(&lay(&off, &Theme::light())).1,
            Color::rgba8(118, 118, 128, 30)
        );
    }

    #[test]
    fn the_pill_and_the_icons_can_be_changed() {
        let red = Color::rgb(1.0, 0.0, 0.0);
        let field: CupertinoSearchTextField<Msg> = CupertinoSearchTextField::new("")
            .background_color(Color::rgb(0.0, 0.0, 1.0))
            .radius(4.0)
            .item_color(red)
            .prefix_icon(crate::Text::new("?"))
            .width(200.0);
        let ui = lay(&field, &Theme::light());
        let (rect, fill, radius, _) = pill(&ui);
        assert_eq!(
            (rect.width, fill, radius),
            (200.0, Color::rgb(0.0, 0.0, 1.0), 4.0)
        );
        assert_eq!(texts(&ui), vec!["?".to_string(), "Search".into()]);
        assert_eq!(paths(&ui), 0, "the magnifier was replaced");

        let tinted: CupertinoSearchTextField<Msg> =
            CupertinoSearchTextField::new("").item_color(red);
        let ui = lay(&tinted, &Theme::light());
        assert!(ui
            .scene()
            .primitives()
            .iter()
            .any(|p| matches!(p, Primitive::Path { fill: Some(c), .. } if *c == red)));
    }

    #[test]
    fn its_action_key_reads_search() {
        fn searches(w: &dyn Widget<Msg>) -> bool {
            w.ime().action == TextInputAction::Search
                || w.children().iter().any(|c| searches(c.as_ref()))
        }
        let field: CupertinoSearchTextField<Msg> = CupertinoSearchTextField::new("");
        assert!(field.children().iter().any(|c| searches(c.as_ref())));
    }

    #[test]
    fn the_magnifier_fits_its_box() {
        let (ring, handle) = search_glyph(Point::new(0.0, 0.0), 20.0);
        assert_eq!(ring.fill_rule(), FillRule::EvenOdd);
        let mut scene = Scene::new();
        scene.fill_path(&ring, Color::BLACK);
        scene.fill_path(&handle, Color::BLACK);
        let b = scene.primitives()[0]
            .bounds()
            .union(scene.primitives()[1].bounds());
        assert!(b.x >= 0.0 && b.y >= 0.0, "{b:?}");
        assert!(b.x + b.width <= 20.0 && b.y + b.height <= 20.0, "{b:?}");
    }
}

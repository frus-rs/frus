// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoContextMenu`] and [`CupertinoContextMenuAction`]: the Apple-style menu a long
//! press opens over a dimmed screen (milestone 924) — what was held, a little larger and with
//! rounded corners, and a sheet of actions under it or beside it.
//!
//! # Where "is it open" lives
//!
//! In the application, as a [`CupertinoContextMenuState`]: closed, or open over the box the
//! held widget had on the screen. One field and one message carrying the new state, as the
//! other menus here have it.

use std::cell::Cell;
use std::rc::Rc;

use frus_core::{Color, Insets, Point, Rect, Scene, Size};
use frus_layout::{Align, Dimension, FlexDirection, Justify, Style};

use crate::cupertinocolors::CupertinoDynamicColor;
use crate::cupertinocontextmenuaction::CupertinoContextMenuAction;
use crate::customlayout::{ChildAxis, ChildConstraints, ChildLayout};
use crate::interaction::Status;
use crate::lazy::Lazy;
use crate::portal::Placement;
use crate::theme::Theme;
use crate::widget::Widget;

/// How much larger the held widget is shown, at most, and at least where the screen has no
/// room for more (`context_menu.dart:23`, `:28`).
const OPEN_SCALE: f32 = 1.15;
const MIN_SCALE: f32 = 1.02;
/// The corners of the held widget's preview (`:33`).
const PREVIEW_RADIUS: f32 = 12.0;
/// The room between the preview, the sheet and the screen's edges (`:1092`).
const PADDING: f32 = 20.0;
/// The sheet of actions: its width, its corners, and its scrollbar's room at either end
/// (`:1349-1351`, `:1374`).
const MENU_WIDTH: f32 = 250.0;
const MENU_RADIUS: f32 = 13.0;
const SCROLLBAR_MARGIN: f32 = 13.0;
/// The line between two actions (`:1394`).
const BORDER_WIDTH: f32 = 0.4;
/// The screen behind the menu, dimmed (`:774`).
const BARRIER: Color = Color::from_argb_u32(0x6604_040F);
/// The sheet's colour and the line between its actions (`:53`, `:58`).
pub(crate) const BACKGROUND: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0xFFF1_F1F1),
    Color::from_argb_u32(0xFF21_2122),
);
const BORDER: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0xFFA9_A9AF),
    Color::from_argb_u32(0xFF57_585A),
);
/// **Whether a [`CupertinoContextMenu`] is open**, and over which box: the one the held widget
/// had on the screen, in the window's logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CupertinoContextMenuState {
    over: Option<Rect>,
}

impl CupertinoContextMenuState {
    /// The menu closed.
    pub fn closed() -> Self {
        Self::default()
    }

    /// The menu open over `rect`, the held widget's box in the window's logical pixels.
    pub fn open_over(rect: Rect) -> Self {
        Self { over: Some(rect) }
    }

    /// Whether the menu is open.
    pub fn is_open(&self) -> bool {
        self.over.is_some()
    }

    /// The box the menu opened over, if it is open.
    pub fn rect(&self) -> Option<Rect> {
        self.over
    }
}

/// Where the sheet hangs from the preview: its start, its centre or its end, after where the
/// held widget is on the screen (`context_menu.dart:412`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Location {
    Left,
    Center,
    Right,
}

fn location(over: Rect, screen_width: f32) -> Location {
    let center = screen_width / 2.0;
    let mid = over.x + over.width / 2.0;
    let divides = over.x < center && over.x + over.width > center;
    if divides && (center - mid).abs() <= over.width / 4.0 {
        Location::Center
    } else if mid > center {
        Location::Right
    } else {
        Location::Left
    }
}

/// How much larger the preview may grow and stay inside what the screen shows
/// (`context_menu.dart:434`).
fn scale_factor(over: Rect, safe: Insets, screen: Size) -> f32 {
    let (cx, cy) = (over.x + over.width / 2.0, over.y + over.height / 2.0);
    let w = over.width.max(f32::EPSILON);
    let h = over.height.max(f32::EPSILON);
    let horizontal = (2.0 * (cx - safe.left) / w).min(2.0 * (screen.width - safe.right - cx) / w);
    let vertical = (2.0 * (cy - safe.top) / h).min(2.0 * (screen.height - safe.bottom - cy) / h);
    horizontal.min(vertical).clamp(MIN_SCALE, OPEN_SCALE)
}

/// **Where the preview and the sheet go** (`context_menu.dart:1461`): `preview` and `menu`
/// are their sizes, `over` the held widget's box and `bounds` what the screen shows. In
/// portrait the preview is centred across the held widget with its bottom on the widget's
/// middle, and the sheet under it, against its start, its middle or its end; in landscape the
/// two sit side by side across the middle of the screen, the sheet first when the widget is on
/// the right. Both are held [`PADDING`] inside the bounds. Returns their top-left corners.
fn place(
    preview: Size,
    menu: Size,
    over: Rect,
    bounds: Rect,
    landscape: bool,
    at: Location,
) -> (Point, Point) {
    let (first, second, menu_first, max_left, max_top) = if landscape {
        let menu_first = at == Location::Right;
        let total = preview.width + menu.width + PADDING;
        let left = bounds.x + bounds.width / 2.0 - total / 2.0;
        let top = bounds.y + bounds.height / 2.0 - preview.height.max(menu.height) / 2.0;
        let dx = if menu_first {
            menu.width
        } else {
            preview.width
        } + PADDING;
        (
            Point::new(left, top),
            Point::new(dx, 0.0),
            menu_first,
            bounds.x + bounds.width - total,
            bounds.y + bounds.height,
        )
    } else {
        let left = over.x + over.width / 2.0 - preview.width / 2.0;
        let top = over.y + over.height / 2.0 - preview.height;
        let dx = match at {
            Location::Center => preview.width / 2.0 - menu.width / 2.0,
            Location::Left => 0.0,
            Location::Right => preview.width - menu.width,
        };
        (
            Point::new(left, top),
            Point::new(dx, preview.height + PADDING),
            false,
            bounds.x + bounds.width - (preview.width + PADDING),
            bounds.y + bounds.height - (preview.height + menu.height + PADDING),
        )
    };
    // The reference's clamp: the lower bound wins where the two cross.
    let clamp = |v: f32, lo: f32, hi: f32| v.min(hi).max(lo);
    let corner = Point::new(
        clamp(first.x, bounds.x + PADDING, max_left),
        clamp(first.y, bounds.y + PADDING, max_top),
    );
    let next = Point::new(corner.x + second.x, corner.y + second.y);
    if menu_first {
        (next, corner)
    } else {
        (corner, next)
    }
}

/// What a [`CupertinoContextMenu`] was told, until it is laid out.
struct MenuParts<Msg> {
    child: Box<dyn Widget<Msg>>,
    state: CupertinoContextMenuState,
    on_change: Rc<dyn Fn(CupertinoContextMenuState) -> Msg>,
    actions: Vec<Box<dyn Widget<Msg>>>,
    preview: Option<Box<dyn Widget<Msg>>>,
    enabled: bool,
}

/// **The Apple-style context menu**: held, the widget it wraps is shown a little larger over a
/// dimmed screen, with a sheet of [`CupertinoContextMenuAction`]s under it — or beside it, in
/// landscape.
///
/// ```
/// use frus_widgets::{
///     CupertinoContextMenu, CupertinoContextMenuAction, CupertinoContextMenuState, Icons, Text,
/// };
///
/// #[derive(Clone)]
/// enum Msg { Menu(CupertinoContextMenuState), Share, Delete }
///
/// let state = CupertinoContextMenuState::closed();
/// let _menu: CupertinoContextMenu<Msg> = CupertinoContextMenu::new(Text::new("Photo"), &state, Msg::Menu)
///     .action(
///         CupertinoContextMenuAction::new(Text::new("Share"))
///             .trailing_icon(Icons::SHARE)
///             .on_pressed(Msg::Share),
///     )
///     .action(
///         CupertinoContextMenuAction::new(Text::new("Delete"))
///             .destructive()
///             .on_pressed(Msg::Delete),
///     );
/// ```
///
/// The application keeps the [`CupertinoContextMenuState`] and is sent the new one when it
/// should change: open, after a long press, over the box the widget had; closed, after a tap
/// on the dimmed screen, Back or Escape. An action's own message is sent when it is chosen —
/// **close the menu when you handle it**, as a menu's rows are handled here.
///
/// While the menu is open the widget's place on the page stays empty, and the widget is shown
/// in the menu instead: up to 1.15 times larger (less where the screen has no room), its
/// corners rounded. [`preview`](Self::preview) shows something else there, at its own size.
/// The sheet is 250 points wide and scrolls where the screen is too short for it.
pub struct CupertinoContextMenu<Msg = crate::callback::Callback> {
    inner: Lazy<MenuParts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoContextMenu<Msg> {
    /// A context menu over `child`, open as `state` says, sending `on_change` the state it
    /// should have next.
    pub fn new<R1: crate::callback::IntoMsg<Msg>>(
        child: impl Widget<Msg> + 'static,
        state: &CupertinoContextMenuState,
        on_change: impl Fn(CupertinoContextMenuState) -> R1 + 'static,
    ) -> Self {
        let on_change = crate::callback::handler1(on_change);
        Self {
            inner: Lazy::new(
                MenuParts {
                    child: Box::new(child),
                    state: *state,
                    on_change: Rc::new(on_change),
                    actions: Vec::new(),
                    preview: None,
                    enabled: true,
                },
                build_menu,
            ),
        }
    }

    /// Adds an action to the sheet, under the ones before it.
    #[must_use]
    pub fn action(mut self, action: CupertinoContextMenuAction<Msg>) -> Self {
        self.inner.parts_mut().actions.push(Box::new(action));
        self
    }

    /// What the open menu shows in the widget's stead, at its own size: a larger picture, a
    /// page's preview. By default the widget itself, scaled up, its corners rounded.
    #[must_use]
    pub fn preview(mut self, preview: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().preview = Some(Box::new(preview));
        self
    }

    /// Whether a long press opens the menu. A disabled one is its child.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.inner.parts_mut().enabled = enabled;
        self
    }
}

crate::composite::composite_widget!(CupertinoContextMenu);

fn build_menu<Msg: Clone + 'static>(p: MenuParts<Msg>) -> Box<dyn Widget<Msg>> {
    let enabled = p.enabled && !p.actions.is_empty();
    let seen = Rc::new(Cell::new(None));
    let open = p.state.rect().filter(|_| enabled);
    let mut children: Vec<Box<dyn Widget<Msg>>> = Vec::new();
    match open {
        Some(over) => {
            // Its place on the page, kept empty while it is shown in the menu.
            children.push(Box::new(
                crate::SizedBox::empty()
                    .width(over.width)
                    .height(over.height),
            ));
            children.push(build_layer(
                over,
                p.child,
                p.preview,
                p.actions,
                &p.on_change,
            ));
        }
        None => children.push(p.child),
    }
    Box::new(Menu {
        on_change: p.on_change,
        enabled,
        open: open.is_some(),
        seen,
        children,
    })
}

/// The open menu: the whole window, dimmed by the scrim under it, with the preview and the
/// sheet placed on it.
fn build_layer<Msg: Clone + 'static>(
    over: Rect,
    child: Box<dyn Widget<Msg>>,
    preview: Option<Box<dyn Widget<Msg>>>,
    actions: Vec<Box<dyn Widget<Msg>>>,
    on_change: &Rc<dyn Fn(CupertinoContextMenuState) -> Msg>,
) -> Box<dyn Widget<Msg>> {
    let media = crate::MediaQuery::of();
    let screen = media.size;
    let safe = media.padding;
    let bounds = Rect::new(
        safe.left,
        safe.top,
        (screen.width - safe.left - safe.right).max(0.0),
        (screen.height - safe.top - safe.bottom).max(0.0),
    );
    let landscape = screen.width > screen.height;
    let at = location(over, screen.width);
    let scaled = preview.is_none();
    let scale = scale_factor(over, safe, screen);
    let shown: Box<dyn Widget<Msg>> = match preview {
        Some(preview) => preview,
        None => Box::new(
            crate::SizedBox::new(
                crate::Transform::scale(scale)
                    .child(crate::ClipRRect::new(PREVIEW_RADIUS / scale).child(BoxedChild(child))),
            )
            .width(over.width)
            .height(over.height),
        ),
    };

    let layout = crate::CustomMultiChildLayout::new(move |size, layout: &mut ChildLayout<'_>| {
        let child_room_width =
            (bounds.width - 2.0 * PADDING - if landscape { MENU_WIDTH } else { 0.0 }).max(0.0);
        let child_room_height = (bounds.height - PADDING).max(0.0);
        let laid = layout.layout_child(
            Part::Preview,
            ChildConstraints::loose(Size::new(
                child_room_width.min(size.width),
                child_room_height.min(size.height),
            )),
        );
        // A scaled widget takes the room its scaled size covers.
        let preview = if scaled {
            Size::new(laid.width * scale, laid.height * scale)
        } else {
            laid
        };
        let menu_room = if landscape {
            child_room_height
        } else {
            (child_room_height - preview.height - PADDING).max(0.0)
        };
        let menu = layout.layout_child(
            Part::Sheet,
            ChildConstraints {
                width: ChildAxis::Exactly(MENU_WIDTH),
                height: ChildAxis::AtMost(menu_room),
            },
        );
        let (preview_at, menu_at) = place(preview, menu, over, bounds, landscape, at);
        let grown = Point::new(
            (preview.width - laid.width) / 2.0,
            (preview.height - laid.height) / 2.0,
        );
        layout.position_child(
            Part::Preview,
            Point::new(preview_at.x + grown.x, preview_at.y + grown.y),
        );
        layout.position_child(Part::Sheet, menu_at);
    })
    .width(screen.width)
    .height(screen.height)
    .child(Part::Preview, BoxedChild(shown))
    .child(Part::Sheet, Sheet::new(actions));

    Box::new(Layer {
        dismiss: on_change(CupertinoContextMenuState::closed()),
        width: screen.width,
        height: screen.height,
        children: vec![Box::new(layout)],
    })
}

/// The two things placed on the open menu.
#[derive(Hash)]
enum Part {
    Preview,
    Sheet,
}

/// A boxed widget, as a widget: what a layout taking `impl Widget` is handed.
pub(crate) struct BoxedChild<Msg>(pub(crate) Box<dyn Widget<Msg>>);

impl<Msg: Clone> Widget<Msg> for BoxedChild<Msg> {
    fn style(&self) -> Style {
        Style::default()
    }

    fn style_themed(&self, theme: &Theme) -> Style {
        crate::nested::nested_box(self.0.style_themed(theme))
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        std::slice::from_ref(&self.0)
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }
}

/// The sheet of actions: 250 wide, rounded, a line between two actions, scrolling where it
/// is held shorter than they are.
struct Sheet;

impl Sheet {
    #[allow(clippy::new_ret_no_self)]
    fn new<Msg: Clone + 'static>(actions: Vec<Box<dyn Widget<Msg>>>) -> impl Widget<Msg> {
        let mut column = crate::Flex::column().align(Align::Stretch);
        for (i, action) in actions.into_iter().enumerate() {
            column = if i == 0 {
                column.child_boxed(action)
            } else {
                column.child(TopBorder {
                    children: vec![action],
                })
            };
        }
        crate::ClipRRect::new(MENU_RADIUS).child(SheetSurface {
            children: vec![Box::new(
                crate::CupertinoScrollbar::new(crate::SingleChildScrollView::new().child(column))
                    .main_axis_margin(SCROLLBAR_MARGIN),
            )],
        })
    }
}

/// The sheet's colour, under its actions.
struct SheetSurface<Msg> {
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for SheetSurface<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align: Align::Stretch,
            ..Style::default()
        }
    }

    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        crate::widget::FillAxes::WIDTH
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        scene.draw_rect(
            bounds,
            BACKGROUND.resolve(theme).fade(status.opacity),
            0.0,
            0.0,
            Color::TRANSPARENT,
        );
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// A press on the sheet between two actions is the sheet's, not the dimmed screen's.
    fn opaque(&self) -> bool {
        true
    }
}

/// An action after the first, with the thin line over it.
struct TopBorder<Msg> {
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for TopBorder<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align: Align::Stretch,
            ..Style::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    /// Over the action, as the reference's foreground decoration is.
    fn paint_over(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        scene.draw_rect(
            Rect::new(bounds.x, bounds.y, bounds.width, BORDER_WIDTH),
            BORDER.resolve(theme).fade(status.opacity),
            0.0,
            0.0,
            Color::TRANSPARENT,
        );
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }
}

/// The open menu's whole window: a tap on it, away from the preview and the sheet, closes
/// the menu.
struct Layer<Msg> {
    dismiss: Msg,
    width: f32,
    height: f32,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for Layer<Msg> {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(self.width),
            height: Dimension::Length(self.height),
            ..Style::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        // Only ever built for a menu that is enabled and open: a disabled one has no layer.
        Some(self.dismiss.clone())
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoContextMenuLayer"
    }
}

/// The menu itself: the widget (or its empty place, while open), and the open menu.
struct Menu<Msg> {
    on_change: Rc<dyn Fn(CupertinoContextMenuState) -> Msg>,
    enabled: bool,
    open: bool,
    /// The box the widget was last painted in, on the window: what a long press opens over.
    seen: Rc<Cell<Option<Rect>>>,
    /// `[child]`, or `[its empty place, the open menu]`.
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone + 'static> Menu<Msg> {
    /// What opens the menu, as a closure that outlives the menu: over the box the widget was
    /// painted in, or round the point held when it has not been painted.
    #[allow(clippy::type_complexity)]
    fn opener(&self) -> Option<Rc<dyn Fn(Point) -> Option<Msg>>> {
        (self.enabled && !self.open).then(|| {
            let on_change = self.on_change.clone();
            let seen = self.seen.clone();
            Rc::new(move |at: Point| {
                let over = seen.get().unwrap_or(Rect::new(at.x, at.y, 0.0, 0.0));
                Some(on_change(CupertinoContextMenuState::open_over(over)))
            }) as Rc<dyn Fn(Point) -> Option<Msg>>
        })
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for Menu<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            justify: Justify::Start,
            ..Style::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {
        self.seen.set(Some(bounds));
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// What registers the widget as held-able: the walk paints it first, so this opens over
    /// the box it was just painted in.
    fn on_long_press(&self) -> Option<Msg> {
        let over = self.seen.get().unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
        self.opener()
            .and_then(|open| open(Point::new(over.x, over.y)))
    }

    fn on_long_press_at(&self, at: Point) -> Option<Msg> {
        self.opener().and_then(|open| open(at))
    }

    /// Kept by the frame: a menu built during layout is gone from the shell's tree by the
    /// time the hold fires, as a [`ContextMenu`](crate::ContextMenu)'s is.
    fn on_long_press_point(&self) -> Option<Rc<dyn Fn(Point) -> Option<Msg>>> {
        self.opener()
    }

    fn overlay(&self) -> Option<(&dyn Widget<Msg>, Placement)> {
        self.children
            .get(1)
            .map(|layer| (layer.as_ref(), Placement::Center))
    }

    /// Back and Escape close it; a tap on the dimmed screen is the layer's own.
    fn overlay_dismiss(&self) -> Option<Msg> {
        self.open
            .then(|| (self.on_change)(CupertinoContextMenuState::closed()))
    }

    fn overlay_scrim(&self, _theme: &Theme) -> Option<Color> {
        Some(BARRIER)
    }

    /// What it wraps says what it is; the menu adds whether it is open.
    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        self.enabled
            .then(|| frus_core::SemanticsProperties::new(frus_core::Role::None).expanded(self.open))
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoContextMenu"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::cupertinobutton::AllPrimitives;
    use crate::cupertinocolors::CupertinoColors;
    use crate::{build_ui, Container, Runtime, Text, Ui};
    use frus_core::Primitive;

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Menu(CupertinoContextMenuState),
        Share,
    }

    const RED: Color = Color::rgb(1.0, 0.0, 0.0);

    fn page(state: &CupertinoContextMenuState) -> impl Widget<Msg> {
        crate::Flex::column()
            .width(400.0)
            .height(800.0)
            .align(Align::Start)
            .child(crate::SizedBox::empty().height(300.0))
            .child(crate::Padding::new(
                Insets::new(0.0, 0.0, 0.0, 150.0),
                CupertinoContextMenu::new(
                    Container::<Msg>::new()
                        .width(100.0)
                        .height(100.0)
                        .color(RED),
                    state,
                    Msg::Menu,
                )
                .action(CupertinoContextMenuAction::new(Text::new("Share")).on_pressed(Msg::Share))
                .action(CupertinoContextMenuAction::new(Text::new("Delete")).destructive()),
            ))
    }

    fn lay(state: &CupertinoContextMenuState, theme: &Theme) -> Ui<Msg> {
        crate::MediaQuery::new(Size::new(400.0, 800.0)).scope(|| {
            build_ui(
                &page(state),
                Size::new(400.0, 800.0),
                &Runtime::default(),
                theme,
            )
        })
    }

    fn rects(ui: &Ui<Msg>) -> Vec<(Rect, Color)> {
        ui.scene()
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Rect { rect, color, .. } => Some((*rect, *color)),
                _ => None,
            })
            .collect()
    }

    /// Where `text` is drawn, and in what colour.
    fn text_at(ui: &Ui<Msg>, wanted: &str) -> (Point, Color) {
        ui.scene()
            .all()
            .into_iter()
            .find_map(|p| match p {
                Primitive::Text {
                    position,
                    text,
                    color,
                    ..
                } if text == wanted => Some((*position, *color)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no {wanted:?}"))
    }

    fn click(ui: &Ui<Msg>, at: Point) -> Option<Msg> {
        ui.hit(at).and_then(|id| ui.msg_for(id))
    }

    #[test]
    fn closed_it_is_its_child() {
        let ui = lay(&CupertinoContextMenuState::closed(), &Theme::light());
        let red: Vec<_> = rects(&ui).into_iter().filter(|(_, c)| *c == RED).collect();
        assert_eq!(red.len(), 1);
        assert_eq!(red[0].0, Rect::new(150.0, 300.0, 100.0, 100.0));
        assert!(!rects(&ui).iter().any(|(_, c)| *c == BARRIER));
    }

    #[test]
    fn open_it_dims_the_screen_and_shows_the_preview_and_the_sheet() {
        let over = Rect::new(150.0, 300.0, 100.0, 100.0);
        let ui = lay(&CupertinoContextMenuState::open_over(over), &Theme::light());
        let all = rects(&ui);
        assert!(
            all.iter()
                .any(|(r, c)| *c == BARRIER && r.width >= 400.0 && r.height >= 800.0),
            "the dimmed screen: {all:?}"
        );
        // The widget is drawn once, in the menu, at its own size: the scaling is the
        // scene's transform.
        let red: Vec<_> = all.iter().filter(|(_, c)| *c == RED).collect();
        assert_eq!(red.len(), 1, "{red:?}");
        // The sheet: 250 wide, the sheet's grey, under the preview's 115-point box.
        let sheet = BACKGROUND.resolve(&Theme::light());
        let sheets: Vec<_> = all
            .iter()
            .filter(|(r, c)| *c == sheet && (r.width - MENU_WIDTH).abs() < 0.5)
            .collect();
        assert!(!sheets.is_empty(), "{all:?}");
        let top = sheets.iter().map(|(r, _)| r.y).fold(f32::MAX, f32::min);
        assert!((top - (235.0 + 115.0 + PADDING)).abs() < 0.5, "{top}");
        let (share, _) = text_at(&ui, "Share");
        let (delete, _) = text_at(&ui, "Delete");
        assert!(share.y + 40.0 < delete.y, "{share:?} {delete:?}");
        // Under the preview's middle, 15.5 in from the sheet's start.
        assert!(
            (share.x - (200.0 - MENU_WIDTH / 2.0 + 15.5)).abs() < 1.0,
            "{share:?}"
        );
    }

    #[test]
    fn an_action_says_what_it_does_in_its_colour() {
        let over = Rect::new(150.0, 300.0, 100.0, 100.0);
        let theme = Theme::light();
        let ui = lay(&CupertinoContextMenuState::open_over(over), &theme);
        let red = CupertinoColors::DESTRUCTIVE_RED.resolve(&theme);
        let label = CupertinoColors::LABEL.resolve(&theme);
        assert_eq!(text_at(&ui, "Delete").1, red);
        assert_eq!(text_at(&ui, "Share").1, label);
    }

    #[test]
    fn a_tap_on_the_dimmed_screen_closes_it_and_an_action_sends_its_message() {
        let over = Rect::new(150.0, 300.0, 100.0, 100.0);
        let ui = lay(&CupertinoContextMenuState::open_over(over), &Theme::light());
        assert_eq!(
            click(&ui, Point::new(20.0, 20.0)),
            Some(Msg::Menu(CupertinoContextMenuState::closed()))
        );
        let (share, _) = text_at(&ui, "Share");
        assert_eq!(
            click(&ui, Point::new(share.x + 2.0, share.y + 8.0)),
            Some(Msg::Share)
        );
        // Between the sheet's actions and its edge is the sheet's, not the screen's.
        assert_eq!(
            click(&ui, Point::new(share.x - 10.0, share.y + 8.0)),
            Some(Msg::Share)
        );
    }

    const SCREEN: Rect = Rect::new(0.0, 0.0, 400.0, 800.0);

    #[test]
    fn the_sheet_hangs_from_where_the_widget_is() {
        let at = |x: f32, w: f32| location(Rect::new(x, 100.0, w, 50.0), 400.0);
        assert_eq!(at(150.0, 100.0), Location::Center);
        assert_eq!(at(20.0, 100.0), Location::Left);
        assert_eq!(at(280.0, 100.0), Location::Right);
        assert_eq!(
            at(170.0, 100.0),
            Location::Center,
            "a little off the middle"
        );
        assert_eq!(at(100.0, 160.0), Location::Center);
        assert_eq!(
            at(10.0, 220.0),
            Location::Left,
            "across the middle, but far off it"
        );
    }

    #[test]
    fn the_preview_grows_only_as_far_as_the_screen_allows() {
        let screen = Size::new(400.0, 800.0);
        let none = Insets::new(0.0, 0.0, 0.0, 0.0);
        let mid = Rect::new(150.0, 300.0, 100.0, 100.0);
        assert_eq!(scale_factor(mid, none, screen), OPEN_SCALE);
        let wide = Rect::new(10.0, 300.0, 380.0, 100.0);
        let grown = scale_factor(wide, none, screen);
        assert!((grown - 400.0 / 380.0).abs() < 1e-4, "{grown}");
        let edge = Rect::new(0.0, 300.0, 100.0, 100.0);
        assert_eq!(scale_factor(edge, none, screen), MIN_SCALE, "never less");
    }

    #[test]
    fn in_portrait_the_sheet_goes_under_the_preview() {
        let over = Rect::new(150.0, 300.0, 100.0, 100.0);
        let preview = Size::new(115.0, 115.0);
        let menu = Size::new(MENU_WIDTH, 129.0);
        let (p, m) = place(preview, menu, over, SCREEN, false, Location::Center);
        // Centred across the widget, its bottom on the widget's middle.
        assert_eq!(p, Point::new(142.5, 235.0));
        assert_eq!(m, Point::new(142.5 + 57.5 - 125.0, 235.0 + 115.0 + PADDING));
        let (p, m) = place(preview, menu, over, SCREEN, false, Location::Left);
        assert_eq!(m.x, p.x, "against the preview's start");
        let (p, m) = place(preview, menu, over, SCREEN, false, Location::Right);
        assert_eq!(m.x + menu.width, p.x + preview.width, "against its end");
    }

    #[test]
    fn the_preview_and_sheet_stay_inside_the_screen() {
        let menu = Size::new(MENU_WIDTH, 300.0);
        let preview = Size::new(115.0, 115.0);
        // Held at the very top: pushed down to the padding.
        let top = Rect::new(150.0, 0.0, 100.0, 50.0);
        let (p, _) = place(preview, menu, top, SCREEN, false, Location::Center);
        assert_eq!(p.y, PADDING);
        // Held at the bottom: raised so the sheet fits under it.
        let bottom = Rect::new(150.0, 760.0, 100.0, 40.0);
        let (p, m) = place(preview, menu, bottom, SCREEN, false, Location::Center);
        assert_eq!(m.y + menu.height, 800.0);
        assert_eq!(p.y, 800.0 - (115.0 + 300.0 + PADDING));
    }

    #[test]
    fn in_landscape_they_sit_side_by_side() {
        let screen = Rect::new(0.0, 0.0, 800.0, 400.0);
        let preview = Size::new(200.0, 100.0);
        let menu = Size::new(MENU_WIDTH, 172.0);
        let left = Rect::new(40.0, 40.0, 100.0, 60.0);
        let (p, m) = place(preview, menu, left, screen, true, Location::Left);
        let total = 200.0 + MENU_WIDTH + PADDING;
        assert_eq!(p, Point::new(400.0 - total / 2.0, 200.0 - 86.0));
        assert_eq!(m, Point::new(p.x + 200.0 + PADDING, p.y));
        // On the right, the sheet comes first.
        let (p, m) = place(preview, menu, left, screen, true, Location::Right);
        assert_eq!(m, Point::new(400.0 - total / 2.0, 200.0 - 86.0));
        assert_eq!(p.x, m.x + MENU_WIDTH + PADDING);
    }
}

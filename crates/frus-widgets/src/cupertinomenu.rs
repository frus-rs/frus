// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoMenuAnchor`], [`CupertinoMenuItem`] and [`CupertinoMenuDivider`]: the Apple-style
//! pull-down menu (milestone 995) — the reference's `menu_anchor.dart` in its Cupertino form.
//!
//! A panel 250 points wide (262 on a tablet) over a blur of the screen, its corners
//! continuous, its rows separated by hairlines and its groups by an eight-point band. It grows
//! out of its anchor: the reference scales it from the anchor's edge, and fades it in, as one.
//!
//! # Where "is it open" lives
//!
//! In the application, as with [`MenuAnchor`](crate::MenuAnchor): a flag the anchor is built
//! with, and a message a press outside the panel sends to close it. A row's message is the
//! application's to act on, and to close the menu with, as the reference's rows close their
//! menu first and then run their action.
//!
//! # Where it goes
//!
//! Where the reference puts it (`menu_anchor.dart:940`, `:1285`): below the anchor when the
//! anchor is in the upper 55 % of the screen and above it otherwise; lined up with the
//! anchor's start edge in the left two fifths, its end edge in the right two fifths, and
//! centred on it between; eight points off the anchor; flipped across the anchor where it
//! would leave the screen, and held eight points inside the screen where flipping does not
//! help.

use frus_core::{
    AlignmentDirectional, BlurStyle, BorderRadius, ClipShape, Color, FillRule, LayerFilter, Path,
    Primitive, Rect, Scene, Size, TextOverflow, TextStyle,
};
use frus_layout::{Align, Dimension, FlexDirection, Style};

use crate::cupertinocolors::{CupertinoColors, CupertinoDynamicColor};
use crate::cupertinocontextmenu::BoxedChild;
use crate::cupertinolistsection::{body, styled};
use crate::icons::IconData;
use crate::interaction::{Interaction, Status};
use crate::lazy::Lazy;
use crate::portal::{OverlayPresentation, Placement};
use crate::theme::Theme;
use crate::widget::Widget;

/// The menu's width on a phone and on a tablet, which starts at 768 points wide
/// (`menu_anchor.dart:116-143`).
const PHONE_WIDTH: f32 = 250.0;
const TABLET_WIDTH: f32 = 262.0;
const TABLET_FROM: f32 = 768.0;
/// The panel's continuous corners (`dialog.dart:574`, `menu_anchor.dart:1183`).
const RADIUS: f32 = 13.0;
/// The blur under the panel (`CupertinoPopupSurface.defaultBlurSigma`).
const BLUR: f32 = 30.0;
/// The panel's fill over the blur (`dialog.dart:118`).
const SURFACE: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0xCCF2_F2F2),
    Color::from_argb_u32(0xCC2D_2D2D),
);
/// How far the panel stands off its anchor, and off the screen's edges (`:773`, `:333`).
pub(crate) const ATTACHMENT: f32 = 8.0;
const SCREEN_PADDING: f32 = ATTACHMENT;
/// The shadow round the panel: its spread, its blur and its colour at full strength
/// (`:1183-1223`). It is never painted under the panel, which is translucent.
const SHADOW_SPREAD: f32 = 50.0;
const SHADOW_SIGMA: f32 = 50.0;
const SHADOW: Color = Color::from_argb_u32(0x1F00_000A);
/// How long the panel takes to open and to close: the reference's springs, 337 ms with a
/// bounce of 0.2 and 409 ms with none (`:529`, `:535`). Both are drawn as the critically
/// damped response of the same stiffness; the opening's 1.5 % overshoot does not show.
const OPEN_SECONDS: f32 = 0.42;
const OPEN_OMEGA: f32 = 18.64 * OPEN_SECONDS;
const CLOSE_SECONDS: f32 = 0.5;
const CLOSE_OMEGA: f32 = 15.36 * CLOSE_SECONDS;

/// A row's type at the default text size: 17 points on a 22-point line for the title, 15 on
/// 20 for the subtitle (`:161`, `:175`, `:1948-1985`).
const TITLE_SIZE: f32 = 17.0;
const TITLE_HEIGHT: f32 = 22.0 / 17.0;
const TITLE_TRACKING: f32 = -0.43;
const SUBTITLE_SIZE: f32 = 15.0;
const SUBTITLE_HEIGHT: f32 = 20.0 / 15.0;
const SUBTITLE_TRACKING: f32 = -0.23;
/// A row's least height and the room above and below its title: the first baseline 28 from
/// the top and the last 16 from the bottom, round a 22-point line (`:2135-2136`, `:2185`).
const ROW_MIN: f32 = 44.0;
const ROW_PAD_Y: f32 = 11.0;
/// The room either side of a row with nothing at that end (`:2117`).
const ROW_PAD_X: f32 = 16.0;
/// The leading and trailing columns, and where in them a picture's middle sits
/// (`:2126-2133`, `:2163-2170`): 32 wide with the middle 58.4 % across, 44 wide with the
/// middle 16 points in.
const LEADING_WIDTH: f32 = 32.0;
const LEADING_MIDDLE: f32 = 0.584;
const TRAILING_WIDTH: f32 = 44.0;
const TRAILING_MIDDLE: f32 = 16.0;
/// The size of a leading and of a trailing icon (`:1926-1942`).
const LEADING_ICON: f32 = 15.0;
const TRAILING_ICON: f32 = 21.0;

/// A row's title, its subtitle, and its highlight while pressed, focused and hovered
/// (`:1861-1909`).
const TITLE: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0xF500_0000),
    Color::from_argb_u32(0xF5FF_FFFF),
);
const SUBTITLE: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0x8C00_0000),
    Color::from_argb_u32(0x66FF_FFFF),
);
const PRESSED: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0x1A32_3232),
    Color::from_argb_u32(0x1AFF_FFFF),
);
const FOCUSED: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0x1332_3232),
    Color::from_argb_u32(0x13FF_FFFF),
);
const HOVERED: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0x0D32_3232),
    Color::from_argb_u32(0x0DFF_FFFF),
);
/// The hairline between two rows (`:1539-1555`) and the band between two groups
/// (`:1598-1603`).
const HAIRLINE: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0x4000_0000),
    Color::from_argb_u32(0x40FF_FFFF),
);
const BAND: CupertinoDynamicColor = CupertinoDynamicColor::with_brightness(
    Color::from_argb_u32(0x1400_0000),
    Color::from_argb_u32(0x2900_0000),
);
const BAND_HEIGHT: f32 = 8.0;

/// **A row of a [`CupertinoMenuAnchor`]**: a title, and optionally a subtitle under it, a
/// picture at its start and one at its end (`menu_anchor.dart:1719`).
///
/// The title is 17 points in the label's colour, two lines at most; the subtitle 15 points,
/// paler. A row that sends nothing is disabled, its title grey. A destructive one is red. If
/// any row of a menu has a leading picture, every row keeps the room for one, so the titles
/// line up.
pub struct CupertinoMenuItem<Msg = crate::callback::Callback> {
    child: Box<dyn Widget<Msg>>,
    subtitle: Option<Box<dyn Widget<Msg>>>,
    leading: Option<Slot<Msg>>,
    trailing: Option<Slot<Msg>>,
    on_pressed: Option<Msg>,
    destructive: bool,
}

/// What a row's leading or trailing column holds. An icon is kept as data so it takes the
/// title's colour when the row is built, whatever order the row was described in.
enum Slot<Msg> {
    Widget(Box<dyn Widget<Msg>>),
    Icon(IconData),
}

impl<Msg: Clone + 'static> CupertinoMenuItem<Msg> {
    /// A row showing `child`, usually a [`Text`](crate::Text).
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            child: Box::new(child),
            subtitle: None,
            leading: None,
            trailing: None,
            on_pressed: None,
            destructive: false,
        }
    }

    /// A row whose title is `label`.
    pub fn text(label: impl Into<String>) -> Self {
        Self::new(crate::Text::new(label))
    }

    /// The message a press sends. Without one the row is disabled.
    #[must_use]
    pub fn on_pressed(mut self, msg: impl Into<Msg>) -> Self {
        self.on_pressed = Some(msg.into());
        self
    }

    /// A second, paler line under the title.
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Widget<Msg> + 'static) -> Self {
        self.subtitle = Some(Box::new(subtitle));
        self
    }

    /// The picture at the row's start, in a 32-point column.
    #[must_use]
    pub fn leading(mut self, leading: impl Widget<Msg> + 'static) -> Self {
        self.leading = Some(Slot::Widget(Box::new(leading)));
        self
    }

    /// An icon at the row's start, 15 points, in the title's colour.
    #[must_use]
    pub fn leading_icon(mut self, icon: IconData) -> Self {
        self.leading = Some(Slot::Icon(icon));
        self
    }

    /// The picture at the row's end, in a 44-point column.
    #[must_use]
    pub fn trailing(mut self, trailing: impl Widget<Msg> + 'static) -> Self {
        self.trailing = Some(Slot::Widget(Box::new(trailing)));
        self
    }

    /// An icon at the row's end, 21 points, in the title's colour.
    #[must_use]
    pub fn trailing_icon(mut self, icon: IconData) -> Self {
        self.trailing = Some(Slot::Icon(icon));
        self
    }

    /// A row that deletes or destroys something: its title and its icons red.
    #[must_use]
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
}

/// **The band between two groups of a [`CupertinoMenuAnchor`]'s rows**: eight points of a
/// darker shade, across the panel (`menu_anchor.dart:1581`). No hairline is drawn either side
/// of it.
#[derive(Clone, Copy, Debug, Default)]
pub struct CupertinoMenuDivider;

impl CupertinoMenuDivider {
    /// A band between two groups.
    pub const fn new() -> Self {
        Self
    }
}

/// One entry of a menu: a row or a band.
enum Entry<Msg> {
    Item(CupertinoMenuItem<Msg>),
    Divider,
}

impl<Msg> From<CupertinoMenuItem<Msg>> for Entry<Msg> {
    fn from(item: CupertinoMenuItem<Msg>) -> Self {
        Entry::Item(item)
    }
}

/// What a [`CupertinoMenuAnchor`] was told, until it is laid out.
struct AnchorParts<Msg> {
    anchor: Box<dyn Widget<Msg>>,
    open: bool,
    on_dismiss: Msg,
    entries: Vec<Entry<Msg>>,
    width: Option<f32>,
}

/// **The Apple-style pull-down menu** (`menu_anchor.dart:320`): an anchor, and while `open`, a
/// panel of [`CupertinoMenuItem`]s and [`CupertinoMenuDivider`]s floating over a blur of the
/// screen next to it.
///
/// It grows out of the anchor's edge as it fades in, and shrinks back into it. A press
/// outside the panel, Escape or Back send `on_dismiss`; a row sends its own message, and the
/// application closes the menu by building it with `open` false. The keyboard's focus stays
/// in the panel while it is open.
///
/// ```ignore
/// CupertinoMenuAnchor::new(
///     CupertinoButton::new(Icon::new(Icons::MORE_HORIZ)).on_pressed(Msg::OpenMenu),
///     model.menu_open,
///     Msg::CloseMenu,
/// )
/// .item(CupertinoMenuItem::text("Share").trailing_icon(Icons::SHARE).on_pressed(Msg::Share))
/// .item(CupertinoMenuItem::text("Duplicate").on_pressed(Msg::Duplicate))
/// .divider()
/// .item(CupertinoMenuItem::text("Delete").destructive().on_pressed(Msg::Delete))
/// ```
pub struct CupertinoMenuAnchor<Msg = crate::callback::Callback> {
    inner: Lazy<AnchorParts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoMenuAnchor<Msg> {
    /// A menu hanging from `anchor`, shown while `open`; a press outside it sends
    /// `on_dismiss`.
    pub fn new(anchor: impl Widget<Msg> + 'static, open: bool, on_dismiss: Msg) -> Self {
        Self {
            inner: Lazy::new(
                AnchorParts {
                    anchor: Box::new(anchor),
                    open,
                    on_dismiss,
                    entries: Vec::new(),
                    width: None,
                },
                build_anchor,
            ),
        }
    }

    /// Adds a row.
    #[must_use]
    pub fn item(mut self, item: CupertinoMenuItem<Msg>) -> Self {
        self.inner.parts_mut().entries.push(item.into());
        self
    }

    /// Adds the band between two groups.
    #[must_use]
    pub fn divider(mut self) -> Self {
        self.inner
            .parts_mut()
            .entries
            .push(CupertinoMenuDivider::new().into());
        self
    }

    /// The panel's width, over the reference's 250 on a phone and 262 on a tablet.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.inner.parts_mut().width = Some(width.max(0.0));
        self
    }
}

impl<Msg: Clone + 'static> From<CupertinoMenuDivider> for Entry<Msg> {
    fn from(_: CupertinoMenuDivider) -> Self {
        Entry::Divider
    }
}

crate::composite::composite_widget!(CupertinoMenuAnchor);

/// An icon in a row's title colour, resolved under the theme it is drawn in.
fn icon_in_title_colour<Msg: Clone + 'static>(
    icon: IconData,
    size: f32,
    destructive: bool,
    enabled: bool,
) -> impl Widget<Msg> {
    crate::ThemeBuilder::new(move |theme: &Theme| {
        crate::Icon::new(icon)
            .size(size)
            .color(title_colour(destructive, enabled, theme))
    })
}

/// A row's title colour: grey when it sends nothing, red when it destroys, the label's
/// otherwise.
fn title_colour(destructive: bool, enabled: bool, theme: &Theme) -> Color {
    if !enabled {
        CupertinoColors::SYSTEM_GREY.resolve(theme)
    } else if destructive {
        CupertinoColors::DESTRUCTIVE_RED.resolve(theme)
    } else {
        TITLE.resolve(theme)
    }
}

/// The panel's width under the media the menu is shown in.
fn menu_width(own: Option<f32>) -> f32 {
    own.unwrap_or_else(|| {
        if crate::MediaQuery::of().size.width < TABLET_FROM {
            PHONE_WIDTH
        } else {
            TABLET_WIDTH
        }
    })
}

fn build_anchor<Msg: Clone + 'static>(p: AnchorParts<Msg>) -> Box<dyn Widget<Msg>> {
    let mut children = vec![p.anchor];
    if !p.entries.is_empty() {
        children.push(Box::new(build_panel(p.entries, menu_width(p.width))));
    }
    Box::new(AnchorShell {
        open: p.open,
        on_dismiss: p.on_dismiss,
        children,
    })
}

/// The rows, the hairlines between them and the bands between groups, on the panel.
fn build_panel<Msg: Clone + 'static>(entries: Vec<Entry<Msg>>, width: f32) -> PanelSurface<Msg> {
    let lead_column = entries
        .iter()
        .any(|e| matches!(e, Entry::Item(item) if item.leading.is_some()));
    let media = crate::MediaQuery::of();
    let hairline = 1.0 / media.device_pixel_ratio.max(1.0);
    let mut column = crate::Flex::column().align(Align::Stretch);
    let mut previous_was_row = false;
    for entry in entries {
        match entry {
            Entry::Divider => {
                column = column.child(Band::<Msg> {
                    height: BAND_HEIGHT,
                    color: BAND,
                    children: Vec::new(),
                });
                previous_was_row = false;
            }
            Entry::Item(item) => {
                // A hairline between two rows, never next to a band (`:872-900`).
                if previous_was_row {
                    column = column.child(Band::<Msg> {
                        height: hairline,
                        color: HAIRLINE,
                        children: Vec::new(),
                    });
                }
                column = column.child_boxed(build_row(item, lead_column));
                previous_was_row = true;
            }
        }
    }
    PanelSurface {
        width,
        children: vec![Box::new(crate::ClipRSuperellipse::new(RADIUS).child(
            crate::BackdropFilter::blur(BLUR).child(Band {
                height: f32::NAN,
                color: SURFACE,
                children: vec![Box::new(crate::SingleChildScrollView::new().child(column))],
            }),
        ))],
    }
}

/// One row: its columns, its words, and what a press sends.
fn build_row<Msg: Clone + 'static>(
    item: CupertinoMenuItem<Msg>,
    lead_column: bool,
) -> Box<dyn Widget<Msg>> {
    let enabled = item.on_pressed.is_some();
    let destructive = item.destructive;
    let mut row = crate::Flex::row().align(Align::Center);
    if lead_column {
        // The picture's middle 58.4 % across the column, for the 15-point icon it usually is.
        let at = 2.0 * (LEADING_MIDDLE * LEADING_WIDTH - LEADING_ICON * 0.5)
            / (LEADING_WIDTH - LEADING_ICON)
            - 1.0;
        let mut slot = crate::Container::new()
            .width(LEADING_WIDTH)
            .alignment(AlignmentDirectional::new(at, 0.0));
        if let Some(leading) = item.leading {
            slot = slot.child(BoxedChild(fill(
                leading,
                LEADING_ICON,
                destructive,
                enabled,
            )));
        }
        row = row.child(slot);
    } else {
        row = row.child(crate::SizedBox::new(crate::Flex::<Msg>::row()).width(ROW_PAD_X));
    }
    let title = styled(item.child, false, move |t| {
        title_style(t).color(title_colour(destructive, enabled, t))
    });
    let mut words = crate::Flex::column()
        .align(Align::Stretch)
        .child(BoxedChild(lines(title, 2)));
    if let Some(subtitle) = item.subtitle {
        words = words
            .child(crate::SizedBox::new(crate::Flex::<Msg>::row()).height(1.0))
            .child(BoxedChild(styled(subtitle, false, |t| {
                body(t)
                    .size(SUBTITLE_SIZE)
                    .height(SUBTITLE_HEIGHT)
                    .letter_spacing(SUBTITLE_TRACKING)
                    .color(SUBTITLE.resolve(t))
            })));
    }
    row = row.child(crate::Expanded::new(words));
    match item.trailing {
        Some(trailing) => {
            let at = 2.0 * (TRAILING_MIDDLE - TRAILING_ICON * 0.5)
                / (TRAILING_WIDTH - TRAILING_ICON)
                - 1.0;
            row = row.child(
                crate::Container::new()
                    .width(TRAILING_WIDTH)
                    .alignment(AlignmentDirectional::new(at, 0.0))
                    .child(BoxedChild(fill(
                        trailing,
                        TRAILING_ICON,
                        destructive,
                        enabled,
                    ))),
            );
        }
        None => {
            row = row.child(crate::SizedBox::new(crate::Flex::<Msg>::row()).width(ROW_PAD_X));
        }
    }
    Box::new(Row {
        on_pressed: item.on_pressed,
        children: vec![Box::new(row)],
    })
}

/// A column's picture: a widget as given, an icon in the title's colour at `size`.
fn fill<Msg: Clone + 'static>(
    slot: Slot<Msg>,
    size: f32,
    destructive: bool,
    enabled: bool,
) -> Box<dyn Widget<Msg>> {
    match slot {
        Slot::Widget(widget) => widget,
        Slot::Icon(icon) => Box::new(icon_in_title_colour(icon, size, destructive, enabled)),
    }
}

/// `child` held to `max` lines, ellipsised.
fn lines<Msg: Clone + 'static>(child: Box<dyn Widget<Msg>>, max: usize) -> Box<dyn Widget<Msg>> {
    Box::new(crate::Themed::tweak(
        move |t| {
            let mut text = t.widgets.text;
            text.max_lines = Some(max);
            text.overflow = Some(TextOverflow::Ellipsis);
            t.widgets.text = text;
        },
        child,
    ))
}

/// A row's title type under `theme`.
fn title_style(theme: &Theme) -> TextStyle {
    body(theme)
        .size(TITLE_SIZE)
        .height(TITLE_HEIGHT)
        .letter_spacing(TITLE_TRACKING)
}

/// The anchor and its panel: the overlay, its animation and what closes it.
struct AnchorShell<Msg> {
    open: bool,
    on_dismiss: Msg,
    /// `[anchor]`, or `[anchor, panel]` with entries to show.
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for AnchorShell<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            ..Style::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// The panel stays an overlay while it closes: the walk drops it once the animation has
    /// brought it back to nothing.
    fn overlay(&self) -> Option<(&dyn Widget<Msg>, Placement)> {
        self.children
            .get(1)
            .map(|panel| (panel.as_ref(), Placement::PullDown))
    }

    fn overlay_dismiss(&self) -> Option<Msg> {
        self.open.then(|| self.on_dismiss.clone())
    }

    fn overlay_traps_focus(&self) -> bool {
        self.open
    }

    /// Grown out of the anchor's edge as it fades in: the reference scales the whole panel
    /// from nothing (`:902-934`).
    fn overlay_presentation(&self) -> Option<OverlayPresentation> {
        Some(OverlayPresentation::fade_and_scale(0.0))
    }

    fn anim_target(&self) -> Option<f32> {
        Some(if self.open { 1.0 } else { 0.0 })
    }

    fn anim_duration(&self) -> f32 {
        if self.open {
            OPEN_SECONDS
        } else {
            CLOSE_SECONDS
        }
    }

    fn anim_curve(&self) -> frus_core::Curve {
        frus_core::Curve::CriticalSpring {
            omega: if self.open { OPEN_OMEGA } else { CLOSE_OMEGA },
        }
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoMenuAnchor"
    }
}

/// The panel: its width, and the shadow round it. The walk holds its height to the screen,
/// and the rows scroll in what is left.
struct PanelSurface<Msg> {
    width: f32,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for PanelSurface<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align: Align::Stretch,
            width: Dimension::Length(self.width),
            ..Style::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    /// The reference's shadow (`:1181-1223`): the panel grown by fifty, blurred by fifty, and
    /// cut away where the panel is — a translucent panel would show it through.
    fn paint(&self, bounds: Rect, status: Status, _theme: &Theme, scene: &mut Scene) {
        let blur = (SHADOW_SIGMA - 0.5) / 0.577_35;
        let grow = SHADOW_SPREAD + blur;
        let shape = Rect::new(
            bounds.x - grow,
            bounds.y - grow,
            bounds.width + 2.0 * grow,
            bounds.height + 2.0 * grow,
        );
        let reach = grow + 3.0 * SHADOW_SIGMA;
        let outer = Rect::new(
            bounds.x - reach,
            bounds.y - reach,
            bounds.width + 2.0 * reach,
            bounds.height + 2.0 * reach,
        );
        let start = scene.primitives().len();
        scene.styled_shadow(
            shape,
            SHADOW.fade(status.opacity),
            BorderRadius::uniform(RADIUS + grow),
            blur,
            BlurStyle::Normal,
        );
        let primitives = scene.split_off(start);
        let owner = scene.current_owner();
        let clip = scene.current_clip().intersect(outer);
        scene.push_primitive(Primitive::Layer {
            primitives,
            opacity: 1.0,
            clip,
            clip_shape: ClipShape::Path(
                Path::rect(outer)
                    .append(Path::rounded_superellipse(bounds, RADIUS))
                    .with_fill_rule(FillRule::EvenOdd),
            ),
            transform: None,
            filter: LayerFilter::NONE,
            owner,
        });
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// Taller than the screen, it is laid out again at the screen's height, and its rows
    /// scroll.
    fn overlay_fits_height(&self) -> bool {
        true
    }

    /// A press on the panel between two rows is the panel's, not the page's.
    fn opaque(&self) -> bool {
        true
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        Some(frus_core::SemanticsProperties::new(frus_core::Role::List))
    }
}

/// A row's box: at least 44 tall, highlighted while pressed, focused or hovered.
struct Row<Msg> {
    on_pressed: Option<Msg>,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> Row<Msg> {
    /// A row is enabled when a press has a message to send.
    fn enabled(&self) -> bool {
        self.on_pressed.is_some()
    }
}

impl<Msg: Clone> Widget<Msg> for Row<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align: Align::Stretch,
            justify: frus_layout::Justify::Center,
            min_height: Dimension::Length(ROW_MIN),
            padding: frus_core::Insets::new(ROW_PAD_Y, 0.0, ROW_PAD_Y, 0.0),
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
        if self.on_pressed.is_none() {
            return;
        }
        let shade = match status.interaction {
            Interaction::Pressed => Some(PRESSED),
            _ if status.focused => Some(FOCUSED),
            Interaction::Hovered => Some(HOVERED),
            Interaction::None => None,
        };
        if let Some(shade) = shade {
            scene.draw_rect(
                bounds,
                shade.resolve(theme).fade(status.opacity),
                0.0,
                0.0,
                Color::TRANSPARENT,
            );
        }
    }

    fn on_click(&self) -> Option<Msg> {
        self.on_pressed.clone().filter(|_| self.enabled())
    }

    fn focusable(&self) -> bool {
        self.enabled()
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        let item = frus_core::SemanticsProperties::new(frus_core::Role::Button);
        Some(if self.enabled() {
            item.clickable()
        } else {
            item.disabled(true)
        })
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoMenuItem"
    }
}

/// A full-width band of one colour: a hairline between two rows, the band between two
/// groups, or — with no height of its own — the panel's fill under its rows.
struct Band<Msg> {
    height: f32,
    color: CupertinoDynamicColor,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for Band<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align: Align::Stretch,
            height: if self.height.is_nan() {
                Dimension::Auto
            } else {
                Dimension::Length(self.height)
            },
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
        scene.fill_rect(bounds, self.color.resolve(theme).fade(status.opacity));
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }
}

/// **Where the panel goes** (`menu_anchor.dart:940-976`, `:1262-1369`): `anchor` and the
/// panel's `size` in the coordinates of `screen`, the part of the window the menu may use.
/// Returns the panel's top-left corner.
pub(crate) fn place(anchor: Rect, size: Size, screen: Rect) -> (f32, f32) {
    let pad = SCREEN_PADDING;
    let (cx, cy) = (
        anchor.x + anchor.width * 0.5,
        anchor.y + anchor.height * 0.5,
    );
    // Which side, and which edge it lines up with, from where the anchor is on the screen.
    let below = screen.height <= 0.0 || (cy - screen.y) / screen.height < 0.55;
    let across = if screen.width > 0.0 {
        (cx - screen.x) / screen.width
    } else {
        0.5
    };
    let dx: f32 = if across < 0.4 {
        -1.0
    } else if across > 0.6 {
        1.0
    } else {
        0.0
    };
    let dy: f32 = if below { 1.0 } else { -1.0 };
    // The anchor's point at (dx, dy), eight points out; the panel's point at (dx, -dy) on it.
    let attach_x = anchor.x + anchor.width * (dx + 1.0) * 0.5;
    let attach_y = anchor.y + anchor.height * (dy + 1.0) * 0.5 + ATTACHMENT * dy;
    let px = attach_x - size.width * (dx + 1.0) * 0.5;
    let py = attach_y - size.height * (1.0 - dy) * 0.5;

    let left = screen.x;
    let right = screen.x + screen.width;
    let top = screen.y;
    let bottom = screen.y + screen.height;
    let over_left = |x: f32| x < left + pad;
    let over_right = |x: f32| x > right - size.width - pad;
    let over_top = |y: f32| y < top + pad;
    let over_bottom = |y: f32| y > bottom - size.height - pad;

    let mut x = px;
    let mut y = py;
    let mut overlaps_across = size.width >= screen.width;
    if overlaps_across {
        x = left + pad;
    } else if over_left(x) {
        let flip = cx * 2.0 - px - size.width;
        overlaps_across = over_right(flip);
        x = if overlaps_across || over_left(flip) {
            left + pad
        } else {
            flip
        };
    } else if over_right(x) {
        let flip = cx * 2.0 - px - size.width;
        overlaps_across = over_left(flip);
        x = if overlaps_across || over_right(flip) {
            right - size.width - pad
        } else {
            flip
        };
    }
    if size.height >= screen.height {
        return (x, top + pad);
    }
    if overlaps_across && anchor.width > 0.0 && anchor.height > 0.0 {
        let under = anchor.y + anchor.height - y;
        let over = y + size.height - anchor.y;
        if under > 0.0 && over > 0.0 {
            y = if under > over {
                anchor.y - size.height
            } else {
                anchor.y + anchor.height
            };
        }
    }
    if over_top(y) {
        let flip = cy * 2.0 - py - size.height;
        y = if over_top(flip) || over_bottom(flip) {
            top + pad
        } else {
            flip
        };
    } else if over_bottom(y) {
        let flip = cy * 2.0 - py - size.height;
        y = if over_top(flip) || over_bottom(flip) {
            bottom - size.height - pad
        } else {
            flip
        };
    }
    (x, y)
}

/// **Where the panel grows from**: the anchor's middle, on the edge the panel is on, eight
/// points out (`:967`).
pub(crate) fn origin(anchor: Rect, panel_top: f32) -> frus_core::Point {
    let cy = anchor.y + anchor.height * 0.5;
    let y = if panel_top >= cy {
        anchor.y + anchor.height + ATTACHMENT
    } else {
        anchor.y - ATTACHMENT
    };
    frus_core::Point::new(anchor.x + anchor.width * 0.5, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0.0, 0.0, 390.0, 800.0);
    const PANEL: Size = Size::new(250.0, 200.0);

    /// **Top left: below, lined up with the anchor's start edge**, eight points down.
    #[test]
    fn an_anchor_in_the_top_left_opens_below_from_its_start() {
        let anchor = Rect::new(16.0, 60.0, 44.0, 44.0);
        assert_eq!(place(anchor, PANEL, SCREEN), (16.0, 112.0));
        assert_eq!(origin(anchor, 112.0), frus_core::Point::new(38.0, 112.0));
    }

    /// **Top right: below, lined up with the anchor's end edge.**
    #[test]
    fn an_anchor_in_the_top_right_opens_below_from_its_end() {
        let anchor = Rect::new(330.0, 60.0, 44.0, 44.0);
        assert_eq!(place(anchor, PANEL, SCREEN), (374.0 - 250.0, 112.0));
    }

    /// **In the middle across: centred on the anchor.**
    #[test]
    fn an_anchor_in_the_middle_centres_the_panel() {
        let anchor = Rect::new(173.0, 60.0, 44.0, 44.0);
        assert_eq!(place(anchor, PANEL, SCREEN), (195.0 - 125.0, 112.0));
    }

    /// **Low on the screen: above**, its bottom eight points over the anchor.
    #[test]
    fn an_anchor_low_on_the_screen_opens_above() {
        let anchor = Rect::new(16.0, 700.0, 44.0, 44.0);
        let (_, y) = place(anchor, PANEL, SCREEN);
        assert_eq!(y + PANEL.height, 692.0);
        assert_eq!(origin(anchor, y), frus_core::Point::new(38.0, 692.0));
    }

    /// **Flipped where it would leave the screen**: a tall panel under an anchor high up that
    /// would run off the bottom goes above, if it fits there, and is held inside otherwise.
    #[test]
    fn a_panel_that_does_not_fit_is_flipped_or_held_inside() {
        let tall = Size::new(250.0, 500.0);
        let anchor = Rect::new(16.0, 400.0, 44.0, 44.0);
        let (_, y) = place(anchor, tall, SCREEN);
        assert!(y >= 8.0 && y + tall.height <= 792.0, "{y}");
        // Taller than the screen: from the top, eight points in.
        let huge = Size::new(250.0, 900.0);
        assert_eq!(place(anchor, huge, SCREEN).1, 8.0);
    }

    /// **Wider than the screen**: held to the start, eight points in.
    #[test]
    fn a_panel_wider_than_the_screen_starts_at_its_edge() {
        let anchor = Rect::new(100.0, 60.0, 44.0, 44.0);
        let wide = Size::new(500.0, 100.0);
        assert_eq!(place(anchor, wide, SCREEN).0, 8.0);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoListSection`] and [`CupertinoListTile`]: the Apple-style grouped list
//! (milestone 921) — rows on a white card over a grey page, hairlines between them, a small
//! grey header above and a footer below; edge to edge as in the Settings app, or inset with
//! rounded corners as in Notes and Reminders.

use frus_core::{
    Color, FontWeight, Insets, InsetsDirectional, InsetsGeometry, Rect, Scene, TextDirection,
    TextOverflow, TextStyle,
};
use frus_layout::{Align, Dimension, FlexDirection, Justify, Style};

use crate::cupertinocolors::{CupertinoColors, CupertinoDynamicColor};
use crate::cupertinotheme::CupertinoTheme;
use crate::interaction::{Interaction, Status};
use crate::lazy::Lazy;
use crate::theme::Theme;
use crate::widget::Widget;
use crate::widgettheme::DefaultTextStyle;

/// The room above an edge-to-edge section (`list_section.dart:18`).
const MARGIN_TOP: f32 = 22.0;
/// The header's room: 20 either side and 6 below, and 16 above it in an inset section
/// (`:21`, `:29`).
const HEADER_MARGIN: InsetsDirectional = InsetsDirectional::new(0.0, 20.0, 6.0, 20.0);
const INSET_HEADER_MARGIN: InsetsDirectional = InsetsDirectional::new(16.0, 20.0, 6.0, 20.0);
/// The footer's room: 20 either side, and 10 below it in an inset section (`:37`, `:45`).
const FOOTER_MARGIN: InsetsDirectional = InsetsDirectional::new(0.0, 20.0, 0.0, 20.0);
const INSET_FOOTER_MARGIN: InsetsDirectional = InsetsDirectional::new(0.0, 20.0, 10.0, 20.0);
/// The room round the rows: 8 below them edge to edge (`:54`); 20 either side, 20 above and
/// 10 below inset, and nothing above under a header (`:58`, `:67`).
const ROWS_MARGIN: Insets = Insets::new(0.0, 0.0, 8.0, 0.0);
const INSET_ROWS_MARGIN: Insets = Insets::new(20.0, 20.0, 10.0, 20.0);
const INSET_ROWS_MARGIN_WITH_HEADER: Insets = Insets::new(0.0, 20.0, 10.0, 20.0);
/// The inset card's corners (`:73`).
const INSET_RADIUS: f32 = 10.0;
/// Where the hairlines between rows start: 20 in, and 44 more past a leading icon, edge to
/// edge (`:77`, `:81`); 14 in, and 42 more past an icon or 14 more without one, inset
/// (`:85`, `:89`, `:93`).
const DIVIDER_MARGIN: f32 = 20.0;
const ADDITIONAL_DIVIDER_MARGIN: f32 = 44.0;
const INSET_DIVIDER_MARGIN: f32 = 14.0;
const INSET_ADDITIONAL_DIVIDER_MARGIN: f32 = 42.0;
const INSET_ADDITIONAL_DIVIDER_MARGIN_WITHOUT_LEADING: f32 = 14.0;
/// The header's and footer's grey, edge to edge (`:96`).
const HEADER_FOOTER_COLOR: CupertinoDynamicColor = CupertinoDynamicColor::new(
    Color::from_argb_u32(0xFF6C6C6C),
    Color::from_argb_u32(0xFF8E8E92),
    Color::from_argb_u32(0xFF4A4A4D),
    Color::from_argb_u32(0xFFB0B0B7),
    Color::from_argb_u32(0xFF6C6C6C),
    Color::from_argb_u32(0xFF8E8E92),
    Color::from_argb_u32(0xFF6C6C6C),
    Color::from_argb_u32(0xFF8E8E92),
);
/// The header's and footer's size edge to edge, and an inset header's (`:415`, `:428`).
const HEADER_FOOTER_SIZE: f32 = 13.0;
const INSET_HEADER_SIZE: f32 = 20.0;

/// The tile's measurements (`list_tile.dart:22-46`): the leading box, the least heights, the
/// padding, the gaps, and the sizes of the second lines.
const LEADING_SIZE: f32 = 28.0;
const NOTCHED_LEADING_SIZE: f32 = 30.0;
const MIN_HEIGHT: f32 = LEADING_SIZE + 2.0 * 8.0;
const MIN_HEIGHT_WITH_SUBTITLE: f32 = LEADING_SIZE + 2.0 * 10.0;
const NOTCHED_MIN_HEIGHT: f32 = NOTCHED_LEADING_SIZE + 2.0 * 12.0;
const NOTCHED_MIN_HEIGHT_WITHOUT_LEADING: f32 = NOTCHED_LEADING_SIZE + 2.0 * 10.0;
const PADDING: InsetsDirectional = InsetsDirectional::new(0.0, 14.0, 0.0, 20.0);
const NOTCHED_PADDING: InsetsDirectional = InsetsDirectional::new(0.0, 14.0, 0.0, 14.0);
const NOTCHED_PADDING_WITHOUT_LEADING: InsetsDirectional =
    InsetsDirectional::new(10.0, 14.0, 10.0, 28.0);
const LEADING_TO_TITLE: f32 = 16.0;
const NOTCHED_LEADING_TO_TITLE: f32 = 12.0;
const TITLE_TO_SUBTITLE: f32 = 3.0;
const ADDITIONAL_INFO_TO_TRAILING: f32 = 6.0;
const NOTCHED_TITLE_WITH_SUBTITLE_SIZE: f32 = 16.0;
const SUBTITLE_SIZE: f32 = 12.0;
const NOTCHED_SUBTITLE_SIZE: f32 = 14.0;

/// What a [`CupertinoListSection`] was told, until it is laid out.
struct SectionParts<Msg> {
    inset: bool,
    header: Option<Box<dyn Widget<Msg>>>,
    footer: Option<Box<dyn Widget<Msg>>>,
    rows: Vec<Box<dyn Widget<Msg>>>,
    margin: Option<InsetsGeometry>,
    background_color: Option<Color>,
    rows_color: Option<Color>,
    radius: Option<f32>,
    clip: Option<bool>,
    divider_margin: Option<f32>,
    additional_divider_margin: Option<f32>,
    has_leading: bool,
    top_margin: Option<f32>,
    separator_color: Option<Color>,
}

/// **An Apple-style list section**: its rows on a card, hairlines between them, an optional
/// header above and footer below, all on the grouped background.
///
/// ```
/// use frus_widgets::{CupertinoListSection, CupertinoListTile, CupertinoListTileChevron, Text};
///
/// #[derive(Clone)]
/// enum Msg { OpenWifi }
/// let _settings: CupertinoListSection<Msg> = CupertinoListSection::inset_grouped()
///     .header(Text::new("Connections"))
///     .child(
///         CupertinoListTile::new(Text::new("Wi-Fi"))
///             .additional_info(Text::new("Home"))
///             .trailing(CupertinoListTileChevron::new())
///             .on_tap(Msg::OpenWifi),
///     )
///     .child(CupertinoListTile::new(Text::new("Bluetooth")));
/// ```
///
/// [`new`](Self::new) is the edge-to-edge section of the Settings app: 22 points of room
/// above, a 13-point grey header, hairlines across the whole width above and below the rows.
/// [`inset_grouped`](Self::inset_grouped) is the section of Notes and Reminders: the rows on
/// a card with 10-point corners, 20 points in from either side, under a 20-point bold
/// header. Between rows a hairline starts where a tile's text does — past its leading icon
/// unless told the rows have none.
///
/// Every measurement and colour can be replaced.
pub struct CupertinoListSection<Msg = crate::callback::Callback> {
    inner: Lazy<SectionParts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoListSection<Msg> {
    fn with(inset: bool) -> Self {
        Self {
            inner: Lazy::new(
                SectionParts {
                    inset,
                    header: None,
                    footer: None,
                    rows: Vec::new(),
                    margin: None,
                    background_color: None,
                    rows_color: None,
                    radius: None,
                    clip: None,
                    divider_margin: None,
                    additional_divider_margin: None,
                    has_leading: true,
                    top_margin: None,
                    separator_color: None,
                },
                build_section,
            ),
        }
    }

    /// An **edge-to-edge** section, as in the Settings app: the rows across the whole width
    /// with hairlines above and below them.
    pub fn new() -> Self {
        Self::with(false)
    }

    /// An **inset grouped** section, as in Notes and Reminders: the rows on a card with
    /// rounded corners, held in from the sides, and no hairline above or below them.
    pub fn inset_grouped() -> Self {
        Self::with(true)
    }

    /// The header above the rows, usually a [`Text`](crate::Text): 13-point grey edge to
    /// edge, 20-point bold inset.
    pub fn header(mut self, header: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().header = Some(Box::new(header));
        self
    }

    /// The footer below the rows, usually a [`Text`](crate::Text) saying more about them.
    pub fn footer(mut self, footer: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().footer = Some(Box::new(footer));
        self
    }

    /// Adds a row, usually a [`CupertinoListTile`].
    pub fn child(mut self, row: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().rows.push(Box::new(row));
        self
    }

    /// Adds every row of `rows`. See [`child`](Self::child).
    pub fn children<W: Widget<Msg> + 'static>(mut self, rows: impl IntoIterator<Item = W>) -> Self {
        let parts = self.inner.parts_mut();
        parts.rows.extend(
            rows.into_iter()
                .map(|row| Box::new(row) as Box<dyn Widget<Msg>>),
        );
        self
    }

    /// The room round the rows. 8 points below them edge to edge; 20 either side and 10
    /// below inset, with 20 above unless there is a header.
    pub fn margin(mut self, margin: impl Into<InsetsGeometry>) -> Self {
        self.inner.parts_mut().margin = Some(margin.into());
        self
    }

    /// The colour behind the whole section. The grouped background by default.
    pub fn background_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().background_color = Some(color);
        self
    }

    /// The rows' card. The secondary grouped background — white in the light — by default.
    pub fn rows_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().rows_color = Some(color);
        self
    }

    /// The card's corners: 10 points inset and square edge to edge by default.
    pub fn radius(mut self, radius: f32) -> Self {
        self.inner.parts_mut().radius = Some(radius);
        self
    }

    /// Whether a row's own painting — a pressed tile's grey — is cut to the card's corners.
    /// On inset and off edge to edge by default.
    pub fn clip(mut self, clip: bool) -> Self {
        self.inner.parts_mut().clip = Some(clip);
        self
    }

    /// Where the hairlines between rows start, from the card's leading edge: 20 points edge
    /// to edge and 14 inset by default.
    pub fn divider_margin(mut self, margin: f32) -> Self {
        self.inner.parts_mut().divider_margin = Some(margin);
        self
    }

    /// How much further in the hairlines start, past the rows' leading icons. 44 points edge
    /// to edge and 42 inset by default; see [`has_leading`](Self::has_leading).
    pub fn additional_divider_margin(mut self, margin: f32) -> Self {
        self.inner.parts_mut().additional_divider_margin = Some(margin);
        self
    }

    /// Whether the rows carry a leading icon, which the hairlines start past. True by
    /// default; false starts them where a plain tile's text does.
    pub fn has_leading(mut self, has_leading: bool) -> Self {
        self.inner.parts_mut().has_leading = has_leading;
        self
    }

    /// The room above an edge-to-edge section: 22 points by default. An inset section has
    /// none unless given one.
    pub fn top_margin(mut self, margin: f32) -> Self {
        self.inner.parts_mut().top_margin = Some(margin);
        self
    }

    /// The hairlines' colour. The system separator by default.
    pub fn separator_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().separator_color = Some(color);
        self
    }
}

impl<Msg: Clone + 'static> Default for CupertinoListSection<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

crate::composite::composite_widget!(CupertinoListSection);

/// Wraps `child` so every text in it takes `style` where it has not answered for itself,
/// on one line cut short with an ellipsis when `one_line`.
pub(crate) fn styled<Msg: Clone + 'static>(
    child: Box<dyn Widget<Msg>>,
    one_line: bool,
    style: impl Fn(&Theme) -> TextStyle + 'static,
) -> Box<dyn Widget<Msg>> {
    Box::new(crate::Themed::tweak(
        move |t| {
            let mut text = DefaultTextStyle::from_text_style(style(t));
            if one_line {
                text.max_lines = Some(1);
                text.overflow = Some(TextOverflow::Ellipsis);
            }
            t.widgets.text = t.widgets.text.merge(text);
        },
        child,
    ))
}

/// The body text of the Apple-style widgets under `theme`.
pub(crate) fn body(theme: &Theme) -> TextStyle {
    CupertinoTheme::of(theme).text_theme.text_style
}

/// `child` held to the leading edge of the section's width, with `margin` round it.
fn at_start<Msg: Clone + 'static>(
    margin: InsetsDirectional,
    child: Box<dyn Widget<Msg>>,
) -> Box<dyn Widget<Msg>> {
    Box::new(crate::Padding::new(
        margin,
        crate::Flex::row().align(Align::Start).child_boxed(child),
    ))
}

fn build_section<Msg: Clone + 'static>(p: SectionParts<Msg>) -> Box<dyn Widget<Msg>> {
    let hairline = 1.0 / crate::MediaQuery::of().device_pixel_ratio.max(1.0);
    let inset = p.inset;
    let has_header = p.header.is_some();
    let divider_margin = p.divider_margin.unwrap_or(if inset {
        INSET_DIVIDER_MARGIN
    } else {
        DIVIDER_MARGIN
    });
    let additional = p
        .additional_divider_margin
        .unwrap_or(match (inset, p.has_leading) {
            (false, true) => ADDITIONAL_DIVIDER_MARGIN,
            (false, false) => 0.0,
            (true, true) => INSET_ADDITIONAL_DIVIDER_MARGIN,
            (true, false) => INSET_ADDITIONAL_DIVIDER_MARGIN_WITHOUT_LEADING,
        });
    let separator = p.separator_color;
    let rule = |indent: f32| -> Box<dyn Widget<Msg>> {
        Box::new(Hairline {
            color: separator,
            indent,
            thickness: hairline,
        })
    };

    let mut parts: Vec<Box<dyn Widget<Msg>>> = Vec::new();
    if let Some(header) = p.header {
        let header = if inset {
            styled(header, false, |t| {
                body(t).size(INSET_HEADER_SIZE).weight(FontWeight::Bold)
            })
        } else {
            styled(header, false, |t| {
                body(t)
                    .size(HEADER_FOOTER_SIZE)
                    .color(HEADER_FOOTER_COLOR.resolve(t))
            })
        };
        let margin = if inset {
            INSET_HEADER_MARGIN
        } else {
            HEADER_MARGIN
        };
        parts.push(at_start(margin, header));
    }

    if !p.rows.is_empty() {
        let count = p.rows.len();
        let mut column: Vec<Box<dyn Widget<Msg>>> = Vec::with_capacity(2 * count + 1);
        if !inset {
            column.push(rule(0.0));
        }
        for (i, row) in p.rows.into_iter().enumerate() {
            column.push(row);
            if i + 1 < count {
                column.push(rule(divider_margin + additional));
            }
        }
        if !inset {
            column.push(rule(0.0));
        }
        let radius = p.radius.unwrap_or(if inset { INSET_RADIUS } else { 0.0 });
        let card: Box<dyn Widget<Msg>> = Box::new(Surface {
            fill: Fill::RowsColor(p.rows_color),
            radius,
            padding: Insets::ZERO,
            fill_width: true,
            children: column,
        });
        let card = if p.clip.unwrap_or(inset) {
            Box::new(crate::ClipRRect::new(radius).child(card)) as Box<dyn Widget<Msg>>
        } else {
            card
        };
        let margin = p
            .margin
            .unwrap_or(InsetsGeometry::Physical(match (inset, has_header) {
                (false, _) => ROWS_MARGIN,
                (true, false) => INSET_ROWS_MARGIN,
                (true, true) => INSET_ROWS_MARGIN_WITH_HEADER,
            }));
        parts.push(Box::new(crate::Padding::new(margin, card)));
    }

    if let Some(footer) = p.footer {
        let footer = if inset {
            styled(footer, false, body)
        } else {
            styled(footer, false, |t| {
                body(t)
                    .size(HEADER_FOOTER_SIZE)
                    .color(HEADER_FOOTER_COLOR.resolve(t))
            })
        };
        let margin = if inset {
            INSET_FOOTER_MARGIN
        } else {
            FOOTER_MARGIN
        };
        parts.push(at_start(margin, footer));
    }

    let top = p.top_margin.unwrap_or(if inset { 0.0 } else { MARGIN_TOP });
    Box::new(Surface {
        fill: Fill::Background(p.background_color),
        radius: 0.0,
        padding: Insets::new(top, 0.0, 0.0, 0.0),
        fill_width: true,
        children: parts,
    })
}

/// What a [`Surface`] is filled with: the caller's colour, or the grouped background
/// behind a section and the secondary one on its card, for the brightness in force.
#[derive(Clone, Copy)]
enum Fill {
    Background(Option<Color>),
    RowsColor(Option<Color>),
}

/// A column that stretches its children across it, painted with a fill.
struct Surface<Msg> {
    fill: Fill,
    radius: f32,
    padding: Insets,
    /// Whether it takes the width it is offered. The section and its card both do, so a page
    /// of sections lines up edge to edge, and a card is as wide as its margin allows,
    /// whatever its rows hold.
    fill_width: bool,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> Widget<Msg> for Surface<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align: Align::Stretch,
            padding: self.padding,
            ..Default::default()
        }
    }

    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        if self.fill_width {
            crate::widget::FillAxes::WIDTH
        } else {
            crate::widget::FillAxes::NONE
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let color = match self.fill {
            Fill::Background(color) => {
                color.unwrap_or_else(|| CupertinoColors::SYSTEM_GROUPED_BACKGROUND.resolve(theme))
            }
            Fill::RowsColor(color) => color.unwrap_or_else(|| {
                CupertinoColors::SECONDARY_SYSTEM_GROUPED_BACKGROUND.resolve(theme)
            }),
        };
        if color.a > 0.0 {
            scene.draw_rect(
                bounds,
                color.fade(status.opacity),
                self.radius,
                0.0,
                Color::TRANSPARENT,
            );
        }
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        match self.fill {
            Fill::Background(_) => "CupertinoListSection",
            Fill::RowsColor(_) => "CupertinoListSectionRows",
        }
    }
}

/// A hairline one device pixel thick, starting `indent` in from the leading edge.
struct Hairline {
    color: Option<Color>,
    indent: f32,
    thickness: f32,
}

impl Hairline {
    /// Where it is drawn inside `bounds`: from the leading edge less its indent, which is the
    /// right-hand side in a right-to-left reading direction.
    fn line(&self, bounds: Rect, direction: TextDirection) -> Rect {
        let indent = self.indent.clamp(0.0, bounds.width);
        let x = if direction == TextDirection::Rtl {
            bounds.x
        } else {
            bounds.x + indent
        };
        Rect::new(x, bounds.y, bounds.width - indent, bounds.height)
    }
}

impl<Msg> Widget<Msg> for Hairline {
    fn style(&self) -> Style {
        Style {
            height: Dimension::Length(self.thickness),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let color = self
            .color
            .unwrap_or_else(|| CupertinoColors::SEPARATOR.resolve(theme));
        scene.draw_rect(
            self.line(bounds, theme.direction),
            color.fade(status.opacity),
            0.0,
            0.0,
            Color::TRANSPARENT,
        );
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoListSectionDivider"
    }
}

/// What a [`CupertinoListTile`] was told, until it is laid out.
struct TileParts<Msg> {
    notched: bool,
    title: Box<dyn Widget<Msg>>,
    subtitle: Option<Box<dyn Widget<Msg>>>,
    additional_info: Option<Box<dyn Widget<Msg>>>,
    leading: Option<Box<dyn Widget<Msg>>>,
    trailing: Option<Box<dyn Widget<Msg>>>,
    on_tap: Option<Msg>,
    background_color: Option<Color>,
    background_color_activated: Option<Color>,
    padding: Option<InsetsGeometry>,
    leading_size: Option<f32>,
    leading_to_title: Option<f32>,
}

/// **An Apple-style list row**: an icon in front, a title and a subtitle, a value and a
/// chevron behind — the typical row of a [`CupertinoListSection`].
///
/// ```
/// use frus_widgets::{CupertinoListTile, CupertinoListTileChevron, Text};
///
/// #[derive(Clone)]
/// enum Msg { OpenGeneral }
/// let _row: CupertinoListTile<Msg> = CupertinoListTile::new(Text::new("General"))
///     .subtitle(Text::new("Software update, storage"))
///     .trailing(CupertinoListTileChevron::new())
///     .on_tap(Msg::OpenGeneral);
/// ```
///
/// [`new`](Self::new) is the Settings app's row: 20 points in, a 28-point leading box 16
/// points before the title, at least 44 tall (48 with a subtitle). [`notched`](Self::notched)
/// is the inset row of Notes and Reminders: a 30-point leading box, a semibold title over a
/// 14-point subtitle. The title is the body text; the subtitle and the additional
/// information are the secondary label's grey; each stays on one line. Held, a row that
/// can be tapped turns a light grey.
pub struct CupertinoListTile<Msg = crate::callback::Callback> {
    inner: Lazy<TileParts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoListTile<Msg> {
    fn with(notched: bool, title: Box<dyn Widget<Msg>>) -> Self {
        Self {
            inner: Lazy::new(
                TileParts {
                    notched,
                    title,
                    subtitle: None,
                    additional_info: None,
                    leading: None,
                    trailing: None,
                    on_tap: None,
                    background_color: None,
                    background_color_activated: None,
                    padding: None,
                    leading_size: None,
                    leading_to_title: None,
                },
                build_tile,
            ),
        }
    }

    /// A row showing `title`, as in the Settings app.
    pub fn new(title: impl Widget<Msg> + 'static) -> Self {
        Self::with(false, Box::new(title))
    }

    /// A row showing `title`, as in the inset lists of Notes and Reminders.
    pub fn notched(title: impl Widget<Msg> + 'static) -> Self {
        Self::with(true, Box::new(title))
    }

    /// The line under the title, in the secondary label's grey.
    pub fn subtitle(mut self, subtitle: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().subtitle = Some(Box::new(subtitle));
        self
    }

    /// The value shown before the trailing widget — the name of the network, the version —
    /// in the secondary label's grey.
    pub fn additional_info(mut self, info: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().additional_info = Some(Box::new(info));
        self
    }

    /// What goes in front, centred in a 28-point box (30 notched): usually an icon.
    pub fn leading(mut self, leading: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().leading = Some(Box::new(leading));
        self
    }

    /// What goes behind: a [`CupertinoListTileChevron`], a switch.
    pub fn trailing(mut self, trailing: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().trailing = Some(Box::new(trailing));
        self
    }

    /// The message a tap sends. A row with one greys while it is held, and takes the
    /// keyboard focus.
    pub fn on_tap(mut self, msg: impl Into<Msg>) -> Self {
        self.inner.parts_mut().on_tap = Some(msg.into());
        self
    }

    /// The row's colour. Transparent by default: it takes the card's.
    pub fn background_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().background_color = Some(color);
        self
    }

    /// The row's colour while it is held. The fourth system grey by default.
    pub fn background_color_activated(mut self, color: Color) -> Self {
        self.inner.parts_mut().background_color_activated = Some(color);
        self
    }

    /// The room round the content, replacing the defaults (20 before and 14 after; 14 either
    /// side notched, 28 before without a leading widget). Directional insets turn round in a
    /// right-to-left reading direction; physical ones keep their sides.
    pub fn padding(mut self, padding: impl Into<InsetsGeometry>) -> Self {
        self.inner.parts_mut().padding = Some(padding.into());
        self
    }

    /// The side of the leading box: 28 points, 30 notched.
    pub fn leading_size(mut self, size: f32) -> Self {
        self.inner.parts_mut().leading_size = Some(size);
        self
    }

    /// The gap between the leading box and the title: 16 points, 12 notched.
    pub fn leading_to_title(mut self, gap: f32) -> Self {
        self.inner.parts_mut().leading_to_title = Some(gap);
        self
    }
}

crate::composite::composite_widget!(CupertinoListTile);

fn build_tile<Msg: Clone + 'static>(p: TileParts<Msg>) -> Box<dyn Widget<Msg>> {
    let notched = p.notched;
    let has_leading = p.leading.is_some();
    let has_subtitle = p.subtitle.is_some();
    let leading_size = p.leading_size.unwrap_or(if notched {
        NOTCHED_LEADING_SIZE
    } else {
        LEADING_SIZE
    });
    let mut row: Vec<Box<dyn Widget<Msg>>> = Vec::new();
    match p.leading {
        Some(leading) => {
            let gap = p.leading_to_title.unwrap_or(if notched {
                NOTCHED_LEADING_TO_TITLE
            } else {
                LEADING_TO_TITLE
            });
            row.push(Box::new(crate::SizedBox::square(
                leading_size,
                crate::Center::new(leading),
            )));
            row.push(Box::new(crate::SizedBox::empty().width(gap)));
        }
        // Without one, the row is still as tall as a leading box would make it.
        None => row.push(Box::new(crate::SizedBox::empty().height(leading_size))),
    }

    let title = if notched && has_subtitle {
        styled(p.title, true, move |t| {
            let style = body(t).weight(FontWeight::SemiBold);
            if has_leading {
                style
            } else {
                style.size(NOTCHED_TITLE_WITH_SUBTITLE_SIZE)
            }
        })
    } else {
        styled(p.title, true, body)
    };
    let mut lines = crate::Flex::column()
        .align(Align::Start)
        .justify(Justify::Center)
        .child_boxed(title);
    if let Some(subtitle) = p.subtitle {
        let size = if notched {
            NOTCHED_SUBTITLE_SIZE
        } else {
            SUBTITLE_SIZE
        };
        lines = lines
            .child(crate::SizedBox::empty().height(TITLE_TO_SUBTITLE))
            .child_boxed(styled(subtitle, true, move |t| {
                body(t)
                    .size(size)
                    .color(CupertinoColors::SECONDARY_LABEL.resolve(t))
            }));
    }
    row.push(Box::new(crate::Expanded::new(lines)));

    let has_trailing = p.trailing.is_some();
    if let Some(info) = p.additional_info {
        row.push(styled(info, true, |t| {
            body(t).color(CupertinoColors::SECONDARY_LABEL.resolve(t))
        }));
        if has_trailing {
            row.push(Box::new(
                crate::SizedBox::empty().width(ADDITIONAL_INFO_TO_TRAILING),
            ));
        }
    }
    if let Some(trailing) = p.trailing {
        row.push(trailing);
    }

    let min_height = match (notched, has_leading, has_subtitle) {
        (false, _, true) => MIN_HEIGHT_WITH_SUBTITLE,
        (false, _, false) => MIN_HEIGHT,
        (true, true, _) => NOTCHED_MIN_HEIGHT,
        (true, false, _) => NOTCHED_MIN_HEIGHT_WITHOUT_LEADING,
    };
    let padding = match p.padding {
        Some(padding) => padding,
        None if !notched => InsetsGeometry::Directional(PADDING),
        None if has_leading => InsetsGeometry::Directional(NOTCHED_PADDING),
        None => InsetsGeometry::Directional(NOTCHED_PADDING_WITHOUT_LEADING),
    };
    Box::new(Tile {
        on_tap: p.on_tap,
        background_color: p.background_color,
        background_color_activated: p.background_color_activated,
        padding,
        min_height,
        children: row,
    })
}

/// The row itself: its content in a line, at least `min_height` tall, across the width.
struct Tile<Msg> {
    on_tap: Option<Msg>,
    background_color: Option<Color>,
    background_color_activated: Option<Color>,
    padding: InsetsGeometry,
    min_height: f32,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for Tile<Msg> {
    fn style(&self) -> Style {
        Widget::<Msg>::style_themed(self, &Theme::default())
    }

    /// The padding **in layout space**, as [`Padding`](crate::Padding) has it: a right-to-left
    /// frame is laid out left to right and mirrored as a whole, so a directional inset is
    /// resolved as if left to right, and a physical one is swapped first so that the mirror
    /// puts it back on the side it names.
    fn style_themed(&self, theme: &Theme) -> Style {
        let padding = match self.padding {
            InsetsGeometry::Directional(padding) => padding.resolve(TextDirection::Ltr),
            InsetsGeometry::Physical(padding) if theme.direction == TextDirection::Rtl => {
                Insets::new(padding.top, padding.left, padding.bottom, padding.right)
            }
            InsetsGeometry::Physical(padding) => padding,
        };
        Style {
            flex_direction: FlexDirection::Row,
            align: Align::Center,
            min_height: Dimension::Length(self.min_height),
            padding,
            ..Default::default()
        }
    }

    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        crate::widget::FillAxes::WIDTH
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    /// Its own colour, transparent unless given one; the fourth system grey while a finger
    /// holds a row that can be tapped.
    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let held = self.on_tap.is_some() && status.interaction == Interaction::Pressed;
        let color = if held {
            self.background_color_activated
                .unwrap_or_else(|| CupertinoColors::SYSTEM_GREY_4.resolve(theme))
        } else {
            self.background_color.unwrap_or(Color::TRANSPARENT)
        };
        if color.a > 0.0 {
            scene.draw_rect(
                bounds,
                color.fade(status.opacity),
                0.0,
                0.0,
                Color::TRANSPARENT,
            );
        }
    }

    fn on_click(&self) -> Option<Msg> {
        self.on_tap.clone()
    }

    fn focusable(&self) -> bool {
        self.on_tap.is_some()
    }

    /// A row that can be tapped is a button; one that cannot is only what it shows.
    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        self.on_tap
            .is_some()
            .then(|| frus_core::SemanticsProperties::new(frus_core::Role::Button).clickable())
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoListTile"
    }
}

/// **The chevron at the end of a row** that opens a page: the right-pointing chevron, as
/// large as the body text, in the second system grey.
pub struct CupertinoListTileChevron<Msg = crate::callback::Callback> {
    inner: Lazy<Option<Color>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoListTileChevron<Msg> {
    /// The chevron.
    pub fn new() -> Self {
        Self {
            inner: Lazy::new(None, build_chevron),
        }
    }

    /// Its colour, replacing the second system grey.
    pub fn color(mut self, color: Color) -> Self {
        *self.inner.parts_mut() = Some(color);
        self
    }
}

impl<Msg: Clone + 'static> Default for CupertinoListTileChevron<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

crate::composite::composite_widget!(CupertinoListTileChevron);

fn build_chevron<Msg: Clone + 'static>(color: Option<Color>) -> Box<dyn Widget<Msg>> {
    Box::new(crate::ThemeBuilder::new(move |theme: &Theme| {
        let size = body(theme).size.unwrap_or(frus_core::DEFAULT_TEXT_SIZE);
        let color = color.unwrap_or_else(|| CupertinoColors::SYSTEM_GREY_2.resolve(theme));
        crate::Icon::new(crate::Icons::CHEVRON_RIGHT)
            .size(size)
            .color(color)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cupertinobutton::AllPrimitives;
    use crate::{build_ui, Runtime, Text, Ui};
    use frus_core::{Point, Primitive, Size};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Open,
    }

    const W: f32 = 320.0;
    const H: f32 = 600.0;

    fn lay(root: impl Widget<Msg> + 'static, theme: &Theme) -> Ui<Msg> {
        let page = crate::Flex::column()
            .width(W)
            .height(H)
            .align(Align::Stretch)
            .child(root);
        build_ui(&page, Size::new(W, H), &Runtime::default(), theme)
    }

    /// Every flat rectangle painted: where, what colour, how round.
    fn rects(ui: &Ui<Msg>) -> Vec<(Rect, Color, f32)> {
        ui.scene()
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Rect {
                    rect,
                    color,
                    radius,
                    blur,
                    ..
                } if *blur == 0.0 => Some((*rect, *color, radius.top_left)),
                _ => None,
            })
            .collect()
    }

    fn texts(ui: &Ui<Msg>) -> Vec<(String, Point, f32, Color, FontWeight)> {
        ui.scene()
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Text {
                    text,
                    position,
                    size,
                    color,
                    weight,
                    ..
                } => Some((text.clone(), *position, *size, *color, *weight)),
                _ => None,
            })
            .collect()
    }

    fn hairlines(ui: &Ui<Msg>, theme: &Theme) -> Vec<Rect> {
        let separator = CupertinoColors::SEPARATOR.resolve(theme);
        rects(ui)
            .into_iter()
            .filter(|(_, c, _)| *c == separator)
            .map(|(r, _, _)| r)
            .collect()
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    /// **An inset section puts its rows on a rounded white card** held 20 points in from
    /// either side, on the grouped grey, with a hairline between the rows only.
    #[test]
    fn an_inset_section_puts_its_rows_on_a_rounded_card() {
        let theme = Theme::light();
        let section = CupertinoListSection::<Msg>::inset_grouped()
            .has_leading(false)
            .child(CupertinoListTile::new(Text::new("One")))
            .child(CupertinoListTile::new(Text::new("Two")));
        let ui = lay(section, &theme);
        let painted = rects(&ui);
        let (page, grey, _) = painted[0];
        assert_eq!((page.x, page.y, page.width), (0.0, 0.0, W));
        assert_eq!(
            grey,
            CupertinoColors::SYSTEM_GROUPED_BACKGROUND.resolve(&theme)
        );
        let (card, white, radius) = painted[1];
        assert_eq!(
            white,
            CupertinoColors::SECONDARY_SYSTEM_GROUPED_BACKGROUND.resolve(&theme)
        );
        assert_eq!(radius, INSET_RADIUS);
        assert_eq!(card, Rect::new(20.0, 20.0, W - 40.0, 44.0 + 1.0 + 44.0));
        let lines = hairlines(&ui, &theme);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0], Rect::new(20.0 + 28.0, 64.0, W - 40.0 - 28.0, 1.0));
        // The page is the card, its margin below, and nothing more.
        assert_eq!(page.height, 20.0 + card.height + 10.0);
    }

    /// **An edge-to-edge section rules its rows across the whole width**, above and below,
    /// and between them from where the text starts past a leading icon; a right-to-left one
    /// from the other side.
    #[test]
    fn an_edge_to_edge_section_rules_its_rows_across() {
        let theme = Theme::light();
        let section = || {
            CupertinoListSection::<Msg>::new()
                .child(CupertinoListTile::new(Text::new("One")))
                .child(CupertinoListTile::new(Text::new("Two")))
        };
        let ui = lay(section(), &theme);
        let lines = hairlines(&ui, &theme);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0], Rect::new(0.0, MARGIN_TOP, W, 1.0));
        assert_eq!(lines[1], Rect::new(64.0, MARGIN_TOP + 45.0, W - 64.0, 1.0));
        assert_eq!(lines[2], Rect::new(0.0, MARGIN_TOP + 90.0, W, 1.0));
        let card = rects(&ui)[1];
        assert_eq!(card.2, 0.0, "square corners edge to edge");
        assert_eq!(card.0.width, W);

        let rtl = Theme::light().rtl();
        let lines = hairlines(&lay(section(), &rtl), &rtl);
        assert_eq!(lines[1], Rect::new(0.0, MARGIN_TOP + 45.0, W - 64.0, 1.0));

        let plain = lay(section().has_leading(false), &theme);
        assert_eq!(hairlines(&plain, &theme)[1].x, DIVIDER_MARGIN);
        let custom = lay(
            section()
                .divider_margin(5.0)
                .additional_divider_margin(0.0)
                .separator_color(Color::from_argb_u32(0xFFFF0000)),
            &theme,
        );
        let red = rects(&custom)
            .into_iter()
            .filter(|(_, c, _)| *c == Color::from_argb_u32(0xFFFF0000))
            .map(|(r, _, _)| r)
            .collect::<Vec<_>>();
        assert_eq!(red.len(), 3);
        assert_eq!(red[1].x, 5.0);
    }

    /// **The header and footer are 13-point grey edge to edge**; inset, the header is
    /// 20-point bold and the footer the body text. Both start 20 points in.
    #[test]
    fn headers_and_footers_take_the_section_style() {
        let theme = Theme::light();
        let grey = HEADER_FOOTER_COLOR.resolve(&theme);
        let ui = lay(
            CupertinoListSection::<Msg>::new()
                .header(Text::new("HEADER"))
                .footer(Text::new("footer"))
                .child(CupertinoListTile::new(Text::new("Row"))),
            &theme,
        );
        let all = texts(&ui);
        let header = all.iter().find(|t| t.0 == "HEADER").expect("header");
        let footer = all.iter().find(|t| t.0 == "footer").expect("footer");
        assert_eq!((header.2, header.3), (HEADER_FOOTER_SIZE, grey));
        assert_eq!((footer.2, footer.3), (HEADER_FOOTER_SIZE, grey));
        assert!(close(header.1.x, 20.0), "{header:?}");

        let ui = lay(
            CupertinoListSection::<Msg>::inset_grouped()
                .header(Text::new("Lists"))
                .footer(Text::new("More"))
                .child(CupertinoListTile::new(Text::new("Row"))),
            &theme,
        );
        let all = texts(&ui);
        let header = all.iter().find(|t| t.0 == "Lists").expect("header");
        let footer = all.iter().find(|t| t.0 == "More").expect("footer");
        assert_eq!(header.2, INSET_HEADER_SIZE);
        assert_eq!(header.4, FontWeight::Bold);
        let body = body(&theme);
        assert_eq!(
            Some(footer.2),
            body.size.or(Some(frus_core::DEFAULT_TEXT_SIZE))
        );
        // With a header, the card starts right under it.
        let card = rects(&ui)[1].0;
        assert!(card.y > header.1.y, "{card:?}");
        assert_eq!(card.x, 20.0);
    }

    fn tile_height(tile: CupertinoListTile<Msg>) -> f32 {
        let theme = Theme::light();
        let marker = Color::from_argb_u32(0xFF123456);
        let ui = lay(tile.background_color(marker), &theme);
        rects(&ui)
            .into_iter()
            .find(|(_, c, _)| *c == marker)
            .expect("the tile")
            .0
            .height
    }

    /// **A tile is as tall as the reference's**: 44, 48 with a subtitle; notched, 54 with a
    /// leading widget and 50 without.
    #[test]
    fn a_tile_is_as_tall_as_the_reference() {
        let icon = || crate::Icon::new(crate::Icons::STAR);
        assert_eq!(tile_height(CupertinoListTile::new(Text::new("A"))), 44.0);
        assert_eq!(
            tile_height(CupertinoListTile::new(Text::new("A")).subtitle(Text::new("b"))),
            48.0
        );
        assert_eq!(
            tile_height(CupertinoListTile::notched(Text::new("A")).leading(icon())),
            54.0
        );
        assert_eq!(
            tile_height(CupertinoListTile::notched(Text::new("A"))),
            50.0
        );
    }

    /// **The title starts 20 points in, or past a 28-point leading box and 16 points**; the
    /// subtitle and the additional information are the secondary label's grey, the
    /// subtitle 12 points; the trailing widget ends 14 points short of the edge.
    #[test]
    fn a_tile_lays_out_its_slots() {
        let theme = Theme::light();
        let secondary = CupertinoColors::SECONDARY_LABEL.resolve(&theme);
        let ui = lay(
            CupertinoListTile::new(Text::new("Title"))
                .subtitle(Text::new("Sub"))
                .additional_info(Text::new("Info")),
            &theme,
        );
        let all = texts(&ui);
        let title = all.iter().find(|t| t.0 == "Title").expect("title");
        let sub = all.iter().find(|t| t.0 == "Sub").expect("subtitle");
        let info = all.iter().find(|t| t.0 == "Info").expect("info");
        assert!(close(title.1.x, 20.0), "{title:?}");
        assert_eq!(title.3, CupertinoColors::LABEL.resolve(&theme));
        assert_eq!((sub.2, sub.3), (SUBTITLE_SIZE, secondary));
        assert_eq!(info.3, secondary);
        assert!(info.1.x > W * 0.5 && info.1.x < W - 14.0, "{info:?}");

        let ui = lay(
            CupertinoListTile::new(Text::new("Title"))
                .leading(crate::Icon::new(crate::Icons::STAR)),
            &theme,
        );
        let title = texts(&ui)
            .into_iter()
            .find(|t| t.0 == "Title")
            .expect("title");
        assert!(close(title.1.x, 20.0 + 28.0 + 16.0), "{title:?}");

        // Notched with a subtitle and no leading widget: a 16-point semibold title 28 in.
        let ui = lay(
            CupertinoListTile::notched(Text::new("Title")).subtitle(Text::new("Sub")),
            &theme,
        );
        let all = texts(&ui);
        let title = all.iter().find(|t| t.0 == "Title").expect("title");
        let sub = all.iter().find(|t| t.0 == "Sub").expect("subtitle");
        assert!(close(title.1.x, 28.0), "{title:?}");
        assert_eq!(title.2, NOTCHED_TITLE_WITH_SUBTITLE_SIZE);
        assert_eq!(title.4, FontWeight::SemiBold);
        assert_eq!(sub.2, NOTCHED_SUBTITLE_SIZE);

        // Right to left, the title starts 20 points from the right.
        let rtl = Theme::light().rtl();
        let ui = lay(CupertinoListTile::new(Text::new("Title")), &rtl);
        let (_, at, size, _, _) = texts(&ui).into_iter().next().expect("title");
        let width = frus_text::measure_style("Title", body(&rtl).size(size)).width;
        assert!(close(at.x + width, W - 20.0), "{at:?} + {width}");
    }

    /// **A tile's own padding keeps its meaning right to left**: a directional start is on
    /// the right, a physical left stays on the left.
    #[test]
    fn a_given_padding_keeps_its_sides_right_to_left() {
        let rtl = Theme::light().rtl();
        let end_of_title = |tile: CupertinoListTile<Msg>| {
            let ui = lay(tile, &rtl);
            let (_, at, size, _, _) = texts(&ui).into_iter().next().expect("title");
            at.x + frus_text::measure_style("Title", body(&rtl).size(size)).width
        };
        let directional = end_of_title(
            CupertinoListTile::new(Text::new("Title")).padding(InsetsDirectional::only_start(40.0)),
        );
        assert!(close(directional, W - 40.0), "{directional}");
        let physical = end_of_title(
            CupertinoListTile::new(Text::new("Title")).padding(Insets::new(0.0, 10.0, 0.0, 40.0)),
        );
        assert!(close(physical, W - 10.0), "{physical}");
    }

    /// **A tile that can be tapped sends its message, takes the focus, is a button and
    /// greys while held**; one that cannot does none of it.
    #[test]
    fn a_tile_with_a_tap_answers_and_greys_while_held() {
        let theme = Theme::light();
        let tile = CupertinoListTile::<Msg>::new(Text::new("Go")).on_tap(Msg::Open);
        assert_eq!(Widget::<Msg>::on_click(&tile), Some(Msg::Open));
        assert!(Widget::<Msg>::focusable(&tile));
        assert_eq!(
            Widget::<Msg>::semantics(&tile).expect("a button").role,
            frus_core::Role::Button
        );
        let bounds = Rect::new(0.0, 0.0, W, 44.0);
        let held = Status {
            interaction: Interaction::Pressed,
            opacity: 1.0,
            ..Default::default()
        };
        let mut scene = Scene::new();
        Widget::<Msg>::paint(&tile, bounds, held, &theme, &mut scene);
        let painted: Vec<Color> = scene
            .all()
            .into_iter()
            .filter_map(|p| match p {
                Primitive::Rect { color, .. } => Some(*color),
                _ => None,
            })
            .collect();
        assert_eq!(
            painted,
            vec![CupertinoColors::SYSTEM_GREY_4.resolve(&theme)]
        );

        let still = CupertinoListTile::<Msg>::new(Text::new("Go"));
        assert_eq!(Widget::<Msg>::on_click(&still), None);
        assert!(!Widget::<Msg>::focusable(&still));
        assert!(Widget::<Msg>::semantics(&still).is_none());
        let mut scene = Scene::new();
        Widget::<Msg>::paint(&still, bounds, held, &theme, &mut scene);
        assert!(scene.all().is_empty());

        let tinted = CupertinoListTile::<Msg>::new(Text::new("Go"))
            .on_tap(Msg::Open)
            .background_color_activated(Color::from_argb_u32(0xFF00FF00));
        let mut scene = Scene::new();
        Widget::<Msg>::paint(&tinted, bounds, held, &theme, &mut scene);
        assert!(matches!(
            scene.all()[0],
            Primitive::Rect { color, .. } if *color == Color::from_argb_u32(0xFF00FF00)
        ));
    }

    /// **The chevron is drawn in the second system grey**, and the dark theme's grey in the
    /// dark.
    #[test]
    fn the_chevron_takes_the_second_grey() {
        for theme in [Theme::light(), Theme::dark()] {
            let ui = lay(
                CupertinoListTile::new(Text::new("Row")).trailing(CupertinoListTileChevron::new()),
                &theme,
            );
            let grey = CupertinoColors::SYSTEM_GREY_2.resolve(&theme);
            let fills: Vec<Color> = ui
                .scene()
                .all()
                .into_iter()
                .filter_map(|p| match p {
                    Primitive::Path { fill: Some(c), .. } => Some(*c),
                    _ => None,
                })
                .collect();
            assert_eq!(fills, vec![grey]);
        }
    }

    /// **In the dark the section and its card take the dark greys.**
    #[test]
    fn the_dark_theme_darkens_the_section() {
        let theme = Theme::dark();
        let ui = lay(
            CupertinoListSection::<Msg>::inset_grouped()
                .child(CupertinoListTile::new(Text::new("Row"))),
            &theme,
        );
        let painted = rects(&ui);
        assert_eq!(
            painted[0].1,
            CupertinoColors::SYSTEM_GROUPED_BACKGROUND.resolve(&theme)
        );
        assert_eq!(
            painted[1].1,
            CupertinoColors::SECONDARY_SYSTEM_GROUPED_BACKGROUND.resolve(&theme)
        );
        assert_ne!(painted[0].1, painted[1].1);
    }
}

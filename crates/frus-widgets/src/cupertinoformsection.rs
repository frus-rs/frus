// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoFormSection`] and [`CupertinoFormRow`]: the Apple-style form (milestone 922) —
//! a list section whose rows are fields, each a label in front, its control behind, and a
//! helper or an error line under it.

use frus_core::{Color, FontWeight, Insets, InsetsDirectional, InsetsGeometry};
use frus_layout::{Align, FlexDirection, Justify, Style};

use crate::cupertinocolors::CupertinoColors;
use crate::cupertinolistsection::{body, styled, CupertinoListSection};
use crate::lazy::Lazy;
use crate::widget::Widget;

/// The room round an inset form's rows: 20 either side and 10 below, header or not
/// (`form_section.dart:16`).
const INSET_ROWS_MARGIN: InsetsDirectional = InsetsDirectional::new(0.0, 20.0, 10.0, 20.0);
/// A form's header and footer: 13 points in the secondary label's grey (`:207`).
const HEADER_FOOTER_SIZE: f32 = 13.0;
/// The room round a row's content: 20 before, 6 elsewhere (`form_row.dart:14`).
const ROW_PADDING: InsetsDirectional = InsetsDirectional::new(6.0, 6.0, 6.0, 20.0);

/// What a [`CupertinoFormSection`] was told, until it is laid out.
struct SectionParts<Msg> {
    inset: bool,
    header: Option<Box<dyn Widget<Msg>>>,
    footer: Option<Box<dyn Widget<Msg>>>,
    rows: Vec<Box<dyn Widget<Msg>>>,
    margin: Option<InsetsGeometry>,
    background_color: Option<Color>,
    rows_color: Option<Color>,
    clip: bool,
}

/// **An Apple-style form section**: [`CupertinoListSection`] for rows that are fields — the
/// hairlines between them start at the text, the header and footer are 13-point grey.
///
/// ```
/// use frus_widgets::{CupertinoFormRow, CupertinoFormSection, CupertinoSwitch, Text};
///
/// #[derive(Clone)]
/// enum Msg { Airplane(bool) }
/// let _form: CupertinoFormSection<Msg> = CupertinoFormSection::inset_grouped()
///     .header(Text::new("NETWORK"))
///     .child(
///         CupertinoFormRow::new(CupertinoSwitch::new(false).on_toggle(Msg::Airplane))
///             .prefix(Text::new("Airplane mode")),
///     );
/// ```
///
/// [`new`](Self::new) is edge to edge, with no room under the rows;
/// [`inset_grouped`](Self::inset_grouped) puts them on a rounded card 20 points in from
/// either side and 10 above what follows. Neither cuts its rows to the card's corners unless
/// told to.
pub struct CupertinoFormSection<Msg = crate::callback::Callback> {
    inner: Lazy<SectionParts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoFormSection<Msg> {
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
                    clip: false,
                },
                build_section,
            ),
        }
    }

    /// An **edge-to-edge** form section.
    pub fn new() -> Self {
        Self::with(false)
    }

    /// An **inset grouped** form section: the rows on a rounded card.
    pub fn inset_grouped() -> Self {
        Self::with(true)
    }

    /// The header above the rows, 13-point grey.
    pub fn header(mut self, header: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().header = Some(Box::new(header));
        self
    }

    /// The footer below the rows, 13-point grey.
    pub fn footer(mut self, footer: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().footer = Some(Box::new(footer));
        self
    }

    /// Adds a row, usually a [`CupertinoFormRow`].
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

    /// The room round the rows: none edge to edge; 20 either side and 10 below inset.
    pub fn margin(mut self, margin: impl Into<InsetsGeometry>) -> Self {
        self.inner.parts_mut().margin = Some(margin.into());
        self
    }

    /// The colour behind the whole section. The grouped background by default.
    pub fn background_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().background_color = Some(color);
        self
    }

    /// The rows' card. The secondary grouped background by default.
    pub fn rows_color(mut self, color: Color) -> Self {
        self.inner.parts_mut().rows_color = Some(color);
        self
    }

    /// Whether a row's own painting is cut to the card's corners. Off by default.
    pub fn clip(mut self, clip: bool) -> Self {
        self.inner.parts_mut().clip = clip;
        self
    }
}

impl<Msg: Clone + 'static> Default for CupertinoFormSection<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

crate::composite::composite_widget!(CupertinoFormSection);

/// A header or footer in the form's style: 13 points in the secondary label's grey, at the
/// regular weight even under an inset section's bold header style.
fn grey<Msg: Clone + 'static>(child: Box<dyn Widget<Msg>>) -> Box<dyn Widget<Msg>> {
    styled(child, false, |t| {
        body(t)
            .size(HEADER_FOOTER_SIZE)
            .weight(FontWeight::Regular)
            .color(CupertinoColors::SECONDARY_LABEL.resolve(t))
    })
}

fn build_section<Msg: Clone + 'static>(p: SectionParts<Msg>) -> Box<dyn Widget<Msg>> {
    let mut section = if p.inset {
        CupertinoListSection::inset_grouped()
    } else {
        CupertinoListSection::new()
    };
    section = section
        .has_leading(false)
        .clip(p.clip)
        .margin(p.margin.unwrap_or(if p.inset {
            InsetsGeometry::Directional(INSET_ROWS_MARGIN)
        } else {
            InsetsGeometry::Physical(Insets::ZERO)
        }));
    if let Some(header) = p.header {
        section = section.header(grey(header));
    }
    if let Some(footer) = p.footer {
        section = section.footer(grey(footer));
    }
    if let Some(color) = p.background_color {
        section = section.background_color(color);
    }
    if let Some(color) = p.rows_color {
        section = section.rows_color(color);
    }
    for row in p.rows {
        section = section.child(row);
    }
    Box::new(section)
}

/// What a [`CupertinoFormRow`] was told, until it is laid out.
struct RowParts<Msg> {
    child: Box<dyn Widget<Msg>>,
    prefix: Option<Box<dyn Widget<Msg>>>,
    helper: Option<Box<dyn Widget<Msg>>>,
    error: Option<Box<dyn Widget<Msg>>>,
    padding: Option<InsetsGeometry>,
}

/// **A row of an Apple-style form**: a label in front, the field's control at the end of the
/// line, and under them a helper line and an error line.
///
/// ```
/// use frus_widgets::{CupertinoFormRow, Text};
///
/// let _row: CupertinoFormRow<()> = CupertinoFormRow::new(Text::new("On"))
///     .prefix(Text::new("Bluetooth"))
///     .helper(Text::new("Visible to nearby devices"));
/// ```
///
/// The prefix and the helper are in the body text, the error in the destructive red at a
/// medium weight; the control keeps to the end of the row, and gives way first when the row
/// is narrow. The content has 20 points of room before it and 6 elsewhere.
pub struct CupertinoFormRow<Msg = crate::callback::Callback> {
    inner: Lazy<RowParts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoFormRow<Msg> {
    /// A row whose control is `child`: a switch, a field, a value.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            inner: Lazy::new(
                RowParts {
                    child: Box::new(child),
                    prefix: None,
                    helper: None,
                    error: None,
                    padding: None,
                },
                build_row,
            ),
        }
    }

    /// The label in front of the control.
    pub fn prefix(mut self, prefix: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().prefix = Some(Box::new(prefix));
        self
    }

    /// A line under the row saying more about the field.
    pub fn helper(mut self, helper: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().helper = Some(Box::new(helper));
        self
    }

    /// A line under the row, in red, saying what is wrong with the field.
    pub fn error(mut self, error: impl Widget<Msg> + 'static) -> Self {
        self.inner.parts_mut().error = Some(Box::new(error));
        self
    }

    /// The room round the content, replacing 20 before and 6 elsewhere.
    pub fn padding(mut self, padding: impl Into<InsetsGeometry>) -> Self {
        self.inner.parts_mut().padding = Some(padding.into());
        self
    }
}

crate::composite::composite_widget!(CupertinoFormRow);

/// `child` held to the leading edge of the row.
fn at_start<Msg: Clone + 'static>(child: Box<dyn Widget<Msg>>) -> crate::Flex<Msg> {
    crate::Flex::row().align(Align::Start).child_boxed(child)
}

fn build_row<Msg: Clone + 'static>(p: RowParts<Msg>) -> Box<dyn Widget<Msg>> {
    let mut line = crate::Flex::row()
        .align(Align::Center)
        .justify(Justify::SpaceBetween);
    if let Some(prefix) = p.prefix {
        line = line.child_boxed(styled(prefix, false, body));
    }
    // The control keeps to the end and is the part that gives way.
    line = line.child(crate::Expanded::new(
        crate::Flex::row()
            .align(Align::Center)
            .justify(Justify::End)
            .child_boxed(p.child),
    ));
    let mut column = crate::Flex::column().align(Align::Stretch).child(line);
    if let Some(helper) = p.helper {
        column = column.child(at_start(styled(helper, false, body)));
    }
    if let Some(error) = p.error {
        column = column.child(at_start(styled(error, false, |t| {
            body(t)
                .weight(FontWeight::Medium)
                .color(CupertinoColors::DESTRUCTIVE_RED.resolve(t))
        })));
    }
    Box::new(Row {
        children: vec![Box::new(crate::Padding::new(
            p.padding
                .unwrap_or(InsetsGeometry::Directional(ROW_PADDING)),
            column,
        ))],
    })
}

/// The row's box: as wide as it is offered, so its control reaches the end of the line.
struct Row<Msg> {
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> Widget<Msg> for Row<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align: Align::Stretch,
            ..Default::default()
        }
    }

    fn fill_axes(&self, _theme: &crate::theme::Theme) -> crate::widget::FillAxes {
        crate::widget::FillAxes::WIDTH
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(
        &self,
        _bounds: frus_core::Rect,
        _status: crate::interaction::Status,
        _theme: &crate::theme::Theme,
        _scene: &mut frus_core::Scene,
    ) {
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoFormRow"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cupertinobutton::AllPrimitives;
    use crate::theme::Theme;
    use crate::{build_ui, Runtime, Text, Ui};
    use frus_core::{Point, Primitive, Rect, Size};

    const W: f32 = 320.0;
    const H: f32 = 600.0;

    fn lay(root: impl Widget<()> + 'static, theme: &Theme) -> Ui<()> {
        let page = crate::Flex::column()
            .width(W)
            .height(H)
            .align(Align::Stretch)
            .child(root);
        build_ui(&page, Size::new(W, H), &Runtime::default(), theme)
    }

    fn rects(ui: &Ui<()>) -> Vec<(Rect, Color)> {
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

    /// Each text drawn: what, where it starts, where it ends, its size, colour and weight.
    fn texts(ui: &Ui<()>, theme: &Theme) -> Vec<Drawn> {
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
                } => {
                    let width =
                        frus_text::measure_style(text, body(theme).size(*size).weight(*weight))
                            .width;
                    Some((
                        text.clone(),
                        *position,
                        position.x + width,
                        *size,
                        *color,
                        *weight,
                    ))
                }
                _ => None,
            })
            .collect()
    }

    type Drawn = (String, Point, f32, f32, Color, FontWeight);

    fn find<'a>(all: &'a [Drawn], text: &str) -> &'a Drawn {
        all.iter()
            .find(|t| t.0 == text)
            .unwrap_or_else(|| panic!("{text} is shown"))
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.5
    }

    fn row(label: &str) -> CupertinoFormRow<()> {
        CupertinoFormRow::new(Text::new("On")).prefix(Text::new(label))
    }

    /// **An edge-to-edge form has no room under its rows, a 13-point grey header, and its
    /// hairlines start where the text does**, 20 points in.
    #[test]
    fn an_edge_to_edge_form_starts_its_hairlines_at_the_text() {
        let theme = Theme::light();
        let ui = lay(
            CupertinoFormSection::new()
                .header(Text::new("NETWORK"))
                .child(row("Wi-Fi"))
                .child(row("Bluetooth")),
            &theme,
        );
        let all = texts(&ui, &theme);
        let header = find(&all, "NETWORK");
        assert_eq!(header.3, HEADER_FOOTER_SIZE);
        assert_eq!(header.4, CupertinoColors::SECONDARY_LABEL.resolve(&theme));
        let separator = CupertinoColors::SEPARATOR.resolve(&theme);
        let lines: Vec<Rect> = rects(&ui)
            .into_iter()
            .filter(|(_, c)| *c == separator)
            .map(|(r, _)| r)
            .collect();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!((lines[1].x, lines[1].width), (20.0, W - 20.0));
        // The page ends at the last hairline: no margin under the rows.
        let page = rects(&ui)[0].0;
        assert!(
            close(page.y + page.height, lines[2].y + lines[2].height),
            "{page:?}"
        );
    }

    /// **An inset form keeps its header at 13 points and the regular weight**, not the
    /// inset list's 20-point bold; its card is 20 points in.
    #[test]
    fn an_inset_form_keeps_a_small_grey_header() {
        let theme = Theme::light();
        let ui = lay(
            CupertinoFormSection::inset_grouped()
                .header(Text::new("Account"))
                .footer(Text::new("Signed in"))
                .child(row("Name"))
                .child(row("Email")),
            &theme,
        );
        let all = texts(&ui, &theme);
        let header = find(&all, "Account");
        let footer = find(&all, "Signed in");
        for t in [header, footer] {
            assert_eq!(t.3, HEADER_FOOTER_SIZE);
            assert_eq!(t.5, FontWeight::Regular);
            assert_eq!(t.4, CupertinoColors::SECONDARY_LABEL.resolve(&theme));
        }
        let card = rects(&ui)[1].0;
        assert_eq!((card.x, card.width), (20.0, W - 40.0));
        let separator = CupertinoColors::SEPARATOR.resolve(&theme);
        let line = rects(&ui)
            .into_iter()
            .find(|(_, c)| *c == separator)
            .expect("a hairline")
            .0;
        assert_eq!(line.x, 20.0 + 14.0 + 14.0);
    }

    /// **A row puts its label 20 points in and its control at the end, 6 short of it**, a
    /// helper under the label in the body text and an error in red at a medium weight.
    #[test]
    fn a_row_puts_the_label_in_front_and_the_control_at_the_end() {
        let theme = Theme::light();
        let ui = lay(
            row("Bluetooth")
                .helper(Text::new("Visible nearby"))
                .error(Text::new("Turned off")),
            &theme,
        );
        let all = texts(&ui, &theme);
        let label = find(&all, "Bluetooth");
        let control = find(&all, "On");
        let helper = find(&all, "Visible nearby");
        let error = find(&all, "Turned off");
        assert!(close(label.1.x, 20.0), "{label:?}");
        // Measured from where the text starts, its end is within a pixel of the edge's room.
        assert!((control.2 - (W - 6.0)).abs() < 1.5, "{control:?}");
        // Centred on the same line: the 17-point label and the 16-point control share a middle.
        let middle = |t: &Drawn| t.1.y + t.3 * 0.5;
        assert!(
            (middle(control) - middle(label)).abs() < 1.0,
            "the same line: {label:?} {control:?}"
        );
        assert!(
            close(helper.1.x, 20.0) && helper.1.y > label.1.y,
            "{helper:?}"
        );
        assert!(
            close(error.1.x, 20.0) && error.1.y > helper.1.y,
            "{error:?}"
        );
        assert_eq!(error.4, CupertinoColors::DESTRUCTIVE_RED.resolve(&theme));
        assert_eq!(error.5, FontWeight::Medium);
        assert_eq!(label.4, body(&theme).color.expect("the body text's colour"));
    }

    /// **Right to left, the label is at the right and the control at the left.**
    #[test]
    fn right_to_left_the_row_turns_round() {
        let theme = Theme::light().rtl();
        let ui = lay(row("Bluetooth"), &theme);
        let all = texts(&ui, &theme);
        let label = find(&all, "Bluetooth");
        let control = find(&all, "On");
        assert!(close(label.2, W - 20.0), "{label:?}");
        assert!(close(control.1.x, 6.0), "{control:?}");
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`TableLayout`]: widgets in rows and columns, each column sized its own way and each cell
//! placed in its row by [`TableCell`] (milestone 1006).

use frus_core::{Rect, Scene};
use frus_layout::{Align, GridTracks, Style, Track};

use crate::interaction::Status;
use crate::theme::Theme;
use crate::widget::Widget;

/// How wide one column of a [`TableLayout`] is — the reference's `TableColumnWidth`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TableColumnWidth {
    /// This many logical pixels — the reference's `FixedColumnWidth`.
    Fixed(f32),
    /// A share of the room the other columns leave, in proportion to the other flexible
    /// columns' factors — the reference's `FlexColumnWidth`. It gives way down to nothing.
    Flex(f32),
    /// This share of the table's width, `1.0` the whole of it — the reference's
    /// `FractionColumnWidth`.
    Fraction(f32),
    /// As wide as the widest of its cells wants to be — the reference's
    /// `IntrinsicColumnWidth`.
    Intrinsic,
}

impl TableColumnWidth {
    fn track(self) -> Track {
        match self {
            Self::Fixed(w) => Track::Length(w),
            Self::Flex(f) => Track::Flex(f),
            Self::Fraction(f) => Track::Percent(f),
            Self::Intrinsic => Track::MaxContent,
        }
    }
}

impl Default for TableColumnWidth {
    /// One share of the room, as the reference's default column is.
    fn default() -> Self {
        Self::Flex(1.0)
    }
}

/// Where a cell sits in its row, which is as tall as its tallest cell — the reference's
/// `TableCellVerticalAlignment`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TableCellVerticalAlignment {
    /// At the top of the row. The default.
    #[default]
    Top,
    /// In the middle of the row.
    Middle,
    /// At the bottom of the row.
    Bottom,
    /// Stretched to the row's height. A cell with a height of its own keeps it.
    Fill,
}

impl TableCellVerticalAlignment {
    fn align(self) -> Align {
        match self {
            Self::Top => Align::Start,
            Self::Middle => Align::Center,
            Self::Bottom => Align::End,
            Self::Fill => Align::Stretch,
        }
    }
}

/// A cell of a [`TableLayout`] that says where it sits in its row — the reference's
/// `TableCell`. A cell given to a [`TableRow`] without one sits where the table's
/// [`default_vertical_alignment`](TableLayout::default_vertical_alignment) says.
///
/// It changes nothing but the cell's place in its row: it is its child in every other way.
pub struct TableCell<Msg = crate::callback::Callback> {
    inner: Box<dyn Widget<Msg>>,
    alignment: Option<TableCellVerticalAlignment>,
}

impl<Msg> TableCell<Msg> {
    /// `child`, placed in its row as the table's default says.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            inner: Box::new(child),
            alignment: None,
        }
    }

    /// Where this cell sits in its row.
    pub fn vertical_alignment(mut self, alignment: TableCellVerticalAlignment) -> Self {
        self.alignment = Some(alignment);
        self
    }

    /// The cell's place in its row, unless an inner cell already said: the innermost
    /// answer wins.
    fn restyle(&self, base: Style) -> Style {
        match self.alignment {
            Some(alignment) if base.align_self.is_none() => Style {
                align_self: Some(alignment.align()),
                ..base
            },
            _ => base,
        }
    }
}

crate::transparent::forward_transparent!(TableCell {
    /// Forwarded: a cell is not a form, and the area's bar is the area's.
    fn autofill_group(&self) -> bool {
        self.inner.autofill_group()
    }
    fn area_toolbar(
        &self,
        context: crate::ToolbarContext,
    ) -> Option<Option<&dyn crate::widget::Widget<Msg>>> {
        self.inner.area_toolbar(context)
    }

    /// A cell is not an identity: the child's key, if it has one.
    fn key(&self) -> Option<u64> {
        self.inner.key()
    }

    /// Forwarded, as for every transparent wrapper: a cell is not a place, not a theme,
    /// and not a surface.
    fn positioned(&self) -> Option<crate::positioned::Positioning> {
        self.inner.positioned()
    }
    fn theme_override(
        &self,
        inherited: &crate::theme::Theme,
    ) -> Option<Box<crate::theme::Theme>> {
        self.inner.theme_override(inherited)
    }
    fn media_override(&self, inherited: crate::MediaQuery) -> Option<crate::MediaQuery> {
        self.inner.media_override(inherited)
    }
    fn scaffold_override(&self) -> Option<crate::ScaffoldInfo> {
        self.inner.scaffold_override()
    }
    fn scroll_behavior_override(&self) -> Option<crate::ScrollBehavior> {
        self.inner.scroll_behavior_override()
    }
});

/// One row of a [`TableLayout`]: its cells, from the start — the reference's `TableRow`.
pub struct TableRow<Msg = crate::callback::Callback> {
    cells: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> TableRow<Msg> {
    /// A row with no cells yet.
    pub fn new() -> Self {
        Self { cells: Vec::new() }
    }

    /// Adds a cell: any widget, or a [`TableCell`] that says where it sits in the row.
    pub fn cell(mut self, cell: impl Widget<Msg> + 'static) -> Self {
        self.cells.push(Box::new(cell));
        self
    }
}

impl<Msg> Default for TableRow<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

/// **Widgets in rows and columns**, each column sized its own way — the reference's
/// `Table`, the layout one. (This crate's [`Table`](crate::Table) is a data table, with
/// headers, sorting and selection.)
///
/// Every row is as tall as its tallest cell, and each cell sits in it where its
/// [`TableCell`] says: at the top, in the middle, at the bottom, or stretched to the row.
/// Each column is as wide as its [`TableColumnWidth`] says: fixed, a fraction of the
/// table, a share of what the others leave, or as wide as its widest cell.
///
/// ```
/// use frus_widgets::{
///     TableCell, TableCellVerticalAlignment, TableColumnWidth, TableLayout, TableRow, Text,
/// };
///
/// let specs = TableLayout::<()>::new()
///     .column_width(0, TableColumnWidth::Intrinsic)
///     .row(TableRow::new().cell(Text::new("Weight")).cell(Text::new("1.2 kg")))
///     .row(
///         TableRow::new()
///             .cell(
///                 TableCell::new(Text::new("Size"))
///                     .vertical_alignment(TableCellVerticalAlignment::Middle),
///             )
///             .cell(Text::new("30 × 20 × 10 cm,\nfolded in half")),
///     );
/// # let _ = specs;
/// ```
///
/// A row with fewer cells than the widest row is filled out with empty ones.
///
/// **Limits.** The reference's baseline and intrinsic-height alignments, its borders and
/// its row decorations are not offered: a cell can carry its own decoration, and
/// [`row_gap`](Self::row_gap) and [`column_gap`](Self::column_gap) space the cells. The
/// columns run from the left whatever the reading direction.
pub struct TableLayout<Msg = crate::callback::Callback> {
    /// The cells, row by row, every row filled out to `columns`: the grid places its
    /// children in order.
    cells: Vec<Box<dyn Widget<Msg>>>,
    /// How many columns there are: as many as the widest row has cells.
    columns: usize,
    widths: Vec<Option<TableColumnWidth>>,
    default_width: TableColumnWidth,
    default_alignment: TableCellVerticalAlignment,
    row_gap: f32,
    column_gap: f32,
}

impl<Msg> TableLayout<Msg> {
    /// A table with no rows yet, every column a share of the width and every cell at the
    /// top of its row.
    pub fn new() -> Self {
        Self {
            cells: Vec::new(),
            columns: 0,
            widths: Vec::new(),
            default_width: TableColumnWidth::default(),
            default_alignment: TableCellVerticalAlignment::default(),
            row_gap: 0.0,
            column_gap: 0.0,
        }
    }

    /// How wide column `index` is, counted from zero — the reference's `columnWidths`.
    pub fn column_width(mut self, index: usize, width: TableColumnWidth) -> Self {
        if self.widths.len() <= index {
            self.widths.resize(index + 1, None);
        }
        self.widths[index] = Some(width);
        self
    }

    /// How wide a column is that [`column_width`](Self::column_width) said nothing about.
    /// Unset, one share of the room.
    pub fn default_column_width(mut self, width: TableColumnWidth) -> Self {
        self.default_width = width;
        self
    }

    /// Where a cell sits in its row when it is not a [`TableCell`] that says. Unset, at
    /// the top.
    pub fn default_vertical_alignment(mut self, alignment: TableCellVerticalAlignment) -> Self {
        self.default_alignment = alignment;
        self
    }

    /// The room between two rows, in logical pixels.
    pub fn row_gap(mut self, gap: f32) -> Self {
        self.row_gap = gap.max(0.0);
        self
    }

    /// The room between two columns, in logical pixels.
    pub fn column_gap(mut self, gap: f32) -> Self {
        self.column_gap = gap.max(0.0);
        self
    }

    /// Each column's width, the default where nothing was said.
    pub(crate) fn column_widths(&self) -> Vec<TableColumnWidth> {
        (0..self.columns)
            .map(|i| {
                self.widths
                    .get(i)
                    .copied()
                    .flatten()
                    .unwrap_or(self.default_width)
            })
            .collect()
    }
}

impl<Msg: Clone + 'static> TableLayout<Msg> {
    /// Adds a row. Its cells sit where the table's default says unless they are
    /// [`TableCell`]s that say otherwise; a row narrower than the widest is filled out
    /// with empty cells, and one wider fills out the rows before it.
    pub fn row(mut self, row: TableRow<Msg>) -> Self {
        let given = row.cells.len();
        if given > self.columns && self.columns > 0 {
            // Every earlier row grows to the new width, from the last so the indices of
            // the ones before it still hold.
            let rows = self.cells.len() / self.columns;
            for r in (0..rows).rev() {
                let end = (r + 1) * self.columns;
                for _ in self.columns..given {
                    self.cells.insert(end, Self::empty());
                }
            }
        }
        self.columns = self.columns.max(given);
        self.cells.extend(row.cells);
        for _ in given..self.columns {
            self.cells.push(Self::empty());
        }
        self
    }

    /// A cell with nothing in it, to fill out a short row.
    fn empty() -> Box<dyn Widget<Msg>> {
        Box::new(crate::Container::<Msg>::new())
    }
}

impl<Msg> Default for TableLayout<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for TableLayout<Msg> {
    fn style(&self) -> Style {
        let tracks: Vec<Track> = self
            .column_widths()
            .into_iter()
            .map(|w| w.track())
            .collect();
        Style {
            grid_tracks: (!tracks.is_empty()).then(|| GridTracks::new(&tracks)),
            // Where a cell that does not say sits: a [`TableCell`] says with its own
            // alignment, which overrides this one.
            align: self.default_alignment.align(),
            row_gap: Some(self.row_gap),
            column_gap: Some(self.column_gap),
            ..Style::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.cells
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// The room across, when a column is a share of it: a flexible or a fractional column
    /// has nothing to be a share of in a box as wide as its content. A table of fixed and
    /// intrinsic columns is as wide as they are, as the reference's is.
    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        let shares = self
            .column_widths()
            .iter()
            .any(|w| matches!(w, TableColumnWidth::Flex(_) | TableColumnWidth::Fraction(_)));
        if shares {
            crate::widget::FillAxes::WIDTH
        } else {
            crate::widget::FillAxes::NONE
        }
    }

    fn debug_name(&self) -> &'static str {
        "TableLayout"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Container, Runtime};
    use frus_core::{Color, Primitive, Size};

    fn color(i: u8) -> Color {
        Color::rgb(f32::from(i) / 10.0, 0.5, 0.25)
    }

    fn block(width: Option<f32>, height: Option<f32>, i: u8) -> Container<()> {
        let mut c = Container::new().color(color(i));
        if let Some(w) = width {
            c = c.width(w);
        }
        if let Some(h) = height {
            c = c.height(h);
        }
        c
    }

    /// The rect painted in `color(i)`.
    fn rect_of(root: &dyn Widget<()>, i: u8) -> Rect {
        build_ui(
            root,
            Size::new(400.0, 600.0),
            &Runtime::default(),
            &Theme::dark(),
        )
        .scene()
        .primitives()
        .iter()
        .find_map(|p| match p {
            Primitive::Rect { rect, color: c, .. } if *c == color(i) => Some(*rect),
            _ => None,
        })
        .unwrap_or_else(|| panic!("nothing painted in colour {i}"))
    }

    /// **Each column is sized its own way**: a fixed one, an intrinsic one as wide as its
    /// widest cell, and two flexible ones sharing what is left two to one.
    #[test]
    fn each_column_is_sized_its_own_way() {
        let table = TableLayout::<()>::new()
            .column_width(0, TableColumnWidth::Fixed(50.0))
            .column_width(1, TableColumnWidth::Intrinsic)
            .column_width(2, TableColumnWidth::Flex(2.0))
            .row(
                TableRow::new()
                    .cell(block(None, Some(10.0), 1))
                    .cell(block(Some(30.0), Some(10.0), 2))
                    .cell(block(None, Some(10.0), 3))
                    .cell(block(None, Some(10.0), 4)),
            )
            .row(TableRow::new().cell(block(None, Some(10.0), 5)).cell(block(
                Some(70.0),
                Some(10.0),
                6,
            )));
        let fixed = rect_of(&table, 1);
        assert_eq!((fixed.x, fixed.width), (0.0, 50.0));
        // The intrinsic column is as wide as its widest cell, 70, and starts after 50.
        assert_eq!(rect_of(&table, 6).x, 50.0);
        let two = rect_of(&table, 3);
        let one = rect_of(&table, 4);
        assert_eq!(two.x, 120.0);
        assert!(
            (two.width - 2.0 * one.width).abs() <= 1.0,
            "{two:?} {one:?}"
        );
        assert!(
            (one.x + one.width - 400.0).abs() < 1.0,
            "the flex columns fill the rest"
        );
        // The second row starts below the first.
        assert_eq!(rect_of(&table, 5).y, 10.0);
    }

    /// **A fraction is of the table's width.**
    #[test]
    fn a_fraction_is_of_the_tables_width() {
        let table = TableLayout::<()>::new()
            .default_column_width(TableColumnWidth::Fraction(0.25))
            .row(
                TableRow::new()
                    .cell(block(None, Some(10.0), 1))
                    .cell(block(None, Some(10.0), 2)),
            );
        assert_eq!(rect_of(&table, 1).width, 100.0);
        assert_eq!(rect_of(&table, 2).x, 100.0);
    }

    /// **Each cell sits in its row where it says**, the row as tall as its tallest cell; a
    /// cell that says nothing sits where the table's default says.
    #[test]
    fn each_cell_sits_in_its_row_where_it_says() {
        let table = TableLayout::<()>::new()
            .default_vertical_alignment(TableCellVerticalAlignment::Bottom)
            .row(
                TableRow::new()
                    .cell(block(None, Some(60.0), 1))
                    .cell(
                        TableCell::new(block(None, Some(20.0), 2))
                            .vertical_alignment(TableCellVerticalAlignment::Top),
                    )
                    .cell(
                        TableCell::new(block(None, Some(20.0), 3))
                            .vertical_alignment(TableCellVerticalAlignment::Middle),
                    )
                    .cell(
                        TableCell::new(block(None, None, 4))
                            .vertical_alignment(TableCellVerticalAlignment::Fill),
                    )
                    .cell(block(None, Some(20.0), 5)),
            )
            .row(TableRow::new().cell(block(None, Some(10.0), 6)));
        assert_eq!(rect_of(&table, 2).y, 0.0);
        assert_eq!(rect_of(&table, 3).y, 20.0);
        let fill = rect_of(&table, 4);
        assert_eq!((fill.y, fill.height), (0.0, 60.0));
        assert_eq!(rect_of(&table, 5).y, 40.0, "the default: at the bottom");
        assert_eq!(
            rect_of(&table, 6).y,
            60.0,
            "the next row starts below the tallest cell"
        );
    }

    /// **Short rows are filled out**, wherever the widest row comes, and the gaps space
    /// the cells.
    #[test]
    fn short_rows_are_filled_out_and_gaps_space_the_cells() {
        let table = TableLayout::<()>::new()
            .default_column_width(TableColumnWidth::Fixed(40.0))
            .row_gap(5.0)
            .column_gap(8.0)
            .row(TableRow::new().cell(block(None, Some(10.0), 1)))
            .row(
                TableRow::new()
                    .cell(block(None, Some(10.0), 2))
                    .cell(block(None, Some(10.0), 3))
                    .cell(block(None, Some(10.0), 4)),
            )
            .row(TableRow::new().cell(block(None, Some(10.0), 5)));
        assert_eq!(table.children().len(), 9);
        let (first, wide, last) = (rect_of(&table, 1), rect_of(&table, 2), rect_of(&table, 5));
        assert_eq!((first.x, first.y), (0.0, 0.0));
        assert_eq!((wide.x, wide.y), (0.0, 15.0));
        assert_eq!(rect_of(&table, 4).x, 96.0);
        assert_eq!((last.x, last.y), (0.0, 30.0));
    }
}

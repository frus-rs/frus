// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`TwoDimensionalScrollView`]: a grid of cells that scrolls both ways and builds only the
//! cells in view (milestone 926) — a spreadsheet, a timetable, a seat map, a large table.

use std::rc::Rc;

use frus_core::{Rect, Scene};
use frus_layout::{Dimension, Style};

use crate::interaction::Status;
use crate::physics::ScrollPhysics;
use crate::theme::Theme;
use crate::widget::Widget;

/// The rows' heights or the columns' widths: one for all, or one per index.
#[derive(Clone)]
pub(crate) enum Extents {
    Uniform(f32),
    Each(Rc<dyn Fn(usize) -> f32>),
}

/// Where each row (or column) starts, worked out for one frame.
pub(crate) struct Lines {
    count: usize,
    uniform: Option<f32>,
    /// `count + 1` starts, the last the total, when the extents differ.
    starts: Vec<f32>,
}

impl Extents {
    /// The lines of `count` rows or columns.
    pub(crate) fn lines(&self, count: usize) -> Lines {
        match self {
            Self::Uniform(extent) => Lines {
                count,
                uniform: Some(extent.max(0.0)),
                starts: Vec::new(),
            },
            Self::Each(extent) => {
                let mut starts = Vec::with_capacity(count + 1);
                let mut at = 0.0;
                starts.push(at);
                for i in 0..count {
                    at += extent(i).max(0.0);
                    starts.push(at);
                }
                Lines {
                    count,
                    uniform: None,
                    starts,
                }
            }
        }
    }
}

impl Lines {
    /// Where line `i` starts.
    pub(crate) fn start(&self, i: usize) -> f32 {
        match self.uniform {
            Some(extent) => i as f32 * extent,
            None => self.starts[i.min(self.count)],
        }
    }

    /// How long line `i` is.
    pub(crate) fn extent(&self, i: usize) -> f32 {
        self.start(i + 1) - self.start(i)
    }

    /// How long they all are together.
    pub(crate) fn total(&self) -> f32 {
        self.start(self.count)
    }

    /// The first line ending after `at`.
    fn first_after(&self, at: f32) -> usize {
        match self.uniform {
            Some(extent) if extent > 0.0 => {
                ((at / extent).floor().max(0.0) as usize).min(self.count)
            }
            Some(_) => self.count,
            None => self.starts[1..]
                .partition_point(|end| *end <= at)
                .min(self.count),
        }
    }

    /// The lines that reach into `[from, to)`.
    pub(crate) fn range(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        let first = self.first_after(from);
        let mut last = first;
        while last < self.count && self.start(last) < to {
            last += 1;
        }
        first..last
    }
}

/// What the walk is told of a [`TwoDimensionalScrollView`]: its rows and columns, their
/// extents, and the cell factory.
pub struct VirtualGrid<'a, Msg = crate::callback::Callback> {
    pub(crate) rows: usize,
    pub(crate) columns: usize,
    pub(crate) row_extents: &'a Extents,
    pub(crate) column_extents: &'a Extents,
    pub(crate) build: &'a dyn Fn(usize, usize) -> Box<dyn Widget<Msg>>,
}

impl<Msg> VirtualGrid<'_, Msg> {
    /// Where each row starts, this frame.
    pub(crate) fn rows_lines(&self) -> Lines {
        self.row_extents.lines(self.rows)
    }

    /// Where each column starts, this frame.
    pub(crate) fn columns_lines(&self) -> Lines {
        self.column_extents.lines(self.columns)
    }
}

/// **A grid of cells that scrolls both ways and builds only the cells in view.**
///
/// `rows` × `columns` cells, cell `(row, column)` built by the function when it comes into
/// view, at the height of its row and the width of its column: 48 and 96 points unless told
/// otherwise, one for all ([`row_extent`](Self::row_extent),
/// [`column_extent`](Self::column_extent)) or one per index
/// ([`row_extents`](Self::row_extents), [`column_extents`](Self::column_extents)). A grid of
/// ten thousand by ten thousand costs the cells on the screen.
///
/// ```
/// use frus_widgets::{Text, TwoDimensionalScrollView};
///
/// let sheet: TwoDimensionalScrollView = TwoDimensionalScrollView::new(10_000, 26, |row, column| {
///     Text::new(format!("{}{}", (b'A' + column as u8) as char, row + 1))
/// })
/// .row_extent(32.0)
/// .column_extents(|column| if column == 0 { 160.0 } else { 96.0 });
/// # let _ = sheet;
/// ```
///
/// It takes the room it is given, as a list does, unless [`width`](Self::width) and
/// [`height`](Self::height) say otherwise. A drag, the wheel and the keyboard move it along
/// both axes; a scrollbar is shown along each axis that scrolls.
pub struct TwoDimensionalScrollView<Msg = crate::callback::Callback> {
    rows: usize,
    columns: usize,
    row_extents: Extents,
    column_extents: Extents,
    build: Box<dyn Fn(usize, usize) -> Box<dyn Widget<Msg>>>,
    width: Option<f32>,
    height: Option<f32>,
    physics: Option<ScrollPhysics>,
}

impl<Msg: 'static> TwoDimensionalScrollView<Msg> {
    /// A grid of `rows` × `columns` cells, cell `(row, column)` built by `build`.
    pub fn new<W: Widget<Msg> + 'static>(
        rows: usize,
        columns: usize,
        build: impl Fn(usize, usize) -> W + 'static,
    ) -> Self {
        Self {
            rows,
            columns,
            row_extents: Extents::Uniform(48.0),
            column_extents: Extents::Uniform(96.0),
            build: Box::new(move |row, column| Box::new(build(row, column))),
            width: None,
            height: None,
            physics: None,
        }
    }

    /// Every row this tall.
    #[must_use]
    pub fn row_extent(mut self, height: f32) -> Self {
        self.row_extents = Extents::Uniform(height);
        self
    }

    /// Row `i` as tall as `height(i)` says. Asked of every row each frame the grid is laid
    /// out: keep it cheap.
    #[must_use]
    pub fn row_extents(mut self, height: impl Fn(usize) -> f32 + 'static) -> Self {
        self.row_extents = Extents::Each(Rc::new(height));
        self
    }

    /// Every column this wide.
    #[must_use]
    pub fn column_extent(mut self, width: f32) -> Self {
        self.column_extents = Extents::Uniform(width);
        self
    }

    /// Column `i` as wide as `width(i)` says. Asked of every column each frame the grid is
    /// laid out: keep it cheap.
    #[must_use]
    pub fn column_extents(mut self, width: impl Fn(usize) -> f32 + 'static) -> Self {
        self.column_extents = Extents::Each(Rc::new(width));
        self
    }

    /// A width of its own, instead of the room.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// A height of its own, instead of the room.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// How it moves past its edges and when a fling stops. The platform's by default.
    #[must_use]
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
        self
    }
}

impl<Msg> Widget<Msg> for TwoDimensionalScrollView<Msg> {
    fn style(&self) -> Style {
        let dimension = |extent: Option<f32>| extent.map_or(Dimension::Auto, Dimension::Length);
        Style {
            width: dimension(self.width),
            height: dimension(self.height),
            ..Style::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// The room on the axes it has no size of its own on, as a list takes it.
    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        crate::widget::FillAxes {
            horizontal: self.width.is_none(),
            vertical: self.height.is_none(),
        }
    }

    fn virtual_grid(&self) -> Option<VirtualGrid<'_, Msg>> {
        Some(VirtualGrid {
            rows: self.rows,
            columns: self.columns,
            row_extents: &self.row_extents,
            column_extents: &self.column_extents,
            build: &*self.build,
        })
    }

    fn scroll_axis(&self) -> crate::scroll::Axis {
        crate::scroll::Axis::Both
    }

    fn scroll_physics(&self) -> Option<ScrollPhysics> {
        self.physics.or(Some(ScrollPhysics::ALWAYS))
    }

    fn debug_name(&self) -> &'static str {
        "TwoDimensionalScrollView"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::{build_ui, Container, Runtime, Text, Ui};
    use frus_core::{Primitive, Size};
    use std::cell::RefCell;

    type Built = Rc<RefCell<Vec<(usize, usize)>>>;

    /// A 1000 × 1000 grid of 40 × 20 cells in a 200 × 100 window, recording what it builds.
    fn grid(built: &Built) -> TwoDimensionalScrollView<()> {
        let built = built.clone();
        TwoDimensionalScrollView::new(1000, 1000, move |row, column| {
            built.borrow_mut().push((row, column));
            Text::new(format!("{row},{column}"))
        })
        .row_extent(20.0)
        .column_extent(40.0)
        .width(200.0)
        .height(100.0)
    }

    fn lay(view: &TwoDimensionalScrollView<()>, runtime: &Runtime) -> Ui<()> {
        build_ui(view, Size::new(200.0, 100.0), runtime, &Theme::light())
    }

    /// Where `text` is drawn.
    fn text_at(ui: &Ui<()>, wanted: &str) -> Option<frus_core::Point> {
        ui.scene().primitives().iter().find_map(|p| match p {
            Primitive::Text { text, position, .. } if text == wanted => Some(*position),
            _ => None,
        })
    }

    #[test]
    fn only_the_cells_in_the_window_are_built() {
        let built: Built = Rc::default();
        let ui = lay(&grid(&built), &Runtime::default());
        let mut cells = built.borrow().clone();
        cells.sort_unstable();
        cells.dedup();
        // 5 rows of 20 and 5 columns of 40 fill the window exactly.
        let expected: Vec<_> = (0..5).flat_map(|r| (0..5).map(move |c| (r, c))).collect();
        assert_eq!(cells, expected);
        let at = text_at(&ui, "2,3").expect("cell 2,3 shown");
        assert!(
            (at.x - 120.0).abs() < 1.0 && (at.y - 40.0).abs() < 4.0,
            "{at:?}"
        );
        // Both axes scroll as far as the grid reaches.
        let area = ui.scroll_regions()[0];
        assert_eq!(
            (area.max_x, area.max_y),
            (40_000.0 - 200.0, 20_000.0 - 100.0)
        );
    }

    #[test]
    fn scrolled_both_ways_it_builds_and_places_the_cells_there() {
        let built: Built = Rc::default();
        let view = grid(&built);
        let mut runtime = Runtime::default();
        let id = lay(&view, &runtime).scroll_regions()[0].id;
        runtime.scroll.insert(id, (410.0, 1005.0));
        built.borrow_mut().clear();
        let ui = lay(&view, &runtime);
        let rows: Vec<usize> = built.borrow().iter().map(|(r, _)| *r).collect();
        let columns: Vec<usize> = built.borrow().iter().map(|(_, c)| *c).collect();
        // Rows 50 (from 1000) to 55 (to 1105), columns 10 (from 400) to 15 (to 610).
        assert_eq!(rows.iter().min().copied(), Some(50));
        assert_eq!(rows.iter().max().copied(), Some(55));
        assert_eq!(columns.iter().min().copied(), Some(10));
        assert_eq!(columns.iter().max().copied(), Some(15));
        let at = text_at(&ui, "51,11").expect("cell 51,11 shown");
        assert!((at.x - (440.0 - 410.0)).abs() < 1.0, "{at:?}");
        assert!((at.y - (1020.0 - 1005.0)).abs() < 4.0, "{at:?}");
        assert!(text_at(&ui, "0,0").is_none());
    }

    #[test]
    fn a_cell_takes_its_row_s_height_and_its_column_s_width() {
        let view: TwoDimensionalScrollView<()> = TwoDimensionalScrollView::new(3, 3, |_, _| {
            Container::new().color(frus_core::Color::rgb(1.0, 0.0, 0.0))
        })
        .row_extents(|r| 10.0 + 10.0 * r as f32)
        .column_extents(|c| 30.0 + 10.0 * c as f32)
        .width(200.0)
        .height(100.0);
        let ui = lay(&view, &Runtime::default());
        let mut rects: Vec<frus_core::Rect> = ui
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Rect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        rects.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
        assert_eq!(rects.len(), 9, "{rects:?}");
        assert_eq!(rects[0], frus_core::Rect::new(0.0, 0.0, 30.0, 10.0));
        assert_eq!(rects[4], frus_core::Rect::new(30.0, 10.0, 40.0, 20.0));
        assert_eq!(rects[8], frus_core::Rect::new(70.0, 30.0, 50.0, 30.0));
        // Smaller than the window: nothing to scroll.
        let area = ui.scroll_regions()[0];
        assert_eq!((area.max_x, area.max_y), (0.0, 0.0));
    }

    #[test]
    fn lines_say_where_each_starts_and_which_are_in_a_window() {
        let uniform = Extents::Uniform(10.0).lines(100);
        assert_eq!(uniform.start(3), 30.0);
        assert_eq!(uniform.total(), 1000.0);
        assert_eq!(uniform.range(25.0, 55.0), 2..6);
        assert_eq!(uniform.range(0.0, 10.0), 0..1);
        assert_eq!(uniform.range(995.0, 1200.0), 99..100);

        let each = Extents::Each(Rc::new(|i| (i + 1) as f32 * 10.0)).lines(4);
        // 10, 20, 30, 40: starts 0, 10, 30, 60, total 100.
        assert_eq!(each.start(2), 30.0);
        assert_eq!(each.extent(3), 40.0);
        assert_eq!(each.total(), 100.0);
        assert_eq!(each.range(15.0, 31.0), 1..3);
        assert_eq!(each.range(60.0, 61.0), 3..4);
        assert_eq!(each.range(100.0, 120.0), 4..4);
    }
}

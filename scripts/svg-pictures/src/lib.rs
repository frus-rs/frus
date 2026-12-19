// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **SVG pictures drawn by frus, in a grid** (milestone 974): the pictures the desktop test
//! `crates/frus-test/tests/svg.rs` compares with resvg, each in a square cell on white,
//! [`COLUMNS`] to a row. A screenshot of the page is cut into cells and each is compared with
//! resvg's picture by `scripts/svg-pictures-check.py`.
//!
//! At scale 1 (a browser) the cells are [`CELL`] pixels a side from the top-left corner. On a
//! screen at another scale (a phone) see [`Grid::at`]: the cells and their origin must fall on
//! whole physical pixels, or every edge would differ from the reference by its antialiasing.

use frus::{
    Align, BoxFit, BuildContext, Color, Column, Container, FrusApp, MediaQuery, Row,
    StatelessWidget, SvgPicture, Widget,
};

/// A cell's side at scale 1, in logical pixels: the desktop test's size.
pub const CELL: f32 = 160.0;

/// Where the cells go on a screen at a given scale, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The first cell's top, below the screen's top inset.
    pub top: f32,
    /// A cell's side.
    pub cell: f32,
}

impl Grid {
    /// The grid on a screen at `ratio` physical pixels to the logical one, under a top inset
    /// of `inset` logical pixels.
    ///
    /// Layout is in whole logical pixels, so at a scale like 2.55 a logical pixel is not a
    /// whole number of physical ones, and a cell 160 physical pixels a side (62.75 logical)
    /// would be rounded to 62 or 63 and its edges would fall between pixels. So the cell and
    /// its top are made multiples of the smallest whole number of logical pixels that is also
    /// a whole number of physical ones (20 at 2.55, 51 pixels): the cell the largest such
    /// side under 160 physical pixels (60, 153 pixels), and the top the first such line at or
    /// below the inset. At scale 1 that is 160 and the inset itself.
    pub fn at(ratio: f32, inset: f32) -> Grid {
        let ratio = if ratio > 0.0 { ratio } else { 1.0 };
        let whole = |v: f32| (v - v.round()).abs() < 1e-3;
        let step = (1..=100u16)
            .map(f32::from)
            .find(|&n| whole(n * ratio))
            .unwrap_or(1.0);
        let cell = ((CELL / ratio / step).floor() * step).max(step);
        let top = (inset.max(0.0) / step).ceil() * step;
        Grid { top, cell }
    }
}

/// Cells to a row.
pub const COLUMNS: usize = 6;

/// A picture: its name (the desktop test's), its source, and whether the reference is laid
/// on white in linear light, as frus lays a translucent layer.
pub struct Picture {
    /// The name the desktop test gives it, and its file's.
    pub name: &'static str,
    /// The SVG.
    pub source: &'static str,
    /// Compared with the reference laid on white in linear light.
    pub linear: bool,
}

macro_rules! pictures {
    ($($name:literal $(, $linear:ident)?;)*) => {
        /// The pictures, in the order of the cells.
        pub const PICTURES: &[Picture] = &[$(Picture {
            name: $name,
            source: include_str!(concat!("../../../crates/frus-test/tests/svg/", $name, ".svg")),
            linear: pictures!(@linear $($linear)?),
        }),*];
    };
    (@linear) => { false };
    (@linear linear) => { true };
}

pictures! {
    "shapes";
    "strokes";
    "gradients";
    "groups";
    "masks", linear;
    "blurs", linear;
    "shadow-graph", linear;
    "clip-shapes";
    "clip-transforms";
    "clip-bbox";
    "mask-groups", linear;
    "pattern_user_space", linear;
    "pattern_bounding_box", linear;
    "pattern_overflow_stroke", linear;
    "group_blend_modes";
    "blend_transfer";
    "morphology";
}

/// The grid.
struct Pictures;

impl StatelessWidget for Pictures {
    fn build(&self, _cx: &BuildContext) -> Box<dyn Widget> {
        let media = MediaQuery::of();
        let grid = Grid::at(media.device_pixel_ratio, media.padding.top);
        // What a screenshot is cut at: `svg-pictures-check.py png <shot> <refs> <cell> 0 <top>`.
        println!(
            "svg-pictures: cells {} pixels a side from (0, {})",
            grid.cell * media.device_pixel_ratio,
            grid.top * media.device_pixel_ratio
        );
        let mut column = Column::new().cross_axis_alignment(Align::Start);
        for row in PICTURES.chunks(COLUMNS) {
            let mut cells = Row::new();
            for picture in row {
                cells = cells.child(
                    SvgPicture::string(picture.source)
                        .size(grid.cell, grid.cell)
                        .fit(BoxFit::Contain)
                        .semantic_label(picture.name),
                );
            }
            column = column.child(cells);
        }
        Box::new(
            Container::new()
                .color(Color::WHITE)
                .padding_each(grid.top, 0.0, 0.0, 0.0)
                .child(column),
        )
    }
}

frus::main!(FrusApp::new(Pictures).title("SVG pictures"));

#[cfg(test)]
mod tests {
    use super::Grid;

    #[test]
    fn at_scale_1_the_cells_are_160_pixels_from_the_inset() {
        assert_eq!(
            Grid::at(1.0, 0.0),
            Grid {
                top: 0.0,
                cell: 160.0
            }
        );
        assert_eq!(
            Grid::at(1.0, 24.0),
            Grid {
                top: 24.0,
                cell: 160.0
            }
        );
    }

    /// The test phone: scale 2.55, a status bar 72 pixels tall (28.24 logical).
    #[test]
    fn at_scale_2_55_the_cells_and_their_top_fall_on_whole_pixels() {
        let grid = Grid::at(2.55, 72.0 / 2.55);
        assert_eq!(
            grid,
            Grid {
                top: 40.0,
                cell: 60.0
            }
        );
        assert!((grid.cell * 2.55 - 153.0).abs() < 1e-3);
        assert!((grid.top * 2.55 - 102.0).abs() < 1e-3);
    }

    #[test]
    fn at_scale_3_every_logical_pixel_is_whole() {
        assert_eq!(
            Grid::at(3.0, 10.0),
            Grid {
                top: 10.0,
                cell: 53.0
            }
        );
    }
}

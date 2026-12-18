// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **SVG pictures drawn by frus, in a grid** (milestone 974): the pictures the desktop test
//! `crates/frus-test/tests/svg.rs` compares with resvg, each in a cell [`CELL`] logical pixels
//! a side on white, [`COLUMNS`] to a row from the top-left corner. A screenshot of the page
//! is cut into cells and each is compared with resvg's picture by
//! `scripts/svg-pictures-check.py`.

use frus::{
    Align, BoxFit, BuildContext, Color, Column, Container, FrusApp, Row, StatelessWidget,
    SvgPicture, Widget,
};

/// A cell's side, in logical pixels: the desktop test's size.
pub const CELL: f32 = 160.0;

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
    "pattern_user_space";
    "pattern_bounding_box";
    "pattern_overflow_stroke";
    "group_blend_modes";
    "blend_transfer";
    "morphology";
}

/// The grid.
struct Pictures;

impl StatelessWidget for Pictures {
    fn build(&self, _cx: &BuildContext) -> Box<dyn Widget> {
        let mut column = Column::new().cross_axis_alignment(Align::Start);
        for row in PICTURES.chunks(COLUMNS) {
            let mut cells = Row::new();
            for picture in row {
                cells = cells.child(
                    SvgPicture::string(picture.source)
                        .size(CELL, CELL)
                        .fit(BoxFit::Contain)
                        .semantic_label(picture.name),
                );
            }
            column = column.child(cells);
        }
        Box::new(Container::new().color(Color::WHITE).child(column))
    }
}

frus::main!(FrusApp::new(Pictures).title("SVG pictures"));

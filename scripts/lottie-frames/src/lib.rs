// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Lottie animations drawn by frus at chosen frames, in a grid** (milestone 975): a row for
//! each animation of `LOTTIE_SAMPLES` (compiled in, see `build.rs`), and in it [`MOMENTS`]
//! cells, [`CELL`] logical pixels a side on white, each the animation held at one frame. The
//! page `web/reference.html` lays out the same frames with the reference player, and
//! `scripts/lottie-frames-check.py` compares the two screenshots cell by cell.

use frus::{
    Align, BoxFit, BuildContext, Color, Column, Container, FrusApp, Lottie, Row, StatelessWidget,
    Widget,
};

include!(concat!(env!("OUT_DIR"), "/samples.rs"));

/// A cell's side, in logical pixels.
pub const CELL: f32 = 160.0;

/// The moments shown of each animation, a cell each: its first frame, a third of the way, two
/// thirds, and its last.
pub const MOMENTS: u32 = 4;

/// The frame shown in cell `k` of an animation from `first` to `end` (its `ip` and `op`):
/// `k` thirds of the way, rounded to a whole frame so that neither player draws between two.
/// `web/reference.html` computes the same.
pub fn frame(first: f64, end: f64, k: u32) -> f64 {
    let last = (end - 1.0).max(first);
    first + ((last - first) * f64::from(k) / f64::from(MOMENTS - 1)).round()
}

/// `frame` as frus's progress: `0` the first frame, `1` the last.
fn progress(first: f64, end: f64, frame: f64) -> f32 {
    let last = (end - 1.0).max(first);
    if last > first {
        ((frame - first) / (last - first)) as f32
    } else {
        0.0
    }
}

/// The grid.
struct Frames;

impl StatelessWidget for Frames {
    fn build(&self, _cx: &BuildContext) -> Box<dyn Widget> {
        let mut column = Column::new().cross_axis_alignment(Align::Start);
        for (name, source) in SAMPLES {
            let json: serde_json::Value = serde_json::from_str(source).unwrap_or_default();
            let first = json["ip"].as_f64().unwrap_or(0.0);
            let end = json["op"].as_f64().unwrap_or(1.0);
            let mut cells = Row::new();
            for k in 0..MOMENTS {
                cells = cells.child(
                    Lottie::string(source)
                        .size(CELL, CELL)
                        .fit(BoxFit::Contain)
                        .animate(false)
                        .progress(progress(first, end, frame(first, end, k)))
                        .semantic_label(format!("{name} {k}")),
                );
            }
            column = column.child(cells);
        }
        Box::new(Container::new().color(Color::WHITE).child(column))
    }
}

frus::main!(FrusApp::new(Frames).title("Lottie frames"));

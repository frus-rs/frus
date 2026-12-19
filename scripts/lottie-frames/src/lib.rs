// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Lottie animations drawn by frus at chosen frames, in a grid** (milestones 975 and 980): a
//! row for each animation of `LOTTIE_SAMPLES` (compiled in, see `build.rs`), and in it
//! [`MOMENTS`] cells on white, each the animation held at one frame. The page
//! `web/reference.html` lays out the same frames with the reference player, and
//! `scripts/lottie-frames-check.py` compares the two screenshots cell by cell.
//!
//! At scale 1 (a browser) the cells are [`CELL`] pixels a side from the top-left corner. On a
//! screen at another scale (a phone) see [`Grid::at`]: the cells and their origin must fall on
//! whole physical pixels, or every edge would differ from the reference by its antialiasing.
//!
//! A tap on the grid plays every animation, once each in its first cell, over and over, to
//! see them move at the screen's rate; another tap holds the frames again.

use frus::{
    Align, BoxFit, BuildContext, Color, Column, Container, FrusApp, GestureDetector, Lottie,
    MediaQuery, Row, State, StateContext, StatefulWidget, Widget,
};

include!(concat!(env!("OUT_DIR"), "/samples.rs"));

/// A cell's side at scale 1, in logical pixels.
pub const CELL: f32 = 160.0;

/// The moments shown of each animation, a cell each: its first frame, a third of the way, two
/// thirds, and its last.
pub const MOMENTS: u32 = 4;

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
    /// whole number of physical ones. The cell and its top are therefore multiples of the
    /// smallest whole number of logical pixels that is also a whole number of physical ones
    /// (20 at 2.55, 51 pixels): the cell the largest such side under 160 physical pixels (60,
    /// 153 pixels), and the top the first such line at or below the inset. At scale 1 that is
    /// 160 and the inset itself. The SVG pictures' grid is laid out the same way.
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

/// Whether the animations play or hold their frames.
#[derive(Default)]
struct FramesState {
    playing: bool,
}

impl StatefulWidget for Frames {
    type State = FramesState;

    fn create_state(&self) -> FramesState {
        FramesState::default()
    }
}

impl State for FramesState {
    type Widget = Frames;

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let media = MediaQuery::of();
        let grid = Grid::at(media.device_pixel_ratio, media.padding.top);
        // What a screenshot is cut at: `lottie-frames-check.py phone <shot> <cell> <top> ..`.
        println!(
            "lottie-frames: cells {} pixels a side from (0, {})",
            grid.cell * media.device_pixel_ratio,
            grid.top * media.device_pixel_ratio
        );
        let mut column = Column::new().cross_axis_alignment(Align::Start);
        for (name, source) in SAMPLES {
            let json: serde_json::Value = serde_json::from_str(source).unwrap_or_default();
            let first = json["ip"].as_f64().unwrap_or(0.0);
            let end = json["op"].as_f64().unwrap_or(1.0);
            let mut cells = Row::new();
            // Playing, each animation plays once, in its first cell, as an application shows it.
            let shown = if self.playing { 1 } else { MOMENTS };
            for k in 0..shown {
                let lottie = Lottie::string(source)
                    .size(grid.cell, grid.cell)
                    .fit(BoxFit::Contain)
                    .semantic_label(format!("{name} {k}"));
                cells = cells.child(if self.playing {
                    lottie.animate(true).repeat(true)
                } else {
                    lottie
                        .animate(false)
                        .progress(progress(first, end, frame(first, end, k)))
                });
            }
            column = column.child(cells);
        }
        Box::new(
            GestureDetector::new(
                Container::new()
                    .color(Color::WHITE)
                    .padding_each(grid.top, 0.0, 0.0, 0.0)
                    .child(column),
            )
            .on_tap(cx.callback(|s: &mut FramesState| s.playing = !s.playing)),
        )
    }
}

frus::main!(
    FrusApp::new(|_: &BuildContext| -> Box<dyn Widget> { Box::new(Frames.into_widget()) })
        .title("Lottie frames")
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_fall_on_whole_pixels() {
        assert_eq!(
            Grid::at(1.0, 0.0),
            Grid {
                top: 0.0,
                cell: 160.0
            }
        );
        let phone = Grid::at(2.55, 33.0);
        assert_eq!(
            phone,
            Grid {
                top: 40.0,
                cell: 60.0
            }
        );
        assert!((phone.cell * 2.55 - 153.0).abs() < 1e-3);
    }

    #[test]
    fn frames_are_whole_and_span_the_animation() {
        assert_eq!(frame(0.0, 61.0, 0), 0.0);
        assert_eq!(frame(0.0, 61.0, 3), 60.0);
        assert_eq!(frame(0.0, 61.0, 1), 20.0);
    }
}

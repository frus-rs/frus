// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What several fingers on one thing come to (milestone 1066): how far apart they are against
//! where they began, how far they have turned, and the point between them. Arithmetic only; the
//! window's side of it is in `app/fingers.rs`.

use frus_widgets::Point;

/// The least distance, in logical pixels, a finger is taken to be from the point between them
/// all: two fingers on one place, or in line with an axis, have no scale to speak of there, and
/// dividing by next to nothing would make one up.
const LEAST_SPAN: f32 = 8.0;

/// The fingers of one gesture. Fingers may come and go: the scale and the rotation go on from
/// where they were, and the point between the fingers moves to where it now is without that
/// counting as a movement.
#[derive(Clone, Debug)]
pub(crate) struct Spread {
    fingers: Vec<(u64, Point)>,
    /// How far apart the fingers were when their number last changed — overall, across, down —
    /// and what the scales were then.
    from: [f32; 3],
    base: [f32; 3],
    scale: [f32; 3],
    /// The direction from the first finger to the second.
    angle: f32,
    rotation: f32,
    focal: Point,
}

impl Spread {
    pub(crate) fn new(fingers: Vec<(u64, Point)>) -> Self {
        let mut spread = Self {
            fingers,
            from: [0.0; 3],
            base: [1.0; 3],
            scale: [1.0; 3],
            angle: 0.0,
            rotation: 0.0,
            focal: Point::new(0.0, 0.0),
        };
        spread.rebase();
        spread
    }

    /// The point between the fingers.
    pub(crate) fn focal(&self) -> Point {
        self.focal
    }

    /// The scale since the beginning: overall, across and down.
    pub(crate) fn scale(&self) -> [f32; 3] {
        self.scale
    }

    /// How far the fingers have turned since the beginning, in radians, clockwise.
    pub(crate) fn rotation(&self) -> f32 {
        self.rotation
    }

    pub(crate) fn count(&self) -> usize {
        self.fingers.len()
    }

    /// A finger joined.
    pub(crate) fn add(&mut self, id: u64, at: Point) {
        self.fingers.push((id, at));
        self.rebase();
    }

    /// A finger left. Whether it was one of these.
    pub(crate) fn remove(&mut self, id: u64) -> bool {
        let before = self.fingers.len();
        self.fingers.retain(|(finger, _)| *finger != id);
        let left = self.fingers.len() != before;
        if left {
            self.rebase();
        }
        left
    }

    /// A finger moved: how far that took the point between them. `None` when it is not one of
    /// these.
    pub(crate) fn moved(&mut self, id: u64, at: Point) -> Option<Point> {
        self.fingers.iter_mut().find(|(finger, _)| *finger == id)?.1 = at;
        let was = self.focal;
        self.focal = self.middle();
        if self.fingers.len() > 1 {
            for (axis, span) in self.spans().into_iter().enumerate() {
                // Fingers in line across say nothing of the scale down, however they turn.
                if axis == 0 || self.from[axis] > LEAST_SPAN {
                    self.scale[axis] = self.base[axis] * span / self.from[axis];
                }
            }
            let angle = self.direction();
            let turned = angle - self.angle;
            // The short way round: from just under a half turn to just over it is a small step.
            let turn = std::f32::consts::TAU;
            self.rotation += turned - (turned / turn).round() * turn;
            self.angle = angle;
        }
        Some(Point::new(self.focal.x - was.x, self.focal.y - was.y))
    }

    /// Counts from here on, the scale and the rotation being what they are.
    fn rebase(&mut self) {
        self.focal = self.middle();
        self.from = self.spans();
        self.base = self.scale;
        self.angle = self.direction();
    }

    fn middle(&self) -> Point {
        let count = self.fingers.len().max(1) as f32;
        let (x, y) = self
            .fingers
            .iter()
            .fold((0.0, 0.0), |(x, y), (_, at)| (x + at.x, y + at.y));
        Point::new(x / count, y / count)
    }

    /// How far the fingers are from the point between them on average: overall, across, down.
    fn spans(&self) -> [f32; 3] {
        let count = self.fingers.len().max(1) as f32;
        let mut spans = [0.0; 3];
        for (_, at) in &self.fingers {
            let (x, y) = (at.x - self.focal.x, at.y - self.focal.y);
            spans[0] += x.hypot(y);
            spans[1] += x.abs();
            spans[2] += y.abs();
        }
        spans.map(|span| (span / count).max(LEAST_SPAN))
    }

    fn direction(&self) -> f32 {
        match self.fingers.as_slice() {
            [(_, a), (_, b), ..] => (b.y - a.y).atan2(b.x - a.x),
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-3, "{a} is not {b}");
    }

    #[test]
    fn fingers_twice_as_far_apart_are_twice_the_scale() {
        let mut spread = Spread::new(vec![(1, at(100.0, 50.0)), (2, at(200.0, 50.0))]);
        let moved = spread.moved(2, at(300.0, 50.0)).unwrap();
        near(moved.x, 50.0);
        near(spread.scale()[0], 2.0);
        near(spread.scale()[1], 2.0);
        // In line across: nothing is known of the scale down.
        near(spread.scale()[2], 1.0);
        near(spread.focal().x, 200.0);
        near(spread.rotation(), 0.0);
        assert!(spread.moved(7, at(0.0, 0.0)).is_none());
    }

    #[test]
    fn a_turn_goes_on_past_a_half_turn() {
        let mut spread = Spread::new(vec![(1, at(0.0, 0.0)), (2, at(100.0, 0.0))]);
        for step in 1..=30 {
            let angle = step as f32 * 0.2;
            spread.moved(2, at(100.0 * angle.cos(), 100.0 * angle.sin()));
        }
        // Down the screen from the right is clockwise.
        near(spread.rotation(), 6.0);
        near(spread.scale()[0], 1.0);
        near(spread.scale()[2], 1.0);
    }

    #[test]
    fn a_finger_that_comes_or_goes_moves_nothing() {
        let mut spread = Spread::new(vec![(1, at(0.0, 0.0)), (2, at(100.0, 0.0))]);
        spread.moved(2, at(200.0, 0.0));
        spread.add(3, at(100.0, 300.0));
        near(spread.scale()[0], 2.0);
        near(spread.focal().y, 100.0);
        assert!(spread.remove(1));
        assert!(!spread.remove(1));
        near(spread.scale()[0], 2.0);
        near(spread.rotation(), 0.0);
        assert!(spread.remove(3));
        // One finger left: it carries the point with it, and the scale stays.
        let moved = spread.moved(2, at(210.0, 5.0)).unwrap();
        near(moved.x, 10.0);
        near(moved.y, 5.0);
        near(spread.scale()[0], 2.0);
        assert_eq!(spread.count(), 1);
    }

    #[test]
    fn fingers_on_one_place_make_no_scale_up() {
        let mut spread = Spread::new(vec![(1, at(50.0, 50.0)), (2, at(50.0, 50.0))]);
        spread.moved(2, at(52.0, 50.0));
        near(spread.scale()[0], 1.0);
    }
}

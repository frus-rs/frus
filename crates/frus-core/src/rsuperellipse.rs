// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Continuous corners**: the rounded superellipse (milestone 994).
//!
//! A rounded rectangle joins a straight edge to a quarter circle, and the curvature jumps
//! from nothing to `1 / r` at the joint. The eye catches that jump at large radii: the
//! corner looks *stuck on*. Apple's platforms draw every card, button, sheet and app icon
//! with corners whose curvature rises gradually instead, and a design that wants that
//! look cannot get it from a rounded rectangle at any radius.
//!
//! The curve is the reference's own (`round_superellipse_param.cc`), not an
//! approximation of the look: each corner is two octants, and each octant is a piece of
//! the superellipse `|x/a|ⁿ + |y/a|ⁿ = 1` running into a circular arc that closes the
//! corner. The exponent `n` and the joint come from the reference's table, which it fitted
//! to the platform's corners, indexed by how long the side is against the radius. A
//! superellipse piece is two conics in the reference; a [`Path`] here has no conics, so
//! each is cut in halves until its weight is within a hair of one, and the halves are
//! drawn as quadratics. Cutting a conic is exact, so the only error left is the last
//! halves' weight, far under a hundredth of a pixel at any size a screen shows.
//!
//! The radius means what it means on a rounded rectangle: where the corner starts
//! bending. The corner then takes a little longer to come round than an arc would, which
//! is what makes it look smooth.

use crate::decoration::BorderRadius;
use crate::geometry::{Point, Rect};
use crate::path::Path;

/// A point in the curve's own arithmetic, in double precision: the table is fitted to
/// eight digits, and the exponents run past ten.
#[derive(Copy, Clone, Debug, PartialEq)]
struct P {
    x: f64,
    y: f64,
}

impl P {
    const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    fn add(self, o: P) -> P {
        P::new(self.x + o.x, self.y + o.y)
    }
    fn sub(self, o: P) -> P {
        P::new(self.x - o.x, self.y - o.y)
    }
    fn mul(self, k: f64) -> P {
        P::new(self.x * k, self.y * k)
    }
    fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    fn point(self) -> Point {
        Point::new(self.x as f32, self.y as f32)
    }
}

/// `1 - cos(π/4)`: how far in from the corner the circular arc's middle sits, as a
/// share of the radius (`round_superellipse_param.h:134`).
const GAP_FACTOR: f64 = 0.292_893_218_81;

/// `(n, 1 / (1 - xJ / a))` against the ratio of the side to the radius, from 2 to 5
/// (`round_superellipse_param.cc:42`).
const N_AND_XJ: [[f64; 2]; 11] = [
    [2.000_000_00, 1.132_766_76], // 2.00
    [2.183_498_05, 1.203_119_21], // 2.10
    [2.338_886_62, 1.286_987_96], // 2.20
    [2.486_605_75, 1.363_519_41], // 2.30
    [2.622_265_96, 1.447_179_76], // 2.40
    [2.751_489_90, 1.533_858_19], // 2.50
    [3.362_982_65, 1.982_882_83], // 3.00
    [4.086_499_29, 2.238_118_46], // 3.50
    [4.854_811_34, 2.475_634_63], // 4.00
    [5.629_455_51, 2.729_485_97], // 4.50
    [6.430_237_96, 2.980_204_21], // 5.00
];

/// The conics' weights, divided by `√n` and by `xJ / a`, against `n` from 2 to 14
/// (`rsuperellipse_param.dart:219`).
const CONIC_FACTORS: [[f64; 2]; 13] = [
    [0.7078, 8.3194],
    [0.7895, 2.4523],
    [0.8379, 1.8528],
    [0.8701, 1.6891],
    [0.8932, 1.5806],
    [0.9107, 1.5043],
    [0.9244, 1.4470],
    [0.9355, 1.4037],
    [0.9448, 1.3701],
    [0.9526, 1.3431],
    [0.9594, 1.3212],
    [0.9653, 1.3032],
    [0.9705, 1.2880],
];

/// The exponent and `xJ / a` for a side `ratio` times the radius
/// (`round_superellipse_param.cc:75`): read off the table, and along a straight line past
/// its end.
fn n_and_xj(ratio: f64) -> (f64, f64) {
    let last = N_AND_XJ[N_AND_XJ.len() - 1];
    if ratio > 5.0 {
        let n = 1.559_599_389 * (ratio - 5.0) + last[0];
        let k = 0.522_807_185 * (ratio - 5.0) + last[1];
        return (n, 1.0 - 1.0 / k);
    }
    let ratio = ratio.clamp(2.0, 5.0);
    let steps = if ratio < 2.5 {
        (ratio - 2.0) * 10.0
    } else {
        (ratio - 2.5) * 2.0 + 5.0
    };
    let left = (steps.floor().max(0.0) as usize).min(N_AND_XJ.len() - 2);
    let frac = steps - left as f64;
    let n = (1.0 - frac) * N_AND_XJ[left][0] + frac * N_AND_XJ[left + 1][0];
    let k = (1.0 - frac) * N_AND_XJ[left][1] + frac * N_AND_XJ[left + 1][1];
    (n, 1.0 - 1.0 / k)
}

/// **One eighth of a square-like corner**: from the middle of the top edge, `(0, a)`,
/// clockwise to the diagonal, in a frame centred on `offset`
/// (`round_superellipse_param.cc:128`). `n` below 2 is a square corner.
#[derive(Copy, Clone, Debug)]
struct Octant {
    offset: P,
    a: f64,
    n: f64,
    /// Where the superellipse gives way to the arc.
    j: P,
    circle_center: P,
    circle_max_angle: f64,
}

impl Octant {
    fn new(offset: P, a: f64, radius: f64) -> Self {
        if radius <= 1e-3 {
            return Self {
                offset,
                a,
                n: 0.0,
                j: P::new(a, a),
                circle_center: P::new(0.0, 0.0),
                circle_max_angle: 0.0,
            };
        }
        let ratio = a * 2.0 / radius;
        let g = GAP_FACTOR * radius;
        let (n, xj_over_a) = n_and_xj(ratio);
        let xj = xj_over_a * a;
        let yj = (1.0 - xj_over_a.powf(n)).powf(1.0 / n) * a;
        let tan_phi_j = (xj / yj).powf(n - 1.0);
        let d = (xj - tan_phi_j * yj) / (1.0 - tan_phi_j);
        let r = (a - d - g) * std::f64::consts::SQRT_2;
        let m = P::new(a - g, a - g);
        let j = P::new(xj, yj);
        let circle_center = circle_center(j, m, r);
        let circle_max_angle = angle_to(m.sub(circle_center), j.sub(circle_center));
        Self {
            offset,
            a,
            n,
            j,
            circle_center,
            circle_max_angle,
        }
    }

    /// The two conics of the superellipse piece, `A → H` and `H → J`, each as
    /// `(start, control, end, weight)` (`rsuperellipse_param.dart:169`).
    fn conics(&self) -> [(P, P, P, f64); 2] {
        let a_pt = P::new(0.0, self.a);
        let j = self.j;
        let (w1, w2, yh_over_a) = conic_factors(self.n, j.x / self.a, j.y / self.a);
        let h = P::new(
            (1.0 - yh_over_a.powf(self.n)).powf(1.0 / self.n) * self.a,
            yh_over_a * self.a,
        );
        let k_j = -(j.x / j.y).powf(self.n - 1.0);
        let k_h = -(h.x / h.y).powf(self.n - 1.0);
        [
            (a_pt, intersection(a_pt, 0.0, h, k_h), h, w1),
            (h, intersection(h, k_h, j, k_j), j, w2),
        ]
    }

    /// The circular arc from `J` to the diagonal, as one cubic
    /// (`rsuperellipse_param.dart:191`).
    fn arc(&self) -> [P; 4] {
        let start = self.j.sub(self.circle_center);
        let end = rotate(start, -self.circle_max_angle);
        let circle_end = self.circle_center.add(end);
        let start_tangent = P::new(start.y, -start.x).mul(1.0 / start.len());
        let end_tangent = P::new(-end.y, end.x).mul(1.0 / end.len());
        let factor = (self.circle_max_angle / 4.0).tan() * 4.0 / 3.0;
        let radius = start.len();
        [
            self.j,
            self.j.add(start_tangent.mul(factor * radius)),
            circle_end.add(end_tangent.mul(factor * radius)),
            circle_end,
        ]
    }

    /// Adds the octant, forwards or backwards, mirrored across the diagonal when `flip`,
    /// placed by `outer` (`rsuperellipse_param.dart:133`).
    fn add_to(&self, out: &mut Builder, outer: &dyn Fn(P) -> P, reverse: bool, flip: bool) {
        let place = |p: P| outer(self.offset.add(if flip { P::new(p.y, p.x) } else { p }));
        let arc = self.arc();
        let [c1, c2] = self.conics();
        if !reverse {
            out.conic(place(c1.0), place(c1.1), place(c1.2), c1.3);
            out.conic(place(c2.0), place(c2.1), place(c2.2), c2.3);
            out.cubic(place(arc[1]), place(arc[2]), place(arc[3]));
        } else {
            out.cubic(place(arc[2]), place(arc[1]), place(arc[0]));
            out.conic(place(c2.2), place(c2.1), place(c2.0), c2.3);
            out.conic(place(c1.2), place(c1.1), place(c1.0), c1.3);
        }
    }
}

/// The two conics' weights and where they meet (`rsuperellipse_param.dart:214`).
fn conic_factors(n: f64, xj_over_a: f64, yj_over_a: f64) -> (f64, f64, f64) {
    let max_n = 2.0 + (CONIC_FACTORS.len() - 1) as f64;
    let n = n.min(max_n);
    let steps = (n - 2.0).clamp(0.0, (CONIC_FACTORS.len() - 1) as f64);
    let left = (steps.floor() as usize).min(CONIC_FACTORS.len() - 2);
    let frac = steps - left as f64;
    let f1 = (1.0 - frac) * CONIC_FACTORS[left][0] + frac * CONIC_FACTORS[left + 1][0];
    let f2 = (1.0 - frac) * CONIC_FACTORS[left][1] + frac * CONIC_FACTORS[left + 1][1];
    let proportion = n.sqrt();
    (
        f1 * n.sqrt(),
        f2 * xj_over_a,
        (proportion + yj_over_a) / (proportion + 1.0),
    )
}

/// The centre of the circle of radius `r` through `a` and `b`, on the side the corner
/// is (`round_superellipse_param.cc:105`).
fn circle_center(a: P, b: P, r: f64) -> P {
    let a_to_b = b.sub(a);
    let m = a.add(b).mul(0.5);
    let c_to_m = P::new(-a_to_b.y, a_to_b.x);
    let half = a_to_b.len() / 2.0;
    let distance = (r * r - half * half).max(0.0).sqrt();
    m.sub(c_to_m.mul(distance / c_to_m.len()))
}

/// Where the lines through `p1` of slope `k1` and through `p2` of slope `k2` cross.
fn intersection(p1: P, k1: f64, p2: P, k2: f64) -> P {
    if (k1 - k2).abs() < 1e-5 {
        return p1.add(p2).mul(0.5);
    }
    let x = (k1 * p1.x - k2 * p2.x + p2.y - p1.y) / (k1 - k2);
    P::new(x, k1 * (x - p1.x) + p1.y)
}

fn angle_to(a: P, b: P) -> f64 {
    (a.x * b.y - a.y * b.x).atan2(a.x * b.x + a.y * b.y)
}

fn rotate(p: P, radians: f64) -> P {
    let (s, c) = radians.sin_cos();
    P::new(p.x * c - p.y * s, p.x * s + p.y * c)
}

/// **One corner**, as two octants of square-like shapes whose centres are pulled apart
/// so that they meet on the arc (`round_superellipse_param.cc:207`).
struct Quadrant {
    offset: P,
    scale: P,
    top: Octant,
    right: Octant,
}

impl Quadrant {
    /// The corner at `corner`, of a shape whose middle (for this corner) is `center`.
    /// `sign` says which way the corner lies when a side has no length.
    fn new(center: P, corner: P, radius: f64, sign: P) -> Self {
        let v = corner.sub(center);
        // Never more radius than the corner has room for, along either side.
        let radii = P::new(radius.abs().min(v.x.abs()), radius.abs().min(v.y.abs()));
        let norm_radius = radii.x.min(radii.y);
        let forward = if norm_radius == 0.0 {
            P::new(1.0, 1.0)
        } else {
            P::new(radii.x / norm_radius, radii.y / norm_radius)
        };
        let half = P::new(v.x.abs() / forward.x, v.y.abs() / forward.y);
        let finite = |q: f64, s: f64| if q.is_finite() { q } else { s };
        let scale = P::new(finite(v.x / half.x, sign.x), finite(v.y / half.y, sign.y));
        let c = half.x - half.y;
        Self {
            offset: center,
            scale,
            top: Octant::new(P::new(0.0, -c), half.x, norm_radius),
            right: Octant::new(P::new(c, 0.0), half.y, norm_radius),
        }
    }

    fn sharp(&self) -> bool {
        self.top.n < 2.0 || self.right.n < 2.0
    }

    /// Adds the corner, from the top edge round to the side edge, or back when `reverse`
    /// (`rsuperellipse_param.dart:373`).
    fn add_to(&self, out: &mut Builder, reverse: bool) {
        let (offset, scale) = (self.offset, self.scale);
        let outer = move |p: P| P::new(offset.x + p.x * scale.x, offset.y + p.y * scale.y);
        if self.sharp() {
            if !reverse {
                let o = self.right.offset;
                out.line(outer(o.add(P::new(self.right.a, self.right.a))));
                out.line(outer(o.add(P::new(self.right.a, 0.0))));
            } else {
                let o = self.top.offset;
                out.line(outer(o.add(P::new(self.top.a, self.top.a))));
                out.line(outer(o.add(P::new(0.0, self.top.a))));
            }
            return;
        }
        if !reverse {
            self.top.add_to(out, &outer, false, false);
            self.right.add_to(out, &outer, true, true);
        } else {
            self.right.add_to(out, &outer, false, true);
            self.top.add_to(out, &outer, true, false);
        }
    }
}

/// The path under construction, with conics lowered to quadratics.
struct Builder {
    path: Path,
}

impl Builder {
    fn line(&mut self, p: P) {
        self.path = std::mem::take(&mut self.path).line_to(p.point());
    }

    fn cubic(&mut self, c1: P, c2: P, to: P) {
        self.path = std::mem::take(&mut self.path).cubic_to(c1.point(), c2.point(), to.point());
    }

    /// A conic from `from` (where the path already is) through `ctrl` to `to`.
    fn conic(&mut self, from: P, ctrl: P, to: P, weight: f64) {
        self.conic_split(from, ctrl, to, weight, 0);
    }

    /// Halves a conic until its weight is within a hair of one — at which point it *is*
    /// a quadratic, to well under a hundredth of a pixel — the way Skia lowers them
    /// (`SkConic::chopAt(0.5)`). Halving is exact, and halves the departure from one
    /// roughly fourfold each time.
    fn conic_split(&mut self, p0: P, p1: P, p2: P, w: f64, depth: u32) {
        if (w - 1.0).abs() < 1e-3 || depth >= 6 {
            self.path = std::mem::take(&mut self.path).quad_to(p1.point(), p2.point());
            return;
        }
        let scale = 1.0 / (1.0 + w);
        let half_w = (0.5 + w * 0.5).sqrt();
        let wp1 = p1.mul(w);
        let mid = p0.add(wp1.mul(2.0)).add(p2).mul(scale * 0.5);
        let a1 = p0.add(wp1).mul(scale);
        let b1 = wp1.add(p2).mul(scale);
        self.conic_split(p0, a1, mid, half_w, depth + 1);
        self.conic_split(mid, b1, p2, half_w, depth + 1);
    }
}

/// Splits `left..right` in the ratio of the two radii: where one corner's share of a side
/// ends and the next one's starts (`round_superellipse_param.cc:13`).
fn split(left: f64, right: f64, ratio_left: f64, ratio_right: f64) -> f64 {
    if ratio_left == 0.0 && ratio_right == 0.0 {
        return (left + right) / 2.0;
    }
    (left * ratio_right + right * ratio_left) / (ratio_left + ratio_right)
}

impl Path {
    /// **A rectangle with continuous corners** — the reference's `RSuperellipse`, the
    /// corner every Apple surface is drawn with (milestone 994).
    ///
    /// The radius is where each corner starts bending, as on a rounded rectangle; each is
    /// held to the room the corner has along both sides, and a corner of no radius is
    /// square. The curve is the reference's own: superellipse pieces running into circular arcs, with the exponent read off the table the reference fitted to the platform's corners.
    ///
    /// ```
    /// use frus_core::{BorderRadius, Path, Rect};
    /// let card = Path::rounded_superellipse(Rect::new(0.0, 0.0, 120.0, 80.0), BorderRadius::uniform(20.0));
    /// assert!(!card.is_empty());
    /// ```
    pub fn rounded_superellipse(rect: Rect, radius: impl Into<BorderRadius>) -> Path {
        let r = radius.into();
        let (l, t) = (rect.x as f64, rect.y as f64);
        let (rt, b) = (
            (rect.x + rect.width.max(0.0)) as f64,
            (rect.y + rect.height.max(0.0)) as f64,
        );
        let [tl, tr, br, bl] =
            [r.top_left, r.top_right, r.bottom_right, r.bottom_left].map(|v| f64::from(v.max(0.0)));
        let top_split = split(l, rt, tl, tr);
        let right_split = split(t, b, tr, br);
        let bottom_split = split(l, rt, bl, br);
        let left_split = split(t, b, tl, bl);

        let start = P::new(top_split, t);
        let mut out = Builder {
            path: Path::new().move_to(start.point()),
        };
        Quadrant::new(
            P::new(top_split, right_split),
            P::new(rt, t),
            tr,
            P::new(1.0, -1.0),
        )
        .add_to(&mut out, false);
        Quadrant::new(
            P::new(bottom_split, right_split),
            P::new(rt, b),
            br,
            P::new(1.0, 1.0),
        )
        .add_to(&mut out, true);
        Quadrant::new(
            P::new(bottom_split, left_split),
            P::new(l, b),
            bl,
            P::new(-1.0, 1.0),
        )
        .add_to(&mut out, false);
        Quadrant::new(
            P::new(top_split, left_split),
            P::new(l, t),
            tl,
            P::new(-1.0, -1.0),
        )
        .add_to(&mut out, true);
        out.line(start);
        out.path.close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PathVerb;

    /// The outline as a polygon, every curve cut into many short segments.
    fn polygon(path: &Path) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        let mut at = (0.0, 0.0);
        let f = |p: Point| (p.x as f64, p.y as f64);
        for verb in path.verbs() {
            match *verb {
                PathVerb::MoveTo(p) | PathVerb::LineTo(p) => {
                    at = f(p);
                    out.push(at);
                }
                PathVerb::QuadTo { ctrl, to } => {
                    let (c, e) = (f(ctrl), f(to));
                    for i in 1..=64 {
                        let s = i as f64 / 64.0;
                        let u = 1.0 - s;
                        out.push((
                            u * u * at.0 + 2.0 * u * s * c.0 + s * s * e.0,
                            u * u * at.1 + 2.0 * u * s * c.1 + s * s * e.1,
                        ));
                    }
                    at = e;
                }
                PathVerb::CubicTo { c1, c2, to } => {
                    let (a, b, e) = (f(c1), f(c2), f(to));
                    for i in 1..=64 {
                        let s = i as f64 / 64.0;
                        let u = 1.0 - s;
                        out.push((
                            u * u * u * at.0
                                + 3.0 * u * u * s * a.0
                                + 3.0 * u * s * s * b.0
                                + s * s * s * e.0,
                            u * u * u * at.1
                                + 3.0 * u * u * s * a.1
                                + 3.0 * u * s * s * b.1
                                + s * s * s * e.1,
                        ));
                    }
                    at = e;
                }
                PathVerb::Close => {}
            }
        }
        out
    }

    fn contains(poly: &[(f64, f64)], p: (f64, f64)) -> bool {
        let mut inside = false;
        let mut j = poly.len() - 1;
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[j]);
            if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// `p` is inside and `p + out` is not: the outline passes between them. "Inside" is
    /// a quarter of `out` back in, five thousandths of a pixel: the reference's points
    /// are its own analytic curve's to that precision (its almond's flat end is two
    /// ten-thousandths outside the circle it is on), and the curve here is drawn.
    #[track_caller]
    fn on_edge(poly: &[(f64, f64)], p: (f64, f64), out: (f64, f64)) {
        let within = (p.0 - out.0 * 0.25, p.1 - out.1 * 0.25);
        assert!(contains(poly, within), "{p:?} should be inside");
        let beyond = (p.0 + out.0, p.1 + out.1);
        assert!(!contains(poly, beyond), "{beyond:?} should be outside");
    }

    /// The four mirrors of a point about the centre, each nudged outwards.
    #[track_caller]
    fn with_mirrors(poly: &[(f64, f64)], center: (f64, f64), p: (f64, f64)) {
        for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            let q = (
                center.0 + (p.0 - center.0) * sx,
                center.1 + (p.1 - center.1) * sy,
            );
            on_edge(poly, q, (0.02 * sx, 0.02 * sy));
        }
    }

    /// **The reference's own points on the curve** (`round_superellipse_unittests.cc:641`):
    /// a square of side 100 with corners of 5, checked within two hundredths of a pixel
    /// on both sides — the straight edge, where the curve starts, the joint with the arc,
    /// the arc's middle, and back down the other side.
    #[test]
    fn a_square_passes_through_the_references_points() {
        let path = Path::rounded_superellipse(Rect::new(-50.0, -50.0, 100.0, 100.0), 5.0);
        let poly = polygon(&path);
        for p in [
            (0.0, 49.995),
            (44.245, 49.95),
            (45.72, 49.87),
            (48.53, 48.53),
            (49.87, 45.72),
            (49.95, 44.245),
            (49.995, 0.0),
        ] {
            with_mirrors(&poly, (0.0, 0.0), p);
        }
    }

    /// The same for a box taller than it is wide with large corners
    /// (`round_superellipse_unittests.cc:683`), where the two octants of a corner differ
    /// and have to meet on the arc. The reference's radii there are elliptical, which a
    /// radius here is not, so it is the edges' middles that are checked, and the corner
    /// that is cut.
    #[test]
    fn a_tall_box_keeps_its_edges_and_cuts_its_corners() {
        let rect = Rect::new(0.0, 0.0, 50.0, 100.0);
        let poly = polygon(&Path::rounded_superellipse(rect, 23.0));
        let center = (25.0, 50.0);
        with_mirrors(&poly, center, (24.99, 99.99));
        with_mirrors(&poly, center, (49.99, 49.99));
        assert!(!contains(&poly, (49.9, 99.9)), "the corner itself is cut");
    }

    /// **The same depth at the diagonal, a longer way round**: the corner crosses the
    /// diagonal where a circular one of the same radius would (the reference's gap is
    /// `1 - cos 45°` of the radius), but starts bending well before the arc would.
    #[test]
    fn the_corner_bends_sooner_and_meets_the_arc_on_the_diagonal() {
        let rect = Rect::new(0.0, 0.0, 200.0, 200.0);
        let poly = polygon(&Path::rounded_superellipse(rect, 60.0));
        let gap = 60.0 * GAP_FACTOR;
        on_edge(&poly, (gap + 0.03, gap + 0.03), (-0.06, -0.06));
        // Where a circular corner is still on the edge, this one has left it.
        assert!(
            !contains(&poly, (60.0, 0.02)),
            "already bending at the radius"
        );
        // And far enough along, it is the straight edge.
        assert!(contains(&poly, (100.0, 0.02)));
    }

    /// **Every point stays in the box** — the reference's regression for corners of
    /// different radii on a wide box (`round_superellipse_unittests.cc:767`), and for a
    /// very long one (`:794`).
    #[test]
    fn the_outline_stays_in_its_box() {
        for (rect, radius) in [
            (
                Rect::new(34.0, 242.0, 732.0, 116.0),
                BorderRadius {
                    top_left: 14.0,
                    top_right: 14.0,
                    bottom_right: 0.0,
                    bottom_left: 0.0,
                },
            ),
            (
                Rect::new(0.0, 0.0, 300.0, 100_000.0),
                BorderRadius::uniform(100.0),
            ),
        ] {
            let path = Path::rounded_superellipse(rect, radius);
            for (x, y) in polygon(&path) {
                assert!(
                    x >= rect.x as f64 - 1e-2
                        && x <= (rect.x + rect.width) as f64 + 1e-2
                        && y >= rect.y as f64 - 1e-2
                        && y <= (rect.y + rect.height) as f64 + 1e-2,
                    "({x}, {y}) is outside {rect:?}"
                );
            }
        }
    }

    /// **The reference's almond** (`round_superellipse_unittests.cc:713`): radii of 99
    /// on one diagonal and 1 on the other.
    #[test]
    fn corners_of_different_radii_share_the_sides() {
        let path = Path::rounded_superellipse(
            Rect::new(-50.0, -50.0, 100.0, 100.0),
            BorderRadius {
                top_left: 1.0,
                top_right: 99.0,
                bottom_right: 1.0,
                bottom_left: 99.0,
            },
        );
        let poly = polygon(&path);
        assert!(contains(&poly, (0.0, 0.0)));
        for corner in [
            (-49.999, -49.999),
            (-49.999, 49.999),
            (49.999, 49.999),
            (49.999, -49.999),
        ] {
            assert!(!contains(&poly, corner), "{corner:?}");
        }
        on_edge(&poly, (-49.70, -49.70), (-0.02, -0.02));
        on_edge(&poly, (49.70, 49.70), (0.02, 0.02));
        for p in [
            (-40.0, -49.59),
            (-20.0, -45.64),
            (0.0, -37.01),
            (20.0, -21.96),
            (21.05, -20.92),
            (40.0, 5.68),
        ] {
            on_edge(&poly, p, (0.02, -0.02));
            on_edge(&poly, (-p.0, -p.1), (-0.02, 0.02));
        }
    }

    /// No radius is a rectangle: four corners, straight lines.
    #[test]
    fn no_radius_is_a_rectangle() {
        let path = Path::rounded_superellipse(Rect::new(0.0, 0.0, 40.0, 20.0), 0.0);
        assert!(path.verbs().iter().all(|v| matches!(
            v,
            PathVerb::MoveTo(_) | PathVerb::LineTo(_) | PathVerb::Close
        )));
        let poly = polygon(&path);
        assert!(contains(&poly, (0.05, 0.05)));
        assert!(contains(&poly, (39.95, 19.95)));
    }
}

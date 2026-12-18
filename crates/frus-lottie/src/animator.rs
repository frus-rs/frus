// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Text animators** (milestone 931): what moves, turns, scales, fades or recolours each
//! character of a text layer, and how much of it each character gets.
//!
//! An animator (`t.a[i]`) pairs a **range selector** (`s`) with **properties** (`a`). The
//! selector gives every character a share between 0 and 1 — all of it inside the range from
//! `s` (start) to `e` (end), shifted by `o` (offset), with a shape that ramps it in and out —
//! and the character takes that share of each property: a position offset, an anchor, a
//! scale, a rotation, an opacity and a fill colour. The selector is usually animated: a range
//! sweeping from 0 % to 100 % over a second is the classic letter-by-letter reveal.
//!
//! velato knows nothing of text, so each character becomes a group of its own whose
//! transform, opacity and colour are keyframed once per frame from what the animators give it
//! on that frame (see `text`). The formulas follow the reference player's.

use serde_json::Value;

/// A property's value at `frame`: a fixed value, or keyframes eased between, as Lottie
/// writes them (`{"a": 1, "k": [{"t", "s", "i", "o", "h"}…]}`, or the old form with `"e"`).
/// `default` when the property is missing.
pub(crate) fn value_at(property: Option<&Value>, frame: f64, default: &[f64]) -> Vec<f64> {
    let Some(property) = property else {
        return default.to_vec();
    };
    let k = property.get("k").unwrap_or(property);
    match k {
        Value::Array(items) if items.first().is_some_and(Value::is_object) => {
            keyframed(items, frame).unwrap_or_else(|| default.to_vec())
        }
        other => numbers(other).unwrap_or_else(|| default.to_vec()),
    }
}

/// Whether a property changes over time.
pub(crate) fn is_animated(property: Option<&Value>) -> bool {
    property.is_some_and(|p| match p.get("k") {
        Some(Value::Array(items)) => items.len() > 1 && items.iter().all(Value::is_object),
        _ => false,
    })
}

fn numbers(v: &Value) -> Option<Vec<f64>> {
    match v {
        Value::Number(n) => Some(vec![n.as_f64()?]),
        Value::Array(a) => a.iter().map(Value::as_f64).collect(),
        _ => None,
    }
}

fn keyframed(frames: &[Value], frame: f64) -> Option<Vec<f64>> {
    let time = |k: &Value| k.get("t").and_then(Value::as_f64).unwrap_or(0.0);
    let start = |k: &Value| k.get("s").and_then(numbers);
    let first = frames.first()?;
    if frame <= time(first) {
        return start(first);
    }
    for pair in frames.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let (t0, t1) = (time(a), time(b));
        if frame >= t1 {
            continue;
        }
        let from = start(a)?;
        // The end is the next keyframe's start, or in the old form this one's `"e"`.
        let to = start(b).or_else(|| a.get("e").and_then(numbers))?;
        if a.get("h").and_then(Value::as_f64) == Some(1.0) || t1 <= t0 {
            return Some(from);
        }
        let linear = (frame - t0) / (t1 - t0);
        let eased = match (handle(a.get("o")), handle(a.get("i"))) {
            (Some(out), Some(into)) => cubic_bezier(out, into, linear),
            _ => linear,
        };
        return Some(
            from.iter()
                .zip(to.iter().chain(std::iter::repeat(&0.0)))
                .map(|(f, t)| f + (t - f) * eased)
                .collect(),
        );
    }
    // Past the last keyframe: its value, or the one the one before it ends on.
    let last = frames.last()?;
    start(last).or_else(|| {
        frames
            .get(frames.len().wrapping_sub(2))
            .and_then(|k| k.get("e"))
            .and_then(numbers)
    })
}

/// An easing handle's first `x` and `y`.
fn handle(v: Option<&Value>) -> Option<(f64, f64)> {
    let v = v?;
    let first = |key: &str| -> Option<f64> {
        let c = v.get(key)?;
        c.as_f64().or_else(|| c.as_array()?.first()?.as_f64())
    };
    Some((first("x")?, first("y")?))
}

/// The CSS-style cubic Bézier easing from (0, 0) to (1, 1) with handles `p1` and `p2`, at
/// `x`: the curve's `y` where its `x` is `x`.
pub(crate) fn cubic_bezier(p1: (f64, f64), p2: (f64, f64), x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    let curve = |a: f64, b: f64, t: f64| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    // `x(t)` rises from 0 to 1 when the handles' `x` stay in [0, 1]: bisection finds `t`.
    let (ax, bx) = (p1.0.clamp(0.0, 1.0), p2.0.clamp(0.0, 1.0));
    let (mut lo, mut hi) = (0.0, 1.0);
    let mut t = x;
    for _ in 0..40 {
        t = (lo + hi) / 2.0;
        if curve(ax, bx, t) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    curve(p1.1, p2.1, t)
}

/// What a range selector counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Basis {
    Characters,
    CharactersExcludingSpaces,
    Words,
    Lines,
}

/// A range selector, its properties still to be read at a frame.
pub(crate) struct Selector<'a> {
    raw: &'a Value,
    pub basis: Basis,
    /// `r`: 1 for percentages of the count, 2 for indices.
    percent: bool,
    /// `sh`: 1 square, 2 ramp up, 3 ramp down, 4 triangle, 5 round, 6 smooth.
    shape: u64,
}

impl<'a> Selector<'a> {
    /// The selector of an animator, or `None` with the reason it is not drawn.
    pub(crate) fn read(raw: &'a Value) -> Result<Selector<'a>, &'static str> {
        // `t` 0 is the range selector; the others run expressions or wiggle at random.
        if raw.get("t").and_then(Value::as_u64).unwrap_or(0) != 0 {
            return Err("text animator selector");
        }
        if raw.get("rn").and_then(Value::as_u64).unwrap_or(0) != 0 {
            return Err("text animator randomness");
        }
        let basis = match raw.get("b").and_then(Value::as_u64).unwrap_or(1) {
            2 => Basis::CharactersExcludingSpaces,
            3 => Basis::Words,
            4 => Basis::Lines,
            _ => Basis::Characters,
        };
        Ok(Selector {
            raw,
            basis,
            percent: raw.get("r").and_then(Value::as_u64).unwrap_or(1) != 2,
            shape: raw.get("sh").and_then(Value::as_u64).unwrap_or(1),
        })
    }

    /// Whether the selector's share for a character changes over time.
    pub(crate) fn is_animated(&self) -> bool {
        ["s", "e", "o", "a", "ne", "xe", "sm"]
            .iter()
            .any(|key| is_animated(self.raw.get(*key)))
    }

    /// The share, from 0 to 1 (or past it, by an amount over 100 %), of the unit at `index`
    /// out of `count`, at `frame`.
    pub(crate) fn share(&self, index: f64, count: f64, frame: f64) -> f64 {
        let get = |key: &str, default: f64| value_at(self.raw.get(key), frame, &[default])[0];
        let divisor = if self.percent {
            100.0 / count.max(1.0)
        } else {
            1.0
        };
        let offset = get("o", 0.0) / divisor;
        let mut s = get("s", 0.0) / divisor + offset;
        let mut e = get("e", if self.percent { 100.0 } else { count }) / divisor + offset;
        if s > e {
            std::mem::swap(&mut s, &mut e);
        }
        // The ease high and low tilt the shape's ramps.
        let (high, low) = (get("xe", 0.0) / 100.0, get("ne", 0.0) / 100.0);
        let (mut x1, mut y1, mut x2, mut y2) = (0.0, 0.0, 1.0, 1.0);
        if high > 0.0 {
            x1 = high;
        } else {
            y1 = -high;
        }
        if low > 0.0 {
            x2 = 1.0 - low;
        } else {
            y2 = 1.0 + low;
        }
        let ease = |m: f64| {
            if (x1, y1, x2, y2) == (0.0, 0.0, 1.0, 1.0) {
                m
            } else {
                cubic_bezier((x1, y1), (x2, y2), m)
            }
        };
        let ramp = |ind: f64| (0.5 / (e - s) + (ind - s) / (e - s)).clamp(0.0, 1.0);
        let ind = index;
        let share = match self.shape {
            2 => ease(if e == s {
                f64::from(u8::from(ind >= e))
            } else {
                ramp(ind)
            }),
            3 => ease(if e == s {
                f64::from(u8::from(ind < e))
            } else {
                1.0 - ramp(ind)
            }),
            4 => ease(if e == s {
                0.0
            } else {
                let m = ramp(ind);
                if m < 0.5 {
                    m * 2.0
                } else {
                    1.0 - 2.0 * (m - 0.5)
                }
            }),
            5 => ease(if e == s {
                0.0
            } else {
                let total = e - s;
                let i = (ind + 0.5 - s).clamp(0.0, total);
                let x = -total / 2.0 + i;
                let a = total / 2.0;
                (1.0 - (x * x) / (a * a)).max(0.0).sqrt()
            }),
            6 => ease(if e == s {
                0.0
            } else {
                let i = (ind + 0.5 - s).clamp(0.0, e - s);
                (1.0 + (std::f64::consts::PI + std::f64::consts::TAU * i / (e - s)).cos()) / 2.0
            }),
            _ => {
                let mut m = 0.0;
                if ind >= s.floor() {
                    m = if ind - s < 0.0 {
                        (e.min(1.0) - (s - ind)).clamp(0.0, 1.0)
                    } else {
                        (e - ind).clamp(0.0, 1.0)
                    };
                }
                let m = ease(m);
                let smoothness = get("sm", 100.0);
                if smoothness == 100.0 {
                    m
                } else {
                    let smooth = (smoothness / 100.0).max(1e-8);
                    let threshold = 0.5 - smooth * 0.5;
                    if m < threshold {
                        0.0
                    } else {
                        ((m - threshold) / smooth).min(1.0)
                    }
                }
            }
        };
        share * get("a", 100.0) / 100.0
    }
}

/// What the animators do to one character at one frame, ready for its group's transform.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pose {
    /// Added to its position.
    pub offset: [f64; 2],
    /// Taken from its position before it is scaled and turned: the point it turns about
    /// moves the other way.
    pub anchor: [f64; 2],
    /// In percent, per axis.
    pub scale: [f64; 2],
    /// In degrees, clockwise.
    pub rotation: f64,
    /// The skew, in degrees, and the axis it is along, in degrees from `x`.
    pub skew: f64,
    pub skew_axis: f64,
    /// In percent.
    pub opacity: f64,
    /// Its fill colour, `None` for the document's.
    pub fill: Option<[f64; 3]>,
}

/// The properties of an animator a character takes a share of.
pub(crate) const PROPERTIES: &[&str] = &["p", "a", "s", "r", "o", "fc", "sk", "sa", "t"];

/// The properties an animator may hold that are not drawn.
pub(crate) const UNDRAWN: &[&str] = &["rx", "ry", "sc", "sw", "fh", "fs", "fb"];

/// The pose of a character the animators give `shares` (one per animator, in order), with
/// `base_fill` the document's fill colour.
pub(crate) fn pose(
    animators: &[&Value],
    shares: &[f64],
    frame: f64,
    base_fill: Option<[f64; 3]>,
) -> Pose {
    let mut pose = Pose {
        offset: [0.0, 0.0],
        anchor: [0.0, 0.0],
        scale: [100.0, 100.0],
        rotation: 0.0,
        skew: 0.0,
        skew_axis: 0.0,
        opacity: 100.0,
        fill: None,
    };
    let mut fill = base_fill;
    for (animator, m) in animators.iter().zip(shares) {
        let m = *m;
        let Some(props) = animator.get("a") else {
            continue;
        };
        let at = |key: &str, default: &[f64]| value_at(props.get(key), frame, default);
        if props.get("p").is_some() {
            let p = at("p", &[0.0, 0.0]);
            pose.offset[0] += p[0] * m;
            pose.offset[1] += p.get(1).copied().unwrap_or(0.0) * m;
        }
        if props.get("a").is_some() {
            let a = at("a", &[0.0, 0.0]);
            pose.anchor[0] += a[0] * m;
            pose.anchor[1] += a.get(1).copied().unwrap_or(0.0) * m;
        }
        if props.get("s").is_some() {
            let s = at("s", &[100.0, 100.0]);
            let sy = s.get(1).copied().unwrap_or(s[0]);
            pose.scale[0] *= 1.0 + (s[0] / 100.0 - 1.0) * m;
            pose.scale[1] *= 1.0 + (sy / 100.0 - 1.0) * m;
        }
        if props.get("r").is_some() {
            pose.rotation += at("r", &[0.0])[0] * m;
        }
        // A share of the skew and of its axis, as the reference player takes them.
        if props.get("sk").is_some() {
            pose.skew += at("sk", &[0.0])[0] * m;
            pose.skew_axis += at("sa", &[0.0])[0] * m;
        }
        if props.get("o").is_some() {
            pose.opacity += (at("o", &[100.0])[0] - 100.0) * m;
        }
        if props.get("fc").is_some() {
            let c = at("fc", &[0.0, 0.0, 0.0]);
            let scale = if c.iter().take(3).any(|v| *v > 1.0) {
                255.0
            } else {
                1.0
            };
            let target = [0, 1, 2].map(|i| c.get(i).copied().unwrap_or(0.0) / scale);
            let from = fill.unwrap_or([0.0, 0.0, 0.0]);
            let mixed = [0, 1, 2].map(|i| from[i] + (target[i] - from[i]) * m.clamp(0.0, 1.0));
            fill = Some(mixed);
            pose.fill = fill;
        }
    }
    pose.opacity = pose.opacity.clamp(0.0, 100.0);
    pose
}

/// **Tracking** the animators give a character with `shares`: room added after it, in the
/// text's units, which moves it and every character after it on its line.
pub(crate) fn tracking(animators: &[&Value], shares: &[f64], frame: f64) -> f64 {
    animators
        .iter()
        .zip(shares)
        .filter_map(|(animator, m)| {
            let t = animator.get("a")?.get("t")?;
            Some(value_at(Some(t), frame, &[0.0])[0] * m)
        })
        .sum()
}

/// The tracking of the animators, all of it: what a centred line's first character is moved
/// back by, as the reference player moves it.
pub(crate) fn full_tracking(animators: &[&Value], frame: f64) -> f64 {
    tracking(animators, &vec![1.0; animators.len()], frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn selector(v: Value) -> Value {
        v
    }

    #[test]
    fn keyframes_ease_hold_and_clamp() {
        let linear = json!({"a": 1, "k": [
            {"t": 0, "s": [0], "o": {"x": [0], "y": [0]}, "i": {"x": [1], "y": [1]}},
            {"t": 10, "s": [100]}]});
        assert_eq!(value_at(Some(&linear), -5.0, &[0.0]), [0.0]);
        assert!((value_at(Some(&linear), 5.0, &[0.0])[0] - 50.0).abs() < 1e-6);
        assert_eq!(value_at(Some(&linear), 20.0, &[0.0]), [100.0]);
        let held = json!({"a": 1, "k": [{"t": 0, "s": [3], "h": 1}, {"t": 10, "s": [7]}]});
        assert_eq!(value_at(Some(&held), 9.0, &[0.0]), [3.0]);
        // Ease in and out: slow at both ends, half way in the middle.
        let eased = json!({"a": 1, "k": [
            {"t": 0, "s": [0], "o": {"x": [0.42], "y": [0]}, "i": {"x": [0.58], "y": [1]}},
            {"t": 10, "s": [100]}]});
        let at = |f| value_at(Some(&eased), f, &[0.0])[0];
        assert!(at(1.0) < 10.0 * 0.6, "slow out of the start: {}", at(1.0));
        assert!((at(5.0) - 50.0).abs() < 1e-3);
        // The old form: the end in `"e"`.
        let old = json!({"a": 1, "k": [{"t": 0, "s": [0], "e": [10]}, {"t": 10}]});
        assert!((value_at(Some(&old), 5.0, &[0.0])[0] - 5.0).abs() < 1e-6);
        assert_eq!(value_at(Some(&old), 15.0, &[0.0]), [10.0]);
        assert_eq!(value_at(Some(&json!({"a": 0, "k": 4})), 3.0, &[0.0]), [4.0]);
        assert_eq!(value_at(None, 3.0, &[9.0]), [9.0]);
    }

    /// **The square range** gives the characters inside it all of the share, those outside
    /// none, and the one the edge crosses the part of it inside: a reveal that sweeps
    /// through a word a character at a time, the edge one partly.
    #[test]
    fn a_square_range_covers_what_is_inside_it() {
        let raw = selector(json!({"t": 0, "b": 1, "r": 1, "sh": 1,
            "s": {"a": 0, "k": 0}, "e": {"a": 0, "k": 50}, "o": {"a": 0, "k": 0}}));
        let s = Selector::read(&raw).unwrap();
        let shares: Vec<f64> = (0..4).map(|i| s.share(f64::from(i), 4.0, 0.0)).collect();
        assert_eq!(shares, [1.0, 1.0, 0.0, 0.0], "half of four characters");
        let raw = json!({"t": 0, "r": 1, "e": {"a": 0, "k": 62.5}});
        let s = Selector::read(&raw).unwrap();
        let third = s.share(2.0, 4.0, 0.0);
        assert!(
            (third - 0.5).abs() < 1e-9,
            "the edge crosses the third: {third}"
        );
        // In indices, with an offset, and an amount of half.
        let raw = json!({"t": 0, "r": 2, "s": {"a": 0, "k": 1}, "e": {"a": 0, "k": 3},
            "o": {"a": 0, "k": 1}, "a": {"a": 0, "k": 50}});
        let s = Selector::read(&raw).unwrap();
        let shares: Vec<f64> = (0..5).map(|i| s.share(f64::from(i), 5.0, 0.0)).collect();
        assert_eq!(shares, [0.0, 0.0, 0.5, 0.5, 0.0]);
    }

    /// **The shaped ranges** rise and fall across the range: a ramp up from nothing to all,
    /// a ramp down the other way, a triangle peaking in the middle, round and smooth humps.
    #[test]
    fn shaped_ranges_rise_and_fall_across_it() {
        let shares = |sh: u64| -> Vec<f64> {
            let raw =
                json!({"t": 0, "r": 2, "sh": sh, "s": {"a": 0, "k": 0}, "e": {"a": 0, "k": 4}});
            let s = Selector::read(&raw).unwrap();
            (0..4).map(|i| s.share(f64::from(i), 4.0, 0.0)).collect()
        };
        let up = shares(2);
        assert!(up.windows(2).all(|w| w[0] < w[1]), "{up:?}");
        let down = shares(3);
        assert!(down.windows(2).all(|w| w[0] > w[1]), "{down:?}");
        let triangle = shares(4);
        assert!(
            triangle[1] > triangle[0] && triangle[1] >= triangle[3],
            "{triangle:?}"
        );
        for hump in [shares(5), shares(6)] {
            assert!(hump[0] < hump[1] && hump[3] < hump[2], "{hump:?}");
            assert!((hump[0] - hump[3]).abs() < 1e-9, "symmetric: {hump:?}");
        }
    }

    #[test]
    fn expression_and_random_selectors_are_refused() {
        assert_eq!(
            Selector::read(&json!({"t": 1})).err(),
            Some("text animator selector")
        );
        assert_eq!(
            Selector::read(&json!({"t": 0, "rn": 1})).err(),
            Some("text animator randomness")
        );
    }

    /// **A character takes its share of each property**: half of a 20-unit lift, of a
    /// doubling, of a quarter turn, of a fade to nothing, and of a red.
    #[test]
    fn a_character_takes_its_share_of_each_property() {
        let animator = json!({"a": {"p": {"a": 0, "k": [0, -20]}, "s": {"a": 0, "k": [200, 200]},
            "r": {"a": 0, "k": 90}, "o": {"a": 0, "k": 0}, "fc": {"a": 0, "k": [1, 0, 0]}}});
        let p = pose(&[&animator], &[0.5], 0.0, Some([0.0, 0.0, 1.0]));
        assert_eq!(p.offset, [0.0, -10.0]);
        assert_eq!(p.scale, [150.0, 150.0]);
        assert_eq!(p.rotation, 45.0);
        assert_eq!((p.skew, p.skew_axis), (0.0, 0.0));
        assert_eq!(p.opacity, 50.0);
        assert_eq!(p.fill, Some([0.5, 0.0, 0.5]));
        // None of it: the character as it was.
        let still = pose(&[&animator], &[0.0], 0.0, Some([0.0, 0.0, 1.0]));
        assert_eq!(still.offset, [0.0, 0.0]);
        assert_eq!(still.opacity, 100.0);
        assert_eq!(still.fill, Some([0.0, 0.0, 1.0]));
    }

    /// **Skew and tracking are shared out too**: half of a 30° skew along a 90° axis, and half
    /// of 10 units of tracking, summed over the animators.
    #[test]
    fn skew_and_tracking_are_shared_out() {
        let skew = json!({"a": {"sk": {"a": 0, "k": 30}, "sa": {"a": 0, "k": 90}}});
        let p = pose(&[&skew], &[0.5], 0.0, None);
        assert_eq!((p.skew, p.skew_axis), (15.0, 45.0));
        let track = json!({"a": {"t": {"a": 0, "k": 10}}});
        assert_eq!(tracking(&[&track, &track], &[0.5, 1.0], 0.0), 15.0);
        assert_eq!(tracking(&[&skew], &[1.0], 0.0), 0.0, "no tracking: none");
        assert_eq!(full_tracking(&[&track], 0.0), 10.0);
    }
}

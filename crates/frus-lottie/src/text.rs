// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Text layers as the shapes they draw**, laid out by frus's own text stack.
//!
//! velato has no text layer. Before it reads the file, a text layer (type 5) becomes a shape
//! layer (type 4) with everything else it had — transform, parent, in and out points,
//! masks, mattes, blend — and, for shapes, its words: each text document shaped with the
//! font the file names, its glyphs turned into Lottie paths, filled with the document's
//! colour and stroked with its stroke. A text whose document is keyframed gets a group per
//! document, each shown from its keyframe to the next by a held opacity: the document
//! changes on its frame, as text documents do, never in between.
//!
//! Read from a document: the text (lines broken at `\r` or `\n`), the font (`f`, looked up
//! in the file's font list for its family and style), the size (`s`), the justification
//! (`j`), the line height (`lh`), the tracking (`tr`), the baseline shift (`ls`), the fill
//! (`fc`), the stroke (`sc`, `sw`, `of`) and a paragraph box (`sz`, `ps`), in which lines
//! wrap.

use frus_core::{Path, PathVerb, Point};
use serde_json::{json, Map, Value};

use crate::animator::{self, Basis, Selector};

/// Turns the text layer `layer` into a shape layer drawing its words. `fonts` is the
/// file's font list (`fonts.list`). `false` when it has no document to draw.
pub(crate) fn text_as_shape(
    layer: &mut Map<String, Value>,
    fonts: &[Value],
    notes: &mut Vec<&'static str>,
) -> bool {
    let Some(text) = layer.get("t") else {
        return false;
    };
    if text.get("p").and_then(|p| p.get("m")).is_some() {
        note(notes, "text on a path");
    }
    let documents = documents(text);
    if documents.is_empty() {
        return false;
    }
    let animators = Animators::read(text, layer, notes);
    let times: Vec<f64> = documents.iter().map(|(t, _)| *t).collect();
    let shapes: Vec<Value> = documents
        .iter()
        .enumerate()
        .map(|(i, (_, document))| {
            let mut items = document_items(document, fonts, animators.as_ref());
            let opacity = if times.len() == 1 {
                json!({"a": 0, "k": 100})
            } else {
                // Held: this document shows from its keyframe to the next one's.
                let keyframes: Vec<Value> = times
                    .iter()
                    .enumerate()
                    .map(|(j, t)| json!({"t": t, "s": [if i == j { 100 } else { 0 }], "h": 1}))
                    .collect();
                json!({"a": 1, "k": keyframes})
            };
            items.push(
                json!({"ty": "tr", "p": fixed(json!([0, 0])), "a": fixed(json!([0, 0])),
                "s": fixed(json!([100, 100])), "r": fixed(json!(0)), "o": opacity}),
            );
            json!({"ty": "gr", "nm": "text", "it": items})
        })
        .collect();
    layer.remove("t");
    layer.insert("ty".to_string(), json!(4));
    layer.insert("shapes".to_string(), Value::Array(shapes));
    true
}

fn note(notes: &mut Vec<&'static str>, what: &'static str) {
    if !notes.contains(&what) {
        notes.push(what);
    }
}

fn fixed(k: Value) -> Value {
    json!({"a": 0, "k": k})
}

/// The layer's text documents with the frame each starts at, in order.
fn documents(text: &Value) -> Vec<(f64, Value)> {
    let Some(d) = text.get("d") else {
        return Vec::new();
    };
    match d.get("k") {
        Some(Value::Array(keyframes)) => {
            let mut out: Vec<(f64, Value)> = keyframes
                .iter()
                .filter_map(|k| {
                    let document = k.get("s")?.clone();
                    Some((k.get("t").and_then(Value::as_f64).unwrap_or(0.0), document))
                })
                .collect();
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
            out
        }
        // An unanimated document, as a few exporters write it.
        Some(document @ Value::Object(_)) => vec![(0.0, document.clone())],
        _ => Vec::new(),
    }
}

/// The font a document names: its family and style from the file's font list.
struct Face {
    family: String,
    weight: u16,
    italic: bool,
    /// The face's ascent, in hundredths of the size, where the file gives it.
    ascent: Option<f64>,
}

fn face(name: &str, fonts: &[Value]) -> Face {
    let entry = fonts
        .iter()
        .find(|f| f.get("fName").and_then(Value::as_str) == Some(name));
    let field = |key: &str| entry.and_then(|e| e.get(key)).and_then(Value::as_str);
    let style = field("fStyle").unwrap_or("").to_ascii_lowercase();
    let weight = match () {
        _ if style.contains("thin") || style.contains("hairline") => 100,
        _ if style.contains("extralight") || style.contains("ultralight") => 200,
        _ if style.contains("semibold") || style.contains("demibold") => 600,
        _ if style.contains("extrabold") || style.contains("ultrabold") => 800,
        _ if style.contains("black") || style.contains("heavy") => 900,
        _ if style.contains("bold") => 700,
        _ if style.contains("medium") => 500,
        _ if style.contains("light") => 300,
        _ => 400,
    };
    let weight = entry
        .and_then(|e| e.get("fWeight"))
        .and_then(|w| {
            w.as_f64()
                .or_else(|| w.as_str().and_then(|s| s.parse().ok()))
        })
        .filter(|w| (1.0..=1000.0).contains(w))
        .map_or(weight, |w| w as u16);
    Face {
        family: field("fFamily").unwrap_or(name).to_string(),
        weight,
        italic: style.contains("italic") || style.contains("oblique"),
        ascent: entry.and_then(|e| e.get("ascent")).and_then(Value::as_f64),
    }
}

/// A colour as Lottie writes one, `[r, g, b]` or `[r, g, b, a]` from 0 to 1 (or to 255 in a
/// few old files), as a fill's or a stroke's `"c"`.
fn colour(value: Option<&Value>) -> Option<Value> {
    let channels: Vec<f64> = value?
        .as_array()?
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    if channels.len() < 3 {
        return None;
    }
    let scale = if channels.iter().take(3).any(|c| *c > 1.0) {
        255.0
    } else {
        1.0
    };
    let c = |i: usize| (channels[i] / scale).clamp(0.0, 1.0);
    Some(fixed(json!([c(0), c(1), c(2), 1])))
}

/// A text layer's animators that are drawn, and the frames their effect is sampled at.
struct Animators<'a> {
    list: Vec<(&'a Value, Selector<'a>)>,
    /// In the layer's own time, which its keyframes are in.
    frames: Vec<f64>,
}

/// The most samples of one property of one character a text layer's animators make: past
/// it, they are sampled every few frames, eased between in straight lines.
const ANIMATOR_SAMPLES: usize = 200_000;

impl<'a> Animators<'a> {
    fn read(
        text: &'a Value,
        layer: &Map<String, Value>,
        notes: &mut Vec<&'static str>,
    ) -> Option<Animators<'a>> {
        let mut list = Vec::new();
        for animator in text.get("a").and_then(Value::as_array)? {
            let Some(props) = animator.get("a").and_then(Value::as_object) else {
                continue;
            };
            if props
                .keys()
                .any(|k| animator::UNDRAWN.contains(&k.as_str()))
            {
                note(notes, "text animator property");
            }
            if !props
                .keys()
                .any(|k| animator::PROPERTIES.contains(&k.as_str()))
            {
                continue;
            }
            match animator.get("s").map(Selector::read) {
                Some(Ok(selector)) => list.push((animator, selector)),
                Some(Err(reason)) => note(notes, reason),
                // No selector: the whole text, as a range from 0 % to 100 %.
                None => list.push((animator, Selector::read(&EVERYTHING).ok()?)),
            }
        }
        if list.is_empty() {
            return None;
        }
        let number = |key: &str| layer.get(key).and_then(Value::as_f64);
        let animated = list.iter().any(|(animator, selector)| {
            selector.is_animated()
                || animator
                    .get("a")
                    .and_then(Value::as_object)
                    .is_some_and(|props| props.values().any(|v| animator::is_animated(Some(v))))
        });
        // The layer's in and out points are in the composition's frames; its keyframes in
        // its own, which start at `st` and run `sr` times slower.
        let (start, stretch) = (number("st").unwrap_or(0.0), number("sr").unwrap_or(1.0));
        let local = |frame: f64| (frame - start) / if stretch > 0.0 { stretch } else { 1.0 };
        let (from, to) = (
            local(number("ip").unwrap_or(0.0)),
            local(number("op").unwrap_or(0.0)),
        );
        let frames = if animated && to > from {
            let count = (to - from).ceil() as usize + 1;
            (0..count).map(|i| (from + i as f64).min(to)).collect()
        } else {
            vec![from]
        };
        Some(Animators { list, frames })
    }
}

/// The range selector an animator without one has: every character, all of it.
static EVERYTHING: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| json!({"t": 0}));

/// One character of a document, as the animators count it.
struct Character {
    /// Its glyphs, placed on their line.
    paths: Vec<Path>,
    /// The point it scales and turns about: the middle of its advance, on its baseline.
    pivot: (f64, f64),
    space: bool,
    word: usize,
    line: usize,
}

/// One document's glyphs as paths, then its stroke and its fill, as group items. With
/// animators, a group per character instead, each with its own transform.
fn document_items(document: &Value, fonts: &[Value], animators: Option<&Animators>) -> Vec<Value> {
    let number = |key: &str| document.get(key).and_then(Value::as_f64);
    let text = document.get("t").and_then(Value::as_str).unwrap_or("");
    let size = number("s").unwrap_or(0.0);
    let face = face(
        document.get("f").and_then(Value::as_str).unwrap_or(""),
        fonts,
    );
    let families = [face.family.as_str()];
    let style = frus_text::OutlineStyle {
        families: &families,
        size: size as f32,
        weight: face.weight,
        italic: face.italic,
        // Tracking is in thousandths of an em.
        letter_spacing: (number("tr").unwrap_or(0.0) * size / 1000.0) as f32,
    };
    let line_height = number("lh").filter(|h| *h > 0.0).unwrap_or(size * 1.2);
    let shift = number("ls").unwrap_or(0.0);
    let justification = document.get("j").and_then(Value::as_u64).unwrap_or(0);
    let pair = |key: &str| -> Option<(f64, f64)> {
        let a = document.get(key)?.as_array()?;
        Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
    };
    // A paragraph box: lines wrap in its width, and the first baseline is an ascent below
    // its top.
    let paragraph = pair("sz").zip(pair("ps"));

    let mut items = Vec::new();
    let hard_lines: Vec<&str> = text.split(['\r', '\n', '\u{3}']).collect();
    let mut lines = Vec::new();
    for (hard, line) in hard_lines.iter().enumerate() {
        match paragraph {
            Some(((width, _), _)) => {
                let wrapped = frus_text::outline_paragraph(line, &style, Some(width as f32));
                if wrapped.is_empty() {
                    lines.push(None);
                }
                lines.extend(wrapped.into_iter().map(|l| Some((hard, l))));
            }
            None => lines.push(Some((hard, frus_text::outline_text(line, &style)))),
        }
    }
    let ascent = face.ascent.map_or(size * 0.75, |a| a * size / 100.0);
    // Each line placed: its glyphs, and where it went.
    let mut placed = Vec::new();
    for (i, line) in lines.into_iter().enumerate() {
        let Some((hard, line)) = line else { continue };
        let advance = f64::from(line.advance);
        let y = i as f64 * line_height - shift;
        let x = match paragraph {
            Some(((width, _), (left, _))) => match justification {
                1 | 4 => left + width - advance,
                2 | 5 => left + (width - advance) / 2.0,
                _ => left,
            },
            None => match justification {
                1 | 4 => -advance,
                2 | 5 => -advance / 2.0,
                _ => 0.0,
            },
        };
        let y = match paragraph {
            Some((_, (_, top))) => top + ascent + y,
            None => y,
        };
        placed.push((hard, i, x, y, line));
    }
    let fill_colour = colour(document.get("fc"));
    let stroke = colour(document.get("sc"))
        .zip(number("sw").filter(|w| *w > 0.0))
        .map(|(c, w)| {
            json!({"ty": "st", "c": c, "o": fixed(json!(100)), "w": fixed(json!(w)),
                "lc": 2, "lj": 2, "ml": 4})
        });
    let stroke_over = document.get("of").and_then(Value::as_bool).unwrap_or(true);
    if let Some(animators) = animators {
        let characters = characters(&hard_lines, &placed);
        return animated_characters(
            &characters,
            animators,
            justification,
            fill_colour.as_ref(),
            stroke.as_ref(),
            stroke_over,
        );
    }
    for (_, _, x, y, line) in &placed {
        let path = line.path.translated(*x as f32, *y as f32);
        items.extend(
            contours(&path)
                .into_iter()
                .map(|bezier| json!({"ty": "sh", "ks": {"a": 0, "k": bezier}})),
        );
    }
    if items.is_empty() {
        return items;
    }
    let fill = fill_colour.map(|c| json!({"ty": "fl", "c": c, "o": fixed(json!(100)), "r": 1}));
    // The first item draws on top: the stroke over the fill unless the document says
    // otherwise.
    let (top, bottom) = if stroke_over {
        (stroke, fill)
    } else {
        (fill, stroke)
    };
    items.extend(top);
    items.extend(bottom);
    items
}

/// The document's characters in order, line breaks left out, each with the glyphs that draw
/// it. `placed` holds each drawn line: the hard line it comes from, its index among the lines
/// drawn, where it was put and its outlines.
fn characters(
    hard_lines: &[&str],
    placed: &[(usize, usize, f64, f64, frus_text::OutlinedLine)],
) -> Vec<Character> {
    // Every character, keyed by its hard line and its byte in it.
    let mut out: Vec<Character> = Vec::new();
    let mut at: std::collections::HashMap<(usize, usize), usize> = Default::default();
    let mut word = 0;
    let mut in_word = false;
    for (hard, line) in hard_lines.iter().enumerate() {
        for (byte, c) in line.char_indices() {
            let space = c.is_whitespace();
            if !space && !in_word && out.iter().any(|ch| !ch.space) {
                word += 1;
            }
            in_word = !space;
            at.insert((hard, byte), out.len());
            out.push(Character {
                paths: Vec::new(),
                pivot: (0.0, 0.0),
                space,
                word,
                line: 0,
            });
        }
        in_word = false;
    }
    // Their glyphs, and the extent along the line each covers.
    let mut extent: Vec<Option<(f64, f64, f64)>> = vec![None; out.len()];
    for (hard, index, x, y, line) in placed {
        for glyph in &line.glyphs {
            let Some(&i) = at.get(&(*hard, glyph.text.start)) else {
                continue;
            };
            out[i].line = *index;
            if !glyph.path.is_empty() {
                out[i]
                    .paths
                    .push(glyph.path.translated(*x as f32, *y as f32));
            }
            let left = x + f64::from(glyph.x);
            let right = left + f64::from(glyph.advance);
            extent[i] = Some(match extent[i] {
                Some((l, r, base)) => (l.min(left), r.max(right), base),
                None => (left, right, *y),
            });
        }
    }
    // A character with no glyph of its own (inside a ligature, a space at a wrap) sits
    // where the one before it ends, on its line.
    let mut previous = (0.0, 0.0, 0);
    for (i, character) in out.iter_mut().enumerate() {
        match extent[i] {
            Some((left, right, base)) => {
                character.pivot = ((left + right) / 2.0, base);
                previous = (right, base, character.line);
            }
            None => {
                character.pivot = (previous.0, previous.1);
                character.line = previous.2;
            }
        }
    }
    out
}

/// A group per character, its transform, opacity and fill keyframed once per sampled frame
/// from what the animators give it then.
fn animated_characters(
    characters: &[Character],
    animators: &Animators,
    justification: u64,
    fill: Option<&Value>,
    stroke: Option<&Value>,
    stroke_over: bool,
) -> Vec<Value> {
    let base_fill = fill.and_then(|c| {
        let k = c.get("k")?.as_array()?;
        Some([0, 1, 2].map(|i| k.get(i).and_then(Value::as_f64).unwrap_or(0.0)))
    });
    // Each character's index and the count, for each animator's basis.
    let counted = |basis: Basis| -> (Vec<f64>, f64) {
        let mut seen = 0usize;
        let index: Vec<f64> = characters
            .iter()
            .map(|c| match basis {
                Basis::Characters => {
                    seen += 1;
                    (seen - 1) as f64
                }
                Basis::CharactersExcludingSpaces => {
                    if !c.space {
                        seen += 1;
                    }
                    seen.saturating_sub(1) as f64
                }
                Basis::Words => c.word as f64,
                Basis::Lines => c.line as f64,
            })
            .collect();
        let count = match basis {
            Basis::Characters => characters.len(),
            Basis::CharactersExcludingSpaces => characters.iter().filter(|c| !c.space).count(),
            Basis::Words => characters.iter().map(|c| c.word + 1).max().unwrap_or(0),
            Basis::Lines => characters.iter().map(|c| c.line + 1).max().unwrap_or(0),
        };
        (index, count as f64)
    };
    let counts: Vec<(Vec<f64>, f64)> = animators
        .list
        .iter()
        .map(|(_, s)| counted(s.basis))
        .collect();
    let drawn: Vec<usize> = (0..characters.len())
        .filter(|&i| !characters[i].paths.is_empty())
        .collect();
    // Few enough samples: every frame; otherwise every few.
    let step = (animators.frames.len() * drawn.len().max(1))
        .div_ceil(ANIMATOR_SAMPLES)
        .max(1);
    let mut frames: Vec<f64> = animators.frames.iter().step_by(step).copied().collect();
    if let (Some(last), Some(&end)) = (frames.last(), animators.frames.last()) {
        if *last < end {
            frames.push(end);
        }
    }
    let list: Vec<&Value> = animators.list.iter().map(|(a, _)| *a).collect();
    let shares_of = |i: usize, frame: f64| -> Vec<f64> {
        animators
            .list
            .iter()
            .zip(&counts)
            .map(|((_, selector), (index, count))| selector.share(index[i], *count, frame))
            .collect()
    };
    let tracked = list
        .iter()
        .any(|a| a.get("a").and_then(|p| p.get("t")).is_some());
    // Tracking, frame by frame: how far each character is moved along its line.
    let shifts: Vec<Vec<f64>> = if tracked {
        frames
            .iter()
            .map(|&frame| tracking_shifts(characters, justification, &list, frame, &shares_of))
            .collect()
    } else {
        Vec::new()
    };
    let mut groups = Vec::new();
    for &i in &drawn {
        let character = &characters[i];
        let poses: Vec<animator::Pose> = frames
            .iter()
            .enumerate()
            .map(|(f, &frame)| {
                let mut pose = animator::pose(&list, &shares_of(i, frame), frame, base_fill);
                if let Some(shift) = shifts.get(f) {
                    pose.offset[0] += shift[i];
                }
                pose
            })
            .collect();
        let (px, py) = character.pivot;
        let mut items: Vec<Value> = character
            .paths
            .iter()
            .flat_map(contours)
            .map(|bezier| json!({"ty": "sh", "ks": {"a": 0, "k": bezier}}))
            .collect();
        let fill = if poses.iter().any(|p| p.fill.is_some()) {
            let colours: Vec<Vec<f64>> = poses
                .iter()
                .map(|p| {
                    let c = p.fill.or(base_fill).unwrap_or([0.0, 0.0, 0.0]);
                    vec![c[0], c[1], c[2], 1.0]
                })
                .collect();
            Some(track(&frames, &colours))
        } else {
            fill.cloned()
        };
        let fill = fill.map(|c| json!({"ty": "fl", "c": c, "o": fixed(json!(100)), "r": 1}));
        let (top, bottom) = if stroke_over {
            (stroke.cloned(), fill)
        } else {
            (fill, stroke.cloned())
        };
        items.extend(top);
        items.extend(bottom);
        let series = |f: &dyn Fn(&animator::Pose) -> Vec<f64>| -> Value {
            track(&frames, &poses.iter().map(f).collect::<Vec<_>>())
        };
        items.push(json!({"ty": "tr",
            "a": series(&|p| vec![px + p.anchor[0], py + p.anchor[1]]),
            "p": series(&|p| vec![px + p.offset[0], py + p.offset[1]]),
            "s": series(&|p| p.scale.to_vec()),
            "r": series(&|p| vec![p.rotation]),
            "sk": series(&|p| vec![p.skew]),
            "sa": series(&|p| vec![p.skew_axis]),
            "o": series(&|p| vec![p.opacity])}));
        groups.push(json!({"ty": "gr", "nm": "character", "it": items}));
    }
    groups
}

/// How far tracking moves each character along its line at `frame`, as the reference player
/// moves it: each character adds its tracking to where it and every character after it on
/// its line go, except the first of a left-aligned line. A centred line is then moved back by
/// half its tracking (and its first character by half the animators' full tracking), a
/// right-aligned one by all of it.
fn tracking_shifts(
    characters: &[Character],
    justification: u64,
    animators: &[&Value],
    frame: f64,
    shares_of: &dyn Fn(usize, f64) -> Vec<f64>,
) -> Vec<f64> {
    let own: Vec<f64> = (0..characters.len())
        .map(|i| animator::tracking(animators, &shares_of(i, frame), frame))
        .collect();
    let mut shifts = vec![0.0; characters.len()];
    let mut start = 0;
    while start < characters.len() {
        let line = characters[start].line;
        let end = (start..characters.len())
            .find(|&k| characters[k].line != line)
            .unwrap_or(characters.len());
        let mut running = 0.0;
        for k in start..end {
            if k > start || justification != 0 {
                running += own[k];
            }
            shifts[k] = running;
        }
        let total: f64 = own[start..end].iter().sum();
        let back = match justification {
            1 | 4 => -total,
            2 | 5 if total != 0.0 => -0.5 * total - 0.5 * animator::full_tracking(animators, frame),
            _ => 0.0,
        };
        for shift in &mut shifts[start..end] {
            *shift += back;
        }
        start = end;
    }
    shifts
}

/// A property taking `values` at `frames`: fixed when they never change, else keyframes in
/// straight lines from one to the next.
fn track(frames: &[f64], values: &[Vec<f64>]) -> Value {
    let scalar = |v: &[f64]| {
        if v.len() == 1 {
            json!(v[0])
        } else {
            json!(v)
        }
    };
    if values.windows(2).all(|w| w[0] == w[1]) {
        return fixed(scalar(&values[0]));
    }
    let dims = values[0].len();
    let keyframes: Vec<Value> = frames
        .iter()
        .zip(values)
        .map(|(t, v)| {
            json!({"t": t, "s": v, "i": {"x": vec![1.0; dims], "y": vec![1.0; dims]},
                "o": {"x": vec![0.0; dims], "y": vec![0.0; dims]}})
        })
        .collect();
    json!({"a": 1, "k": keyframes})
}

/// A path's contours as Lottie Béziers: vertices, and the in and out tangents relative to
/// them.
fn contours(path: &Path) -> Vec<Value> {
    struct Contour {
        v: Vec<Point>,
        i: Vec<Point>,
        o: Vec<Point>,
        closed: bool,
    }
    let zero = Point::new(0.0, 0.0);
    let mut out: Vec<Contour> = Vec::new();
    let mut current: Option<Contour> = None;
    let finish = |contour: Option<Contour>, out: &mut Vec<Contour>| {
        if let Some(mut c) = contour {
            // A contour closed by a curve back to its start: that vertex once.
            if c.v.len() > 1 {
                let (first, last) = (c.v[0], c.v[c.v.len() - 1]);
                if (first.x - last.x).abs() < 1e-4 && (first.y - last.y).abs() < 1e-4 {
                    c.v.pop();
                    let in_tangent = c.i.pop().unwrap_or(zero);
                    c.o.pop();
                    c.i[0] = in_tangent;
                    c.closed = true;
                }
            }
            if c.v.len() > 1 {
                out.push(c);
            }
        }
    };
    let rel = |p: Point, to: Point| Point::new(p.x - to.x, p.y - to.y);
    for verb in path.verbs() {
        match *verb {
            PathVerb::MoveTo(p) => {
                finish(current.take(), &mut out);
                current = Some(Contour {
                    v: vec![p],
                    i: vec![zero],
                    o: vec![zero],
                    closed: false,
                });
            }
            PathVerb::LineTo(p) => {
                if let Some(c) = current.as_mut() {
                    c.v.push(p);
                    c.i.push(zero);
                    c.o.push(zero);
                }
            }
            PathVerb::QuadTo { ctrl, to } => {
                if let Some(c) = current.as_mut() {
                    let from = c.v[c.v.len() - 1];
                    // The same curve as a cubic: its handles two thirds of the way to the
                    // quadratic's control point.
                    let c1 = Point::new(
                        from.x + 2.0 / 3.0 * (ctrl.x - from.x),
                        from.y + 2.0 / 3.0 * (ctrl.y - from.y),
                    );
                    let c2 = Point::new(
                        to.x + 2.0 / 3.0 * (ctrl.x - to.x),
                        to.y + 2.0 / 3.0 * (ctrl.y - to.y),
                    );
                    let last = c.o.len() - 1;
                    c.o[last] = rel(c1, from);
                    c.v.push(to);
                    c.i.push(rel(c2, to));
                    c.o.push(zero);
                }
            }
            PathVerb::CubicTo { c1, c2, to } => {
                if let Some(c) = current.as_mut() {
                    let from = c.v[c.v.len() - 1];
                    let last = c.o.len() - 1;
                    c.o[last] = rel(c1, from);
                    c.v.push(to);
                    c.i.push(rel(c2, to));
                    c.o.push(zero);
                }
            }
            PathVerb::Close => {
                if let Some(c) = current.as_mut() {
                    c.closed = true;
                }
            }
        }
    }
    finish(current, &mut out);
    let xy = |points: &[Point]| -> Vec<Value> {
        points
            .iter()
            .map(|p| json!([f64::from(p.x), f64::from(p.y)]))
            .collect()
    };
    out.iter()
        .map(|c| json!({"c": c.closed, "v": xy(&c.v), "i": xy(&c.i), "o": xy(&c.o)}))
        .collect()
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **A Lottie file brought to the form velato reads**, before velato sees it.
//!
//! velato reads the format as Bodymovin 5.5 and later write it. Files written before — and a
//! good share of the animations in circulation were — differ in ways that are mechanical to
//! undo: properties without their `"a"` flag, keyframes that carry their end value (`"e"`)
//! and leave the last keyframe a bare time. Some features velato does not handle at all, and a
//! few of those it does not refuse either: it panics on them, which in an application built
//! to abort on a panic is the application gone. Those are repaired where a meaning survives —
//! a missing rotation is no rotation, an unanimated split position is a position, an
//! unsupported blend is the normal one — and refused with an error where it does not.
//!
//! What is dropped or changed is named, for [`Animation::unsupported`](crate::Animation::unsupported).

use serde_json::{json, Map, Value};

/// Rewrites `root`, a parsed Lottie file, into the form velato reads. `notes` collects what
/// was dropped or changed; an error is what cannot be read at all.
pub(crate) fn normalize(root: &mut Value, notes: &mut Vec<&'static str>) -> Result<(), String> {
    properties(root);
    let Some(root) = root.as_object_mut() else {
        return Err("not a Lottie animation: the file is not a JSON object".to_string());
    };
    // The fonts text layers name.
    let fonts = root
        .get("fonts")
        .and_then(|f| f.get("list"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(Value::Array(layers)) = root.get_mut("layers") {
        normalize_layers(layers, &fonts, notes)?;
    }
    if let Some(Value::Array(assets)) = root.get_mut("assets") {
        for asset in assets {
            if let Some(Value::Array(layers)) = asset.get_mut("layers") {
                normalize_layers(layers, &fonts, notes)?;
            }
        }
    }
    Ok(())
}

fn note(notes: &mut Vec<&'static str>, what: &'static str) {
    if !notes.contains(&what) {
        notes.push(what);
    }
}

/// Every animatable property in the tree, given its `"a"` flag and modern keyframes.
///
/// A property is an object with a `"k"` and no `"ty"` (shape items have one): its `"k"` is a
/// number, an array of numbers, a Bézier (an object with `"v"`), or an array of keyframes
/// (objects with `"t"`). A gradient's `"g"` holds its property under `"k"` as an object, and is
/// left alone: its inner property is reached by the walk.
fn properties(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if !map.contains_key("ty") {
                if let Some(k) = map.get("k") {
                    let keyframes = is_keyframes(k);
                    let static_value = !keyframes
                        && (k.is_number()
                            || k.as_array().is_some_and(|a| a.iter().all(Value::is_number))
                            || k.as_object().is_some_and(|o| o.contains_key("v")));
                    if keyframes || static_value {
                        map.entry("a")
                            .or_insert(json!(if keyframes { 1 } else { 0 }));
                    }
                    if keyframes {
                        if let Some(Value::Array(frames)) = map.get_mut("k") {
                            modern_keyframes(frames);
                        }
                    }
                }
            }
            for child in map.values_mut() {
                properties(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(properties),
        _ => {}
    }
}

fn is_keyframes(k: &Value) -> bool {
    k.as_array()
        .and_then(|a| a.first())
        .is_some_and(|first| first.as_object().is_some_and(|o| o.contains_key("t")))
}

/// Old keyframes as modern ones: each keyframe's start value (`"s"`) is the previous one's end
/// (`"e"`) where it has none — the last keyframe of an old file is a bare time.
fn modern_keyframes(frames: &mut [Value]) {
    for i in 1..frames.len() {
        let missing = frames[i].get("s").is_none();
        if missing {
            if let Some(end) = frames[i - 1].get("e").cloned() {
                if let Some(frame) = frames[i].as_object_mut() {
                    frame.insert("s".to_string(), end);
                }
            }
        }
    }
}

fn normalize_layers(
    layers: &mut Vec<Value>,
    fonts: &[Value],
    notes: &mut Vec<&'static str>,
) -> Result<(), String> {
    // Text layers (type 5): velato has none, and refuses the whole file for one. Each
    // becomes the shape layer that draws its words; one with nothing to draw goes.
    let before = layers.len();
    layers.retain_mut(|layer| match layer.as_object_mut() {
        Some(layer) if layer.get("ty").and_then(Value::as_u64) == Some(5) => {
            crate::text::text_as_shape(layer, fonts, notes)
        }
        _ => true,
    });
    if layers.len() != before {
        note(notes, "text");
    }
    for layer in layers.iter_mut() {
        let Some(layer) = layer.as_object_mut() else {
            continue;
        };
        // A solid layer (type 1) is a rectangle of a colour: velato reads it and draws
        // nothing, so it becomes the shape layer that draws it.
        if layer.get("ty").and_then(Value::as_u64) == Some(1) {
            solid_as_shape(layer);
        }
        // The blends velato panics on: Add (16) and Hard Mix (17).
        if matches!(layer.get("bm").and_then(Value::as_u64), Some(16 | 17)) {
            layer.insert("bm".to_string(), json!(0));
            note(notes, "blend mode add or hard mix");
        }
        if let Some(Value::Object(ks)) = layer.get_mut("ks") {
            transform(ks, notes, true)?;
        }
        masks(layer, notes);
        if let Some(Value::Array(shapes)) = layer.get_mut("shapes") {
            normalize_shapes(shapes, notes)?;
        }
    }
    Ok(())
}

/// A solid layer as a shape layer: a `sw` × `sh` rectangle from the layer's origin, filled
/// with `sc` (`#rrggbb`).
fn solid_as_shape(layer: &mut Map<String, Value>) {
    let size = |key: &str| layer.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    let (w, h) = (size("sw"), size("sh"));
    let hex = layer
        .get("sc")
        .and_then(Value::as_str)
        .unwrap_or("#000000")
        .to_string();
    let channel = |at: usize| {
        hex.trim_start_matches('#')
            .get(at..at + 2)
            .and_then(|c| u8::from_str_radix(c, 16).ok())
            .map_or(0.0, |c| f64::from(c) / 255.0)
    };
    let fixed = |k: Value| json!({"a": 0, "k": k});
    layer.insert("ty".to_string(), json!(4));
    layer.insert(
        "shapes".to_string(),
        json!([{"ty": "gr", "nm": "solid", "it": [
            {"ty": "rc", "d": 1, "p": fixed(json!([w / 2.0, h / 2.0])),
             "s": fixed(json!([w, h])), "r": fixed(json!(0))},
            {"ty": "fl", "c": fixed(json!([channel(0), channel(2), channel(4), 1])),
             "o": fixed(json!(100)), "r": 1},
            {"ty": "tr", "p": fixed(json!([0, 0])), "a": fixed(json!([0, 0])),
             "s": fixed(json!([100, 100])), "r": fixed(json!(0)), "o": fixed(json!(100))}
        ]}]),
    );
}

fn normalize_shapes(shapes: &mut Vec<Value>, notes: &mut Vec<&'static str>) -> Result<(), String> {
    // A path with no vertices panics when it is drawn: it draws nothing anyway.
    shapes.retain(|shape| !empty_path(shape));
    for shape in shapes.iter_mut() {
        let Some(shape) = shape.as_object_mut() else {
            continue;
        };
        match shape.get("ty").and_then(Value::as_str) {
            Some("gr") => {
                if let Some(Value::Array(items)) = shape.get_mut("it") {
                    normalize_shapes(items, notes)?;
                }
            }
            Some("tr") => transform(shape, notes, false)?,
            Some(kind @ ("fl" | "gf" | "gs")) => {
                // velato fills every shape non-zero, whatever its rule (`"r"`, 2 for even-odd).
                if kind != "gs" && shape.get("r").and_then(Value::as_u64) == Some(2) {
                    note(notes, "even-odd fill rule");
                }
                if kind != "fl" {
                    gradient_opacity(shape);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// What velato does not draw of a layer's masks (`"masksProperties"`): it clips the layer to
/// each mask's path in turn, so one added mask, and masks that intersect, are drawn as the file
/// means; masks that add up, subtract, are inverted, faded or expanded are not.
fn masks(layer: &Map<String, Value>, notes: &mut Vec<&'static str>) {
    let Some(Value::Array(masks)) = layer.get("masksProperties") else {
        return;
    };
    let mut added = 0;
    for mask in masks {
        let mode = mask.get("mode").and_then(Value::as_str).unwrap_or("a");
        match mode {
            "a" => added += 1,
            "i" => {}
            _ => note(notes, "mask mode"),
        }
        if mask.get("inv").and_then(Value::as_bool) == Some(true) {
            note(notes, "inverted mask");
        }
        let fixed_at = |key: &str, value: f64| {
            mask.get(key).and_then(|p| p.get("k")).is_none_or(|k| {
                let k = k.as_f64().or_else(|| k.as_array()?.first()?.as_f64());
                k == Some(value)
            })
        };
        if !fixed_at("o", 100.0) {
            note(notes, "mask opacity");
        }
        if !fixed_at("x", 0.0) {
            note(notes, "mask expansion");
        }
    }
    if added > 1 {
        note(notes, "mask mode");
    }
}

/// A gradient's own opacity (`"o"`), which velato does not apply, carried by its opacity stops,
/// which it does: the stops a gradient's colours (`"g"`) may end with, offset and opacity
/// pairs, are multiplied by it, or made (`0` and `1`, at that opacity) where there are none.
///
/// An animated opacity over fixed colours makes the colours animated, a keyframe at each of the
/// opacity's with its timing and easing: the stops then change as the opacity would have. Over
/// colours that are animated too, each colour keyframe takes the opacity at its time, and in
/// between the two are interpolated together, not each by its own easing.
fn gradient_opacity(shape: &mut Map<String, Value>) {
    let Some(opacity) = shape.get("o").and_then(|o| o.get("k")).cloned() else {
        return;
    };
    let count = shape
        .get("g")
        .and_then(|g| g.get("p"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let Some(colors) = shape.get_mut("g").and_then(|g| g.get_mut("k")) else {
        return;
    };
    let Some(k) = colors.get("k").cloned() else {
        return;
    };
    if is_keyframes(&opacity) {
        let frames = opacity.as_array().unwrap();
        if is_keyframes(&k) {
            let mut k = k;
            for frame in k.as_array_mut().unwrap() {
                let at = frame.get("t").and_then(Value::as_f64).unwrap_or(0.0);
                let alpha = opacity_at(frames, at) / 100.0;
                scale_keyframe(frame, count, alpha);
            }
            colors["k"] = k;
        } else {
            let Some(stops) = k.as_array() else {
                return;
            };
            let mut previous = 100.0;
            let keyframes: Vec<Value> = frames
                .iter()
                .map(|frame| {
                    let mut frame = frame.clone();
                    let value = scalar(frame.get("s")).unwrap_or(previous);
                    previous = value;
                    frame["s"] = Value::Array(scaled(stops, count, value / 100.0));
                    if let Some(end) = scalar(frame.get("e")) {
                        frame["e"] = Value::Array(scaled(stops, count, end / 100.0));
                    }
                    frame
                })
                .collect();
            colors["a"] = json!(1);
            colors["k"] = Value::Array(keyframes);
        }
    } else {
        let alpha = scalar(Some(&opacity)).unwrap_or(100.0) / 100.0;
        if alpha >= 1.0 {
            return;
        }
        let mut k = k;
        if is_keyframes(&k) {
            for frame in k.as_array_mut().unwrap() {
                scale_keyframe(frame, count, alpha);
            }
        } else if let Some(stops) = k.as_array() {
            k = Value::Array(scaled(stops, count, alpha));
        }
        colors["k"] = k;
    }
    shape.insert("o".to_string(), json!({"a": 0, "k": 100}));
}

/// A number, or the first of an array of them.
fn scalar(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    value
        .as_f64()
        .or_else(|| value.as_array()?.first()?.as_f64())
}

/// `stops` (`count` colours, then opacity pairs) with every opacity multiplied by `alpha`.
fn scaled(stops: &[Value], count: usize, alpha: f64) -> Vec<Value> {
    let mut out = stops.to_vec();
    let colours = 4 * count;
    if out.len() <= colours {
        out.extend([json!(0), json!(alpha), json!(1), json!(alpha)]);
    } else {
        for pair in out[colours..].chunks_mut(2) {
            if let [_, opacity] = pair {
                *opacity = json!(opacity.as_f64().unwrap_or(1.0) * alpha);
            }
        }
    }
    out
}

/// A colour keyframe's stops (its start, and its end where it has one) faded by `alpha`.
fn scale_keyframe(frame: &mut Value, count: usize, alpha: f64) {
    for key in ["s", "e"] {
        if let Some(Value::Array(stops)) = frame.get(key) {
            let faded = scaled(stops, count, alpha);
            frame[key] = Value::Array(faded);
        }
    }
}

/// An animated opacity's value at frame `at`, between its keyframes in a straight line (their
/// easing left out), held where a keyframe holds.
fn opacity_at(frames: &[Value], at: f64) -> f64 {
    let time = |f: &Value| f.get("t").and_then(Value::as_f64).unwrap_or(0.0);
    let mut previous: Option<(f64, f64, bool)> = None;
    for frame in frames {
        let t = time(frame);
        let value = scalar(frame.get("s"))
            .or(previous.map(|p| p.1))
            .unwrap_or(100.0);
        if t >= at {
            return match previous {
                Some((t0, v0, hold)) if !hold && t > t0 => v0 + (value - v0) * (at - t0) / (t - t0),
                Some((_, v0, _)) => v0,
                None => value,
            };
        }
        let hold = frame.get("h").and_then(Value::as_u64) == Some(1);
        previous = Some((t, value, hold));
    }
    previous.map_or(100.0, |p| p.1)
}

/// Whether `shape` is a path (`"sh"`) whose Bézier — or any keyframe's — has no vertex.
fn empty_path(shape: &Value) -> bool {
    if shape.get("ty").and_then(Value::as_str) != Some("sh") {
        return false;
    }
    let Some(k) = shape.get("ks").and_then(|ks| ks.get("k")) else {
        return false;
    };
    let empty = |bezier: &Value| {
        bezier
            .get("v")
            .and_then(Value::as_array)
            .is_some_and(|v| v.is_empty())
    };
    if is_keyframes(k) {
        k.as_array().unwrap().iter().any(|frame| {
            frame
                .get("s")
                .and_then(Value::as_array)
                .is_some_and(|s| s.iter().any(empty))
        })
    } else {
        empty(k)
    }
}

/// A layer's (`"ks"`) or a group's (`"tr"`) transform, in the form velato does not panic on.
fn transform(
    t: &mut Map<String, Value>,
    notes: &mut Vec<&'static str>,
    layer: bool,
) -> Result<(), String> {
    // Rotation: a 3D layer has `rx`, `ry` and `rz` and no `r`; the turn in the plane is `rz`.
    // velato panics on a rotation that is missing or split.
    let split_rotation = t.get("r").is_some_and(|r| r.get("x").is_some());
    if !t.contains_key("r") || split_rotation {
        let r = t
            .get("rz")
            .cloned()
            .unwrap_or_else(|| json!({"a": 0, "k": 0}));
        if t.contains_key("rx") || t.contains_key("ry") || split_rotation {
            note(notes, "3D rotation");
        }
        t.insert("r".to_string(), r);
    }
    // No position at all (`"ks": {}`): the origin, where velato refuses the file.
    t.entry("p")
        .or_insert_with(|| json!({"a": 0, "k": [0, 0, 0]}));
    // Split position: a group's (velato panics on it), and a layer's whose parts velato cannot
    // read. Unanimated, it is one position; animated, it is refused.
    if let Some(p) = t.get("p") {
        if p.get("s").and_then(Value::as_bool) == Some(true) || p.get("x").is_some() {
            let part = |axis: &str| -> Option<f64> {
                let k = p.get(axis)?.get("k")?;
                k.as_f64()
                    .or_else(|| k.as_array().and_then(|a| a.first()).and_then(Value::as_f64))
            };
            let animated = ["x", "y"].iter().any(|axis| {
                p.get(*axis)
                    .and_then(|v| v.get("k"))
                    .is_some_and(is_keyframes)
            });
            match (part("x"), part("y"), animated) {
                (Some(x), Some(y), false) => {
                    t.insert("p".to_string(), json!({"a": 0, "k": [x, y, 0]}));
                }
                _ if layer => {
                    // velato reads a layer's split position itself when its parts are well
                    // formed; leave it to it.
                }
                _ => {
                    return Err(
                        "a shape group's position is animated per axis, which is not supported"
                            .to_string(),
                    )
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normalized(source: Value) -> (Value, Vec<&'static str>) {
        let mut value = source;
        let mut notes = Vec::new();
        normalize(&mut value, &mut notes).expect("normalizes");
        (value, notes)
    }

    #[test]
    fn an_old_property_gets_its_animated_flag() {
        let (v, _) =
            normalized(json!({"layers":[{"ty":4,"ks":{"o":{"k":100},"p":{"k":[1,2,0]}}}]}));
        assert_eq!(v["layers"][0]["ks"]["o"]["a"], json!(0));
        assert_eq!(v["layers"][0]["ks"]["p"]["a"], json!(0));
    }

    #[test]
    fn old_keyframes_take_their_start_from_the_previous_end() {
        let (v, _) = normalized(json!({"layers":[{"ty":4,"ks":{"o":{"k":[
            {"t":0,"s":[0],"e":[100]},{"t":30}
        ]}}}]}));
        let o = &v["layers"][0]["ks"]["o"];
        assert_eq!(o["a"], json!(1));
        assert_eq!(o["k"][1]["s"], json!([100]));
    }

    #[test]
    fn a_missing_rotation_is_the_layers_turn_in_the_plane() {
        let (v, notes) = normalized(
            json!({"layers":[{"ty":4,"ks":{"rz":{"a":0,"k":45},"rx":{"a":0,"k":0}}},
                                                     {"ty":4,"ks":{}}]}),
        );
        assert_eq!(v["layers"][0]["ks"]["r"]["k"], json!(45));
        assert_eq!(v["layers"][1]["ks"]["r"]["k"], json!(0));
        assert_eq!(notes, vec!["3D rotation"]);
    }

    #[test]
    fn a_still_split_position_is_one_position_and_an_animated_one_is_refused() {
        let (v, _) = normalized(json!({"layers":[{"ty":4,"ks":{"r":{"a":0,"k":0}},"shapes":[
            {"ty":"tr","r":{"a":0,"k":0},"p":{"s":true,"x":{"a":0,"k":10},"y":{"a":0,"k":20}}}
        ]}]}));
        assert_eq!(
            v["layers"][0]["shapes"][0]["p"]["k"],
            json!([10.0, 20.0, 0])
        );
        let mut animated = json!({"layers":[{"ty":4,"ks":{"r":{"a":0,"k":0}},"shapes":[
            {"ty":"tr","r":{"a":0,"k":0},"p":{"s":true,"x":{"a":1,"k":[{"t":0,"s":[0]},{"t":9,"s":[5]}]},
             "y":{"a":0,"k":20}}}
        ]}]});
        assert!(normalize(&mut animated, &mut Vec::new()).is_err());
    }

    #[test]
    fn a_solid_layer_becomes_the_rectangle_it_is() {
        let (v, _) =
            normalized(json!({"layers":[{"ty":1,"sc":"#ff8000","sw":200,"sh":100,"ks":{}}]}));
        let layer = &v["layers"][0];
        assert_eq!(layer["ty"], json!(4));
        let items = &layer["shapes"][0]["it"];
        assert_eq!(items[0]["s"]["k"], json!([200.0, 100.0]));
        assert_eq!(items[0]["p"]["k"], json!([100.0, 50.0]));
        assert_eq!(items[1]["c"]["k"], json!([1.0, 128.0 / 255.0, 0.0, 1]));
        assert_eq!(
            layer["ks"]["p"]["k"],
            json!([0, 0, 0]),
            "no position: the origin"
        );
    }

    #[test]
    fn text_layers_unsupported_blends_and_empty_paths_go() {
        let (v, notes) = normalized(json!({"layers":[
            {"ty":5,"ks":{}},
            {"ty":4,"bm":16,"ks":{"r":{"a":0,"k":0}},"shapes":[
                {"ty":"sh","ks":{"a":0,"k":{"i":[],"o":[],"v":[],"c":false}}},
                {"ty":"rc"}
            ]}
        ]}));
        let layers = v["layers"].as_array().unwrap();
        assert_eq!(layers.len(), 1, "the text layer is gone");
        assert_eq!(layers[0]["bm"], json!(0));
        assert_eq!(
            layers[0]["shapes"].as_array().unwrap().len(),
            1,
            "the empty path is gone"
        );
        assert!(notes.contains(&"text") && notes.contains(&"blend mode add or hard mix"));
    }

    fn gradient(o: Value, k: Value) -> Value {
        let (v, _) = normalized(json!({"layers":[{"ty":4,"ks":{},"shapes":[
            {"ty":"gf","r":1,"o":o,"g":{"p":2,"k":k}}
        ]}]}));
        v["layers"][0]["shapes"][0].clone()
    }

    #[test]
    fn a_gradients_opacity_becomes_its_opacity_stops() {
        // No opacity stops: two are made, at the gradient's opacity.
        let g = gradient(json!({"a":0,"k":50}), json!({"a":0,"k":[0,0,0,0,1,1,1,1]}));
        assert_eq!(
            g["g"]["k"]["k"],
            json!([0, 0, 0, 0, 1, 1, 1, 1, 0, 0.5, 1, 0.5])
        );
        assert_eq!(
            g["o"],
            json!({"a":0,"k":100}),
            "the opacity is now in the stops"
        );

        // Opacity stops already there are multiplied.
        let g = gradient(
            json!({"a":0,"k":50}),
            json!({"a":0,"k":[0,0,0,0,1,1,1,1,0,1,1,0.5]}),
        );
        assert_eq!(
            g["g"]["k"]["k"],
            json!([0, 0, 0, 0, 1, 1, 1, 1, 0, 0.5, 1, 0.25])
        );

        // Opaque: nothing changes.
        let g = gradient(json!({"a":0,"k":100}), json!({"a":0,"k":[0,0,0,0,1,1,1,1]}));
        assert_eq!(g["g"]["k"]["k"], json!([0, 0, 0, 0, 1, 1, 1, 1]));
    }

    #[test]
    fn an_animated_gradient_opacity_animates_the_stops() {
        // Over fixed colours: a colour keyframe per opacity keyframe, same timing.
        let g = gradient(
            json!({"a":1,"k":[{"t":0,"s":[0],"o":{"x":[0.3],"y":[0]},"i":{"x":[0.7],"y":[1]}},{"t":10,"s":[100]}]}),
            json!({"a":0,"k":[0,0,0,0,1,1,1,1]}),
        );
        let frames = &g["g"]["k"];
        assert_eq!(frames["a"], json!(1));
        assert_eq!(frames["k"][0]["t"], json!(0));
        assert_eq!(
            frames["k"][0]["s"],
            json!([0, 0, 0, 0, 1, 1, 1, 1, 0, 0.0, 1, 0.0])
        );
        assert_eq!(frames["k"][0]["o"]["x"], json!([0.3]), "the easing is kept");
        assert_eq!(
            frames["k"][1]["s"],
            json!([0, 0, 0, 0, 1, 1, 1, 1, 0, 1.0, 1, 1.0])
        );

        // Over animated colours: each colour keyframe takes the opacity at its time.
        let g = gradient(
            json!({"a":1,"k":[{"t":0,"s":[0]},{"t":10,"s":[100]}]}),
            json!({"a":1,"k":[
                {"t":5,"s":[0,0,0,0,1,1,1,1]},
                {"t":20,"s":[0,1,1,1,1,0,0,0]}
            ]}),
        );
        let frames = &g["g"]["k"]["k"];
        assert_eq!(
            frames[0]["s"],
            json!([0, 0, 0, 0, 1, 1, 1, 1, 0, 0.5, 1, 0.5])
        );
        assert_eq!(
            frames[1]["s"],
            json!([0, 1, 1, 1, 1, 0, 0, 0, 0, 1.0, 1, 1.0])
        );
    }

    #[test]
    fn an_animated_opacity_is_read_between_its_keyframes() {
        let frames = [
            json!({"t":0,"s":[0]}),
            json!({"t":10,"s":[100],"h":1}),
            json!({"t":20,"s":[0]}),
        ];
        assert_eq!(opacity_at(&frames, -5.0), 0.0);
        assert_eq!(opacity_at(&frames, 5.0), 50.0);
        assert_eq!(opacity_at(&frames, 15.0), 100.0, "held");
        assert_eq!(opacity_at(&frames, 30.0), 0.0);
    }

    #[test]
    fn fill_rules_and_masks_velato_ignores_are_named() {
        let (_, notes) = normalized(json!({"layers":[{"ty":4,"ks":{},
            "masksProperties":[
                {"mode":"a","inv":false,"o":{"a":0,"k":100},"x":{"a":0,"k":0}},
                {"mode":"i"}
            ],
            "shapes":[{"ty":"fl","r":1},{"ty":"gs"}]}]}));
        assert!(notes.is_empty(), "{notes:?}");

        let (_, notes) = normalized(json!({"layers":[{"ty":4,"ks":{},
            "masksProperties":[
                {"mode":"s","inv":true,"o":{"a":0,"k":50},"x":{"a":0,"k":4}}
            ],
            "shapes":[{"ty":"fl","r":2}]}]}));
        for note in [
            "even-odd fill rule",
            "mask mode",
            "inverted mask",
            "mask opacity",
            "mask expansion",
        ] {
            assert!(notes.contains(&note), "{note}: {notes:?}");
        }

        let (_, notes) = normalized(json!({"layers":[{"ty":4,"ks":{},
            "masksProperties":[{"mode":"a"},{"mode":"a"}]}]}));
        assert_eq!(notes, ["mask mode"], "two masks that add up");
    }
}

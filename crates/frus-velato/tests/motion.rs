// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! frus: motion that velato drew in a straight line or at a constant pace: a position along
//! its keyframes' curve, and a shape at its keyframes' easing.

use std::str::FromStr;
use velato::Composition;
use velato::model::{Content, Geometry, Shape};

/// A file with one shape layer, its position `position` and its shapes `shapes`.
fn layer(position: &str, shapes: &str) -> Composition {
    let source = format!(
        r#"{{"v":"5.7.0","fr":30,"ip":0,"op":30,"w":100,"h":100,"layers":[
        {{"ty":4,"ind":1,"ip":0,"op":30,"st":0,"ks":{{"p":{position},"a":{{"a":0,"k":[0,0,0]}},
          "s":{{"a":0,"k":[100,100,100]}},"r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}}}},
          "shapes":[{shapes}]}}]}}"#
    );
    Composition::from_str(&source).expect("valid file")
}

/// Where the layer's origin is at `frame`.
fn origin(composition: &Composition, frame: f64) -> kurbo::Point {
    composition.layers[0].transform.evaluate(frame).into_owned() * kurbo::Point::ORIGIN
}

/// A linear easing.
const LINEAR: &str = r#""o":{"x":0,"y":0},"i":{"x":1,"y":1}"#;

#[test]
fn a_position_follows_its_keyframes_curve() {
    // From (0, 0) to (100, 0), leaving straight down and arriving from straight down: a U.
    let file = layer(
        &format!(
            r#"{{"a":1,"k":[{{"t":0,"s":[0,0,0],"to":[0,100,0],"ti":[0,100,0],{LINEAR}}},
                           {{"t":30,"s":[100,0,0]}}]}}"#
        ),
        "",
    );
    let start = origin(&file, 0.0);
    let middle = origin(&file, 15.0);
    let end = origin(&file, 30.0);
    assert!(start.distance(kurbo::Point::new(0.0, 0.0)) < 1e-6);
    assert!(end.distance(kurbo::Point::new(100.0, 0.0)) < 1e-6);
    // The curve's lowest point, half way along it: x 50, y three quarters of the handles.
    assert!((middle.x - 50.0).abs() < 0.5, "{middle:?}");
    assert!((middle.y - 75.0).abs() < 0.5, "{middle:?}");
}

#[test]
fn a_position_moves_along_its_curve_at_the_eased_pace() {
    // A straight line with handles bunched at its start: by parameter, the point would rush to
    // the far end; by length, a linear easing keeps an even pace, as the reference player does.
    let file = layer(
        &format!(
            r#"{{"a":1,"k":[{{"t":0,"s":[0,0,0],"to":[0,0,0],"ti":[-90,0,0],{LINEAR}}},
                           {{"t":30,"s":[100,0,0]}}]}}"#
        ),
        "",
    );
    for (frame, x) in [(6.0, 20.0), (15.0, 50.0), (24.0, 80.0)] {
        let at = origin(&file, frame);
        assert!(
            (at.x - x).abs() < 0.2 && at.y.abs() < 1e-6,
            "frame {frame}: {at:?}"
        );
    }
}

#[test]
fn a_position_without_tangents_moves_in_a_straight_line() {
    let file = layer(
        &format!(r#"{{"a":1,"k":[{{"t":0,"s":[0,0,0],{LINEAR}}},{{"t":30,"s":[60,30,0]}}]}}"#),
        "",
    );
    let at = origin(&file, 10.0);
    assert!(at.distance(kurbo::Point::new(20.0, 10.0)) < 1e-6, "{at:?}");
}

#[test]
fn a_shape_moves_at_its_keyframes_easing() {
    // A one-segment path whose end goes from x 0 to x 100, eased in hard: at a third of the
    // time an ease-in has covered far less than a third of the way.
    let path = |x: u32| {
        format!(r#"{{"i":[[0,0],[0,0]],"o":[[0,0],[0,0]],"v":[[0,0],[{x},0]],"c":false}}"#)
    };
    let file = layer(
        r#"{"a":0,"k":[0,0,0]}"#,
        &format!(
            r#"{{"ty":"sh","ks":{{"a":1,"k":[
                {{"t":0,"s":[{}],"o":{{"x":0.9,"y":0}},"i":{{"x":1,"y":1}}}},
                {{"t":30,"s":[{}]}}]}}}},
               {{"ty":"fl","c":{{"a":0,"k":[0,0,0,1]}},"o":{{"a":0,"k":100}}}}"#,
            path(0),
            path(100)
        ),
    );
    let Content::Shape(shapes) = &file.layers[0].content else {
        panic!("a shape layer");
    };
    let spline = shapes
        .iter()
        .find_map(|shape| match shape {
            Shape::Geometry(geometry @ Geometry::Spline(_)) => Some(geometry),
            Shape::Group(inner, _) => inner.iter().find_map(|s| match s {
                Shape::Geometry(geometry @ Geometry::Spline(_)) => Some(geometry),
                _ => None,
            }),
            _ => None,
        })
        .expect("the path");
    let mut elements = Vec::new();
    spline.evaluate(10.0, &mut elements);
    let end = elements
        .iter()
        .filter_map(|el| match el {
            kurbo::PathEl::LineTo(p) | kurbo::PathEl::CurveTo(_, _, p) => Some(*p),
            _ => None,
        })
        .next_back()
        .expect("a segment");
    assert!(
        end.x < 20.0,
        "eased in, the end is at {end:?}, not a third of the way"
    );
}

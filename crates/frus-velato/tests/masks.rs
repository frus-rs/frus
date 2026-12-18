// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! frus: what a layer's masks keep of the file, which velato dropped.

use std::str::FromStr;
use velato::Composition;
use velato::model::MaskMode;

fn masks(properties: &str) -> Vec<velato::model::Mask> {
    let path = r#"{"a":0,"k":{"i":[[0,0],[0,0],[0,0]],"o":[[0,0],[0,0],[0,0]],"v":[[0,0],[10,0],[0,10]],"c":true}}"#;
    let source = format!(
        r#"{{"v":"5.7.0","fr":30,"ip":0,"op":30,"w":100,"h":100,"layers":[
        {{"ty":4,"ind":1,"ip":0,"op":30,"st":0,"ks":{{"p":{{"a":0,"k":[0,0,0]}},"a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}},"r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}}}},"shapes":[],
          "masksProperties":[{}]}}]}}"#,
        properties.replace("PATH", path)
    );
    let composition = Composition::from_str(&source).expect("valid file");
    composition.layers[0].masks.clone()
}

#[test]
fn a_mask_keeps_its_mode_inversion_opacity_and_expansion() {
    let read = masks(
        r#"{"mode":"s","inv":true,"pt":PATH,"o":{"a":0,"k":40},"x":{"a":0,"k":-3}},
           {"pt":PATH},
           {"mode":"n","pt":PATH},
           {"mode":"i","pt":PATH}"#,
    );
    let modes: Vec<_> = read.iter().map(|m| m.mode).collect();
    assert_eq!(
        modes,
        [MaskMode::Subtract, MaskMode::Add, MaskMode::Intersect],
        "a mask without a mode adds; one whose mode is none is no mask"
    );
    assert!(read[0].inverted && !read[1].inverted);
    assert_eq!(read[0].opacity.evaluate(0.0), 40.0);
    assert_eq!(read[0].expansion.evaluate(0.0), -3.0);
    assert_eq!(read[1].opacity.evaluate(0.0), 100.0);
    assert_eq!(read[1].expansion.evaluate(0.0), 0.0);
}

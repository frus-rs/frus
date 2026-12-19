// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Compiles in the animations of the folder `LOTTIE_SAMPLES` names (every `.json` in it, in
//! the order of their names): they are other people's files, so they are not kept here.

use std::fmt::Write;

fn main() {
    println!("cargo::rerun-if-env-changed=LOTTIE_SAMPLES");
    let mut code = String::from(
        "/// The animations: name, source.\npub const SAMPLES: &[(&str, &str)] = &[\n",
    );
    if let Ok(folder) = std::env::var("LOTTIE_SAMPLES") {
        println!("cargo::rerun-if-changed={folder}");
        let mut files: Vec<_> = std::fs::read_dir(&folder)
            .expect("LOTTIE_SAMPLES: a folder")
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        for path in files {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let path = path.canonicalize().unwrap();
            writeln!(
                code,
                "    ({name:?}, include_str!({:?})),",
                path.display().to_string()
            )
            .unwrap();
        }
    } else {
        println!("cargo::warning=LOTTIE_SAMPLES is not set: the grid is empty");
    }
    code.push_str("];\n");
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("samples.rs");
    std::fs::write(out, code).unwrap();
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The application template, built into the program.
//!
//! The files live in `template/`, beside this crate's manifest, so that `cargo publish` ships
//! them inside `frus-cli` and `cargo install` builds them in: a `frus` installed from crates.io
//! needs no checkout and no network to create an application. A test compares this list with
//! the directory, so a file added to one and not the other fails the build's tests.

/// One file of the template: its path inside the template, with `/` separators and the
/// template syntax still in it, and its bytes.
pub struct TemplateFile {
    pub path: &'static str,
    pub bytes: &'static [u8],
}

macro_rules! files {
    ($dir:literal: $($path:literal),* $(,)?) => {
        &[$(TemplateFile {
            path: $path,
            bytes: include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $dir, "/", $path)),
        }),*]
    };
}

/// Every file of the template, in byte order of their paths.
pub static FILES: &[TemplateFile] = files!["template":
    ".github/workflows/ci.yml",
    ".github/workflows/release.yml",
    ".gitignore",
    ".mcp.json",
    "Cargo.toml.liquid",
    "README.md",
    "cargo-generate.toml",
    "res/mipmap-hdpi/ic_launcher.png",
    "res/mipmap-mdpi/ic_launcher.png",
    "res/mipmap-xhdpi/ic_launcher.png",
    "res/mipmap-xxhdpi/ic_launcher.png",
    "res/mipmap-xxxhdpi/ic_launcher.png",
    "res/values/styles.xml",
    "src/bin/{{project-name}}.rs",
    "src/counter.rs",
    "src/lib.rs",
    "tests/counter_test.rs",
    "web/index.html",
];

/// `frus create --template package`: a library of widgets for frus applications (milestone 791).
pub static PACKAGE_FILES: &[TemplateFile] = files!["template-package":
    ".gitignore",
    "Cargo.toml.liquid",
    "README.md",
    "examples/gallery.rs",
    "src/lib.rs",
    "tests/tag_test.rs",
];

/// `frus create --template plugin`: something the platform does, called from Rust by name, with
/// a side on each of the six platforms (milestones 791, 863), declared once (milestone 864): a
/// battery plugin.
pub static PLUGIN_FILES: &[TemplateFile] = files!["template-plugin":
    ".gitignore",
    "Cargo.toml.liquid",
    "README.md",
    "android/java/{{org_path}}/{{crate_name}}/{{ClassName}}Android.java",
    "android/java/{{org_path}}/{{crate_name}}/{{ClassName}}Api.java",
    "apple/{{ClassName}}Api.swift",
    "apple/{{ClassName}}Apple.swift",
    "examples/demo.rs",
    "src/desktop.rs",
    "src/lib.rs",
    "src/linux.rs",
    "src/windows.rs",
    "tests/plugin_test.rs",
    "tests/this_computer_test.rs",
    "web/{{ClassName}}Api.d.ts",
    "web/{{crate_name}}.js",
];

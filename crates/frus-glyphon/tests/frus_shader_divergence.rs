// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Guard for the one frus divergence from upstream glyphon 0.12.0 (audit T-62).
//!
//! `frus-glyphon` is a copy of glyphon changed in exactly one place (its README): the fragment
//! stage reads a struct of its own (`FragmentInput`) instead of the vertex output, because
//! reusing the vertex output carried `@invariant` into the fragment shader, which the GLSL/GLES
//! backend emits as `invariant gl_FragCoord;` — rejected by OpenGL ES, so no text drew where frus
//! needs GLES (the Android emulator, devices without Vulkan). An upgrade that re-applies the fork
//! and misses this would compile and run on Vulkan while blanking every GLES device. This test
//! pins the change in the embedded shader source so that silent revert fails here.

const SHADER: &str = include_str!("../src/shader.wgsl");

#[test]
fn the_fragment_stage_reads_its_own_struct_without_invariant() {
    // The divergence is marked, so it is not mistaken for an accident on the next upgrade.
    assert!(
        SHADER.contains("frus:"),
        "the shader lost its `frus:` marker — the one documented change may have been dropped"
    );

    // The fragment stage must read `FragmentInput`, a struct of its own — not the vertex output.
    assert!(
        SHADER.contains("struct FragmentInput"),
        "the fragment stage no longer has its own input struct; reusing the vertex output \
         carries @invariant into the fragment shader and GLES refuses it (blank text on GLES)"
    );
    assert!(
        SHADER.contains("fn fs_main(in_frag: FragmentInput)"),
        "fs_main no longer reads FragmentInput — it likely reverted to the vertex output"
    );

    // And that struct must not carry @invariant (the whole point of splitting it out).
    let frag = SHADER
        .split_once("struct FragmentInput")
        .and_then(|(_, rest)| rest.split_once('}'))
        .map(|(body, _)| body)
        .expect("the FragmentInput struct");
    assert!(
        !frag.contains("@invariant"),
        "FragmentInput carries @invariant — GLES will reject the fragment shader"
    );
}

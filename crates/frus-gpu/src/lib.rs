// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus-gpu` — the GPU context and the 2D rendering engine.
//!
//! This crate depends on no windowing library: it is handed a
//! [`wgpu::SurfaceTarget`] by the platform layer — `frus-shell`, say — and takes
//! care of everything else: device, queue, pipeline, presentation.
//!
//! What is to be drawn is described in a [`Scene`] — coloured [`Rect`]s and the
//! rest — which is then handed to [`Renderer::render`].

#![deny(missing_docs)]

// The README's example is compiled and run by `cargo test --doc`, so it cannot rot.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

// Re-exported so the layers above can handle wgpu types without depending on `wgpu`
// directly.
pub use wgpu;

mod batch;
mod compositor;
mod compression;
mod custom;
// External texture frames (milestone 793).
mod external;
mod filter;
mod gpu_timer;
// Hardware buffer frames imported without a copy (milestone 800).
#[cfg(all(target_os = "android", feature = "hardware-buffers"))]
mod hardware;
mod image;
// What transformed layers cost, measured on the machine's GPU (milestone 850).
#[cfg(test)]
mod layer_bench;
mod mesh;
mod mipmap;
// Why no GPU could be reached (milestone 769): said on Android, tested everywhere.
#[cfg(any(target_os = "android", test))]
mod no_gpu;
mod offscreen;
mod painter;
mod path;
mod pipeline_cache;
// At what scale a transformed layer is drawn, and when it gets a mip chain (milestone 850).
mod raster;
mod renderer;
mod text;
// The web: which GPU interface a page draws through (milestone 745). Tested on every host.
#[cfg(any(target_arch = "wasm32", test))]
mod web_backend;

/// How many draw calls a scene's rectangles, images and paths will cost.
///
/// The renderer draws them interleaved, in the scene's order wherever they cover one
/// another, and batched wherever they do not — so this number says how well a screen
/// batches. A frame of real interface should be a handful; one draw call per widget
/// means something is breaking every batch, and that is worth noticing before a
/// device does. Text and layers are not counted: they have passes of their own.
pub fn draw_calls(scene: &Scene) -> usize {
    batch::plan(scene).len()
}

// The data types — geometry, colour, scene — come from the shared foundation.
pub use compression::{texture_compression, TextureCompression};
pub use custom::{
    GpuCallback, GpuPassContext, PassState, PassTargets, GPU_PASS_DEPTH_FORMAT, GPU_PASS_FORMAT,
};
pub use frus_core::{Color, Rect, Scene};
pub use offscreen::{render_offscreen, render_offscreen_frames, OffscreenFrame};
pub use pipeline_cache::set_pipeline_cache_dir;
pub use renderer::{backdrop, RenderOutcome, RenderTimings, Renderer, StartupTimes, WindowSurface};

/// **The GPU memory a renderer holds** (milestone 796): what a page leaves behind it, made
/// visible so that it cannot grow unseen. See [`Renderer::gpu_memory`].
///
/// ```
/// let memory = frus_gpu::GpuMemory::default();
/// assert_eq!(memory.megabytes(), 0.0);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuMemory {
    /// The textures the renderer keeps from one frame to the next: layers kept as they
    /// were drawn, multisampled targets, images, glyph atlases, GPU passes' pictures.
    pub textures: u32,
    /// What those textures take, in bytes. A multisampled target the GPU keeps in its tile
    /// memory (a phone's) takes nothing and counts for nothing.
    pub bytes: u64,
}

impl GpuMemory {
    /// [`bytes`](Self::bytes) in mebibytes.
    pub fn megabytes(&self) -> f32 {
        self.bytes as f32 / (1024.0 * 1024.0)
    }
}

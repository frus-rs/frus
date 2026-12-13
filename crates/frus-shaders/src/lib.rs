// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus-shaders` — custom fragment shaders and a GPU pass, as an application uses them
//! (milestone 792):
//!
//! - an [`AnimatedShader`] painting a plasma, its clock running while it plays;
//! - a [`ShaderMask`] running a shimmer across a title;
//! - a [`GpuPass`] drawing a turning triangle with its own wgpu pipeline;
//! - "3D in a list": a lit cube turning in a [`GpuPass`] with a depth buffer and 4×
//!   multisampling, one row of a scrolling list among ordinary widgets (milestone 844).
//!
//! "Full screen" shows the plasma alone, over the whole window: a tap stops or starts it.
//! That is the page the frame times and the idle CPU of the milestone were measured on.
//!
//! Run it with `frus run` in `crates/frus-shaders`.

#![deny(missing_docs)]

mod cube;

pub use cube::CUBE;

use frus::wgpu;
use frus::{
    button, column, text, Align, AnimatedShader, BlendMode, ClipRRect, Color, Container, Flex,
    FrusApp, GestureDetector, GpuPass, GpuPassContext, Justify, LayoutBuilder, MediaQuery,
    SafeArea, Shader, ShaderMask, SingleChildScrollView, Size, State, StateContext, StatefulWidget,
    Variant, Widget, Wrap,
};

/// The plasma: three waves, mixed between two colours the application sets.
pub const PLASMA: &str = include_str!("plasma.wgsl");

/// A bright band running across what it masks.
pub const SHIMMER: &str = include_str!("shimmer.wgsl");

/// The triangle the GPU pass draws, turned by a uniform.
const TRIANGLE: &str = include_str!("triangle.wgsl");

/// The page.
#[derive(Clone)]
struct Gallery;

/// What the page keeps between rebuilds.
#[derive(Default)]
struct GalleryState {
    /// The plasma alone over the whole window.
    full_screen: bool,
    /// The 3D page: a cube among the rows of a list.
    cube: bool,
    /// Whether the clocks are stopped.
    paused: bool,
}

impl StatefulWidget for Gallery {
    type State = GalleryState;

    fn create_state(&self) -> GalleryState {
        GalleryState::default()
    }
}

/// The plasma's paint: compiled once, its colours set by name.
fn plasma() -> AnimatedShader {
    let shader = Shader::from_wgsl(PLASMA).unwrap_or_else(Shader::placeholder);
    AnimatedShader::new(
        shader
            .paint()
            .color("deep", Color::rgb8(18, 24, 80))
            .color("bright", Color::rgb8(255, 140, 60))
            .float("scale", 6.0),
    )
}

/// What the triangle pass keeps: its pipeline, and the buffer its angle is written to.
struct Triangle {
    pipeline: wgpu::RenderPipeline,
    angle: wgpu::Buffer,
    group: wgpu::BindGroup,
}

impl Triangle {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Triangle {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("triangle"),
            source: wgpu::ShaderSource::Wgsl(TRIANGLE.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("triangle"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let angle = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("triangle.angle"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("triangle.group"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: angle.as_entire_binding(),
            }],
        });
        Triangle {
            pipeline,
            angle,
            group,
        }
    }
}

/// Draws the turning triangle into the pass's picture.
fn draw_triangle(ctx: &mut GpuPassContext<'_>) {
    let aspect = ctx.width as f32 / ctx.height.max(1) as f32;
    let time = ctx.time;
    let queue = ctx.queue;
    let state = ctx.state(Triangle::new);
    queue.write_buffer(
        &state.angle,
        0,
        &[time * 1.5, aspect, 0.0, 0.0]
            .iter()
            .flat_map(|f: &f32| f.to_le_bytes())
            .collect::<Vec<u8>>(),
    );
    let (pipeline, group) = (state.pipeline.clone(), state.group.clone());
    let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("triangle"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: ctx.target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..3, 0..1);
}

impl State for GalleryState {
    type Widget = Gallery;

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let media = MediaQuery::of();
        let Size { width, height } = media.size;
        let playing = !self.paused;
        if self.full_screen {
            // The measured page: the plasma over the whole window, a tap to stop it.
            return Box::new(
                GestureDetector::new(plasma().playing(playing).size(width, height))
                    .on_tap(cx.callback(|s: &mut GalleryState| s.paused = !s.paused)),
            );
        }
        // The other pages keep clear of the system bars and a cutout: their background runs
        // under them, their content does not.
        let room = media.padding;
        let (outer_width, outer_height) = (width, height);
        let width = (width - room.left - room.right).max(1.0);
        let height = (height - room.top - room.bottom).max(1.0);
        if self.cube {
            return framed(
                cx.theme().background,
                outer_width,
                outer_height,
                cube_page(cx, width, height, playing),
            );
        }
        let shimmer = Shader::from_wgsl(SHIMMER).unwrap_or_else(Shader::placeholder);
        let title = ShaderMask::shader(shimmer.paint().color("base", Color::rgb8(150, 160, 190)))
            .blend(BlendMode::SrcIn)
            .playing(playing)
            .child(text("Custom shaders").size(36.0));
        let page = column![
            title,
            GpuPass::new(draw_triangle)
                .playing(playing)
                .size(220.0, 160.0),
            // The room left under the rest, rounded: measured, so that the buttons below
            // stay in the window however tall it is. The buttons share a line, and wrap
            // onto another on a narrow screen.
            LayoutBuilder::new(move |room: Size| {
                ClipRRect::new(16.0).child(
                    plasma()
                        .playing(playing)
                        .size(room.width.max(1.0), room.height.max(1.0)),
                )
            })
            .width((width - 48.0).max(1.0))
            .flex(1.0),
            Wrap::new()
                .gap(8.0)
                .run_gap(8.0)
                .justify(Justify::Center)
                .width((width - 48.0).max(1.0))
                .child(
                    button(
                        if playing { "Stop" } else { "Play" },
                        cx.callback(|s: &mut GalleryState| s.paused = !s.paused),
                    )
                    .variant(Variant::Outlined)
                )
                .child(
                    button(
                        "Full screen",
                        cx.callback(|s: &mut GalleryState| s.full_screen = true),
                    )
                    .variant(Variant::Filled),
                )
                .child(
                    button(
                        "3D in a list",
                        cx.callback(|s: &mut GalleryState| s.cube = true),
                    )
                    .variant(Variant::Outlined),
                ),
        ]
        .gap(16.0)
        .padding(24.0)
        .align(Align::Center)
        .width(width)
        .height(height);
        framed(cx.theme().background, outer_width, outer_height, page)
    }
}

/// A page: `background` over the whole window, `content` inside its safe area.
fn framed(
    background: Color,
    width: f32,
    height: f32,
    content: impl Widget + 'static,
) -> Box<dyn Widget> {
    Box::new(
        Container::new()
            .width(width)
            .height(height)
            .color(background)
            .child(SafeArea::new(content)),
    )
}

/// The 3D page: rows of text in a scrolling list, the turning cube one of them, so that it
/// scrolls, and is clipped by the list's edges, with the rest.
fn cube_page(
    cx: &StateContext<GalleryState>,
    width: f32,
    height: f32,
    playing: bool,
) -> impl Widget {
    let theme = cx.theme();
    let row = |i: usize| {
        Container::new()
            .padding(16.0)
            .color(theme.surface)
            .child(text(format!("Row {i}")).size(18.0))
    };
    let mut rows = Flex::column().gap(8.0).padding(24.0);
    for i in 1..=4 {
        rows = rows.child(row(i));
    }
    rows = rows.child(cube::cube(playing).size((width - 48.0).clamp(120.0, 480.0), 260.0));
    for i in 5..=16 {
        rows = rows.child(row(i));
    }
    let list = SingleChildScrollView::new()
        .width(width)
        .flex(1.0)
        .child(rows);
    let bar = column![
        button("Back", cx.callback(|s: &mut GalleryState| s.cube = false),)
            .variant(Variant::Outlined),
    ]
    .padding(12.0)
    .align(Align::Center);
    column![list, bar].width(width).height(height)
}

frus::main!({
    // Loaded before the window opens: their pipelines compile on a thread of the renderer's
    // while it starts, and the first frame finds them ready (milestone 800).
    let _ = Shader::from_wgsl(PLASMA);
    let _ = Shader::from_wgsl(SHIMMER);
    FrusApp::stateful(Gallery).title("frus — shaders")
});

#[cfg(test)]
mod tests {
    use super::*;

    /// The shaders the page ships compile, and say their uniforms.
    #[test]
    fn the_shaders_compile() {
        let plasma = Shader::from_wgsl(PLASMA).unwrap();
        let names: Vec<&str> = plasma.uniforms().iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["deep", "bright", "scale"]);
        Shader::from_wgsl(SHIMMER).unwrap();
    }
}

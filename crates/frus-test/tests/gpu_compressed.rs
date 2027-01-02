// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Compressed textures in a GPU pass** (milestone 1067), rendered: each family the GPU says it
//! reads is uploaded from its own bytes, with a second mip level, and drawn as the colours those
//! bytes mean. A GPU reads some of them and not others; what is not read is skipped.

use frus_core::{Color, Rect, Scene};
use frus_gpu::wgpu::{self, util::DeviceExt, AstcBlock, AstcChannel, TextureFormat};
use frus_gpu::{GpuCallback, TextureCompression};
use frus_test::render_scene;

/// The texture over the whole box: its first level on the left, its second on the right.
const SHOW: &str = "
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var nearest: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) v: u32) -> Out {
    let c = vec2<f32>(f32((v << 1u) & 2u), f32(v & 2u));
    var out: Out;
    out.position = vec4<f32>(c * 2.0 - 1.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return textureSampleLevel(picture, nearest, in.uv, select(0.0, 1.0, in.uv.x > 0.5));
}
";

/// One block of plain red and one of plain blue, 4×4 pixels each, as each format writes them.
fn blocks(format: TextureFormat) -> [Vec<u8>; 2] {
    match format {
        // Two 5:6:5 colours, the greater first, and every pixel the first.
        TextureFormat::Bc1RgbaUnormSrgb => [
            vec![0x00, 0xf8, 0, 0, 0, 0, 0, 0],
            vec![0x1f, 0x00, 0, 0, 0, 0, 0, 0],
        ],
        // Four bits a channel for each half, and the smallest step up from it.
        TextureFormat::Etc2Rgb8UnormSrgb => [
            vec![0xff, 0x00, 0x00, 0, 0, 0, 0, 0],
            vec![0x00, 0x00, 0xff, 0, 0, 0, 0, 0],
        ],
        // A block of one colour ("void extent"), 16 bits a channel.
        TextureFormat::Astc { .. } => {
            let block = |rgba: [u8; 4]| {
                let mut bytes = vec![0xfc, 0xfd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
                bytes.extend(rgba.iter().flat_map(|channel| [*channel; 2]));
                bytes
            };
            [block([255, 0, 0, 255]), block([0, 0, 255, 255])]
        }
        other => panic!("no blocks of {other:?}"),
    }
}

/// An 8×8 texture of `format`, its first level red and its second (4×4) blue, drawn.
fn draw(format: TextureFormat) -> Option<frus_test::Snapshot> {
    let callback = GpuCallback::new(move |ctx| {
        assert!(ctx.compression().supports(format));
        let [red, blue] = blocks(format);
        let levels = [red.repeat(4), blue].concat();
        let texture = ctx.device.create_texture_with_data(
            ctx.queue,
            &wgpu::TextureDescriptor {
                label: Some("compressed"),
                size: wgpu::Extent3d {
                    width: 8,
                    height: 8,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 2,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &levels,
        );
        let module = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("compressed"),
                source: wgpu::ShaderSource::Wgsl(SHOW.into()),
            });
        let pipeline = ctx
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("compressed"),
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
                    targets: &[Some(ctx.targets.color_target())],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: ctx.targets.multisample(),
                multiview_mask: None,
                cache: None,
            });
        let view = texture.create_view(&Default::default());
        let nearest = ctx.device.create_sampler(&Default::default());
        let bound = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&nearest),
                },
            ],
        });
        let mut pass = ctx.begin_render_pass(Some("compressed"));
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bound, &[]);
        pass.draw(0..3, 0..1);
    });
    let mut scene = Scene::new();
    callback.paint(&mut scene, Rect::new(0.0, 0.0, 40.0, 20.0), 0.0);
    render_scene(&scene, 40, 20, Color::BLACK)
}

/// What the device the tests draw with reads.
fn reads() -> Option<TextureCompression> {
    let told = std::sync::Arc::new(std::sync::Mutex::new(None));
    let tell = told.clone();
    let callback = GpuCallback::new(move |ctx| {
        *tell.lock().unwrap() = Some(ctx.compression());
    });
    let mut scene = Scene::new();
    callback.paint(&mut scene, Rect::new(0.0, 0.0, 4.0, 4.0), 0.0);
    render_scene(&scene, 4, 4, Color::BLACK)?;
    let told = *told.lock().unwrap();
    told
}

#[test]
fn what_the_gpu_reads_is_drawn_from_its_own_bytes() {
    let Some(reads) = reads() else {
        eprintln!("no GPU adapter available: test skipped");
        return;
    };
    eprintln!("this GPU reads {reads:?}");
    let astc = TextureFormat::Astc {
        block: AstcBlock::B4x4,
        channel: AstcChannel::UnormSrgb,
    };
    let formats = [
        TextureFormat::Bc1RgbaUnormSrgb,
        TextureFormat::Etc2Rgb8UnormSrgb,
        astc,
    ];
    for format in formats.into_iter().filter(|format| reads.supports(*format)) {
        let shown = draw(format).expect("a GPU answered a moment ago");
        for (x, [red, blue]) in [(5, [255, 0]), (35, [0, 255])] {
            let p = shown.pixel(x, 10);
            let near = |a: u8, b: u8| a.abs_diff(b) <= 3;
            assert!(
                near(p[0], red) && near(p[1], 0) && near(p[2], blue),
                "{format:?} at {x}: {p:?}"
            );
        }
    }
}

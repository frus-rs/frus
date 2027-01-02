// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The renderer bound to a surface (a window): it configures wgpu and delegates
//! primitive drawing to the [`Painter`].

use frus_core::Scene;

use crate::compositor::{preferred_sample_count, Painters};

/// The background colour, a midnight blue.
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.05,
    g: 0.05,
    b: 0.08,
    a: 1.0,
};

/// **The window's background** where nothing is drawn — the clear colour, as a scene colour —
/// for a [`see-through`](Renderer::see_through) renderer, whose frames start transparent and
/// whose owner paints it where the window is not meant to be seen through (milestone 643).
pub fn backdrop() -> frus_core::Color {
    // The clear colour is linear; a scene colour is sRGB.
    frus_core::Color::rgb(
        CLEAR_COLOR.r as f32,
        CLEAR_COLOR.g as f32,
        CLEAR_COLOR.b as f32,
    )
    .to_srgb()
}

/// Holds the GPU state bound to a surface and presents the frames.
pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    /// The format the frames are drawn in: the surface's own when it is sRGB, its sRGB twin
    /// (a view of the same image) when the surface offers none, as a WebGPU canvas (#234).
    render_format: wgpu::TextureFormat,
    painters: Painters,
    /// What making it took, phase by phase.
    startup: StartupTimes,
    /// Set by the device when it is lost.
    lost: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Where the last frame's rendering spent its time.
    timings: RenderTimings,
    /// The frame on the screen, once one was drawn that may be asked for again: see
    /// [`Renderer::render_if_changed`].
    shown: Option<Scene>,
    /// The GPU's own timing of each frame, where the device has a clock (milestone 612).
    gpu_timer: Option<crate::gpu_timer::GpuTimer>,
    /// Whether the frames are composed with what is behind the window (milestone 643).
    see_through: bool,
    /// The compiled pipelines kept between launches, its file and what was read from it:
    /// written again when an application's shader adds a pipeline (milestone 792).
    pipeline_cache: Option<(wgpu::PipelineCache, std::path::PathBuf, Option<Vec<u8>>)>,
    /// The instance and the adapter the device came from: another window's surface is made
    /// from them, to be drawn by the same device (milestone 827).
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
}

/// **Another window's surface, drawn by a [`Renderer`]** that already draws one (milestone
/// 827): the same device, the same pipelines, the same glyph atlas and the same image
/// textures, so that a second window costs its surface and the targets of its own size, not a
/// second GPU context.
///
/// Made by [`Renderer::add_surface`], drawn by [`Renderer::render_to`]. It belongs to the
/// renderer that made it: after a lost device, a new renderer makes new ones.
pub struct WindowSurface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// What the painters keep for this surface between its frames.
    targets: crate::compositor::SurfaceTargets,
    /// The frame on the screen, as the renderer keeps its own.
    shown: Option<Scene>,
}

impl WindowSurface {
    /// The surface's size, in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }
}

impl Renderer {
    /// Initialises the GPU context for a given surface.
    ///
    /// `target` is typically an `Arc<Window>` supplied by the platform layer.
    /// `width` and `height` must both be > 0.
    pub async fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> anyhow::Result<Self> {
        Self::make(target, width, height, false).await
    }

    /// **A renderer whose frames let what is behind the window show** where they are
    /// transparent (milestone 643): its frames start transparent, are composed with the
    /// window's surroundings by the system's compositor, and are made of premultiplied
    /// colours — which is what this renderer's blending produces over a transparent start.
    ///
    /// On Windows it presents through DirectComposition (Direct3D 12): where a frame is
    /// transparent on the title bar's line, the system's own caption shows — its backdrop
    /// and its three buttons. Fails where that is not available — another system, no
    /// Direct3D 12 adapter, no premultiplied composition — and the caller then makes an
    /// ordinary [`new`](Self::new) one. Its owner paints [`backdrop`] wherever the window is
    /// not meant to be seen through.
    pub async fn see_through(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> anyhow::Result<Self> {
        Self::make(target, width, height, true).await
    }

    /// Whether this renderer's frames let what is behind the window show where they are
    /// transparent: made by [`see_through`](Self::see_through).
    pub fn sees_through(&self) -> bool {
        self.see_through
    }

    async fn make(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
        see_through: bool,
    ) -> anyhow::Result<Self> {
        if see_through && !cfg!(windows) {
            anyhow::bail!("a see-through window is composed by DirectComposition, on Windows");
        }
        let started = web_time::Instant::now();
        let mut descriptor = wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        };
        if see_through {
            // Presented through a DirectComposition visual made from the window: the one
            // way a Direct3D swap chain is composed with what is behind it.
            descriptor.backends = wgpu::Backends::DX12;
            descriptor.backend_options.dx12.presentation_system =
                wgpu::Dx12SwapchainKind::DxgiFromVisual;
        }
        // No debug names for GPU objects on Android: a debug build asks for them, and the
        // emulator's Vulkan driver crashes in `vkSetDebugUtilsObjectNameEXT` as the device is
        // made (a release build never asks). `WGPU_DEBUG=1` still asks for them on a device.
        #[cfg(target_os = "android")]
        if std::env::var_os("WGPU_DEBUG").is_none() {
            descriptor.flags.remove(wgpu::InstanceFlags::DEBUG);
        }
        // Android and Linux draw through Vulkan alone. Where there is none — an old device, a
        // driver missing — or only the Android emulator's (gfxstream, which crashes in its own
        // code at the first submission), the GPU is reached through OpenGL ES instead
        // (milestones 681, 686).
        #[cfg(any(target_os = "android", target_os = "linux"))]
        let no_vulkan = vulkan_unusable(descriptor.flags).await;
        #[cfg(any(target_os = "android", target_os = "linux"))]
        if let Some(why) = no_vulkan {
            log::info!("{why}: OpenGL ES instead");
            descriptor.backends = wgpu::Backends::GL;
        }
        // Where no GPU can be reached, the failure says why, when the device tells: an
        // OpenGL ES 2 device, the Android emulator's default on old system images (milestone
        // 769).
        #[cfg(target_os = "android")]
        let explained =
            |err: anyhow::Error| match crate::no_gpu::explain(&crate::no_gpu::survey(no_vulkan)) {
                Some(why) => err.context(why),
                None => err,
            };
        #[cfg(not(target_os = "android"))]
        let explained = |err: anyhow::Error| err;
        // `WGPU_BACKEND` (`vulkan`, `gl`, `dx12`, `metal`, `webgpu`, comma-separated) decides
        // over all of the above: a device whose driver frus's choice fails on can be given
        // another backend without rebuilding the application (milestone 686, #217).
        if let Some(backends) = wgpu::Backends::from_env() {
            log::info!("GPU backends from WGPU_BACKEND: {backends:?}");
            descriptor.backends = backends;
        }
        // DirectX 12 compiles the shaders with DXC when its DLL is beside the program —
        // `frus run` and `frus build desktop` put it there —, several times faster than
        // Windows' own compiler (FXC): about half a second of a start (milestone 684, #217).
        #[cfg(windows)]
        {
            let dxc = std::env::current_exe()
                .ok()
                .and_then(|exe| Some(exe.parent()?.join("dxcompiler.dll")))
                .filter(|dll| dll.is_file());
            match dxc {
                Some(dll) => {
                    log::info!("DirectX 12 shaders: DXC ({})", dll.display());
                    descriptor.backend_options.dx12.shader_compiler =
                        wgpu::Dx12Compiler::DynamicDxc {
                            dxc_path: dll.display().to_string(),
                        };
                }
                None => log::info!(
                    "DirectX 12 shaders: Windows' own compiler (no dxcompiler.dll beside the \
                     program: a slower start)"
                ),
            }
        }
        // On the Web, WebGPU where the browser offers it and WebGL 2 where it does not — no
        // `navigator.gpu`, no adapter, no device (milestone 745). The WebGPU device is made
        // before the surface: a canvas given a WebGPU context can no longer give a WebGL one.
        #[cfg(target_arch = "wasm32")]
        let (instance, opened) = {
            let _ = descriptor;
            crate::web_backend::open(crate::web_backend::REQUESTED).await?
        };
        #[cfg(not(target_arch = "wasm32"))]
        let instance = wgpu::Instance::new(descriptor);

        let target: wgpu::SurfaceTarget<'static> = target.into();
        // A page's canvas that refuses its `webgpu` context, where a canvas of the device's own
        // took one, has given no context at all: WebGL 2 can still draw in it (milestone 847).
        #[cfg(target_arch = "wasm32")]
        let (instance, opened, surface) = match opened {
            Some(opened) => {
                let canvas = match &target {
                    wgpu::SurfaceTarget::DisplayAndWindow(window) => {
                        crate::web_backend::canvas_of(window.as_ref())
                    }
                    wgpu::SurfaceTarget::Window(window) => {
                        crate::web_backend::canvas_of(window.as_ref())
                    }
                    wgpu::SurfaceTarget::Canvas(canvas) => Some(canvas.clone()),
                    _ => None,
                };
                match instance.create_surface(target) {
                    Ok(surface) => (instance, Some(opened), surface),
                    Err(err) => {
                        let Some(canvas) = canvas else {
                            return Err(explained(err.into()));
                        };
                        log::warn!(
                            "GPU interface: WebGL 2 (the page's canvas refused WebGPU: {err})"
                        );
                        opened.device.destroy();
                        let instance = crate::web_backend::webgl2_instance();
                        let surface = instance
                            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
                            .map_err(|err| explained(err.into()))?;
                        (instance, None, surface)
                    }
                }
            }
            None => {
                let surface = instance
                    .create_surface(target)
                    .map_err(|err| explained(err.into()))?;
                (instance, None, surface)
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        let surface = instance
            .create_surface(target)
            .map_err(|err| explained(err.into()))?;

        #[cfg(target_arch = "wasm32")]
        let opened = opened.map(|o| (o.adapter, o.device, o.queue));
        #[cfg(not(target_arch = "wasm32"))]
        let opened: Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> = None;
        let (adapter, device, queue, adapter_time, device_started) = match opened {
            Some((adapter, device, queue)) => {
                let now = web_time::Instant::now();
                (adapter, device, queue, started.elapsed(), now)
            }
            None => {
                let adapter = instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        // The discrete GPU where there is a choice — but not in a browser,
                        // which ignores the hint and **says so** in the console (Chrome, on
                        // Windows) on every page load, for something the page cannot change.
                        power_preference: if cfg!(target_arch = "wasm32") {
                            wgpu::PowerPreference::None
                        } else {
                            wgpu::PowerPreference::HighPerformance
                        },
                        compatible_surface: Some(&surface),
                        force_fallback_adapter: false,
                        ..Default::default()
                    })
                    .await
                    .map_err(|err| explained(err.into()))?;
                let adapter_time = started.elapsed();
                let device_started = web_time::Instant::now();
                let (device, queue) = request_device(&adapter).await?;
                (adapter, device, queue, adapter_time, device_started)
            }
        };
        log::info!("GPU adapter: {:?}", adapter.get_info());
        crate::compression::opened(&device);
        let device_time = device_started.elapsed();
        let surface_started = web_time::Instant::now();
        // A lost device — a driver reset, a GPU removed — says so here; the renderer then
        // answers `DeviceLost`, and its owner makes a new one (milestone 686).
        let lost = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        {
            let lost = lost.clone();
            device.set_device_lost_callback(move |reason, message| {
                log::warn!("the GPU device was lost ({reason:?}): {message}");
                lost.store(true, std::sync::atomic::Ordering::SeqCst);
            });
        }

        let caps = surface.get_capabilities(&adapter);
        let alpha_mode = if see_through {
            if !caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
            {
                anyhow::bail!(
                    "no premultiplied composition on this surface: {:?}",
                    caps.alpha_modes
                );
            }
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            caps.alpha_modes[0]
        };
        let (format, render_format, view_formats) = canvas_formats(&adapter, &caps)
            .ok_or_else(|| anyhow::anyhow!("this surface offers no format"))?;
        if render_format != format.add_srgb_suffix() {
            // Asking for the view anyway is a validation error, which wgpu treats as fatal: the
            // Android emulator's OpenGL ES offers neither an sRGB surface nor views of one, and
            // every application closed as it opened there. Drawn plain, it runs, a little dark.
            log::warn!(
                "this surface has no sRGB format ({format:?}) and cannot be viewed as one: \
                 colours are drawn a little dark here"
            );
        }

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            // **Fifo, always** (milestone 610): one image per refresh of the display, in
            // order. It was the first mode the surface offered, and on the test phone that
            // was Mailbox, under which the application draws as fast as it can, the
            // display shows whichever image is latest, and the rest are drawn for nothing:
            // frames at 14 ms intervals on a 16.7 ms display, the battery spent on images
            // never seen, and a motion that is not paced by the display. Fifo is the one
            // mode every surface supports.
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats,
            desired_maximum_frame_latency: 2,
        };
        log::info!(
            "present mode: {:?}, of {:?}",
            config.present_mode,
            caps.present_modes
        );
        surface.configure(&device, &config);

        // MSAA when the adapter supports it for this format; otherwise 1, disabled.
        let sample_count = preferred_sample_count(&adapter, render_format);
        log::info!("MSAA: {sample_count}×");

        let surface_time = surface_started.elapsed();
        let pipelines_started = web_time::Instant::now();
        let pipeline_cache =
            crate::pipeline_cache::open(&adapter, &device, crate::pipeline_cache::cache_dir());
        let mut painters = Painters::new(
            &device,
            &queue,
            render_format,
            sample_count,
            pipeline_cache.as_ref().map(|(cache, _, _)| cache),
        );
        // A tiled GPU — a phone's — keeps a multisampled target in its tile memory when it
        // is never stored: no memory at all, where it was four times the screen (milestone
        // 796).
        let transient = adapter.get_info().transient_saves_memory == Some(true);
        painters.set_transient_scratch(transient);
        log::info!("transient multisampled targets: {transient}");
        let pipelines = pipelines_started.elapsed();
        // Warms every pipeline before the first real frame, to avoid jank.
        let warm_up_started = web_time::Instant::now();
        // The application's shaders loaded so far start compiling on a thread of their own
        // while the built-in pipelines are warmed here, and every shader loaded later as it
        // is loaded (milestone 800).
        painters.warm_shaders();
        painters.warm_up(&device, &queue, render_format);
        // Kept once the warm-up has built what drivers build lazily, so the next launch finds
        // every pipeline of a frame.
        if let Some((cache, file, read)) = &pipeline_cache {
            crate::pipeline_cache::keep(cache, file, read.as_deref());
        }
        let startup = StartupTimes {
            adapter: adapter_time,
            device: device_time,
            surface: surface_time,
            pipelines,
            warm_up: warm_up_started.elapsed(),
        };

        let gpu_timer = crate::gpu_timer::GpuTimer::new(&device, &queue);
        log::info!(
            "GPU clock: {}",
            if gpu_timer.is_some() {
                "frames timed on the GPU"
            } else {
                "none, frames timed on the CPU only"
            }
        );
        Ok(Self {
            surface,
            device,
            queue,
            config,
            render_format,
            gpu_timer,
            painters,
            startup,
            lost,
            timings: RenderTimings::default(),
            shown: None,
            see_through,
            pipeline_cache,
            instance,
            adapter,
        })
    }

    /// **A surface on another window**, drawn by this renderer's device (milestone 827).
    ///
    /// It is drawn in this renderer's format, which every surface of the same adapter on the
    /// same system offers; one that does not is refused. Its frames are opaque, whatever this
    /// renderer's own are: a see-through main window does not make the others see-through.
    pub fn add_surface(
        &self,
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> anyhow::Result<WindowSurface> {
        let surface = self.instance.create_surface(target)?;
        let caps = surface.get_capabilities(&self.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.add_srgb_suffix() == self.render_format.add_srgb_suffix())
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "this window's surface offers none of the formats the renderer draws in \
                     ({:?}): {:?}",
                    self.render_format,
                    caps.formats
                )
            })?;
        let alpha_mode = if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes[0]
        };
        let view_formats = if self.render_format == format {
            vec![]
        } else {
            vec![self.render_format]
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats,
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&self.device, &config);
        Ok(WindowSurface {
            surface,
            config,
            targets: Default::default(),
            shown: None,
        })
    }

    /// Reconfigures another window's surface after that window is resized.
    pub fn resize_surface(&self, surface: &mut WindowSurface, width: u32, height: u32) {
        if width > 0 && height > 0 {
            surface.shown = None;
            surface.config.width = width;
            surface.config.height = height;
            surface.surface.configure(&self.device, &surface.config);
        }
    }

    /// Reapplies another window's surface configuration, after it was lost or outdated.
    pub fn reconfigure_surface(&self, surface: &mut WindowSurface) {
        surface.shown = None;
        surface.surface.configure(&self.device, &surface.config);
    }

    /// Draws `scene` into another window's surface and presents it: as
    /// [`render`](Self::render) does for this renderer's own (milestone 827).
    pub fn render_to(&mut self, surface: &mut WindowSurface, scene: &Scene) -> RenderOutcome {
        surface.shown = None;
        self.painters.swap_targets(&mut surface.targets);
        let outcome = self.draw(Some(surface), scene);
        self.painters.swap_targets(&mut surface.targets);
        outcome
    }

    /// [`render_to`](Self::render_to), as [`render_if_changed`](Self::render_if_changed) does for
    /// this renderer's own surface.
    pub fn render_to_if_changed(
        &mut self,
        surface: &mut WindowSurface,
        scene: Scene,
    ) -> RenderOutcome {
        self.painters.swap_targets(&mut surface.targets);
        let same = self.shows(surface.shown.as_ref(), &scene);
        let outcome = match same {
            true => RenderOutcome::Skipped,
            false => self.draw(Some(surface), &scene),
        };
        self.painters.swap_targets(&mut surface.targets);
        if !same {
            surface.shown = matches!(outcome, RenderOutcome::Presented).then_some(scene);
        }
        outcome
    }

    /// Whether the device is gone: see [`RenderOutcome::DeviceLost`].
    pub fn is_lost(&self) -> bool {
        self.lost.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Destroys the device as a driver reset would, for testing what follows: the next
    /// [`Renderer::render`] says [`RenderOutcome::DeviceLost`].
    #[doc(hidden)]
    pub fn lose_device_for_testing(&self) {
        self.device.destroy();
    }

    /// What making this renderer took, phase by phase (#211).
    pub fn startup_times(&self) -> StartupTimes {
        self.startup
    }

    /// Reconfigures the surface after the window is resized. The painters' viewports
    /// are set every frame by `Painters::render`.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.shown = None;
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// Reapplies the current configuration, after a lost or outdated surface.
    pub fn reconfigure(&mut self) {
        self.shown = None;
        self.surface.configure(&self.device, &self.config);
    }

    /// Where the last [`render`](Self::render) spent its time, in milliseconds: waiting for
    /// a surface image to draw into, drawing into it (tessellating, encoding and submitting),
    /// and handing it to the display (milestone 609). Zero on the web, which has no clock
    /// here.
    pub fn last_timings(&self) -> RenderTimings {
        self.timings
    }

    /// **The GPU memory this renderer holds**, at the end of the last frame (milestone 796):
    /// the textures it keeps from one frame to the next and what they take.
    ///
    /// A page left and gone should leave this where it found it; the frame statistics
    /// (`FRUS_FRAME_STATS=1`) print it with every line.
    pub fn gpu_memory(&self) -> crate::GpuMemory {
        self.painters.memory()
    }

    /// **Gives back the GPU memory this renderer can rebuild**, as much as `level` says
    /// (milestone 840), between two frames:
    ///
    /// - [`TrimLevel::Moderate`](frus_core::TrimLevel::Moderate): nothing, since between
    ///   frames it holds what the last one drew;
    /// - [`TrimLevel::Critical`](frus_core::TrimLevel::Critical): the glyph atlas back to its
    ///   first size, the rasterised glyphs and the triangles kept for paths;
    /// - [`TrimLevel::Hidden`](frus_core::TrimLevel::Hidden): that, plus the kept layers, the
    ///   images' textures and the scratch targets of this renderer's own surface; another
    ///   window's are given back by [`trim_surface`](Self::trim_surface).
    ///
    /// The next frame makes again what it draws, so it costs more than an ordinary one.
    /// [`gpu_memory`](Self::gpu_memory) counts what is left.
    pub fn trim_caches(&mut self, level: frus_core::TrimLevel) {
        self.painters.trim(&self.device, &self.queue, level);
    }

    /// Gives back what is kept for another window's surface — its layers and scratch
    /// targets — at [`TrimLevel::Hidden`](frus_core::TrimLevel::Hidden) (milestone 840).
    pub fn trim_surface(&self, surface: &mut WindowSurface, level: frus_core::TrimLevel) {
        if level >= frus_core::TrimLevel::Hidden {
            surface.targets.clear();
        }
    }

    /// Draws the scene — rectangles, images, paths, text, layers — and presents it.
    pub fn render(&mut self, scene: &Scene) -> RenderOutcome {
        self.shown = None;
        self.draw(None, scene)
    }

    /// [`render`](Self::render), for a frame asked for in case something changed (milestone
    /// 1065): when `scene` is the one on the screen, and each GPU pass in it would draw what it
    /// drew last, nothing is drawn and the frame is [`Skipped`](RenderOutcome::Skipped).
    ///
    /// The first such frame is drawn: only then is a frame kept to compare with, so that
    /// ordinary frames keep nothing.
    pub fn render_if_changed(&mut self, scene: Scene) -> RenderOutcome {
        let shown = self.shown.take();
        if self.shows(shown.as_ref(), &scene) {
            self.shown = shown;
            return RenderOutcome::Skipped;
        }
        let outcome = self.draw(None, &scene);
        self.shown = matches!(outcome, RenderOutcome::Presented).then_some(scene);
        outcome
    }

    /// Whether `shown`, on the screen, is what `scene` would draw.
    fn shows(&mut self, shown: Option<&Scene>, scene: &Scene) -> bool {
        !self.is_lost()
            && shown.is_some_and(|shown| shown.primitives() == scene.primitives())
            && self.painters.passes_unchanged(scene.primitives())
    }

    /// Draws a frame into `other`'s surface, or this renderer's own.
    fn draw(&mut self, other: Option<&WindowSurface>, scene: &Scene) -> RenderOutcome {
        let (surface, config, see_through) = match other {
            Some(other) => (&other.surface, &other.config, false),
            None => (&self.surface, &self.config, self.see_through),
        };
        // Without waiting: a lost device is reported when the device is polled (milestone 686).
        let _ = self.device.poll(wgpu::PollType::Poll);
        if self.lost.load(std::sync::atomic::Ordering::SeqCst) {
            return RenderOutcome::DeviceLost;
        }
        let clock = Clock::start();
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return RenderOutcome::Skipped;
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                return RenderOutcome::NeedsReconfigure;
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                log::warn!("frame skipped: surface validation error");
                return RenderOutcome::Skipped;
            }
        };
        let acquired = clock.lap();
        let timed = self
            .gpu_timer
            .as_mut()
            .and_then(|timer| timer.begin(&self.device, &self.queue));
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.render_format),
            ..Default::default()
        });

        self.painters.render(
            &self.device,
            &self.queue,
            self.render_format,
            &view,
            config.width,
            config.height,
            scene,
            // A see-through frame starts transparent: what its owner paints is all there is.
            Some(if see_through {
                wgpu::Color::TRANSPARENT
            } else {
                CLEAR_COLOR
            }),
        );

        // A shader drawn for the first time made a pipeline: the next launch finds it.
        if self.painters.take_new_pipelines() {
            if let Some((cache, file, read)) = &mut self.pipeline_cache {
                if crate::pipeline_cache::keep(cache, file, read.as_deref()) {
                    *read = cache.get_data();
                }
            }
        }
        if let (Some(timer), Some(at)) = (self.gpu_timer.as_mut(), timed) {
            timer.end(&self.device, &self.queue, at);
        }
        let drawn = clock.lap();
        self.queue.present(frame);
        let presented = clock.lap();
        self.timings = RenderTimings {
            acquire: acquired,
            draw: drawn - acquired,
            present: presented - drawn,
            gpu: self.gpu_timer.as_ref().and_then(|timer| timer.last_ms()),
        };
        RenderOutcome::Presented
    }
}

/// The device and its queue, from an adapter, with the limits frus asks of every GPU.
pub(crate) async fn request_device(
    adapter: &wgpu::Adapter,
) -> anyhow::Result<(wgpu::Device, wgpu::Queue)> {
    // Downlevel limits, for GLES compatibility, but with the adapter's **real**
    // resolution: on mobile a screen of, say, 1080x2340 exceeds the downlevel
    // maximum texture size of 2048, and without this `surface.configure` panics.
    // A GPU without compute shaders (OpenGL ES 3.0, as the Android emulator's, or WebGL 2) cannot
    // give even the downlevel compute limits: the WebGL 2 ones, which ask for none.
    let downlevel = if adapter
        .get_downlevel_capabilities()
        .flags
        .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
    {
        wgpu::Limits::downlevel_defaults()
    } else {
        wgpu::Limits::downlevel_webgl2_defaults()
    };
    let required_limits = downlevel.using_resolution(adapter.limits());
    let descriptor = wgpu::DeviceDescriptor {
        label: Some("frus.device"),
        // The GPU's own clock where it has one, for the frame statistics
        // (milestone 612), and the compressed textures it reads, for an application's own
        // passes (milestone 1067). Nothing is asked of a device that has not.
        required_features: crate::compression::wanted(adapter)
            | adapter.features()
                & (wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::PIPELINE_CACHE),
        required_limits,
        memory_hints: memory_hints(),
        ..Default::default()
    };
    // On Android, a Vulkan device that can import hardware buffers where the GPU offers it:
    // video and camera frames are then shown without a copy (milestone 800). Any other
    // device copies them, which needs nothing. Behind the `hardware-buffers` feature.
    #[cfg(all(target_os = "android", feature = "hardware-buffers"))]
    if adapter.get_info().backend == wgpu::Backend::Vulkan {
        if let Some(opened) = crate::hardware::open_device(adapter, &descriptor) {
            frus_core::textures().set_hardware_buffers(true);
            return Ok(opened);
        }
    }
    let opened = adapter.request_device(&descriptor).await?;
    frus_core::textures().set_hardware_buffers(false);
    Ok(opened)
}

/// How the device's memory allocator cuts its blocks (milestone 796).
///
/// A phone's memory is the system's: on one, blocks of 8 to 64 MB, where the default takes
/// 128 to 256 MB at a time from the driver and keeps a block for as long as one texture
/// lives in it. A page that drew a few large textures for its transition and left one small
/// one behind held a whole block: on the test phone, about 130 MB more after each page
/// visited. A desktop keeps the larger blocks, which allocate less often.
fn memory_hints() -> wgpu::MemoryHints {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        wgpu::MemoryHints::MemoryUsage
    } else {
        wgpu::MemoryHints::Performance
    }
}

/// Whether the Vulkan this device offers is unusable: only the Android emulator's (gfxstream, the
/// "Goldfish" GPU), which crashes in its own code at the first submission — or none at all:
/// why, then. `WGPU_BACKEND`, when set, decides instead.
#[cfg(any(target_os = "android", target_os = "linux"))]
async fn vulkan_unusable(flags: wgpu::InstanceFlags) -> Option<&'static str> {
    if std::env::var_os("WGPU_BACKEND").is_some() {
        return None;
    }
    let probe = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        flags,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapters = probe.enumerate_adapters(wgpu::Backends::VULKAN).await;
    let emulator = |adapter: &wgpu::Adapter| {
        let info = adapter.get_info();
        info.driver.eq_ignore_ascii_case("gfxstream") || info.name.contains("Goldfish")
    };
    if adapters.is_empty() {
        Some("no Vulkan driver on this device")
    } else if adapters.iter().all(emulator) {
        Some("the emulator's Vulkan driver fails at the first frame")
    } else {
        None
    }
}

/// Where a frame's rendering spent its time, in milliseconds. See
/// [`Renderer::last_timings`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RenderTimings {
    /// Waiting for a surface image: time the display, not the drawing, decides.
    pub acquire: f32,
    /// Tessellating, encoding and submitting the scene.
    pub draw: f32,
    /// Handing the image to the display.
    pub present: f32,
    /// What the GPU took over the latest frame it has finished, by its own clock, a few
    /// frames behind: `None` where the device has no clock (milestone 612).
    pub gpu: Option<f32>,
}

/// Milliseconds since it started; nothing on the web, where `std` has no clock.
struct Clock {
    #[cfg(not(target_arch = "wasm32"))]
    start: std::time::Instant,
}

impl Clock {
    fn start() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            start: std::time::Instant::now(),
        }
    }

    fn lap(&self) -> f32 {
        #[cfg(not(target_arch = "wasm32"))]
        return self.start.elapsed().as_secs_f32() * 1000.0;
        #[cfg(target_arch = "wasm32")]
        0.0
    }
}

/// What happened when [`Renderer::render`] tried to present a frame.
pub enum RenderOutcome {
    /// The frame was drawn and presented.
    Presented,
    /// The frame was skipped (occlusion, timeout, or a validation error); the caller
    /// should just try again on the next redraw.
    Skipped,
    /// The surface is lost or outdated: call [`Renderer::reconfigure`] before retrying.
    NeedsReconfigure,
    /// The GPU device is gone — a driver reset, a GPU removed or restarted: this renderer can
    /// draw nothing more, and a new one is to be made (milestone 686, #217).
    DeviceLost,
}

/// What making the renderer took, phase by phase (milestone 683, #211): a part of an
/// application's time to its first frame. See [`Renderer::startup_times`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StartupTimes {
    /// The GPU instance, the surface and the adapter.
    pub adapter: std::time::Duration,
    /// The device and its queue.
    pub device: std::time::Duration,
    /// The surface's capabilities read, and the surface configured for the device
    /// (milestone 696).
    pub surface: std::time::Duration,
    /// The pipelines and resources every frame draws with.
    pub pipelines: std::time::Duration,
    /// A frame drawn before the first real one, which builds what drivers build lazily.
    pub warm_up: std::time::Duration,
}

/// The format a surface is configured in, the one frames are drawn in, and the views asked
/// for: an sRGB format where the surface offers one, else its first, drawn through its sRGB
/// twin where the adapter can view it so. `None` for a surface that offers no format.
///
/// The shaders write linear values, which an sRGB target encodes. A WebGPU canvas offers only
/// plain formats (`bgra8unorm`): drawn as they are, the linear values are shown as if
/// encoded, and every colour comes out darker (#234). The canvas lets its image be drawn
/// through an sRGB view: the frames are drawn in that twin, and the hardware encodes, as
/// everywhere else. Shared with the trial of a page's WebGPU (milestone 847), so that the
/// trial configures a canvas exactly as the renderer will.
pub(crate) fn canvas_formats(
    adapter: &wgpu::Adapter,
    caps: &wgpu::SurfaceCapabilities,
) -> Option<(
    wgpu::TextureFormat,
    wgpu::TextureFormat,
    Vec<wgpu::TextureFormat>,
)> {
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|f| f.has_srgb_suffix())
        .or_else(|| caps.formats.first().copied())?;
    let can_view = adapter
        .get_downlevel_capabilities()
        .flags
        .contains(wgpu::DownlevelFlags::SURFACE_VIEW_FORMATS);
    let (render_format, view_formats) = surface_formats(format, can_view);
    Some((format, render_format, view_formats))
}

/// The format the frames are drawn in, and the view formats the surface is configured with:
/// the surface's own format when it is sRGB; its sRGB twin, through a view, when the device can
/// view a surface in another format (the Web); and the plain format itself when it cannot.
fn surface_formats(
    format: wgpu::TextureFormat,
    can_view: bool,
) -> (wgpu::TextureFormat, Vec<wgpu::TextureFormat>) {
    let srgb = format.add_srgb_suffix();
    if srgb == format {
        (format, vec![])
    } else if can_view {
        (srgb, vec![srgb])
    } else {
        (format, vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An sRGB surface is drawn as it is; a plain one through its sRGB twin where views are
    /// supported, and plain where they are not (the emulator's OpenGL ES), rather than asking
    /// for a view the device refuses.
    #[test]
    fn a_surface_is_drawn_in_srgb_when_it_can_be() {
        use wgpu::TextureFormat::*;
        assert_eq!(
            surface_formats(Bgra8UnormSrgb, false),
            (Bgra8UnormSrgb, vec![])
        );
        assert_eq!(
            surface_formats(Bgra8Unorm, true),
            (Bgra8UnormSrgb, vec![Bgra8UnormSrgb])
        );
        assert_eq!(surface_formats(Rgba8Unorm, false), (Rgba8Unorm, vec![]));
    }
}

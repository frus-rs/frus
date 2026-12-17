// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`AnimatedImage`]: an animated GIF, WebP or PNG, played (milestone 909).
//!
//! The frames come from [`frus_image::decode_frames_at`], decoded **once per process** for a
//! source and a size, off the interface's thread where there are threads, and kept as one
//! [`ImageHandle`] each: playing is then choosing which handle to draw, which costs a frame
//! nothing but a lookup.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use frus_core::{
    Alignment, AlignmentGeometry, BoxFit, Color, Curve, DecodeSize, FilterQuality, ImageHandle,
    Rect, Scene,
};
use frus_layout::{Dimension, Style};

use crate::image::State;
use crate::interaction::Status;
use crate::remote::Remote;
use crate::theme::Theme;
use crate::widget::Widget;

/// How many plays a repeating animation is given: its value runs to this, read modulo one,
/// as [`Lottie`](crate::Lottie)'s does. Ten thousand plays of a one-second sticker is close to
/// three hours, still precise to a thousandth of a play.
const LOOPS: f32 = 10_000.0;

/// The decoded frames of one animation, and when each one ends.
#[derive(Debug)]
struct Clip {
    frames: Vec<ImageHandle>,
    /// When each frame stops being shown, in seconds from the start: rising, the last the
    /// whole duration.
    ends: Vec<f32>,
}

impl Clip {
    fn new(frames: Vec<frus_image::Frame>) -> Self {
        let mut ends = Vec::with_capacity(frames.len());
        let mut at = 0.0;
        let frames = frames
            .into_iter()
            .map(|frame| {
                at += frame.delay_ms as f32 / 1000.0;
                ends.push(at);
                Arc::new(frame.image)
            })
            .collect();
        Self { frames, ends }
    }

    /// How many pictures the animation has; one for a still picture.
    fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// How long one play takes, in seconds; zero for a still picture.
    fn duration(&self) -> f32 {
        self.ends.last().copied().unwrap_or(0.0)
    }

    /// The frame shown `seconds` into a play.
    fn index_at(&self, seconds: f32) -> usize {
        self.ends
            .partition_point(|&end| end <= seconds)
            .min(self.frames.len().saturating_sub(1))
    }

    /// The pixels of frame `index`.
    fn frame(&self, index: usize) -> Option<&ImageHandle> {
        self.frames.get(index)
    }
}

/// A decoded animation, shared by every widget that shows it.
type ClipHandle = Arc<Clip>;

/// Where an animation's bytes are, and the size it is decoded at: one entry each.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Memory(usize, DecodeSize),
    Network(String, DecodeSize),
}

/// The most animations kept; past this, those not on their way are forgotten.
const ENTRIES: usize = 64;

static CLIPS: Mutex<Option<HashMap<Key, Remote<ClipHandle>>>> = Mutex::new(None);

/// Animations still being fetched or decoded. The shell keeps frames coming while there are
/// any, so that what arrives is shown.
pub(crate) fn in_flight() -> usize {
    CLIPS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map_or(0, |clips| {
            clips
                .values()
                .filter(|clip| matches!(clip, Remote::Loading))
                .count()
        })
}

/// The frames of `bytes` at `size`, as a stored outcome; a panicking decoder is a failure.
fn decode(bytes: &[u8], size: DecodeSize) -> Remote<ClipHandle> {
    match std::panic::catch_unwind(|| frus_image::decode_frames_at(bytes, size)) {
        Ok(Ok(frames)) => Remote::Ready(Arc::new(Clip::new(frames))),
        Ok(Err(why)) => {
            log::warn!(
                "frus: an animation of {} bytes could not be decoded: {}",
                bytes.len(),
                why.message()
            );
            Remote::Failed(why.message().to_string())
        }
        Err(_) => Remote::Failed("the decoder panicked".to_string()),
    }
}

fn store(key: Key, outcome: Remote<ClipHandle>) {
    let mut guard = CLIPS.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(HashMap::new).insert(key, outcome);
}

/// The animation for `key`, starting its fetch or its decode on the first ask. `bytes` are
/// a memory key's own.
fn resolve(key: Key, bytes: Option<&'static [u8]>) -> Remote<ClipHandle> {
    {
        let mut guard = CLIPS.lock().unwrap_or_else(|e| e.into_inner());
        let clips = guard.get_or_insert_with(HashMap::new);
        if let Some(known) = clips.get(&key) {
            return known.clone();
        }
        if clips.len() >= ENTRIES {
            clips.retain(|_, clip| matches!(clip, Remote::Loading));
        }
        clips.insert(key.clone(), Remote::Loading);
        // The lock goes here: a fetcher may answer on this thread, and `store` takes it.
    }
    match &key {
        Key::Memory(_, size) => {
            let size = *size;
            let bytes = bytes.unwrap_or_default();
            // A long animation takes a while to decode; the Web has no threads to give it.
            #[cfg(not(target_arch = "wasm32"))]
            {
                let on_thread = key.clone();
                let spawned = std::thread::Builder::new()
                    .name("frus-animated-image".to_string())
                    .spawn(move || store(on_thread, decode(bytes, size)));
                if spawned.is_err() {
                    store(key.clone(), decode(bytes, size));
                }
            }
            #[cfg(target_arch = "wasm32")]
            store(key.clone(), decode(bytes, size));
        }
        Key::Network(url, size) => {
            let size = *size;
            let Some(fetcher) = frus_core::image_fetcher() else {
                let failed = Remote::Failed("no fetcher registered".to_string());
                store(key, failed.clone());
                return failed;
            };
            let stored = key.clone();
            let url_for_log = url.clone();
            fetcher(
                url,
                Box::new(move |result| {
                    let outcome = match result {
                        Ok(bytes) => decode(&bytes, size),
                        Err(why) => {
                            log::warn!("frus: {url_for_log} could not be fetched: {why}");
                            Remote::Failed(why)
                        }
                    };
                    store(stored, outcome);
                }),
            );
        }
    }
    // It may have answered already.
    CLIPS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|clips| clips.get(&key).cloned())
        .unwrap_or(Remote::Loading)
}

/// Where an [`AnimatedImage`]'s bytes are.
enum Origin {
    Memory(&'static [u8]),
    Network(String),
}

/// **An animated GIF, WebP or PNG, played.**
///
/// ```ignore
/// AnimatedImage::memory(include_bytes!("../assets/loader.gif")).size(48.0, 48.0)
/// AnimatedImage::network("https://example.com/reaction.webp").width(160.0)
/// ```
///
/// [`Image`](crate::Image) shows the first frame of such a picture; this plays them all, each
/// for as long as the file says (10 ms or less read as 100 ms, as browsers read it). It loops
/// by default, as most such files are made to: [`repeat`](AnimatedImage::repeat)`(false)`
/// plays it once and rests on the last frame, [`speed`](AnimatedImage::speed) scales the rate
/// and [`animate`](AnimatedImage::animate)`(false)` holds the first frame. A still picture is
/// shown still.
///
/// Decoded once per process for a source and a size, on a background thread (at once on the
/// Web), and played from its first frame when it is there. **Decoded at the size shown** when
/// given a [`width`](AnimatedImage::width) or a [`height`](AnimatedImage::height): every frame
/// is kept, so a large animation at full size is a lot of memory. One that would pass
/// [`frus_image::FRAMES_MEMORY_LIMIT`] fails, and [`error`](AnimatedImage::error) says to show
/// it smaller.
///
/// GIF needs the `gif` feature and WebP the `webp` one; an animated PNG needs nothing beyond
/// `images`.
pub struct AnimatedImage {
    origin: Origin,
    width: Option<f32>,
    height: Option<f32>,
    cache: DecodeSize,
    fit: BoxFit,
    alignment: AlignmentGeometry,
    filter_quality: FilterQuality,
    animate: bool,
    repeat: bool,
    speed: f32,
    opacity: f32,
    semantic_label: Option<String>,
    exclude_from_semantics: bool,
    /// Resolved on the first ask, once the size is known.
    source: std::cell::OnceCell<Remote<ClipHandle>>,
}

/// Physical pixels are asked for in steps of this many, as [`Image`](crate::Image) asks.
const DECODE_STEP: u32 = 32;

impl AnimatedImage {
    /// An animation from embedded bytes — what `include_bytes!` gives a `.gif`, `.webp` or
    /// `.png`.
    pub fn memory(bytes: &'static [u8]) -> Self {
        Self::from_origin(Origin::Memory(bytes))
    }

    /// An animation fetched from `url`, through the fetcher images use
    /// ([`frus_core::set_image_fetcher`], which the shell installs with the `net` feature).
    /// Fetched and decoded once per process for an address and a size; a failure is
    /// remembered too.
    pub fn network(url: impl AsRef<str>) -> Self {
        Self::from_origin(Origin::Network(url.as_ref().to_string()))
    }

    fn from_origin(origin: Origin) -> Self {
        Self {
            origin,
            width: None,
            height: None,
            cache: DecodeSize::FULL,
            fit: BoxFit::Contain,
            alignment: AlignmentGeometry::Physical(Alignment::CENTER),
            filter_quality: FilterQuality::Medium,
            animate: true,
            repeat: true,
            speed: 1.0,
            opacity: 1.0,
            semantic_label: None,
            exclude_from_semantics: false,
            source: std::cell::OnceCell::new(),
        }
    }

    /// The width, in logical pixels; with no height, the height follows the picture's ratio.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self.source = std::cell::OnceCell::new();
        self
    }

    /// The height, in logical pixels; with no width, the width follows the picture's ratio.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self.source = std::cell::OnceCell::new();
        self
    }

    /// Both at once.
    #[must_use]
    pub fn size(self, width: f32, height: f32) -> Self {
        self.width(width).height(height)
    }

    /// Decodes every frame this many physical pixels wide; see
    /// [`Image::cache_width`](crate::Image::cache_width).
    #[must_use]
    pub fn cache_width(mut self, pixels: u32) -> Self {
        self.cache.width = Some(pixels.max(1));
        self.source = std::cell::OnceCell::new();
        self
    }

    /// [`cache_width`](AnimatedImage::cache_width), for the height.
    #[must_use]
    pub fn cache_height(mut self, pixels: u32) -> Self {
        self.cache.height = Some(pixels.max(1));
        self.source = std::cell::OnceCell::new();
        self
    }

    /// How the picture fits its box; [`BoxFit::Contain`] by default.
    #[must_use]
    pub fn fit(mut self, fit: BoxFit) -> Self {
        self.fit = fit;
        self.source = std::cell::OnceCell::new();
        self
    }

    /// Where the picture sits in a box it does not fill; centred by default.
    #[must_use]
    pub fn alignment(mut self, alignment: impl Into<AlignmentGeometry>) -> Self {
        self.alignment = alignment.into();
        self
    }

    /// How the pixels are filtered when drawn at another size; see
    /// [`Image::filter_quality`](crate::Image::filter_quality). [`FilterQuality::None`] keeps
    /// pixel art blocky.
    #[must_use]
    pub fn filter_quality(mut self, quality: FilterQuality) -> Self {
        self.filter_quality = quality;
        self
    }

    /// Whether it plays by itself; `true` by default. Held still, it shows its first frame.
    #[must_use]
    pub fn animate(mut self, animate: bool) -> Self {
        self.animate = animate;
        self
    }

    /// Whether it starts again when it ends; `true` by default. Played once, it rests on its
    /// last frame.
    #[must_use]
    pub fn repeat(mut self, repeat: bool) -> Self {
        self.repeat = repeat;
        self
    }

    /// Its rate: `2.0` twice as fast, `0.5` half. `1.0` by default.
    #[must_use]
    pub fn speed(mut self, speed: f32) -> Self {
        self.speed = if speed.is_finite() && speed > 0.0 {
            speed
        } else {
            1.0
        };
        self
    }

    /// Draws it at a fraction of its opacity.
    #[must_use]
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    /// What a screen reader says instead of the picture.
    #[must_use]
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    /// Leaves it out of what a screen reader walks: for decoration.
    #[must_use]
    pub fn exclude_from_semantics(mut self, exclude: bool) -> Self {
        self.exclude_from_semantics = exclude;
        self
    }

    /// The size the frames are decoded at: [`cache_width`](AnimatedImage::cache_width) and
    /// [`cache_height`](AnimatedImage::cache_height), or the box in physical pixels.
    fn decode_size(&self) -> DecodeSize {
        if !self.cache.is_full() {
            return self.cache;
        }
        if self.fit == BoxFit::None {
            return DecodeSize::FULL;
        }
        let ratio = crate::MediaQuery::of().device_pixel_ratio;
        let ratio = if ratio.is_finite() && ratio > 0.0 {
            ratio
        } else {
            1.0
        };
        let physical = |logical: Option<f32>| {
            let logical = logical.filter(|l| l.is_finite() && *l > 0.0)?;
            let pixels = (logical * ratio).ceil() as u32;
            Some(pixels.div_ceil(DECODE_STEP).max(1) * DECODE_STEP)
        };
        DecodeSize::new(physical(self.width), physical(self.height))
    }

    fn source(&self) -> &Remote<ClipHandle> {
        self.source.get_or_init(|| {
            let size = self.decode_size();
            match &self.origin {
                // Keyed by where the bytes live, as `Image::memory` is: `'static` bytes at
                // one address are the same bytes for the whole process.
                Origin::Memory(bytes) => {
                    resolve(Key::Memory(bytes.as_ptr() as usize, size), Some(bytes))
                }
                Origin::Network(url) => resolve(Key::Network(url.clone(), size), None),
            }
        })
    }

    /// How many pictures the animation has, once it is here; one for a still picture.
    pub fn frame_count(&self) -> Option<usize> {
        self.clip().map(|clip| clip.frame_count())
    }

    /// How long one play takes at speed one, in seconds, once it is here; zero for a still
    /// picture.
    pub fn duration(&self) -> Option<f32> {
        self.clip().map(|clip| clip.duration())
    }

    fn clip(&self) -> Option<&ClipHandle> {
        match self.source() {
            Remote::Ready(clip) => Some(clip),
            _ => None,
        }
    }

    /// Whether the frames are here, on their way, or will not come.
    pub fn state(&self) -> State<'_> {
        match self.source() {
            Remote::Ready(_) => State::Ready,
            Remote::Loading => State::Loading,
            Remote::Failed(why) => State::Failed(why),
        }
    }

    /// Why there are no frames, when the source could not be fetched or decoded.
    pub fn error(&self) -> Option<&str> {
        match self.source() {
            Remote::Failed(why) => Some(why),
            _ => None,
        }
    }

    /// Whether the widget plays by itself, with more than one frame to play.
    fn plays(&self) -> bool {
        self.animate
            && self
                .clip()
                .is_some_and(|clip| clip.frame_count() > 1 && clip.duration() > 0.0)
    }

    /// The frame shown for the played value `value` (from `0`, one per play).
    fn frame_at(&self, value: f32) -> usize {
        let Some(clip) = self.clip() else {
            return 0;
        };
        if !self.plays() {
            return 0;
        }
        let within = if self.repeat {
            value.fract()
        } else if value >= 1.0 {
            return clip.frame_count() - 1;
        } else {
            value.max(0.0)
        };
        clip.index_at(within * clip.duration())
    }
}

impl<Msg> Widget<Msg> for AnimatedImage {
    fn style(&self) -> Style {
        let length = |v: Option<f32>| v.map_or(Dimension::Auto, Dimension::Length);
        let Some(first) = self.clip().and_then(|clip| clip.frame(0)) else {
            return Style {
                width: Dimension::Length(self.width.unwrap_or(0.0)),
                height: Dimension::Length(self.height.unwrap_or(0.0)),
                ..Default::default()
            };
        };
        let natural = first.size();
        let ratio = if natural.height > 0.0 {
            natural.width / natural.height
        } else {
            1.0
        };
        match (self.width, self.height) {
            (None, None) => Style {
                width: Dimension::Length(natural.width),
                height: Dimension::Length(natural.height),
                ..Default::default()
            },
            (w, h) => Style {
                width: length(w),
                height: length(h),
                aspect_ratio: (w.is_none() || h.is_none()).then_some(ratio),
                ..Default::default()
            },
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    /// Playing, the value runs from nought when the frames are here to one play's end, or to
    /// ten thousand plays when repeating.
    fn anim_target(&self) -> Option<f32> {
        self.plays()
            .then_some(if self.repeat { LOOPS } else { 1.0 })
    }

    fn anim_initial(&self) -> Option<f32> {
        self.plays().then_some(0.0)
    }

    fn anim_duration(&self) -> f32 {
        let one = self.clip().map_or(0.0, |clip| clip.duration()) / self.speed;
        if self.repeat {
            one * LOOPS
        } else {
            one
        }
    }

    /// Evenly: the file's own timing is in its delays.
    fn anim_curve(&self) -> Curve {
        Curve::Linear
    }

    fn paint(&self, bounds: Rect, status: Status, _theme: &Theme, scene: &mut Scene) {
        let Some(clip) = self.clip() else {
            return;
        };
        let Some(image) = clip.frame(self.frame_at(status.value)) else {
            return;
        };
        let align = self.alignment.resolve(frus_core::TextDirection::Ltr);
        let (dst, uv) = self.fit.apply_aligned(image.size(), bounds, align);
        let tint = Color::WHITE.fade(status.opacity * self.opacity);
        scene.draw_image_with(image, dst, uv, tint, false, self.filter_quality);
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        if self.exclude_from_semantics {
            return None;
        }
        let mut semantics = frus_core::SemanticsProperties::new(frus_core::Role::Image);
        if let Some(label) = self.semantic_label.as_deref() {
            semantics = semantics.label(label);
        }
        Some(semantics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frus_core::{ImageData, Primitive};

    fn solid(rgba: [u8; 4]) -> frus_image::Frame {
        frus_image::Frame {
            image: ImageData::from_rgba(2, 2, rgba.repeat(4)),
            delay_ms: 0,
        }
    }

    /// Red for 100 ms, green for 200 ms, blue for 100 ms: 0.4 s a play.
    fn clip() -> ClipHandle {
        let frames = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]
            .into_iter()
            .zip([100, 200, 100])
            .map(|(rgba, delay_ms)| frus_image::Frame {
                delay_ms,
                ..solid(rgba)
            })
            .collect();
        Arc::new(Clip::new(frames))
    }

    /// A widget already holding `clip`, as one does once its frames are decoded.
    fn showing(clip: ClipHandle) -> AnimatedImage {
        let widget = AnimatedImage::network("test://unused");
        let _ = widget.source.set(Remote::Ready(clip));
        widget
    }

    #[test]
    fn each_frame_is_shown_for_its_delay() {
        let clip = clip();
        assert_eq!(clip.frame_count(), 3);
        assert!((clip.duration() - 0.4).abs() < 1e-6);
        assert_eq!(clip.index_at(0.0), 0);
        assert_eq!(clip.index_at(0.099), 0);
        assert_eq!(clip.index_at(0.1), 1);
        assert_eq!(clip.index_at(0.299), 1);
        assert_eq!(clip.index_at(0.3), 2);
        // Past the end, the last frame.
        assert_eq!(clip.index_at(5.0), 2);
    }

    #[test]
    fn it_loops_by_default() {
        let widget = showing(clip());
        assert_eq!(Widget::<()>::anim_target(&widget), Some(LOOPS));
        assert_eq!(Widget::<()>::anim_initial(&widget), Some(0.0));
        assert!((Widget::<()>::anim_duration(&widget) - 0.4 * LOOPS).abs() < 1.0);
        // A quarter of the way into the third play: 0.1 s in, the green frame.
        assert_eq!(widget.frame_at(2.25), 1);
        assert_eq!(widget.frame_at(7.8), 2);
    }

    #[test]
    fn played_once_it_rests_on_the_last_frame() {
        let widget = showing(clip()).repeat(false);
        assert_eq!(Widget::<()>::anim_target(&widget), Some(1.0));
        assert_eq!(widget.frame_at(0.1), 0);
        assert_eq!(widget.frame_at(1.0), 2);
    }

    #[test]
    fn speed_scales_the_play_and_held_it_shows_the_first_frame() {
        let fast = showing(clip()).speed(2.0).repeat(false);
        assert!((Widget::<()>::anim_duration(&fast) - 0.2).abs() < 1e-6);
        let held = showing(clip()).animate(false);
        assert_eq!(Widget::<()>::anim_target(&held), None);
        assert_eq!(held.frame_at(0.6), 0);
    }

    #[test]
    fn a_still_picture_does_not_play() {
        let still = showing(Arc::new(Clip::new(vec![solid([9, 9, 9, 255])])));
        assert_eq!(Widget::<()>::anim_target(&still), None);
        assert_eq!(still.frame_count(), Some(1));
    }

    #[test]
    fn the_frame_painted_follows_the_value() {
        let clip = clip();
        let widget = showing(clip.clone());
        let painted = |value: f32| {
            let mut scene = Scene::new();
            let status = Status {
                value,
                ..Status::default()
            };
            let bounds = Rect::new(0.0, 0.0, 20.0, 20.0);
            Widget::<()>::paint(&widget, bounds, status, &Theme::default(), &mut scene);
            match &scene.primitives()[0] {
                Primitive::Image { image, .. } => image.clone(),
                other => panic!("an image, not {other:?}"),
            }
        };
        assert!(Arc::ptr_eq(&painted(0.0), &clip.frames[0]));
        assert!(Arc::ptr_eq(&painted(0.5), &clip.frames[1]));
        assert!(Arc::ptr_eq(&painted(0.9), &clip.frames[2]));
    }

    #[test]
    fn it_takes_its_own_size_or_the_one_given() {
        let widget = showing(clip());
        let style = Widget::<()>::style(&widget);
        assert_eq!(style.width, Dimension::Length(2.0));
        // Sized first: a size set later forgets the frames, to decode them at that size.
        let sized = AnimatedImage::network("test://unused").width(40.0);
        let _ = sized.source.set(Remote::Ready(clip()));
        let style = Widget::<()>::style(&sized);
        assert_eq!(style.width, Dimension::Length(40.0));
        assert_eq!(style.aspect_ratio, Some(1.0));
    }

    /// An animated PNG: three frames of 4 × 4, red, green and blue, 50 ms each.
    fn apng() -> &'static [u8] {
        static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        BYTES.get_or_init(|| {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, 4, 4);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_animated(3, 0).unwrap();
            let mut writer = encoder.write_header().unwrap();
            for rgba in [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
                writer.set_frame_delay(50, 1000).unwrap();
                writer.write_image_data(&rgba.repeat(16)).unwrap();
            }
            writer.finish().unwrap();
            bytes
        })
    }

    #[test]
    fn embedded_bytes_are_decoded_off_the_thread_and_played() {
        let bytes = apng();
        let mut widget = AnimatedImage::memory(bytes);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while matches!(widget.state(), State::Loading) {
            assert!(
                std::time::Instant::now() < deadline,
                "the decode never landed"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            // A widget is rebuilt every frame; the next one asks the store again.
            widget = AnimatedImage::memory(bytes);
        }
        assert_eq!(widget.state(), State::Ready);
        assert_eq!(widget.frame_count(), Some(3));
        assert!((widget.duration().unwrap() - 0.15).abs() < 1e-6);
        assert!(Widget::<()>::anim_target(&widget).is_some());
    }

    #[test]
    fn bytes_that_are_not_an_image_say_why() {
        static JUNK: &[u8] = b"not a picture at all";
        let mut widget = AnimatedImage::memory(JUNK);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while matches!(widget.state(), State::Loading) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
            widget = AnimatedImage::memory(JUNK);
        }
        assert!(widget.error().is_some());
        assert_eq!(Widget::<()>::anim_target(&widget), None);
        let style = Widget::<()>::style(&widget.size(10.0, 12.0));
        assert_eq!(style.height, Dimension::Length(12.0));
    }
}

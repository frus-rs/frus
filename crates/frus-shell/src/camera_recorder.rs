// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Recording a video from the camera** (milestone 1035, feature `video-recording`): the
//! frames the preview shows and the microphone's sound, in one file.
//!
//! Off the web, the recorder is one more listener of the camera's [`Sink`](super::Sink): each
//! frame is copied, on the camera's thread, into the platform's encoder. The camera's session
//! is not touched when a recording starts or stops, so the preview does not blink, pictures and
//! the image stream go on, and another camera may take over in the middle of a recording: its
//! frames are turned and scaled into the picture the file began with.
//!
//! In a browser there is a recorder already, and it is given the camera's stream.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{lock, CameraController, CameraError, Inner};
use crate::record_clock::Clock;
use crate::{DataSource, VideoPlayerController};

#[cfg(not(web))]
use super::{CameraImage, CameraImageFormat, FrameOrientation};
#[cfg(not(web))]
use crate::Permission;
#[cfg(not(web))]
use std::sync::{Arc, Mutex};
#[cfg(not(web))]
use std::time::Instant;

#[cfg(android)]
#[path = "camera_recorder_android.rs"]
mod platform;
#[cfg(all(windows, not(android), not(web)))]
#[path = "camera_recorder_windows.rs"]
mod platform;
#[cfg(web)]
#[path = "camera_recorder_web.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "camera_recorder_linux.rs"]
mod platform;
#[cfg(not(any(android, windows, web, target_os = "linux")))]
mod platform {
    //! No camera here yet, so nothing to record.

    use super::*;

    pub(super) enum Encoder {}

    pub(super) fn format() -> Result<Format, CameraError> {
        Err(super::super::platform::UNSUPPORTED)
    }

    impl Encoder {
        pub(super) fn start(_: &Spec, _: Arc<Mutex<Clock>>) -> Result<Self, CameraError> {
            Err(super::super::platform::UNSUPPORTED)
        }
        pub(super) fn frame(&mut self, _: &[u8], _: Duration) -> Result<(), CameraError> {
            match *self {}
        }
        pub(super) fn pause(&mut self) {
            match *self {}
        }
        pub(super) fn resume(&mut self) {
            match *self {}
        }
        pub(super) fn finish(self) -> Result<(), CameraError> {
            match self {}
        }
    }
}

/// How [`CameraController::start_video_recording_with`] records.
///
/// ```
/// use frus_shell::VideoRecordConfig;
/// let silent = VideoRecordConfig { audio: false, ..Default::default() };
/// assert_eq!(silent.path, None);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VideoRecordConfig {
    /// Whether the microphone is recorded too. On by default: the application must be allowed
    /// to use it, and the person is asked when the recording starts.
    pub audio: bool,
    /// Bits a second of the encoded pictures; `None`, the default, picks them from the size
    /// (about 4 million for 1280×720).
    pub bit_rate: Option<u32>,
    /// Bits a second of the encoded sound: 128 000 by default.
    pub audio_bit_rate: u32,
    /// The file to write, an `.mp4`: its folder is made if missing, and a file already there is
    /// replaced. `None`, the default, picks a name in the application's cache folder. Not used
    /// on the web, where the recording stays in the page's memory.
    pub path: Option<PathBuf>,
}

impl Default for VideoRecordConfig {
    fn default() -> Self {
        Self {
            audio: true,
            bit_rate: None,
            audio_bit_rate: 128_000,
            path: None,
        }
    }
}

/// A finished video, from [`CameraController::stop_video_recording`].
#[derive(Clone, Debug)]
pub struct VideoRecording {
    source: DataSource,
    duration: Duration,
    mime_type: String,
    #[cfg(web)]
    blob: super::platform::PageOnly<wasm_bindgen::JsValue>,
}

impl VideoRecording {
    /// The file it is in; `None` on the web, where it stays in the page's memory.
    pub fn path(&self) -> Option<&Path> {
        match &self.source {
            DataSource::File(path) => Some(path),
            _ => None,
        }
    }

    /// How long it is, pauses left out, as the recorder timed it.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Its format: `video/mp4` (H.264 and AAC), or `video/webm` from a browser or a Linux
    /// desktop that has no encoder for those.
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }

    /// Where a player reads it from.
    pub fn data_source(&self) -> &DataSource {
        &self.source
    }

    /// A player for it.
    pub fn player(&self) -> VideoPlayerController {
        VideoPlayerController::new(self.source.clone())
    }

    /// Its bytes: to send it, or keep it elsewhere. All of them in memory: for a long video,
    /// read the file at [`path`](Self::path) a piece at a time instead.
    pub async fn bytes(&self) -> Result<Vec<u8>, CameraError> {
        #[cfg(web)]
        {
            platform::bytes(&self.blob.0).await
        }
        #[cfg(not(web))]
        {
            let path = self.path().map(Path::to_path_buf);
            blocking::unblock(move || match path {
                Some(path) => {
                    std::fs::read(&path).map_err(|e| CameraError::Platform(e.to_string()))
                }
                None => Err(CameraError::NotRecording),
            })
            .await
        }
    }
}

/// The recording of a controller.
#[derive(Default)]
pub(super) enum Slot {
    #[default]
    Idle,
    /// Asked for, or being closed: neither can be asked again meanwhile.
    Busy,
    Running(Running),
    /// Closed with the camera, before the application asked for it: kept for when it does.
    #[cfg(not(web))]
    Ended(Result<VideoRecording, CameraError>),
    /// The same in a browser, which gives the last of it later; and how long it is.
    #[cfg(web)]
    Ended(Running, Duration),
}

#[cfg(not(web))]
type Running = Arc<Active>;
#[cfg(web)]
type Running = platform::Active;

impl CameraController {
    /// **Starts recording** what the preview shows, with the microphone's sound, into a new
    /// file of the application's cache folder.
    ///
    /// Call it from an `async` handler: the microphone's question waits for the person. With
    /// `frus build`, declare `camera` and `microphone` among the permissions.
    ///
    /// ```no_run
    /// # async fn f(camera: frus_shell::CameraController) -> Result<(), frus_shell::CameraError> {
    /// camera.start_video_recording().await?;
    /// // … the person films …
    /// let video = camera.stop_video_recording().await?;
    /// println!("{:?}, {:?}", video.path(), video.duration());
    /// let player = video.player(); // for a `VideoPlayer`
    /// # let _ = player;
    /// # Ok(()) }
    /// ```
    ///
    /// The video stands the way the device was held when it started. The front camera is
    /// recorded as others see the person, not mirrored as its preview is.
    pub async fn start_video_recording(&self) -> Result<(), CameraError> {
        self.start_video_recording_with(VideoRecordConfig::default())
            .await
    }

    /// **Starts recording** with `config`: without the sound, at another quality, into a file
    /// of your own.
    pub async fn start_video_recording_with(
        &self,
        config: VideoRecordConfig,
    ) -> Result<(), CameraError> {
        self.inner.with_session(|_| Ok(()))?;
        {
            let mut slot = lock(&self.inner.recording);
            if matches!(*slot, Slot::Busy | Slot::Running(_)) {
                return Err(CameraError::AlreadyRecording);
            }
            *slot = Slot::Busy;
        }
        // Given back whatever happens, the future being dropped included.
        let claim = Claim(self.inner.clone());
        #[cfg(not(web))]
        if config.audio {
            let status = Permission::Microphone.request().await;
            if !status.is_granted() {
                return Err(CameraError::MicrophoneDenied(status));
            }
        }
        #[cfg(web)]
        let running = platform::start(&self.inner, &config).await?;
        #[cfg(not(web))]
        let running = {
            let inner = self.inner.clone();
            blocking::unblock(move || Active::start(&inner, config)).await?
        };
        claim.keep(running);
        // The camera may have been closed while the encoder was starting.
        if self.inner.with_session(|_| Ok(())).is_err() {
            self.inner.end_recording();
        }
        Ok(())
    }

    /// **Stops** and closes the file: the video, ready to play or send.
    ///
    /// A recording also ends when its camera closes: the application going to the background,
    /// [`pause_preview`](Self::pause_preview), [`dispose`](Self::dispose). Its file is closed
    /// there and then, so nothing filmed is lost, and this hands it over.
    pub async fn stop_video_recording(&self) -> Result<VideoRecording, CameraError> {
        let running = {
            let mut slot = lock(&self.inner.recording);
            match std::mem::take(&mut *slot) {
                Slot::Idle => return Err(CameraError::NotRecording),
                #[cfg(not(web))]
                Slot::Ended(ended) => return ended,
                #[cfg(web)]
                Slot::Ended(running, duration) => Some((running, duration)),
                Slot::Busy => {
                    *slot = Slot::Busy;
                    None
                }
                Slot::Running(running) => {
                    *slot = Slot::Busy;
                    #[cfg(web)]
                    let running = {
                        let duration = running.stop();
                        (running, duration)
                    };
                    Some(running)
                }
            }
        };
        let Some(running) = running else {
            return self.inner.being_closed().await;
        };
        let _claim = Claim(self.inner.clone());
        #[cfg(web)]
        {
            let (running, duration) = running;
            running.gather(duration).await
        }
        #[cfg(not(web))]
        {
            let inner = self.inner.clone();
            blocking::unblock(move || running.finish(&inner)).await
        }
    }

    /// **Pauses** the recording: what follows
    /// [`resume_video_recording`](Self::resume_video_recording) goes on in the same file. The
    /// preview goes on.
    pub fn pause_video_recording(&self) -> Result<(), CameraError> {
        match &*lock(&self.inner.recording) {
            Slot::Running(running) => running.pause(),
            _ => Err(CameraError::NotRecording),
        }
    }

    /// **Resumes** after [`pause_video_recording`](Self::pause_video_recording).
    pub fn resume_video_recording(&self) -> Result<(), CameraError> {
        match &*lock(&self.inner.recording) {
            Slot::Running(running) => running.resume(),
            _ => Err(CameraError::NotRecording),
        }
    }

    /// Whether a video is being recorded, paused or not.
    pub fn is_recording_video(&self) -> bool {
        matches!(*lock(&self.inner.recording), Slot::Running(_))
    }

    /// Whether the recording going on is paused.
    pub fn is_video_recording_paused(&self) -> bool {
        match &*lock(&self.inner.recording) {
            Slot::Running(running) => running.is_paused(),
            _ => false,
        }
    }

    /// How long has been recorded so far, pauses left out: for the counter on the screen.
    pub fn video_recording_elapsed(&self) -> Duration {
        match &*lock(&self.inner.recording) {
            Slot::Running(running) => running.elapsed(),
            _ => Duration::ZERO,
        }
    }
}

/// The slot while it is [`Slot::Busy`]: idle again when this is dropped.
struct Claim(std::sync::Arc<Inner>);

impl Claim {
    fn keep(self, running: Running) {
        *lock(&self.0.recording) = Slot::Running(running);
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut slot = lock(&self.0.recording);
        if matches!(*slot, Slot::Busy) {
            *slot = Slot::Idle;
        }
    }
}

impl Inner {
    /// Closes the recording going on, if there is one, and keeps it for
    /// [`CameraController::stop_video_recording`]. Before the camera closes.
    pub(super) fn end_recording(&self) {
        let running = {
            let mut slot = lock(&self.recording);
            match std::mem::take(&mut *slot) {
                Slot::Running(running) => {
                    *slot = Slot::Busy;
                    running
                }
                other => {
                    *slot = other;
                    return;
                }
            }
        };
        log::info!("camera: the recording ends with the camera");
        #[cfg(not(web))]
        let ended = Slot::Ended(running.finish(self));
        #[cfg(web)]
        let ended = {
            let duration = running.stop();
            Slot::Ended(running, duration)
        };
        *lock(&self.recording) = ended;
    }

    /// Waits for a recording another thread is closing.
    #[cfg(not(web))]
    async fn being_closed(self: &std::sync::Arc<Self>) -> Result<VideoRecording, CameraError> {
        let inner = self.clone();
        blocking::unblock(move || {
            let since = Instant::now();
            while since.elapsed() < Duration::from_secs(15) {
                {
                    let mut slot = lock(&inner.recording);
                    match std::mem::take(&mut *slot) {
                        Slot::Ended(ended) => return ended,
                        Slot::Idle => return Err(CameraError::NotRecording),
                        other => *slot = other,
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(CameraError::NotRecording)
        })
        .await
    }

    /// A page has one thread: nothing else is closing it.
    #[cfg(web)]
    async fn being_closed(&self) -> Result<VideoRecording, CameraError> {
        Err(CameraError::NotRecording)
    }
}

/// The bits a second for pictures of this size: a phone's own camera gives about as many.
fn bit_rate_for(width: u32, height: u32) -> u32 {
    (u64::from(width) * u64::from(height) * 4).clamp(600_000, 40_000_000) as u32
}

/// A file's format: its extension and its MIME type.
#[cfg(not(web))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Format {
    extension: &'static str,
    mime_type: &'static str,
}

#[cfg(all(not(web), any(android, windows, target_os = "linux")))]
const MP4: Format = Format {
    extension: "mp4",
    mime_type: "video/mp4",
};

/// What an encoder is made for.
#[cfg(not(web))]
#[derive(Clone, Debug)]
#[cfg_attr(not(any(android, windows, target_os = "linux")), allow(dead_code))]
struct Spec {
    path: PathBuf,
    /// Even, as the encoders ask.
    width: u32,
    height: u32,
    /// The clockwise turn that stands the pictures upright.
    degrees: u32,
    bit_rate: u32,
    /// The sound's bits a second; `None` without the microphone.
    audio: Option<u32>,
}

#[cfg(not(web))]
impl Spec {
    /// Bytes from one row of an NV12 picture to the next: a multiple of four, as GStreamer
    /// lays them out.
    fn stride(&self) -> usize {
        self.width.next_multiple_of(4) as usize
    }
}

/// A recording going on.
#[cfg(not(web))]
pub(super) struct Active {
    path: PathBuf,
    format: Format,
    /// Paused until the first frame: the file begins with a picture.
    clock: Arc<Mutex<Clock>>,
    feed: Mutex<Feed>,
}

/// What the camera's thread uses for a frame.
#[cfg(not(web))]
struct Feed {
    encoder: Option<platform::Encoder>,
    size: (u32, u32),
    stride: usize,
    /// The clockwise quarter turns the file's reader applies.
    file_turns: u32,
    /// The quarter turns that put the camera's frames in the file's picture; worked out at the
    /// first frame of each camera.
    turns: Option<u32>,
    /// Paused by the person, not waiting for the first frame.
    paused: bool,
    frames: u64,
    /// The time spent on them, on the camera's thread.
    spent: Duration,
    picture: Vec<u8>,
    failure: Option<CameraError>,
}

#[cfg(not(web))]
impl Active {
    fn start(inner: &Inner, config: VideoRecordConfig) -> Result<Arc<Self>, CameraError> {
        let ((width, height), orientation) =
            inner.with_session(|s| Ok((s.preview_size(), s.orientation())))?;
        let format = platform::format()?;
        let path = match config.path {
            Some(path) => path,
            None => super::cache_file("VID", format.extension).ok_or(CameraError::Unsupported(
                "no cache folder: give the recording a path",
            ))?,
        };
        let io = |e: std::io::Error| CameraError::Platform(format!("{}: {e}", path.display()));
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(io)?;
        }
        std::fs::File::create(&path).map_err(io)?;
        let turns = upright_turns(orientation);
        let spec = Spec {
            path: path.clone(),
            width: (width & !1).max(2),
            height: (height & !1).max(2),
            degrees: turns * 90,
            bit_rate: config
                .bit_rate
                .unwrap_or_else(|| bit_rate_for(width, height)),
            audio: config.audio.then_some(config.audio_bit_rate),
        };
        let clock = Arc::new(Mutex::new(Clock::waiting()));
        let encoder = match platform::Encoder::start(&spec, clock.clone()) {
            Ok(encoder) => encoder,
            Err(err) => {
                let _ = std::fs::remove_file(&path);
                return Err(err);
            }
        };
        log::info!(
            "camera: recording {}×{} at {}°, {} kbit/s{}",
            spec.width,
            spec.height,
            spec.degrees,
            spec.bit_rate / 1000,
            if spec.audio.is_some() {
                ", with sound"
            } else {
                ""
            }
        );
        let active = Arc::new(Self {
            path,
            format,
            clock,
            feed: Mutex::new(Feed {
                encoder: Some(encoder),
                size: (spec.width, spec.height),
                stride: spec.stride(),
                file_turns: turns,
                turns: None,
                paused: false,
                frames: 0,
                spent: Duration::ZERO,
                picture: Vec::new(),
                failure: None,
            }),
        });
        inner.sink.record(Some(active.clone()));
        Ok(active)
    }

    /// A frame, on the camera's thread.
    pub(super) fn frame(&self, image: &CameraImage<'_>) {
        let mut feed = lock(&self.feed);
        let feed = &mut *feed;
        let Some(encoder) = feed.encoder.as_mut() else {
            return;
        };
        if feed.paused || feed.failure.is_some() {
            return;
        }
        let now = Instant::now();
        let at = {
            let mut clock = lock(&self.clock);
            clock.resume(now);
            clock.elapsed(now)
        };
        let turns = *feed
            .turns
            .get_or_insert_with(|| (4 + upright_turns(image.orientation) - feed.file_turns) % 4);
        // Android's camera gives full-range BT.601; the others the limited range of a video.
        let full = cfg!(android);
        fit(
            image,
            turns,
            feed.size,
            feed.stride,
            full,
            &mut feed.picture,
        );
        match encoder.frame(&feed.picture, at) {
            Ok(()) => {
                feed.frames += 1;
                feed.spent += now.elapsed();
            }
            Err(err) => {
                log::warn!("camera: the recording stopped ({err})");
                feed.failure = Some(err);
            }
        }
    }

    /// Another camera takes over: its frames may be turned another way.
    pub(super) fn camera_changed(&self) {
        lock(&self.feed).turns = None;
    }

    fn pause(&self) -> Result<(), CameraError> {
        let mut feed = lock(&self.feed);
        if !feed.paused {
            feed.paused = true;
            lock(&self.clock).pause(Instant::now());
            if let Some(encoder) = feed.encoder.as_mut() {
                encoder.pause();
            }
        }
        Ok(())
    }

    fn resume(&self) -> Result<(), CameraError> {
        let mut feed = lock(&self.feed);
        if feed.paused {
            feed.paused = false;
            // The clock goes on with the next frame, as it began with the first.
            if let Some(encoder) = feed.encoder.as_mut() {
                encoder.resume();
            }
        }
        Ok(())
    }

    fn is_paused(&self) -> bool {
        lock(&self.feed).paused
    }

    fn elapsed(&self) -> Duration {
        lock(&self.clock).elapsed(Instant::now())
    }

    /// Closes the file. Blocks for as long as the encoder needs.
    fn finish(&self, inner: &Inner) -> Result<VideoRecording, CameraError> {
        inner.sink.record(None);
        let (encoder, frames, spent, failure) = {
            let mut feed = lock(&self.feed);
            lock(&self.clock).pause(Instant::now());
            (
                feed.encoder.take(),
                feed.frames,
                feed.spent,
                feed.failure.take(),
            )
        };
        let closed = encoder.map_or(Err(CameraError::NotRecording), |e| e.finish());
        let ended = match (failure, closed) {
            _ if frames == 0 => Err(CameraError::NothingRecorded),
            (Some(err), _) | (None, Err(err)) => Err(err),
            (None, Ok(())) => Ok(()),
        };
        if let Err(err) = ended {
            // A file that is not whole plays nowhere.
            let _ = std::fs::remove_file(&self.path);
            return Err(err);
        }
        let duration = self.elapsed();
        log::info!(
            "camera: recorded {frames} frames in {duration:.1?}, {:.1?} of work each",
            spent / frames.max(1) as u32
        );
        Ok(VideoRecording {
            source: DataSource::File(self.path.clone()),
            duration,
            mime_type: self.format.mime_type.into(),
        })
    }
}

/// The clockwise quarter turns that stand a camera's frame upright, unmirrored, from the
/// orientation its preview is drawn with.
#[cfg(not(web))]
fn upright_turns(orientation: FrameOrientation) -> u32 {
    let turns = orientation.quarter_turns() % 4;
    if orientation.mirrored() {
        // The preview mirrors first, which reverses its turn (`preview_orientation`).
        (4 - turns) % 4
    } else {
        turns
    }
}

/// A pixel's colour in BT.601: limited range from RGB, the camera's own from YUV.
#[cfg(not(web))]
fn yuv(image: &CameraImage<'_>, x: u32, y: u32) -> [u8; 3] {
    let sample = |plane: usize, x: usize, y: usize, offset: usize, missing: u8| {
        image.planes.get(plane).map_or(missing, |p| {
            p.bytes
                .get(y * p.row_stride + x * p.pixel_stride + offset)
                .copied()
                .unwrap_or(missing)
        })
    };
    let (x, y) = (x as usize, y as usize);
    match image.format {
        CameraImageFormat::Yuv420 => [
            sample(0, x, y, 0, 16),
            sample(1, x / 2, y / 2, 0, 128),
            sample(2, x / 2, y / 2, 0, 128),
        ],
        CameraImageFormat::Nv12 => [
            sample(0, x, y, 0, 16),
            sample(1, x / 2, y / 2, 0, 128),
            sample(1, x / 2, y / 2, 1, 128),
        ],
        CameraImageFormat::Rgba8 => {
            let [r, g, b] = [0, 1, 2].map(|c| i32::from(sample(0, x, y, c, 0)));
            [
                ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16,
                ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128,
                ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128,
            ]
            .map(|c| c.clamp(0, 255) as u8)
        }
    }
}

/// NV12's row of colours from NV21's, or the other way.
#[cfg(not(web))]
fn swap_pairs(row: &mut [u8]) {
    for pair in row.as_chunks_mut::<2>().0 {
        pair.swap(0, 1);
    }
}

/// Turns a plane upside down where it is: rows of `width` bytes, `stride` apart, whose samples
/// are `size` bytes long.
#[cfg(not(web))]
fn half_turn(plane: &mut [u8], stride: usize, width: usize, size: usize) {
    let mut rows = plane.chunks_exact_mut(stride).map(|row| &mut row[..width]);
    let turn = |row: &mut [u8]| {
        row.reverse();
        if size == 2 {
            swap_pairs(row);
        }
    };
    while let Some(top) = rows.next() {
        if let Some(bottom) = rows.next_back() {
            top.swap_with_slice(bottom);
            turn(bottom);
        }
        turn(top);
    }
}

/// Full-range luma brought into the limited range (16 to 235).
#[cfg(not(web))]
fn limited_luma(y: u8) -> u8 {
    // 219 / 255, in 65536ths: a shape the compiler turns into vector instructions.
    ((u32::from(y) * 56_284 + 0x8000 + (16 << 16)) >> 16) as u8
}

/// A full-range colour difference brought into the limited range (16 to 240, about 128).
#[cfg(not(web))]
fn limited_chroma(c: u8) -> u8 {
    // 224 / 255 about 128, in 65536ths.
    ((u32::from(c) * 57_569 + 1_052_560) >> 16) as u8
}

/// `image`, turned clockwise by `turns` quarters, in an NV12 picture of `size` with rows
/// `stride` bytes apart. One of another shape is scaled to fit, on black. The picture is of
/// the limited range; `full` says that the YUV samples of `image` are not.
#[cfg(not(web))]
fn fit(
    image: &CameraImage<'_>,
    turns: u32,
    (width, height): (u32, u32),
    stride: usize,
    full: bool,
    out: &mut Vec<u8>,
) {
    let full = full && image.format != CameraImageFormat::Rgba8;
    let (w, h) = (width as usize, height as usize);
    let luma_len = stride * h;
    out.resize(luma_len + stride * (h / 2), 0);
    let (luma, chroma) = out.split_at_mut(luma_len);

    // The same picture, give or take the odd row an encoder cannot take: what every frame is
    // until another camera takes over. A phone's two cameras are mounted half a turn apart, so
    // that turn is a copy too.
    let same = turns.is_multiple_of(2) && image.width & !1 == width && image.height & !1 == height;
    if same && image.format != CameraImageFormat::Rgba8 {
        let row = |plane: usize, y: usize, len: usize| {
            image.planes.get(plane).and_then(|p| {
                let start = y * p.row_stride;
                // The last row of a plane may stop at its last sample.
                let end = (start + len).min(p.bytes.len());
                p.bytes.get(start..end).map(|b| (b, p.pixel_stride))
            })
        };
        for (y, to) in luma.chunks_exact_mut(stride).enumerate() {
            if let Some((from, 1)) = row(0, y, w) {
                to[..from.len()].copy_from_slice(from);
            }
        }
        // How the two colours lie. The camera's memory is often slow to read a byte at a time,
        // and nearly every camera interleaves them: whole rows are copied, then put in order.
        let (first, swapped) = match (image.format, image.planes) {
            (CameraImageFormat::Yuv420, [_, u, v, ..]) => {
                let after = v.bytes.as_ptr() as isize - u.bytes.as_ptr() as isize;
                match (u.pixel_stride, after) {
                    (2, 1) => (1, false),
                    (2, -1) => (2, true),
                    _ => (0, false),
                }
            }
            _ => (1, false),
        };
        for (y, to) in chroma.chunks_exact_mut(stride).enumerate() {
            if first != 0 {
                if let Some((from, _)) = row(first, y, w) {
                    to[..from.len()].copy_from_slice(from);
                    // Android's planes stop at their own last sample: the other colour's is in
                    // the other plane.
                    let other = image.planes.get(3 - first).map(|p| p.bytes);
                    if let (true, Some(other)) = (from.len() < w, other) {
                        to[w - 1] = other.last().copied().unwrap_or(128);
                    }
                }
                if swapped {
                    swap_pairs(&mut to[..w]);
                }
                continue;
            }
            let wide = |p: usize| image.planes.get(p).map_or(0, |p| p.pixel_stride) * (w / 2);
            if let (Some((u, step_u)), Some((v, step_v))) = (row(1, y, wide(1)), row(2, y, wide(2)))
            {
                let samples = u.iter().step_by(step_u).zip(v.iter().step_by(step_v));
                for (pair, (u, v)) in to.as_chunks_mut::<2>().0.iter_mut().zip(samples) {
                    *pair = [*u, *v];
                }
            }
        }
        if turns == 2 {
            half_turn(luma, stride, w, 1);
            half_turn(chroma, stride, w, 2);
        }
        if full {
            for row in luma.chunks_exact_mut(stride) {
                row[..w].iter_mut().for_each(|y| *y = limited_luma(*y));
            }
            for row in chroma.chunks_exact_mut(stride) {
                row[..w].iter_mut().for_each(|c| *c = limited_chroma(*c));
            }
        }
        return;
    }

    let (sw, sh) = (image.width.max(1), image.height.max(1));
    let (rw, rh) = if turns % 2 == 1 { (sh, sw) } else { (sw, sh) };
    let scale = (width as f32 / rw as f32).min(height as f32 / rh as f32);
    let (left, top) = (
        (width as f32 - rw as f32 * scale) / 2.0,
        (height as f32 - rh as f32 * scale) / 2.0,
    );
    // Where each column and row of the file's picture falls in the turned frame; `None` beside
    // it. Worked out once for each, not for every pixel.
    let along = |count: usize, start: f32, end: u32| -> Vec<Option<u32>> {
        (0..count)
            .map(|i| (i as f32 + 0.5 - start) / scale)
            .map(|at| (at >= 0.0 && at < end as f32).then_some(at as u32))
            .collect()
    };
    let (columns, rows) = (along(w, left, rw), along(h, top, rh));
    let colour = |x: usize, y: usize| {
        let (Some(rx), Some(ry)) = (columns[x], rows[y]) else {
            return [16, 128, 128];
        };
        let (x, y) = match turns {
            1 => (ry, sh - 1 - rx),
            2 => (sw - 1 - rx, sh - 1 - ry),
            3 => (sw - 1 - ry, rx),
            _ => (rx, ry),
        };
        match yuv(image, x, y) {
            [y, u, v] if full => [limited_luma(y), limited_chroma(u), limited_chroma(v)],
            limited => limited,
        }
    };
    for y in 0..h {
        for x in 0..w {
            luma[y * stride + x] = colour(x, y)[0];
        }
    }
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let [_, u, v] = colour(x * 2, y * 2);
            chroma[y * stride + x * 2] = u;
            chroma[y * stride + x * 2 + 1] = v;
        }
    }
}

#[cfg(all(test, not(web)))]
#[path = "camera_recorder_tests.rs"]
mod tests;

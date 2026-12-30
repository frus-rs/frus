// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A video made smaller before it is sent (feature `video-reduction`, milestone 1046): what
//! [`VideoReduction`] asks of each platform.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::controller::{DataSource, VideoError, VideoPlayerController};
#[cfg(not(target_arch = "wasm32"))]
use super::place;
#[cfg(any(target_os = "android", target_os = "linux", windows))]
use super::place::Place;

#[cfg(target_os = "android")]
#[path = "reduction/android.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "reduction/linux.rs"]
mod platform;
#[cfg(target_arch = "wasm32")]
#[path = "reduction/web.rs"]
mod platform;
#[cfg(windows)]
#[path = "reduction/windows.rs"]
mod platform;

/// Makes a video smaller: what a phone films, before it is sent.
///
/// ```no_run
/// use frus_shell::{DataSource, VideoReduction};
///
/// # async fn run() -> Result<(), frus_shell::VideoReductionError> {
/// let film = DataSource::File("holidays.mp4".into());
/// let small = VideoReduction::new()
///     .max_side(1280)
///     .of_with(&film, |done| println!("{:.0} %", done * 100.0))
///     .await?;
/// println!("{} by {}, {:?}", small.width(), small.height(), small.path());
/// # Ok(()) }
/// ```
///
/// The new video is an MPEG-4 with H.264 pictures and AAC sound, which every device plays; a
/// WebM where a Linux desktop or a browser has no encoder for those. It keeps the pictures and
/// the sound, and **not the place it was filmed at**, which phones write in theirs.
///
/// The platform's own decoders and encoders do the work, off the interface's thread. A
/// browser has no such tool: the video is played, unseen and unheard, and recorded again, which
/// takes **as long as it lasts**, while the page is visible. macOS and iOS answer [`VideoReductionError::Unsupported`].
///
/// Dropping the future gives up, and leaves no file behind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoReduction {
    max_width: Option<u32>,
    max_height: Option<u32>,
    bit_rate: Option<u32>,
    audio_bit_rate: u32,
    sound: bool,
    path: Option<PathBuf>,
}

impl Default for VideoReduction {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoReduction {
    /// The video's own size, with its sound, at a rate that suits the size.
    pub fn new() -> Self {
        Self {
            max_width: None,
            max_height: None,
            bit_rate: None,
            audio_bit_rate: 128_000,
            sound: true,
            path: None,
        }
    }

    /// The most pixels of width **and** of height: what suits a video, held either way. 1280 is
    /// what "720p" is.
    #[must_use]
    pub fn max_side(self, pixels: u32) -> Self {
        self.max_width(pixels).max_height(pixels)
    }

    /// The most pixels of width, the video standing as it plays. The height follows, and a
    /// smaller video is not enlarged.
    #[must_use]
    pub fn max_width(mut self, pixels: u32) -> Self {
        self.max_width = Some(pixels);
        self
    }

    /// The most pixels of height. The width follows, and a smaller video is not enlarged.
    #[must_use]
    pub fn max_height(mut self, pixels: u32) -> Self {
        self.max_height = Some(pixels);
        self
    }

    /// Bits a second of the pictures. Unless said, it follows the size: about 2.5 million for
    /// 1280×720. Never more than the video has already, where the platform tells.
    #[must_use]
    pub fn bit_rate(mut self, bits: u32) -> Self {
        self.bit_rate = Some(bits);
        self
    }

    /// Bits a second of the sound, where it is written again: 128 000 unless said.
    #[must_use]
    pub fn audio_bit_rate(mut self, bits: u32) -> Self {
        self.audio_bit_rate = bits;
        self
    }

    /// Whether the sound is kept: it is, unless said.
    #[must_use]
    pub fn sound(mut self, kept: bool) -> Self {
        self.sound = kept;
        self
    }

    /// The file to write: its folder is made if missing, and a file already there is replaced
    /// once the new one is whole. Unless said, a name in the application's cache folder. Not
    /// used on the web, where the video stays in the page's memory.
    #[must_use]
    pub fn path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Makes `video` smaller.
    ///
    /// # Errors
    ///
    /// [`Source`](VideoReductionError::Source) when it cannot be read or has no picture,
    /// [`Failed`](VideoReductionError::Failed) when the new one cannot be written, and
    /// [`Unsupported`](VideoReductionError::Unsupported) where frus has nothing to do it with.
    pub async fn of(&self, video: &DataSource) -> Result<ReducedVideo, VideoReductionError> {
        self.of_with(video, |_| ()).await
    }

    /// Makes `video` smaller, and says how far it is: from 0 to 1, several times a second, on
    /// the thread that waits.
    ///
    /// # Errors
    ///
    /// As [`of`](Self::of).
    pub async fn of_with(
        &self,
        video: &DataSource,
        progress: impl FnMut(f32),
    ) -> Result<ReducedVideo, VideoReductionError> {
        #[cfg(target_arch = "wasm32")]
        {
            platform::reduce(self, video, progress).await
        }
        #[cfg(any(target_os = "android", target_os = "linux", windows))]
        {
            let (how, video) = (self.clone(), video.clone());
            watch::follow(progress, move |watch| how.here(&video, watch)).await
        }
        #[cfg(not(any(
            target_os = "android",
            target_os = "linux",
            target_arch = "wasm32",
            windows
        )))]
        {
            let _ = (video, progress);
            Err(VideoReductionError::Unsupported(
                "frus makes videos smaller on Android, Windows, Linux and the Web for now",
            ))
        }
    }

    /// Makes a video held in memory smaller: what a page has of a file that was picked.
    /// Elsewhere it goes through a file of the cache, removed after: with a path,
    /// [`of_with`](Self::of_with) copies nothing.
    ///
    /// # Errors
    ///
    /// As [`of`](Self::of).
    pub async fn of_bytes(
        &self,
        video: impl Into<Vec<u8>>,
        progress: impl FnMut(f32),
    ) -> Result<ReducedVideo, VideoReductionError> {
        let video: Vec<u8> = video.into();
        #[cfg(target_arch = "wasm32")]
        {
            platform::reduce_bytes(self, &video, progress).await
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let kept = blocking::unblock(move || place::Kept::new(&video)).await?;
            let source = DataSource::File(kept.path().to_path_buf());
            self.of_with(&source, progress).await
        }
    }

    /// The work itself, on the thread it is called from.
    #[cfg(any(target_os = "android", target_os = "linux", windows))]
    fn here(
        &self,
        video: &DataSource,
        watch: &watch::Watch,
    ) -> Result<ReducedVideo, VideoReductionError> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let failed = |path: &Path, why: std::io::Error| {
            VideoReductionError::Failed(format!("{}: {why}", path.display()))
        };
        let from = Place::of(video)?;
        let (extension, mime_type) = platform::format()?;
        let number = format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = match &self.path {
            Some(path) => std::path::absolute(path).map_err(|why| failed(path, why))?,
            None => place::folder().join(format!("reduced-{number}.{extension}")),
        };
        let folder = path.parent().unwrap_or(Path::new(""));
        std::fs::create_dir_all(folder).map_err(|why| failed(folder, why))?;
        // Written aside, and given its name once whole: it may be the video's own.
        let aside = Aside(path.with_file_name(format!("frus-{number}.{extension}")));
        let made = platform::reduce(&from, &aside.0, self, watch)?;
        // Given up while its last picture was written: nobody wants the file any more.
        if !watch.finish() {
            return Err(VideoReductionError::Failed("given up".into()));
        }
        std::fs::rename(&aside.0, &path).map_err(|why| failed(&path, why))?;
        let bytes = std::fs::metadata(&path).map_err(|why| failed(&path, why))?;
        Ok(ReducedVideo {
            source: DataSource::File(path),
            duration: made.duration,
            size: made.size,
            length: bytes.len(),
            mime_type: mime_type.to_owned(),
        })
    }

    /// The new size of a video of `width` by `height`: as wide and as high as allowed, in even
    /// numbers, which the encoders ask for.
    #[cfg_attr(
        not(any(
            target_os = "android",
            target_os = "linux",
            target_arch = "wasm32",
            windows
        )),
        allow(dead_code)
    )]
    fn size(&self, width: u32, height: u32) -> (u32, u32) {
        let fits = |most: Option<u32>, side: u32| {
            most.map_or(1.0, |most| f64::from(most.max(2)) / f64::from(side.max(1)))
        };
        let scale = fits(self.max_width, width)
            .min(fits(self.max_height, height))
            .min(1.0);
        let even = |side: u32, most: Option<u32>| {
            let wanted = (f64::from(side) * scale / 2.0).round() as u32 * 2;
            // Rounded, never past the limit nor the video itself.
            let most = most.unwrap_or(u32::MAX).min(side) / 2 * 2;
            wanted.min(most).max(2)
        };
        (even(width, self.max_width), even(height, self.max_height))
    }

    /// Bits a second for pictures of this size, out of a video that has `source` of them.
    #[cfg_attr(
        not(any(
            target_os = "android",
            target_os = "linux",
            target_arch = "wasm32",
            windows
        )),
        allow(dead_code)
    )]
    fn rate(&self, (width, height): (u32, u32), source: Option<u32>) -> u32 {
        let suits = u64::from(width) * u64::from(height) * 27 / 10;
        let wanted = self
            .bit_rate
            .unwrap_or(suits.clamp(200_000, 20_000_000) as u32);
        // Under a hundred thousand is a figure the file has wrong, not a video.
        match source.filter(|source| *source >= 100_000) {
            Some(source) => wanted.min(source),
            None => wanted,
        }
        .max(50_000)
    }
}

/// A file on its way, removed unless it was given its name.
#[cfg(any(target_os = "android", target_os = "linux", windows))]
struct Aside(PathBuf);

#[cfg(any(target_os = "android", target_os = "linux", windows))]
impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What a platform says of the video it wrote, standing as it plays.
#[cfg(any(target_os = "android", target_os = "linux", windows))]
struct Made {
    duration: Duration,
    size: (u32, u32),
}

/// How far the work is, between its thread and the one that waits.
#[cfg(any(target_os = "android", target_os = "linux", windows))]
mod watch {
    use std::future::{poll_fn, Future};
    use std::pin::Pin;
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::task::Waker;

    const WORKING: u8 = 0;
    const LEFT: u8 = 1;
    const WHOLE: u8 = 2;

    #[derive(Default)]
    pub(super) struct Watch {
        done: Mutex<(f32, Option<Waker>)>,
        /// Settled once, by the first of the two: left by who waits, or whole.
        state: AtomicU8,
    }

    impl Watch {
        /// Says how far the work is, from 0 to 1.
        pub(super) fn tell(&self, done: f32) {
            let mut known = self.done.lock().unwrap_or_else(PoisonError::into_inner);
            let done = done.clamp(0.0, 1.0);
            if done > known.0 {
                known.0 = done;
                if let Some(waker) = known.1.take() {
                    waker.wake();
                }
            }
        }

        /// Whether nobody waits any more: the work is to stop.
        pub(super) fn given_up(&self) -> bool {
            self.state.load(Ordering::Relaxed) == LEFT
        }

        /// Says the video is whole; `false` when it was given up before.
        pub(super) fn finish(&self) -> bool {
            self.settle(WHOLE)
        }

        fn settle(&self, state: u8) -> bool {
            let settled =
                self.state
                    .compare_exchange(WORKING, state, Ordering::Relaxed, Ordering::Relaxed);
            settled.is_ok()
        }

        fn look(&self, waker: &Waker) -> f32 {
            let mut known = self.done.lock().unwrap_or_else(PoisonError::into_inner);
            known.1 = Some(waker.clone());
            known.0
        }
    }

    /// Does `work` on another thread, and says how far it is on this one.
    pub(super) async fn follow<T: Send + 'static>(
        mut progress: impl FnMut(f32),
        work: impl FnOnce(&Watch) -> T + Send + 'static,
    ) -> T {
        struct Leaving(Arc<Watch>);
        impl Drop for Leaving {
            fn drop(&mut self) {
                self.0.settle(LEFT);
            }
        }
        let watch = Arc::new(Watch::default());
        let leaving = Leaving(watch.clone());
        let mut work = blocking::unblock(move || work(&watch));
        let mut said = 0.0;
        poll_fn(|cx| {
            let done = leaving.0.look(cx.waker());
            if done > said {
                said = done;
                progress(done);
            }
            Pin::new(&mut work).poll(cx)
        })
        .await
    }
}

/// What [`VideoReduction`] made.
#[derive(Clone, Debug)]
pub struct ReducedVideo {
    source: DataSource,
    duration: Duration,
    size: (u32, u32),
    length: u64,
    mime_type: String,
    #[cfg(target_arch = "wasm32")]
    blob: platform::Kept,
}

impl ReducedVideo {
    /// The file it is in; `None` on the web, where it stays in the page's memory.
    pub fn path(&self) -> Option<&Path> {
        match &self.source {
            DataSource::File(path) => Some(path),
            _ => None,
        }
    }

    /// Where a player, or a `VideoStill`, reads it from.
    pub fn data_source(&self) -> &DataSource {
        &self.source
    }

    /// A player for it.
    pub fn player(&self) -> VideoPlayerController {
        VideoPlayerController::new(self.source.clone())
    }

    /// Its format: `video/mp4`, or `video/webm` where nothing writes the first.
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }

    /// Its width in pixels, standing as it plays.
    pub fn width(&self) -> u32 {
        self.size.0
    }

    /// Its height in pixels, standing as it plays.
    pub fn height(&self) -> u32 {
        self.size.1
    }

    /// How long it lasts.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// How many bytes it takes: a video already well compressed may not have become smaller.
    pub fn size_in_bytes(&self) -> u64 {
        self.length
    }

    /// Its bytes: to send it, or keep it elsewhere. All of them in memory: for a long video,
    /// read the file at [`path`](Self::path) a piece at a time instead.
    ///
    /// # Errors
    ///
    /// When its file is no longer there.
    pub async fn bytes(&self) -> Result<Vec<u8>, VideoReductionError> {
        #[cfg(target_arch = "wasm32")]
        {
            platform::bytes(&self.blob.0).await
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = self.path().unwrap_or(Path::new("")).to_path_buf();
            blocking::unblock(move || {
                std::fs::read(&path).map_err(|why| {
                    VideoReductionError::Failed(format!("{}: {why}", path.display()))
                })
            })
            .await
        }
    }
}

/// Why a video could not be made smaller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoReductionError {
    /// Nothing here does it, or not for this kind of source.
    Unsupported(&'static str),
    /// The video cannot be read, or has no picture. The platform's own words.
    Source(String),
    /// The new video cannot be written: no encoder, no room.
    Failed(String),
}

impl std::fmt::Display for VideoReductionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "videos are not made smaller here: {what}"),
            Self::Source(why) => write!(f, "the video could not be read: {why}"),
            Self::Failed(why) => write!(f, "the smaller video could not be made: {why}"),
        }
    }
}

impl std::error::Error for VideoReductionError {}

impl From<VideoError> for VideoReductionError {
    fn from(why: VideoError) -> Self {
        match why {
            VideoError::Unsupported(what) => Self::Unsupported(what),
            VideoError::Source(why) => Self::Source(why),
            VideoError::Disposed => Self::Source(why.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "reduction/tests.rs"]
mod tests;

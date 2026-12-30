// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A still picture out of a video (features `video` and `images`, milestone 1045): what
//! [`VideoStill`] asks of each platform.

use std::time::Duration;

use super::controller::{DataSource, VideoError};
use crate::{ImageReduction, ReducedImage};

#[cfg(target_os = "android")]
#[path = "still/android.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "still/linux.rs"]
mod platform;
#[cfg(target_arch = "wasm32")]
#[path = "still/web.rs"]
mod platform;
#[cfg(windows)]
#[path = "still/windows.rs"]
mod platform;

/// How long an address may take before it is given up.
#[cfg(any(target_os = "linux", target_arch = "wasm32"))]
const LONGEST: Duration = Duration::from_secs(20);

/// Takes a picture out of a video: what a list or a conversation shows of it before it plays.
///
/// ```no_run
/// use std::time::Duration;
/// use frus_shell::{DataSource, VideoStill};
///
/// # async fn run() -> Result<(), frus_shell::VideoError> {
/// let film = DataSource::File("holidays.mp4".into());
/// let still = VideoStill::new()
///     .at(Duration::from_secs(1))
///     .max_side(480)
///     .of(&film)
///     .await?;
/// println!("{} by {}, {} bytes", still.width, still.height, still.bytes.len());
/// # Ok(()) }
/// ```
///
/// The picture is a JPEG, upright as the video plays: `Image::bytes` shows it, and it can be
/// kept or sent. Nothing plays, and no sound is heard.
///
/// The platform reads the video, off the interface's thread: what it plays, it takes a picture
/// of. macOS and iOS do not yet, and answer [`VideoError::Unsupported`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoStill {
    at: Duration,
    how: ImageReduction,
}

impl Default for VideoStill {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoStill {
    /// The first picture, at the video's own size, at a quality of 80.
    pub fn new() -> Self {
        Self {
            at: Duration::ZERO,
            how: ImageReduction::new(),
        }
    }

    /// The picture shown at that moment; past the end, the last one. Films often begin in the
    /// dark: a second later says more.
    #[must_use]
    pub fn at(mut self, moment: Duration) -> Self {
        self.at = moment;
        self
    }

    /// The most pixels of width **and** of height. A smaller picture is not enlarged.
    #[must_use]
    pub fn max_side(mut self, pixels: u32) -> Self {
        self.how = self.how.max_side(pixels);
        self
    }

    /// The most pixels of width. The height follows.
    #[must_use]
    pub fn max_width(mut self, pixels: u32) -> Self {
        self.how = self.how.max_width(pixels);
        self
    }

    /// The most pixels of height. The width follows.
    #[must_use]
    pub fn max_height(mut self, pixels: u32) -> Self {
        self.how = self.how.max_height(pixels);
        self
    }

    /// The JPEG's quality, from 1 to 100; 80 unless said.
    #[must_use]
    pub fn quality(mut self, quality: u8) -> Self {
        self.how = self.how.quality(quality);
        self
    }

    /// Takes the picture out of `video`.
    ///
    /// # Errors
    ///
    /// [`VideoError::Source`] when the video cannot be read or has no picture,
    /// [`VideoError::Unsupported`] where the platform has no reader frus can drive. A browser
    /// reads an address of another site only if its server allows it.
    pub async fn of(&self, video: &DataSource) -> Result<ReducedImage, VideoError> {
        #[cfg(target_arch = "wasm32")]
        {
            platform::take(self.at, &self.how, video).await
        }
        #[cfg(any(target_os = "android", target_os = "linux", windows))]
        {
            let (still, video) = (self.clone(), video.clone());
            blocking::unblock(move || still.here(&video)).await
        }
        #[cfg(not(any(
            target_os = "android",
            target_os = "linux",
            target_arch = "wasm32",
            windows
        )))]
        {
            let _ = video;
            Err(VideoError::Unsupported(
                "frus reads videos on Android, Windows, Linux and the Web for now",
            ))
        }
    }

    /// Takes the picture out of a video held in memory: what a page has of a file that was
    /// picked. Elsewhere it goes through a file of the cache, removed at once: with a path,
    /// [`of`](Self::of) copies nothing.
    ///
    /// # Errors
    ///
    /// As [`of`](Self::of).
    pub async fn of_bytes(&self, video: impl Into<Vec<u8>>) -> Result<ReducedImage, VideoError> {
        let video: Vec<u8> = video.into();
        #[cfg(target_arch = "wasm32")]
        {
            platform::take_bytes(self.at, &self.how, &video).await
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let still = self.clone();
            let kept = blocking::unblock(move || Kept::new(&video)).await?;
            still.of(&DataSource::File(kept.0.clone())).await
        }
    }

    /// The work itself, on the thread it is called from.
    #[cfg(any(target_os = "android", target_os = "linux", windows))]
    fn here(&self, video: &DataSource) -> Result<ReducedImage, VideoError> {
        let place = match video {
            DataSource::Asset(bytes) => Place::File(super::platform::asset_file(bytes)?),
            DataSource::File(path) => match std::path::absolute(path) {
                Ok(path) if path.exists() => Place::File(path),
                _ => {
                    let why = format!("{}: no such file", path.display());
                    return Err(VideoError::Source(why));
                }
            },
            DataSource::Network(url) => Place::Address(url.clone()),
        };
        let picture = platform::take(&place, self.at)?;
        self.how.pixels(&picture).map_err(VideoError::Source)
    }
}

/// Where a video is.
#[cfg(any(target_os = "android", target_os = "linux", windows))]
enum Place {
    File(std::path::PathBuf),
    Address(String),
}

/// A video in the cache folder for as long as it is read.
#[cfg(not(target_arch = "wasm32"))]
struct Kept(std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl Kept {
    fn new(video: &[u8]) -> Result<Self, VideoError> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let folder = crate::cache_dir::app_cache_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("video");
        let kept = Kept(folder.join(format!(
            "still-{}-{}.{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            super::platform::extension(video)
        )));
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&kept.0, video))
            .map_err(|e| VideoError::Source(format!("{}: {e}", kept.0.display())))?;
        Ok(kept)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::super::platform::trial::{self, CLIP};
    use super::*;

    const NEAR: f64 = 6.0;

    fn take(still: VideoStill, video: DataSource) -> Result<ReducedImage, VideoError> {
        pollster::block_on(still.of(&video))
    }

    fn gray(still: &ReducedImage) -> Vec<u8> {
        let picture = frus_image::decode(&still.bytes).expect("a JPEG");
        assert_eq!(
            (picture.width(), picture.height()),
            (still.width, still.height)
        );
        let pixels = picture.rgba().as_chunks::<4>().0.iter();
        pixels
            .map(|&[r, g, b, _]| ((u32::from(r) + u32::from(g) + u32::from(b)) / 3) as u8)
            .collect()
    }

    fn apart(a: &[u8], b: &[u8]) -> f64 {
        assert_eq!(a.len(), b.len());
        let sum: u64 = a
            .iter()
            .zip(b)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        sum as f64 / a.len() as f64
    }

    /// The demo's clip, by the system's reader. Linux needs GStreamer: CI installs it, and runs
    /// this by its name with the player's trials.
    #[test]
    #[cfg_attr(target_os = "linux", ignore)]
    fn gstreamer_or_windows_takes_the_picture_of_a_moment() {
        let still = VideoStill::new().quality(95);
        let at = |ms| still.clone().at(Duration::from_millis(ms));
        let first = take(still.clone(), DataSource::Asset(CLIP)).expect("the first");
        assert_eq!((first.width, first.height), (320, 240));
        assert_eq!(first.mime_type, "image/jpeg");
        let first = gray(&first);
        let later = gray(&take(at(1500), DataSource::Asset(CLIP)).expect("a later one"));
        assert!(apart(&first, &later) > 2.0, "{}", apart(&first, &later));
        // The one shown then, not the one it is decoded from.
        let soon = gray(&take(at(1500 + 400), DataSource::Asset(CLIP)).expect("a bit later"));
        assert!(apart(&soon, &later) > 1.0, "{}", apart(&soon, &later));

        // Past the end, the last.
        let last = take(at(3_600_000), DataSource::Asset(CLIP)).expect("the last");
        assert!(apart(&first, &gray(&last)) > 2.0);

        // Smaller, from memory.
        let small = pollster::block_on(at(1500).max_side(160).of_bytes(CLIP)).expect("smaller");
        assert_eq!((small.width, small.height), (160, 120));

        // Held a quarter clockwise.
        let turned = trial::turned_clip();
        let turned = take(at(1500), DataSource::Asset(turned)).expect("turned");
        assert_eq!((turned.width, turned.height), (240, 320));
        let far = trial::distance(&later, &gray(&turned), 320, 240);
        assert!(far < NEAR, "{far}");
    }

    #[test]
    #[cfg_attr(target_os = "linux", ignore)]
    fn gstreamer_or_windows_says_why_there_is_no_picture() {
        let nowhere = DataSource::File("no/such/clip.mp4".into());
        let why = take(VideoStill::new(), nowhere).unwrap_err().to_string();
        assert!(why.contains("no such file"), "{why}");
        for broken in [&b"words, not a video"[..], &CLIP[..64]] {
            let made = pollster::block_on(VideoStill::new().of_bytes(broken));
            assert!(matches!(made, Err(VideoError::Source(_))), "{made:?}");
        }
    }

    #[test]
    fn a_video_kept_for_the_reader_goes_away() {
        let kept = Kept::new(CLIP).expect("kept");
        let path = kept.0.clone();
        assert_eq!(std::fs::read(&path).expect("it"), CLIP);
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("mp4"));
        drop(kept);
        assert!(!path.exists());
    }

    #[test]
    fn a_film_of_the_application_is_written_once_for_all_who_ask() {
        for turn in 0..20 {
            let film = [CLIP, format!("{turn}-{}", std::process::id()).as_bytes()].concat();
            let film: &'static [u8] = film.leak();
            let start = std::sync::Barrier::new(8);
            let places: Vec<_> = std::thread::scope(|threads| {
                let ask = || {
                    start.wait();
                    super::super::platform::asset_file(film)
                };
                let asked: Vec<_> = (0..8).map(|_| threads.spawn(ask)).collect();
                asked.into_iter().map(|t| t.join().unwrap()).collect()
            });
            let place = places[0].as_ref().expect("written").clone();
            for other in &places {
                assert_eq!(other.as_ref().expect("written"), &place);
            }
            assert_eq!(std::fs::read(&place).expect("it"), film);
            let _ = std::fs::remove_file(place);
        }
    }
}

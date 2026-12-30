// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Where the platform's readers find a video: what a [`VideoStill`](super::VideoStill) and a
//! [`VideoReduction`](super::VideoReduction) are given (milestones 1045 and 1046).

use std::path::{Path, PathBuf};

#[cfg(any(target_os = "android", target_os = "linux", windows))]
use super::controller::DataSource;
use super::controller::VideoError;

/// The application's folder for videos that may go.
pub(super) fn folder() -> PathBuf {
    crate::cache_dir::app_cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("video")
}

/// Where a video is.
#[cfg(any(target_os = "android", target_os = "linux", windows))]
pub(super) enum Place {
    File(PathBuf),
    Address(String),
}

#[cfg(any(target_os = "android", target_os = "linux", windows))]
impl Place {
    /// Where `video` is read from, by a platform that reads files and addresses.
    pub(super) fn of(video: &DataSource) -> Result<Self, VideoError> {
        match video {
            DataSource::Asset(bytes) => Ok(Self::File(super::platform::asset_file(bytes)?)),
            DataSource::File(path) => match std::path::absolute(path) {
                Ok(path) if path.exists() => Ok(Self::File(path)),
                _ => {
                    let why = format!("{}: no such file", path.display());
                    Err(VideoError::Source(why))
                }
            },
            DataSource::Network(url) => Ok(Self::Address(url.clone())),
        }
    }
}

/// A video in the cache folder for as long as it is read.
pub(super) struct Kept(PathBuf);

impl Kept {
    pub(super) fn new(video: &[u8]) -> Result<Self, VideoError> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let folder = folder();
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

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::super::platform::trial::CLIP;
    use super::*;

    #[test]
    fn a_video_kept_for_the_reader_goes_away() {
        let kept = Kept::new(CLIP).expect("kept");
        let path = kept.path().to_path_buf();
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

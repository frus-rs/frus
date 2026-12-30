// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Windows**: the system's transcoder, with the graphics card's encoder where there is one.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use windows::core::{Error, Interface, Result, HSTRING};
use windows::Foundation::{AsyncActionProgressHandler, AsyncStatus, Uri};
use windows::Media::MediaProperties::{
    AudioEncodingProperties, MediaEncodingProfile, VideoEncodingQuality,
};
use windows::Media::Transcoding::{MediaTranscoder, TranscodeFailureReason};
use windows::Storage::Streams::{IRandomAccessStream, RandomAccessStreamReference};
use windows::Storage::{FileAccessMode, StorageFile};
use windows::Win32::Foundation::E_FAIL;

use super::watch::Watch;
use super::{Made, Place, VideoReduction, VideoReductionError};

pub(super) fn format() -> std::result::Result<(&'static str, &'static str), VideoReductionError> {
    Ok(("mp4", "video/mp4"))
}

pub(super) fn reduce(
    from: &Place,
    to: &Path,
    how: &VideoReduction,
    watch: &Watch,
) -> std::result::Result<Made, VideoReductionError> {
    let source = open(from).map_err(|why| VideoReductionError::Source(why.to_string()))?;
    let failed = |why: windows::core::Error| VideoReductionError::Failed(why.to_string());
    let has = MediaEncodingProfile::CreateFromStreamAsync(&source)
        .and_then(|has| has.join())
        .map_err(|why| VideoReductionError::Source(why.to_string()))?;
    let (width, height) = has
        .Video()
        .and_then(|video| Ok((video.Width()?, video.Height()?)))
        .ok()
        .filter(|(width, height)| *width > 0 && *height > 0)
        .ok_or_else(|| VideoReductionError::Source("there is no picture in it".into()))?;
    let size = how.size(width, height);
    let wanted = profile(&has, how, size).map_err(failed)?;
    let file = make(to).map_err(failed)?;
    let written = file
        .OpenAsync(FileAccessMode::ReadWrite)
        .and_then(|opened| opened.join())
        .map_err(failed)?;
    let transcoder = MediaTranscoder::new().map_err(failed)?;
    transcoder.SetAlwaysReencode(true).map_err(failed)?;
    let ready = transcoder
        .PrepareStreamTranscodeAsync(&source, &written, &wanted)
        .and_then(|ready| ready.join())
        .map_err(failed)?;
    if !ready.CanTranscode().map_err(failed)? {
        let why = match ready.FailureReason().map_err(failed)? {
            TranscodeFailureReason::CodecNotFound => "the system has no decoder for it",
            TranscodeFailureReason::InvalidProfile => "the system's encoder refuses this size",
            _ => "the system cannot",
        };
        return Err(VideoReductionError::Source(why.into()));
    }
    let work = ready.TranscodeAsync().map_err(failed)?;
    // Told on a thread of the system's; read on this one.
    let percent = Arc::new(AtomicU32::new(0));
    let told = percent.clone();
    let heard = AsyncActionProgressHandler::<f64>::new(move |_, done| {
        told.store(done as u32, Ordering::Relaxed);
        Ok(())
    });
    work.SetProgress(&heard).map_err(failed)?;
    while work.Status().map_err(failed)? == AsyncStatus::Started {
        if watch.given_up() {
            let _ = work.Cancel();
        }
        watch.tell(percent.load(Ordering::Relaxed) as f32 / 100.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    work.GetResults().map_err(failed)?;
    let _ = written.Close();
    let made = file
        .Properties()
        .and_then(|all| all.GetVideoPropertiesAsync()?.join())
        .map_err(failed)?;
    drop((written, file));
    forget(to)
        .map_err(|why| VideoReductionError::Failed(format!("what it says of the film: {why}")))?;
    Ok(Made {
        duration: Duration::try_from(made.Duration().map_err(failed)?).unwrap_or_default(),
        size: (
            made.Width().map_err(failed)?,
            made.Height().map_err(failed)?,
        ),
    })
}

fn open(from: &Place) -> Result<IRandomAccessStream> {
    match from {
        Place::File(path) => StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?
            .join()?
            .OpenAsync(FileAccessMode::Read)?
            .join(),
        Place::Address(url) => {
            let url = Uri::CreateUri(&HSTRING::from(url))?;
            let found = RandomAccessStreamReference::CreateFromUri(&url)?;
            found.OpenReadAsync()?.join()?.cast()
        }
    }
}

/// An empty file, for the transcoder to fill.
fn make(to: &Path) -> Result<StorageFile> {
    std::fs::File::create(to).map_err(|why| Error::new(E_FAIL, why.to_string()))?;
    StorageFile::GetFileFromPathAsync(&HSTRING::from(to.as_os_str()))?.join()
}

/// Blanks what the transcoder copied of the film's own words: its title, and **the place it was
/// filmed at**. A box is made a hole of the same size, so that nothing else moves.
fn forget(film: &Path) -> std::io::Result<()> {
    let mut film = std::fs::File::options().read(true).write(true).open(film)?;
    let end = film.seek(SeekFrom::End(0))?;
    // What holds other boxes is looked into.
    let mut inside = vec![(0, end)];
    while let Some((mut at, end)) = inside.pop() {
        while at + 8 <= end {
            film.seek(SeekFrom::Start(at))?;
            let mut head = [0; 8];
            film.read_exact(&mut head)?;
            let [a, b, c, d, name @ ..] = head;
            let (size, head) = match u32::from_be_bytes([a, b, c, d]) {
                0 => (end - at, 8),
                1 => {
                    let mut long = [0; 8];
                    film.read_exact(&mut long)?;
                    (u64::from_be_bytes(long), 16)
                }
                size => (u64::from(size), 8),
            };
            if size < head || size > end - at {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            match &name {
                b"moov" | b"trak" => inside.push((at + head, at + size)),
                b"udta" | b"meta" | b"uuid" => {
                    film.seek(SeekFrom::Start(at + 4))?;
                    film.write_all(b"free")?;
                    film.seek(SeekFrom::Start(at + head))?;
                    std::io::copy(&mut std::io::repeat(0).take(size - head), &mut film)?;
                }
                _ => {}
            }
            at += size;
        }
    }
    Ok(())
}

/// What the new video is to be, out of one that is as `has` says.
fn profile(
    has: &MediaEncodingProfile,
    how: &VideoReduction,
    size: (u32, u32),
) -> Result<MediaEncodingProfile> {
    let wanted = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD720p)?;
    let (from, video) = (has.Video()?, wanted.Video()?);
    video.SetWidth(size.0)?;
    video.SetHeight(size.1)?;
    video.SetBitrate(how.rate(size, from.Bitrate().ok()))?;
    if let (Ok(had), Ok(rate)) = (from.FrameRate(), video.FrameRate()) {
        let (pictures, seconds) = (had.Numerator()?, had.Denominator()?);
        // Windows says 15 of a WebM that has 30: under 24, the 30 of the profile is kept, where
        // a film that has fewer shows some twice.
        if seconds > 0 && pictures / seconds >= 23 {
            rate.SetNumerator(pictures)?;
            rate.SetDenominator(seconds)?;
        }
    }
    let sound = has
        .Audio()
        .ok()
        .filter(|sound| how.sound && sound.SampleRate().is_ok_and(|rate| rate > 0));
    match sound {
        Some(sound) => {
            // What Windows' AAC encoder takes: these rates, and no others.
            let hertz = match sound.SampleRate()? {
                44_100 => 44_100,
                _ => 48_000,
            };
            let bits = [96_000, 128_000, 160_000, 192_000]
                .into_iter()
                .min_by_key(|bits| how.audio_bit_rate.abs_diff(*bits))
                .unwrap_or(128_000);
            let channels = sound.ChannelCount()?.clamp(1, 2);
            wanted.SetAudio(&AudioEncodingProperties::CreateAac(hertz, channels, bits)?)?;
        }
        None => wanted.SetAudio(None)?,
    }
    Ok(wanted)
}

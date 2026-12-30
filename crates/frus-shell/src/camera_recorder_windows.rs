// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Recording a video on **Windows** (milestone 1035): Media Foundation's sink writer, H.264
//! and AAC in an MPEG-4 file.
//!
//! The camera's frames and the microphone's sound are given to the writer with the time of the
//! recording's clock, so a pause leaves a hole in neither. The microphone is read on a thread
//! of its own, from the system's default capture device.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::*;

use super::super::platform::start as start_media_foundation;
use super::{lock, CameraError, Clock, Format, Spec, MP4};
use crate::PermissionStatus;

/// The pictures a second the rate is worked out for: a webcam's usual.
const FRAMES_PER_SECOND: u32 = 30;
/// The sound, as the AAC encoder takes it.
const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: u32 = 1;
const BLOCK: u32 = CHANNELS * 2;
/// The pictures that may wait for the encoder; past them, new ones are left out.
const MOST_WAITING: u64 = 15;

/// `E_ACCESSDENIED`: the privacy settings refuse the microphone.
const ACCESS_DENIED: i32 = 0x8007_0005_u32 as i32;

pub(super) fn format() -> Result<Format, CameraError> {
    Ok(MP4)
}

fn failed(what: &str) -> impl Fn(windows::core::Error) -> CameraError + '_ {
    move |err| CameraError::Platform(format!("{what}: {err}"))
}

fn ticks(at: Duration) -> i64 {
    (at.as_nanos() / 100) as i64
}

/// The sink writer and its streams.
struct Writer {
    writer: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
}

// SAFETY: made in the multithreaded apartment, which every thread that uses it joins first
// (`start_media_foundation`), and used under a lock.
unsafe impl Send for Writer {}

impl Writer {
    fn open(spec: &Spec, hardware: bool) -> windows::core::Result<Self> {
        let pack = |a: u32, b: u32| (u64::from(a) << 32) | u64::from(b);
        // SAFETY: Media Foundation is started; every argument outlives its call.
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 2)?;
            let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
            attributes.SetUINT32(
                &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
                u32::from(hardware),
            )?;
            // The frames come at the camera's pace: nothing is to hold them back.
            attributes.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            let writer = MFCreateSinkWriterFromURL(
                &HSTRING::from(spec.path.as_os_str()),
                None,
                &attributes,
            )?;

            let picture = |kind| -> windows::core::Result<IMFMediaType> {
                let media = MFCreateMediaType()?;
                media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                media.SetGUID(&MF_MT_SUBTYPE, &kind)?;
                media.SetUINT64(&MF_MT_FRAME_SIZE, pack(spec.width, spec.height))?;
                media.SetUINT64(&MF_MT_FRAME_RATE, pack(FRAMES_PER_SECOND, 1))?;
                media.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                media.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                // What the pictures hold, at every size: unsaid, a player takes 720p for BT.709.
                media.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT601.0 as u32)?;
                media.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
                media.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                media.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                Ok(media)
            };
            let encoded = picture(MFVideoFormat_H264)?;
            encoded.SetUINT32(&MF_MT_AVG_BITRATE, spec.bit_rate)?;
            encoded.SetUINT32(&MF_MT_VIDEO_ROTATION, spec.degrees)?;
            let video = writer.AddStream(&encoded)?;
            let raw = picture(MFVideoFormat_NV12)?;
            raw.SetUINT32(&MF_MT_DEFAULT_STRIDE, spec.stride() as u32)?;
            writer.SetInputMediaType(video, &raw, None)?;

            let audio = match spec.audio {
                Some(bit_rate) => {
                    let encoded = sound(MFAudioFormat_AAC)?;
                    encoded.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, aac_bytes(bit_rate))?;
                    let audio = writer.AddStream(&encoded)?;
                    writer.SetInputMediaType(audio, &pcm()?, None)?;
                    Some(audio)
                }
                None => None,
            };
            writer.BeginWriting()?;
            Ok(Self {
                writer,
                video,
                audio,
            })
        }
    }

    /// The samples given to `stream` that its encoder has not taken yet.
    fn waiting(&self, stream: u32) -> u64 {
        let mut statistics = MF_SINK_WRITER_STATISTICS {
            cb: std::mem::size_of::<MF_SINK_WRITER_STATISTICS>() as u32,
            ..Default::default()
        };
        // SAFETY: a structure of the size it says.
        match unsafe { self.writer.GetStatistics(stream, &mut statistics) } {
            Ok(()) => statistics
                .qwNumSamplesReceived
                .saturating_sub(statistics.qwNumSamplesEncoded),
            Err(_) => 0,
        }
    }

    fn write(
        &self,
        stream: u32,
        data: &[u8],
        at: Duration,
        long: Duration,
    ) -> windows::core::Result<()> {
        // SAFETY: the buffer is as long as `data`, and locked while it is written.
        unsafe {
            let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(data.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(ticks(at))?;
            sample.SetSampleDuration(ticks(long))?;
            self.writer.WriteSample(stream, &sample)
        }
    }
}

unsafe fn sound(kind: windows::core::GUID) -> windows::core::Result<IMFMediaType> {
    let media = MFCreateMediaType()?;
    media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    media.SetGUID(&MF_MT_SUBTYPE, &kind)?;
    media.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
    media.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SAMPLE_RATE)?;
    media.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
    Ok(media)
}

unsafe fn pcm() -> windows::core::Result<IMFMediaType> {
    let media = sound(MFAudioFormat_PCM)?;
    media.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, BLOCK)?;
    media.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, SAMPLE_RATE * BLOCK)?;
    Ok(media)
}

/// The system's AAC encoder offers four rates, in bytes a second: the closest to `bit_rate`.
fn aac_bytes(bit_rate: u32) -> u32 {
    [12_000u32, 16_000, 20_000, 24_000]
        .into_iter()
        .min_by_key(|bytes| (bytes * 8).abs_diff(bit_rate))
        .expect("four of them")
}

/// Where the sound of a chunk goes in the recording: right after the chunk before it, unless
/// the clock says some was left out.
#[derive(Default)]
struct SoundTrack {
    next: Duration,
}

impl SoundTrack {
    /// The time of a chunk of `long` whose last sample was heard at `heard`.
    fn place(&mut self, heard: Duration, long: Duration) -> Duration {
        let begins = heard.saturating_sub(long);
        // The chunks do not arrive as evenly as they were heard: a small gap is only that.
        if begins > self.next + Duration::from_millis(80) {
            self.next = begins;
        }
        let at = self.next;
        self.next += long;
        at
    }
}

/// The microphone's thread.
struct Microphone {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

impl Microphone {
    fn start(
        writer: Arc<Mutex<Writer>>,
        stream: u32,
        clock: Arc<Mutex<Clock>>,
    ) -> Result<Self, CameraError> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let (ready, opened) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("frus-camera-sound".into())
            .spawn(move || {
                let reader = match start_media_foundation().and_then(|()| open_microphone()) {
                    Ok(reader) => {
                        let _ = ready.send(Ok(()));
                        reader
                    }
                    Err(err) => {
                        let _ = ready.send(Err(err));
                        return;
                    }
                };
                listen(&reader, &stopping, &clock, &writer, stream);
            })
            .map_err(|e| CameraError::Platform(e.to_string()))?;
        opened
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| CameraError::Platform("the microphone did not open".into()))??;
        Ok(Self { stop, thread })
    }

    fn stop(self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.thread.join();
    }
}

fn open_microphone() -> Result<IMFSourceReader, CameraError> {
    let refused = |err: windows::core::Error| match err.code() {
        code if code.0 == ACCESS_DENIED => CameraError::MicrophoneDenied(PermissionStatus::Blocked),
        MF_E_NO_CAPTURE_DEVICES_AVAILABLE
        | MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED
        | MF_E_NOT_FOUND
        | MF_E_ATTRIBUTENOTFOUND => CameraError::NoMicrophone,
        _ => CameraError::Platform(format!("the microphone: {err}")),
    };
    let open = || -> windows::core::Result<IMFSourceReader> {
        // SAFETY: Media Foundation is started; every argument outlives its call.
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 2)?;
            let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
            attributes.SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_AUDCAP_GUID,
            )?;
            // `eConsole`: the microphone chosen in the system's settings.
            attributes.SetUINT32(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_AUDCAP_ROLE, 0)?;
            let source = MFCreateDeviceSource(&attributes)?;
            let reader = MFCreateSourceReaderFromMediaSource(&source, None)?;
            let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            reader.SetCurrentMediaType(stream, None, &pcm()?)?;
            Ok(reader)
        }
    };
    open().map_err(refused)
}

/// Gives the writer what the microphone hears, until `stop`.
fn listen(
    reader: &IMFSourceReader,
    stop: &AtomicBool,
    clock: &Mutex<Clock>,
    writer: &Mutex<Writer>,
    stream: u32,
) {
    let source = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    let ended = (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32;
    let mut track = SoundTrack::default();
    while !stop.load(Ordering::Acquire) {
        let (mut flags, mut sample) = (0u32, None);
        // SAFETY: the reader is this thread's.
        let read = unsafe {
            reader.ReadSample(source, 0, None, Some(&mut flags), None, Some(&mut sample))
        };
        if read.is_err() || flags & ended != 0 {
            log::warn!("camera: the microphone stopped ({read:?}, flags {flags:#x})");
            return;
        }
        let heard = {
            let clock = lock(clock);
            if clock.is_paused() {
                continue;
            }
            clock.elapsed(Instant::now())
        };
        let Some(buffer) = sample.and_then(|s| unsafe { s.ConvertToContiguousBuffer() }.ok())
        else {
            continue;
        };
        let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
        // SAFETY: the bytes are read while the buffer is locked.
        let written = unsafe {
            if buffer.Lock(&mut data, None, Some(&mut len)).is_err() || data.is_null() {
                continue;
            }
            let bytes = std::slice::from_raw_parts(data, len as usize);
            let long = sound_length(bytes.len());
            let at = track.place(heard, long);
            let written = lock(writer).write(stream, bytes, at, long);
            let _ = buffer.Unlock();
            written
        };
        if let Err(err) = written {
            log::warn!("camera: the sound stopped ({err})");
            return;
        }
    }
}

fn sound_length(bytes: usize) -> Duration {
    Duration::from_secs_f64(bytes as f64 / f64::from(SAMPLE_RATE * BLOCK))
}

pub(super) struct Encoder {
    writer: Arc<Mutex<Writer>>,
    microphone: Option<Microphone>,
    /// Pictures left out because the encoder was behind.
    late: u32,
}

impl Encoder {
    pub(super) fn start(spec: &Spec, clock: Arc<Mutex<Clock>>) -> Result<Self, CameraError> {
        let mut encoder = Self::silent(spec)?;
        let stream = lock(&encoder.writer).audio;
        if let Some(stream) = stream {
            encoder.microphone = Some(Microphone::start(encoder.writer.clone(), stream, clock)?);
        }
        Ok(encoder)
    }

    /// The writer, no microphone listening.
    fn silent(spec: &Spec) -> Result<Self, CameraError> {
        start_media_foundation()?;
        // The graphics card's encoder, or the system's own where it refuses the size.
        let writer = Writer::open(spec, true)
            .or_else(|err| {
                log::info!("camera: no hardware encoder ({err})");
                Writer::open(spec, false)
            })
            .map_err(failed("the video encoder"))?;
        Ok(Self {
            writer: Arc::new(Mutex::new(writer)),
            microphone: None,
            late: 0,
        })
    }

    pub(super) fn frame(&mut self, picture: &[u8], at: Duration) -> Result<(), CameraError> {
        let writer = lock(&self.writer);
        if writer.waiting(writer.video) > MOST_WAITING {
            self.late += 1;
            return Ok(());
        }
        writer
            .write(
                writer.video,
                picture,
                at,
                Duration::from_secs(1) / FRAMES_PER_SECOND,
            )
            .map_err(failed("the video encoder"))
    }

    /// The clock stands still: the microphone's thread leaves out what it hears.
    pub(super) fn pause(&mut self) {}

    pub(super) fn resume(&mut self) {}

    pub(super) fn finish(mut self) -> Result<(), CameraError> {
        start_media_foundation()?;
        if let Some(microphone) = self.microphone.take() {
            microphone.stop();
        }
        if self.late > 0 {
            log::info!("camera: {} pictures left out, too many at once", self.late);
        }
        // SAFETY: nothing else writes any more.
        unsafe { lock(&self.writer).writer.Finalize() }.map_err(failed("closing the video"))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        if let Some(microphone) = self.microphone.take() {
            microphone.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{record_two_cameras, spec};
    use super::*;

    #[test]
    fn the_sound_follows_the_clock_over_a_gap_only() {
        let ms = Duration::from_millis;
        let mut track = SoundTrack::default();
        assert_eq!(track.place(ms(10), ms(10)), ms(0));
        assert_eq!(track.place(ms(60), ms(10)), ms(10), "late, not lost");
        assert_eq!(track.place(ms(62), ms(10)), ms(20));
        assert_eq!(track.place(ms(500), ms(10)), ms(490), "some was lost");
        assert_eq!(track.place(ms(495), ms(10)), ms(500), "never back");
    }

    #[test]
    fn the_sounds_rate_is_one_the_encoder_has() {
        assert_eq!(aac_bytes(128_000), 16_000);
        assert_eq!(aac_bytes(32_000), 12_000);
        assert_eq!(aac_bytes(320_000), 24_000);
    }

    /// The system's encoders, with a tone for a microphone: what they wrote is read back.
    #[test]
    fn media_foundation_records_a_video_that_reads_back() {
        let spec = spec("windows.mp4", Some(128_000));
        let encoder = Encoder::silent(&spec).expect("an encoder");
        {
            let writer = lock(&encoder.writer);
            let stream = writer.audio.expect("a sound stream");
            let mut track = SoundTrack::default();
            for chunk in 0..200u32 {
                let tone: Vec<u8> = (0..SAMPLE_RATE / 100)
                    .flat_map(|i| {
                        let t = (chunk * SAMPLE_RATE / 100 + i) as f32 / SAMPLE_RATE as f32;
                        let level = (t * 440.0 * std::f32::consts::TAU).sin() * 9000.0;
                        (level as i16).to_le_bytes()
                    })
                    .collect();
                let long = sound_length(tone.len());
                assert_eq!(long, Duration::from_millis(10));
                let at = track.place(long * (chunk + 1), long);
                writer.write(stream, &tone, at, long).expect("sound");
            }
        }
        let video = record_two_cameras(encoder, &spec);

        // SAFETY: Media Foundation is started, by the encoder.
        let (size, matrix, long, frames, sound) = unsafe {
            let url = HSTRING::from(spec.path.as_os_str());
            let reader = MFCreateSourceReaderFromURL(&url, None).expect("a reader");
            let pictures = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let sound = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let size = reader
                .GetNativeMediaType(pictures, 0)
                .and_then(|m| m.GetUINT64(&MF_MT_FRAME_SIZE))
                .expect("its size");
            let matrix = reader
                .GetNativeMediaType(pictures, 0)
                .and_then(|m| m.GetUINT32(&MF_MT_YUV_MATRIX));
            let count = |stream| {
                let (mut count, mut last) = (0, 0i64);
                loop {
                    let (mut flags, mut at, mut sample) = (0, 0, None);
                    reader
                        .ReadSample(
                            stream,
                            0,
                            None,
                            Some(&mut flags),
                            Some(&mut at),
                            Some(&mut sample),
                        )
                        .expect("a sample");
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                        return (count, Duration::from_nanos(last as u64 * 100));
                    }
                    if sample.is_some() {
                        count += 1;
                        last = at;
                    }
                }
            };
            let (frames, long) = count(pictures);
            let (_, sound) = count(sound);
            (size, matrix, long, frames, sound)
        };
        assert_eq!(size, (320 << 32) | 240);
        assert_eq!(matrix, Ok(MFVideoTransferMatrix_BT601.0 as u32));
        assert_eq!(frames, 60, "none during the pause, none lost");
        assert!(
            long.abs_diff(video.duration()) < Duration::from_millis(150),
            "{long:?}"
        );
        assert!(
            sound.abs_diff(Duration::from_secs(2)) < Duration::from_millis(60),
            "{sound:?}"
        );
        let _ = std::fs::remove_file(&spec.path);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Recording from the microphone** (milestone 903, feature `audio`): [`AudioRecorder`]
//! records a voice note, a memo, a message, into a file the application can keep, send or play
//! back with an [`AudioPlayer`].
//!
//! ```no_run
//! use frus_shell::{AudioRecorder, Permission, PermissionStatus};
//!
//! # async fn f() -> Result<(), frus_shell::RecordError> {
//! if Permission::Microphone.request().await != PermissionStatus::Granted {
//!     return Ok(());
//! }
//! let recorder = AudioRecorder::new();
//! let path = frus_shell::app_data_dir().unwrap().join("note.m4a");
//! recorder.start(path).await?;
//! // … the person speaks …
//! let note = recorder.stop().await?;
//! note.player().play();
//! # Ok(()) }
//! ```
//!
//! The sound is AAC in an MPEG-4 file (`.m4a`), which every platform plays back, at 44.1 kHz,
//! mono, 128 kbit/s unless [`RecordConfig`] says otherwise.
//!
//! - **Android**: the platform's `MediaRecorder`, from the video's dex. The application's
//!   manifest must name `RECORD_AUDIO` (declare `microphone = "…"` among the permissions) and
//!   the person must have granted it: ask with [`Permission::Microphone`] first.
//! - **Windows**: `MediaCapture`, the system's capture pipeline. The person's privacy settings
//!   must let desktop applications use the microphone.
//! - **The web**: the browser's `MediaRecorder`, on a secure page. The browser asks the person
//!   when the recording starts; it picks the format (Opus in WebM on Chrome and Firefox, AAC in
//!   MP4 on Safari, see [`Recording::mime_type`]), and the recording stays in the page's memory:
//!   the path given to [`AudioRecorder::start`] is not used, and [`Recording::player`] plays it
//!   from there.
//! - **Linux**: GStreamer, which GNOME and KDE install, opened at run time, through the desktop's
//!   sound server. An AAC encoder must be among its plugins: `gstreamer1.0-libav` on Debian and
//!   Ubuntu.
//! - **macOS, iOS**: [`RecordError::Unsupported`] for now.
//!
//! [`Permission::Microphone`]: crate::Permission::Microphone

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// `std`'s clock panics in the browser ("time not implemented on this platform"); this one
// reads `performance.now()` there and is `std`'s everywhere else.
use web_time::Instant;

use crate::{AudioPlayer, DataSource};

/// How the sound is recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecordConfig {
    /// Samples a second: 44 100 by default; 16 000 is enough for speech.
    pub sample_rate: u32,
    /// 1 (mono, the default) or 2 (stereo, where the microphone has two).
    pub channels: u16,
    /// Bits a second of the encoded sound: 128 000 by default; 32 000 is enough for speech.
    pub bit_rate: u32,
}

impl Default for RecordConfig {
    fn default() -> Self {
        Self {
            sample_rate: 44_100,
            channels: 1,
            bit_rate: 128_000,
        }
    }
}

/// Why a recording did not start or did not end well.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordError {
    /// The application may not use the microphone: ask with `Permission::Microphone`, or the
    /// person turned it off for applications in the system's settings.
    PermissionDenied,
    /// The device has no microphone, or none is free.
    NoMicrophone,
    /// A recording is already going on with this recorder.
    AlreadyRecording,
    /// No recording is going on.
    NotRecording,
    /// Nothing was recorded: stopped before the microphone gave any sound.
    Empty,
    /// This platform does not record in frus (yet).
    Unsupported,
    /// The platform refused, in its own words.
    Failed(String),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecordError::PermissionDenied => f.write_str("the microphone is not allowed"),
            RecordError::NoMicrophone => f.write_str("no microphone is available"),
            RecordError::AlreadyRecording => f.write_str("a recording is already going on"),
            RecordError::NotRecording => f.write_str("no recording is going on"),
            RecordError::Empty => f.write_str("nothing was recorded"),
            RecordError::Unsupported => f.write_str("this platform does not record"),
            RecordError::Failed(why) => write!(f, "the recording failed: {why}"),
        }
    }
}

impl std::error::Error for RecordError {}

/// A finished recording, from [`AudioRecorder::stop`].
#[derive(Clone, Debug)]
pub struct Recording {
    source: DataSource,
    duration: Duration,
    mime_type: String,
    #[cfg(web)]
    blob: wasm_bindgen::JsValue,
}

impl Recording {
    /// The file it is in; `None` on the web, where it stays in the page's memory.
    pub fn path(&self) -> Option<&Path> {
        match &self.source {
            DataSource::File(path) => Some(path),
            _ => None,
        }
    }

    /// How long the recording is, pauses left out, as the recorder timed it.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Its format: `audio/mp4` (AAC), or on the web what the browser chose.
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }

    /// Where a player reads it from.
    pub fn data_source(&self) -> &DataSource {
        &self.source
    }

    /// A player for it.
    pub fn player(&self) -> AudioPlayer {
        AudioPlayer::new(self.source.clone())
    }

    /// Its bytes: to send it, or keep it elsewhere.
    pub async fn bytes(&self) -> Result<Vec<u8>, RecordError> {
        #[cfg(web)]
        {
            platform::bytes(&self.blob).await
        }
        #[cfg(not(web))]
        {
            let path = self.path().map(Path::to_path_buf);
            blocking::unblock(move || match path {
                Some(path) => std::fs::read(&path).map_err(|e| RecordError::Failed(e.to_string())),
                None => Err(RecordError::NotRecording),
            })
            .await
        }
    }
}

/// Records from the microphone. Clones are handles of the same recorder.
#[derive(Clone, Default)]
pub struct AudioRecorder {
    inner: Arc<Mutex<State>>,
}

impl fmt::Debug for AudioRecorder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioRecorder")
            .field("recording", &self.is_recording())
            .field("paused", &self.is_paused())
            .finish()
    }
}

#[derive(Default)]
struct State {
    session: Option<Session>,
    /// Between the start being asked and the platform answering.
    starting: bool,
}

struct Session {
    recording: Arc<platform::Recording>,
    path: PathBuf,
    clock: Clock,
}

/// The time recorded, pauses left out.
#[derive(Clone, Copy, Debug)]
struct Clock {
    /// When the running stretch began; `None` while paused.
    since: Option<Instant>,
    /// What the stretches before it added up to.
    before: Duration,
}

impl Clock {
    fn start(now: Instant) -> Self {
        Self {
            since: Some(now),
            before: Duration::ZERO,
        }
    }

    fn elapsed(&self, now: Instant) -> Duration {
        self.before + self.since.map_or(Duration::ZERO, |since| now - since)
    }

    fn pause(&mut self, now: Instant) {
        if let Some(since) = self.since.take() {
            self.before += now - since;
        }
    }

    fn resume(&mut self, now: Instant) {
        if self.since.is_none() {
            self.since = Some(now);
        }
    }
}

impl AudioRecorder {
    /// A recorder; nothing is opened before [`start`](Self::start).
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// **Starts recording** into `path` (an `.m4a` file; its folder is made if missing, a file
    /// already there is replaced), with the default [`RecordConfig`].
    pub async fn start(&self, path: impl Into<PathBuf>) -> Result<(), RecordError> {
        self.start_with(path, RecordConfig::default()).await
    }

    /// **Starts recording** into `path` with `config`.
    pub async fn start_with(
        &self,
        path: impl Into<PathBuf>,
        config: RecordConfig,
    ) -> Result<(), RecordError> {
        {
            let mut state = self.lock();
            if state.session.is_some() || state.starting {
                return Err(RecordError::AlreadyRecording);
            }
            state.starting = true;
        }
        let path = path.into();
        let started = platform::start(path.clone(), config).await;
        let mut state = self.lock();
        state.starting = false;
        let recording = started?;
        // On the web the recording is the page's (`!Send`), and so is everything holding it.
        #[cfg_attr(web, allow(clippy::arc_with_non_send_sync))]
        let recording = Arc::new(recording);
        state.session = Some(Session {
            recording,
            path,
            clock: Clock::start(Instant::now()),
        });
        Ok(())
    }

    /// **Pauses**: what follows [`resume`](Self::resume) goes on in the same file.
    pub async fn pause(&self) -> Result<(), RecordError> {
        let recording = {
            let mut state = self.lock();
            let session = state.session.as_mut().ok_or(RecordError::NotRecording)?;
            if session.clock.since.is_none() {
                return Ok(());
            }
            session.clock.pause(Instant::now());
            session.recording.clone()
        };
        platform::pause(recording).await
    }

    /// **Resumes** after [`pause`](Self::pause).
    pub async fn resume(&self) -> Result<(), RecordError> {
        let recording = {
            let state = self.lock();
            let session = state.session.as_ref().ok_or(RecordError::NotRecording)?;
            if session.clock.since.is_some() {
                return Ok(());
            }
            session.recording.clone()
        };
        platform::resume(recording).await?;
        // The clock runs again once the platform records again, not when it was asked to.
        if let Some(session) = self.lock().session.as_mut() {
            session.clock.resume(Instant::now());
        }
        Ok(())
    }

    /// **Stops** and closes the file: the recording, ready to play or send.
    pub async fn stop(&self) -> Result<Recording, RecordError> {
        let session = self
            .lock()
            .session
            .take()
            .ok_or(RecordError::NotRecording)?;
        let duration = session.clock.elapsed(Instant::now());
        platform::stop(session.recording, session.path, duration).await
    }

    /// **Stops and throws the recording away**, its file deleted.
    pub async fn cancel(&self) {
        if let Ok(recording) = self.stop().await {
            if let Some(path) = recording.path().map(Path::to_path_buf) {
                let _ = blocking_remove(path).await;
            }
        }
    }

    /// Whether a recording is going on, paused or not.
    pub fn is_recording(&self) -> bool {
        self.lock().session.is_some()
    }

    /// Whether the recording going on is paused.
    pub fn is_paused(&self) -> bool {
        self.lock()
            .session
            .as_ref()
            .is_some_and(|session| session.clock.since.is_none())
    }

    /// How long has been recorded so far, pauses left out.
    pub fn elapsed(&self) -> Duration {
        self.lock()
            .session
            .as_ref()
            .map_or(Duration::ZERO, |session| {
                session.clock.elapsed(Instant::now())
            })
    }

    /// How loud the microphone was since the last call, 0 (silence) to 1 (the loudest it
    /// reports): for a level meter, read a few times a second. `None` where the platform does
    /// not say (Windows), or when nothing is being recorded.
    pub fn amplitude(&self) -> Option<f32> {
        let recording = self.lock().session.as_ref()?.recording.clone();
        platform::amplitude(&recording)
    }
}

#[cfg(not(web))]
async fn blocking_remove(path: PathBuf) -> std::io::Result<()> {
    blocking::unblock(move || std::fs::remove_file(path)).await
}

#[cfg(web)]
async fn blocking_remove(_path: PathBuf) -> std::io::Result<()> {
    Ok(())
}

/// The platforms that do not record in frus.
#[cfg(not(any(android, windows, web, target_os = "linux")))]
mod platform {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    use super::{RecordConfig, RecordError};

    pub(super) enum Recording {}

    pub(super) async fn start(_: PathBuf, _: RecordConfig) -> Result<Recording, RecordError> {
        Err(RecordError::Unsupported)
    }

    pub(super) async fn pause(recording: Arc<Recording>) -> Result<(), RecordError> {
        match *recording {}
    }

    pub(super) async fn resume(recording: Arc<Recording>) -> Result<(), RecordError> {
        match *recording {}
    }

    pub(super) async fn stop(
        recording: Arc<Recording>,
        _: PathBuf,
        _: Duration,
    ) -> Result<super::Recording, RecordError> {
        match *recording {}
    }

    pub(super) fn amplitude(recording: &Recording) -> Option<f32> {
        match *recording {}
    }
}

/// What every native platform's file recording ends with.
#[cfg(any(android, windows, target_os = "linux"))]
fn finished(path: PathBuf, duration: Duration) -> Recording {
    Recording {
        source: DataSource::File(path),
        duration,
        mime_type: "audio/mp4".into(),
    }
}

/// Android: `FrusRecorder`, in the video's dex.
#[cfg(android)]
mod platform {
    use std::path::PathBuf;
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;

    use jni::objects::{GlobalRef, JClass, JValue};
    use jni::{JNIEnv, JavaVM};

    use super::{RecordConfig, RecordError};
    use crate::{Permission, PermissionStatus};

    pub(super) struct Recording {
        object: GlobalRef,
    }

    struct Bridge {
        vm: &'static JavaVM,
        class: GlobalRef,
    }

    static BRIDGE: OnceLock<Option<Bridge>> = OnceLock::new();

    fn bridge() -> Option<&'static Bridge> {
        BRIDGE
            .get_or_init(|| {
                crate::video::dex_class("dev.frus.video.FrusRecorder")
                    .map(|(vm, class)| Bridge { vm, class })
            })
            .as_ref()
    }

    /// Runs `work` attached, clearing a pending exception; the error says what was thrown.
    fn with_env<T>(
        work: impl FnOnce(&mut JNIEnv, &Bridge) -> jni::errors::Result<T>,
    ) -> Result<T, RecordError> {
        let bridge = bridge().ok_or(RecordError::Unsupported)?;
        let mut env = bridge
            .vm
            .attach_current_thread_permanently()
            .map_err(|e| RecordError::Failed(e.to_string()))?;
        match work(&mut env, bridge) {
            Ok(value) => Ok(value),
            Err(err) => {
                Err(thrown(&mut env).unwrap_or_else(|| RecordError::Failed(err.to_string())))
            }
        }
    }

    /// The exception pending, cleared and put in words.
    fn thrown(env: &mut JNIEnv) -> Option<RecordError> {
        if !env.exception_check().unwrap_or(false) {
            return None;
        }
        let exception = env.exception_occurred().ok();
        let _ = env.exception_clear();
        let text = exception
            .and_then(|e| {
                env.call_method(&e, "toString", "()Ljava/lang/String;", &[])
                    .ok()?
                    .l()
                    .ok()
            })
            .and_then(|s| env.get_string(&s.into()).ok().map(String::from))
            .unwrap_or_else(|| "MediaRecorder failed".into());
        let _ = env.exception_clear();
        Some(RecordError::Failed(text))
    }

    pub(super) async fn start(
        path: PathBuf,
        config: RecordConfig,
    ) -> Result<Recording, RecordError> {
        if Permission::Microphone.status().await != PermissionStatus::Granted {
            return Err(RecordError::PermissionDenied);
        }
        blocking::unblock(move || {
            with_env(|env, bridge| {
                let class: &JClass = bridge.class.as_obj().into();
                let path = env.new_string(path.to_string_lossy())?;
                let object = env
                    .call_static_method(
                        class,
                        "start",
                        "(Ljava/lang/String;III)Ldev/frus/video/FrusRecorder;",
                        &[
                            JValue::Object(&path),
                            JValue::Int(config.sample_rate as i32),
                            JValue::Int(i32::from(config.channels)),
                            JValue::Int(config.bit_rate as i32),
                        ],
                    )?
                    .l()?;
                Ok(Recording {
                    object: env.new_global_ref(object)?,
                })
            })
        })
        .await
    }

    fn call(recording: &Recording, method: &str) -> Result<(), RecordError> {
        with_env(|env, _| {
            env.call_method(recording.object.as_obj(), method, "()V", &[])?;
            Ok(())
        })
    }

    pub(super) async fn pause(recording: Arc<Recording>) -> Result<(), RecordError> {
        blocking::unblock(move || call(&recording, "pause")).await
    }

    pub(super) async fn resume(recording: Arc<Recording>) -> Result<(), RecordError> {
        blocking::unblock(move || call(&recording, "resume")).await
    }

    pub(super) async fn stop(
        recording: Arc<Recording>,
        path: PathBuf,
        duration: Duration,
    ) -> Result<super::Recording, RecordError> {
        let kept = blocking::unblock(move || {
            with_env(|env, _| {
                env.call_method(recording.object.as_obj(), "stop", "()Z", &[])?
                    .z()
            })
        })
        .await?;
        if kept {
            Ok(super::finished(path, duration))
        } else {
            Err(RecordError::Empty)
        }
    }

    pub(super) fn amplitude(recording: &Recording) -> Option<f32> {
        let peak = with_env(|env, _| {
            env.call_method(recording.object.as_obj(), "maxAmplitude", "()I", &[])?
                .i()
        })
        .ok()?;
        Some((peak as f32 / 32_767.0).clamp(0.0, 1.0))
    }
}

/// Windows: `MediaCapture`, recording AAC into an `.m4a` file.
#[cfg(windows)]
mod platform {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    use windows::core::HSTRING;
    use windows::Media::Capture::{
        LowLagMediaRecording, MediaCapture, MediaCaptureInitializationSettings,
        StreamingCaptureMode,
    };
    use windows::Media::Devices::MediaCapturePauseBehavior;
    use windows::Media::MediaProperties::{AudioEncodingQuality, MediaEncodingProfile};
    use windows::Storage::StorageFile;

    use super::{RecordConfig, RecordError};

    /// The capture and its recording.
    pub(super) struct Recording {
        capture: MediaCapture,
        recording: LowLagMediaRecording,
    }

    // SAFETY: the two objects are made, called and released only on threads of the blocking
    // pool, each of which joins the multithreaded apartment first (`join_apartment`); an
    // object made in that apartment may be called from any of its threads.
    unsafe impl Send for Recording {}
    unsafe impl Sync for Recording {}

    /// `E_ACCESSDENIED`: the privacy settings refuse the microphone.
    const ACCESS_DENIED: i32 = 0x8007_0005_u32 as i32;
    /// `MF_E_NO_CAPTURE_DEVICES_AVAILABLE`, and the device being gone.
    const NO_DEVICE: [i32; 2] = [0xC00D_ABE0_u32 as i32, 0xC00D_36D5_u32 as i32];

    fn failed(err: windows::core::Error) -> RecordError {
        let code = err.code().0;
        if code == ACCESS_DENIED {
            RecordError::PermissionDenied
        } else if NO_DEVICE.contains(&code) {
            RecordError::NoMicrophone
        } else {
            RecordError::Failed(err.message().to_string())
        }
    }

    fn join_apartment() {
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        // SAFETY: no precondition; a thread already in an apartment answers an error, ignored.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    }

    fn start_blocking(path: PathBuf, config: RecordConfig) -> windows::core::Result<Recording> {
        join_apartment();
        let settings = MediaCaptureInitializationSettings::new()?;
        settings.SetStreamingCaptureMode(StreamingCaptureMode::Audio)?;
        let capture = MediaCapture::new()?;
        capture.InitializeWithSettingsAsync(&settings)?.join()?;
        let path = if path.is_absolute() {
            path
        } else {
            std::env::current_dir().unwrap_or_default().join(path)
        };
        // Made (or emptied) here, then handed to WinRT, which opens files that exist.
        let io = |e: std::io::Error| {
            windows::core::Error::new(windows::core::HRESULT(-1), e.to_string())
        };
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(io)?;
        }
        std::fs::File::create(&path).map_err(io)?;
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        let profile = MediaEncodingProfile::CreateM4a(AudioEncodingQuality::Auto)?;
        let audio = profile.Audio()?;
        audio.SetSampleRate(config.sample_rate)?;
        audio.SetChannelCount(u32::from(config.channels))?;
        audio.SetBitrate(config.bit_rate)?;
        let recording = capture
            .PrepareLowLagRecordToStorageFileAsync(&profile, &file)?
            .join()?;
        recording.StartAsync()?.join()?;
        Ok(Recording { capture, recording })
    }

    pub(super) async fn start(
        path: PathBuf,
        config: RecordConfig,
    ) -> Result<Recording, RecordError> {
        blocking::unblock(move || start_blocking(path, config).map_err(failed)).await
    }

    pub(super) async fn pause(recording: Arc<Recording>) -> Result<(), RecordError> {
        blocking::unblock(move || {
            join_apartment();
            recording
                .recording
                .PauseAsync(MediaCapturePauseBehavior::RetainHardwareResources)
                .and_then(|pausing| pausing.join())
                .map_err(failed)
        })
        .await
    }

    pub(super) async fn resume(recording: Arc<Recording>) -> Result<(), RecordError> {
        blocking::unblock(move || {
            join_apartment();
            recording
                .recording
                .ResumeAsync()
                .and_then(|resuming| resuming.join())
                .map_err(failed)
        })
        .await
    }

    pub(super) async fn stop(
        recording: Arc<Recording>,
        path: PathBuf,
        duration: Duration,
    ) -> Result<super::Recording, RecordError> {
        blocking::unblock(move || {
            join_apartment();
            let stopped = recording.recording.StopAsync().and_then(|s| s.join());
            let _ = recording.recording.FinishAsync().and_then(|f| f.join());
            let _ = recording.capture.Close();
            stopped.map_err(failed)?;
            let written = std::fs::metadata(&path).map_or(0, |m| m.len());
            if written == 0 {
                let _ = std::fs::remove_file(&path);
                return Err(RecordError::Empty);
            }
            Ok(super::finished(path, duration))
        })
        .await
    }

    pub(super) fn amplitude(_recording: &Recording) -> Option<f32> {
        None
    }
}

/// Linux: a GStreamer pipeline, from the sound server to an `.m4a` file.
#[cfg(target_os = "linux")]
mod platform {
    use std::ffi::{c_int, c_void};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use super::{RecordConfig, RecordError};
    use crate::gstreamer::{self as gst, Object, Ptr};

    pub(super) struct Recording {
        pipeline: Object,
        /// The loudest sample since it was last read, as an `f32`'s bits. Behind the pipeline:
        /// `Drop` stops it before this goes.
        peak: Box<AtomicU32>,
    }

    impl Drop for Recording {
        fn drop(&mut self) {
            // Waits for GStreamer's threads: the probe reads `peak` no more.
            self.pipeline.set_state(gst::STATE_NULL);
        }
    }

    /// The AAC encoders GStreamer may have, the best first.
    const ENCODERS: [(&std::ffi::CStr, &str); 3] = [
        (c"fdkaacenc", "fdkaacenc"),
        (c"avenc_aac", "avenc_aac"),
        (c"voaacenc", "voaacenc"),
    ];

    /// Keeps the loudest sample: the pipeline makes them `f32` where this is called.
    unsafe extern "C" fn listen(_pad: Ptr, info: Ptr, user: *mut c_void) -> c_int {
        let peak = &*user.cast::<AtomicU32>();
        gst::probed(info, |data| {
            let (samples, _) = data.as_chunks::<4>();
            let loudest = samples
                .iter()
                .map(|s| f32::from_ne_bytes(*s).abs())
                .fold(0.0f32, f32::max);
            // Positive floats are in the order of their bits.
            peak.fetch_max(loudest.to_bits(), Ordering::Relaxed);
        })
    }

    /// `path` between quotes, as `gst_parse_launch` reads it.
    fn quoted(path: &Path) -> String {
        let text = path.to_string_lossy();
        format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
    }

    /// `autoaudiosrc` records from the desktop's chosen microphone.
    const MICROPHONE: &str = "autoaudiosrc";

    fn start_blocking(
        source: &str,
        path: &Path,
        config: RecordConfig,
    ) -> Result<Recording, RecordError> {
        let api = gst::api().ok_or_else(|| RecordError::Failed(gst::MISSING.into()))?;
        let (_, encoder) = ENCODERS
            .iter()
            .find(|(factory, _)| gst::has(api, factory))
            .ok_or_else(|| {
                RecordError::Failed(
                    "GStreamer has no AAC encoder: install its libav plugin \
                     (gstreamer1.0-libav)"
                        .into(),
                )
            })?;
        let io = |e: std::io::Error| RecordError::Failed(format!("{}: {e}", path.display()));
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(io)?;
        }
        std::fs::File::create(path).map_err(io)?;
        let RecordConfig {
            sample_rate,
            channels,
            bit_rate,
        } = config;
        let pipeline = api
            .parse(&format!(
                "{source} ! audioconvert ! audioresample \
                 ! audio/x-raw,format={native},layout=interleaved,rate={sample_rate},channels={channels} \
                 ! identity name=level ! audioconvert ! {encoder} bitrate={bit_rate} \
                 ! aacparse ! mp4mux ! filesink location={file}",
                native = if cfg!(target_endian = "big") { "F32BE" } else { "F32LE" },
                file = quoted(path),
            ))
            .map_err(|refusal| RecordError::Failed(refusal.text))?;
        let recording = Recording {
            pipeline,
            peak: Box::default(),
        };
        let user = std::ptr::from_ref::<AtomicU32>(&recording.peak)
            .cast_mut()
            .cast();
        // SAFETY: `peak` is boxed, and freed after the pipeline is stopped (`Drop`).
        unsafe { recording.pipeline.watch_output(c"level", listen, user) };
        let started = recording.pipeline.set_state(gst::STATE_PLAYING)
            && recording.pipeline.wait_state(Duration::from_secs(5));
        // With no microphone, `autoaudiosrc` warns and goes on with silence of its own.
        let trouble = recording
            .pipeline
            .bus()
            .next_message(gst::MESSAGE_ERROR | gst::MESSAGE_WARNING, Duration::ZERO);
        let failure = match trouble {
            Some(trouble) => {
                let why = trouble.refusal().text;
                log::warn!("recording: {why}");
                Some(RecordError::NoMicrophone)
            }
            None if !started => Some(RecordError::NoMicrophone),
            None => None,
        };
        match failure {
            None => Ok(recording),
            Some(failure) => {
                drop(recording);
                let _ = std::fs::remove_file(path);
                Err(failure)
            }
        }
    }

    pub(super) async fn start(
        path: PathBuf,
        config: RecordConfig,
    ) -> Result<Recording, RecordError> {
        blocking::unblock(move || start_blocking(MICROPHONE, &path, config)).await
    }

    async fn go(recording: Arc<Recording>, state: c_int) -> Result<(), RecordError> {
        blocking::unblock(move || {
            let pipeline = &recording.pipeline;
            if pipeline.set_state(state) && pipeline.wait_state(Duration::from_secs(5)) {
                Ok(())
            } else {
                Err(RecordError::Failed(
                    "GStreamer refused to change state".into(),
                ))
            }
        })
        .await
    }

    pub(super) async fn pause(recording: Arc<Recording>) -> Result<(), RecordError> {
        go(recording, gst::STATE_PAUSED).await
    }

    pub(super) async fn resume(recording: Arc<Recording>) -> Result<(), RecordError> {
        go(recording, gst::STATE_PLAYING).await
    }

    pub(super) async fn stop(
        recording: Arc<Recording>,
        path: PathBuf,
        duration: Duration,
    ) -> Result<super::Recording, RecordError> {
        blocking::unblock(move || {
            let pipeline = &recording.pipeline;
            // The end reaches the file only while the pipeline runs: a paused one goes on for
            // the time it takes.
            pipeline.set_state(gst::STATE_PLAYING);
            pipeline.send_end();
            let ended = pipeline.bus().next_message(
                gst::MESSAGE_EOS | gst::MESSAGE_ERROR,
                Duration::from_secs(10),
            );
            pipeline.set_state(gst::STATE_NULL);
            let written = std::fs::metadata(&path).map_or(0, |m| m.len());
            let failure = match ended {
                _ if written == 0 => Some(RecordError::Empty),
                Some(end) if end.kind() == gst::MESSAGE_EOS => None,
                Some(error) => Some(RecordError::Failed(error.refusal().text)),
                None => Some(RecordError::Failed(
                    "the file was not closed in time".into(),
                )),
            };
            match failure {
                None => Ok(super::finished(path, duration)),
                Some(failure) => {
                    if failure == RecordError::Empty {
                        let _ = std::fs::remove_file(&path);
                    }
                    Err(failure)
                }
            }
        })
        .await
    }

    pub(super) fn amplitude(recording: &Recording) -> Option<f32> {
        Some(f32::from_bits(recording.peak.swap(0, Ordering::Relaxed)).clamp(0.0, 1.0))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use futures_lite::future::block_on;

        #[test]
        fn a_path_is_quoted_for_the_description() {
            assert_eq!(quoted(Path::new("/a b/n.m4a")), "\"/a b/n.m4a\"");
            assert_eq!(quoted(Path::new(r#"/a"b\c"#)), r#""/a\"b\\c""#);
        }

        /// The real pipeline, with a tone for a microphone: recorded, paused, closed, and
        /// played back by the player. Run as the player's own test is.
        #[test]
        #[ignore]
        fn gstreamer_records_a_tone_that_plays_back() {
            let path = std::env::temp_dir().join("frus \"tone\" é/note.m4a");
            let tone = "audiotestsrc is-live=true volume=0.5";
            let recording =
                start_blocking(tone, &path, RecordConfig::default()).expect("recording");
            let recording = Arc::new(recording);
            std::thread::sleep(Duration::from_millis(1000));
            let level = amplitude(&recording).expect("a level");
            assert!((0.4..=0.6).contains(&level), "{level}");
            block_on(pause(recording.clone())).expect("paused");
            amplitude(&recording);
            std::thread::sleep(Duration::from_millis(1500));
            assert_eq!(amplitude(&recording), Some(0.0), "silent while paused");
            block_on(resume(recording.clone())).expect("resumed");
            std::thread::sleep(Duration::from_millis(1000));
            let note =
                block_on(stop(recording, path.clone(), Duration::from_secs(2))).expect("a file");
            assert_eq!(note.path(), Some(path.as_path()));

            let api = gst::api().expect("GStreamer");
            // SAFETY: no callback.
            let player = unsafe {
                api.player(
                    c"video/x-raw",
                    gst::AppSinkCallbacks {
                        eos: None,
                        new_preroll: None,
                        new_sample: None,
                        rest: [std::ptr::null_mut(); 4],
                    },
                    std::ptr::null_mut(),
                )
            }
            .expect("a player");
            let mut address = String::from("file://");
            for byte in path.to_str().expect("text").bytes() {
                address.push_str(&if byte == b'/' {
                    "/".into()
                } else {
                    format!("%{byte:02X}")
                });
            }
            player.set(c"uri", &address);
            assert!(player.set_state(gst::STATE_PAUSED));
            assert!(player.wait_state(Duration::from_secs(10)));
            let long = player.duration().expect("its length");
            println!(
                "{long:?}, {} bytes",
                std::fs::metadata(&path).unwrap().len()
            );
            assert!(
                (Duration::from_millis(1700)..Duration::from_millis(2700)).contains(&long),
                "the pause left out: {long:?}"
            );
            player.set_state(gst::STATE_NULL);
            let _ = std::fs::remove_dir_all(path.parent().expect("its folder"));
        }

        #[test]
        #[ignore]
        fn gstreamer_without_a_microphone_says_so() {
            let path = std::env::temp_dir().join("frus-no-microphone.m4a");
            let config = RecordConfig::default();
            let refused = start_blocking("pulsesrc server=/nowhere", &path, config);
            assert_eq!(refused.err(), Some(RecordError::NoMicrophone));
            assert!(!path.exists());
        }
    }
}

/// The web: `getUserMedia` and the browser's `MediaRecorder`, through `js_sys::Reflect`.
#[cfg(web)]
mod platform {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::Duration;

    use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    use super::{RecordConfig, RecordError};
    use crate::DataSource;

    fn get(target: &JsValue, key: &str) -> Option<JsValue> {
        Reflect::get(target, &JsValue::from_str(key))
            .ok()
            .filter(|value| !value.is_undefined() && !value.is_null())
    }

    fn call(target: &JsValue, method: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
        let function: Function = get(target, method)
            .ok_or_else(|| JsValue::from_str(method))?
            .dyn_into()?;
        function.apply(target, &args.iter().cloned().collect::<Array>())
    }

    fn construct(class: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
        let class: Function = get(&js_sys::global(), class)
            .ok_or_else(|| JsValue::from_str(class))?
            .dyn_into()?;
        Reflect::construct(&class, &args.iter().cloned().collect::<Array>())
    }

    fn error_name(error: &JsValue) -> String {
        get(error, "name")
            .and_then(|name| name.as_string())
            .unwrap_or_default()
    }

    fn failed(error: JsValue) -> RecordError {
        match error_name(&error).as_str() {
            "NotAllowedError" | "SecurityError" => RecordError::PermissionDenied,
            "NotFoundError" | "NotReadableError" | "OverconstrainedError" => {
                RecordError::NoMicrophone
            }
            _ => RecordError::Failed(
                get(&error, "message")
                    .and_then(|m| m.as_string())
                    .unwrap_or_else(|| format!("{error:?}")),
            ),
        }
    }

    type Callback = Closure<dyn FnMut(JsValue)>;

    pub(super) struct Recording {
        recorder: JsValue,
        stream: JsValue,
        chunks: Rc<RefCell<Vec<JsValue>>>,
        _on_data: Callback,
        /// The level meter: an analyser fed by the stream, and its buffer.
        analyser: Option<(JsValue, JsValue)>,
    }

    /// The first format the browser records, AAC first so that a file plays everywhere.
    fn mime_type() -> Option<String> {
        let class = get(&js_sys::global(), "MediaRecorder")?;
        [
            "audio/mp4",
            "audio/webm;codecs=opus",
            "audio/webm",
            "audio/ogg;codecs=opus",
        ]
        .into_iter()
        .find(|kind| {
            call(&class, "isTypeSupported", &[JsValue::from_str(kind)])
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .map(String::from)
    }

    pub(super) async fn start(
        _path: PathBuf,
        config: RecordConfig,
    ) -> Result<Recording, RecordError> {
        let devices = get(&js_sys::global(), "navigator")
            .and_then(|navigator| get(&navigator, "mediaDevices"))
            .ok_or(RecordError::Unsupported)?;
        if get(&js_sys::global(), "MediaRecorder").is_none() {
            return Err(RecordError::Unsupported);
        }
        let constraints = Object::new();
        let audio = Object::new();
        let _ = Reflect::set(
            &audio,
            &"channelCount".into(),
            &JsValue::from(config.channels),
        );
        let _ = Reflect::set(
            &audio,
            &"sampleRate".into(),
            &JsValue::from(config.sample_rate),
        );
        let _ = Reflect::set(&constraints, &"audio".into(), &audio);
        let asked = call(&devices, "getUserMedia", &[constraints.into()]).map_err(failed)?;
        let stream = JsFuture::from(Promise::from(asked)).await.map_err(failed)?;

        let options = Object::new();
        if let Some(kind) = mime_type() {
            let _ = Reflect::set(&options, &"mimeType".into(), &JsValue::from_str(&kind));
        }
        let _ = Reflect::set(
            &options,
            &"audioBitsPerSecond".into(),
            &JsValue::from(config.bit_rate),
        );
        let recorder =
            construct("MediaRecorder", &[stream.clone(), options.into()]).map_err(failed)?;
        let chunks = Rc::new(RefCell::new(Vec::new()));
        let kept = chunks.clone();
        let on_data = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
            if let Some(data) = get(&event, "data") {
                kept.borrow_mut().push(data);
            }
        });
        let _ = call(
            &recorder,
            "addEventListener",
            &["dataavailable".into(), on_data.as_ref().clone()],
        );
        call(&recorder, "start", &[]).map_err(failed)?;
        Ok(Recording {
            analyser: analyser(&stream),
            recorder,
            stream,
            chunks,
            _on_data: on_data,
        })
    }

    /// An analyser on the stream, for the level meter; `None` where the page has no audio
    /// context.
    fn analyser(stream: &JsValue) -> Option<(JsValue, JsValue)> {
        let context = construct("AudioContext", &[]).ok()?;
        let source = call(
            &context,
            "createMediaStreamSource",
            std::slice::from_ref(stream),
        )
        .ok()?;
        let analyser = call(&context, "createAnalyser", &[]).ok()?;
        call(&source, "connect", std::slice::from_ref(&analyser)).ok()?;
        let size = get(&analyser, "fftSize")?.as_f64()? as u32;
        let buffer = js_sys::Float32Array::new_with_length(size);
        Some((analyser, buffer.into()))
    }

    pub(super) async fn pause(recording: Arc<Recording>) -> Result<(), RecordError> {
        call(&recording.recorder, "pause", &[])
            .map(|_| ())
            .map_err(failed)
    }

    pub(super) async fn resume(recording: Arc<Recording>) -> Result<(), RecordError> {
        call(&recording.recorder, "resume", &[])
            .map(|_| ())
            .map_err(failed)
    }

    pub(super) async fn stop(
        recording: Arc<Recording>,
        _path: PathBuf,
        duration: Duration,
    ) -> Result<super::Recording, RecordError> {
        // The last data comes in a `dataavailable` event just before `stop`.
        let mut wait = |resolve: Function, _reject: Function| {
            let _ = call(
                &recording.recorder,
                "addEventListener",
                &["stop".into(), resolve.into()],
            );
        };
        let stopped = Promise::new(&mut wait);
        call(&recording.recorder, "stop", &[]).map_err(failed)?;
        let _ = JsFuture::from(stopped).await;
        // Let the microphone go: the browser's indicator goes off.
        if let Ok(tracks) = call(&recording.stream, "getTracks", &[]) {
            for track in Array::from(&tracks).iter() {
                let _ = call(&track, "stop", &[]);
            }
        }
        if let Some((analyser, _)) = &recording.analyser {
            if let Some(context) = get(analyser, "context") {
                let _ = call(&context, "close", &[]);
            }
        }
        let parts: Array = recording.chunks.borrow().iter().collect();
        if parts.length() == 0 {
            return Err(RecordError::Empty);
        }
        let kind = get(&recording.recorder, "mimeType")
            .and_then(|kind| kind.as_string())
            .unwrap_or_else(|| "audio/webm".into());
        let options = Object::new();
        let _ = Reflect::set(&options, &"type".into(), &JsValue::from_str(&kind));
        let blob = construct("Blob", &[parts.into(), options.into()]).map_err(failed)?;
        let url = get(&js_sys::global(), "URL")
            .and_then(|class| call(&class, "createObjectURL", std::slice::from_ref(&blob)).ok())
            .and_then(|url| url.as_string())
            .ok_or(RecordError::Failed("no address for the recording".into()))?;
        let kind = kind.split(';').next().unwrap_or(&kind).to_string();
        Ok(super::Recording {
            source: DataSource::Network(url),
            duration,
            mime_type: kind,
            blob,
        })
    }

    pub(super) fn amplitude(recording: &Recording) -> Option<f32> {
        let (analyser, buffer) = recording.analyser.as_ref()?;
        call(
            analyser,
            "getFloatTimeDomainData",
            std::slice::from_ref(buffer),
        )
        .ok()?;
        let samples = js_sys::Float32Array::from(buffer.clone()).to_vec();
        let peak = samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        Some(peak.clamp(0.0, 1.0))
    }

    pub(super) async fn bytes(blob: &JsValue) -> Result<Vec<u8>, RecordError> {
        let reading = call(blob, "arrayBuffer", &[]).map_err(failed)?;
        let buffer = JsFuture::from(Promise::from(reading))
            .await
            .map_err(failed)?;
        Ok(Uint8Array::new(&buffer).to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_leaves_pauses_out() {
        let t0 = Instant::now();
        let mut clock = Clock::start(t0);
        assert_eq!(
            clock.elapsed(t0 + Duration::from_secs(2)),
            Duration::from_secs(2)
        );
        clock.pause(t0 + Duration::from_secs(3));
        clock.pause(t0 + Duration::from_secs(4));
        assert_eq!(
            clock.elapsed(t0 + Duration::from_secs(9)),
            Duration::from_secs(3)
        );
        clock.resume(t0 + Duration::from_secs(10));
        clock.resume(t0 + Duration::from_secs(11));
        assert_eq!(
            clock.elapsed(t0 + Duration::from_secs(12)),
            Duration::from_secs(5)
        );
    }

    #[test]
    fn a_recorder_not_recording_says_so() {
        let recorder = AudioRecorder::new();
        assert!(!recorder.is_recording());
        assert!(!recorder.is_paused());
        assert_eq!(recorder.elapsed(), Duration::ZERO);
        assert_eq!(recorder.amplitude(), None);
        let stopped = futures_lite::future::block_on(recorder.stop());
        assert_eq!(stopped.unwrap_err(), RecordError::NotRecording);
        let paused = futures_lite::future::block_on(recorder.pause());
        assert_eq!(paused, Err(RecordError::NotRecording));
    }

    #[test]
    fn the_default_config_is_good_sound_for_a_voice() {
        let config = RecordConfig::default();
        assert_eq!(config.sample_rate, 44_100);
        assert_eq!(config.channels, 1);
        assert_eq!(config.bit_rate, 128_000);
    }

    #[test]
    fn errors_say_what_happened() {
        for error in [
            RecordError::PermissionDenied,
            RecordError::NoMicrophone,
            RecordError::AlreadyRecording,
            RecordError::NotRecording,
            RecordError::Empty,
            RecordError::Unsupported,
            RecordError::Failed("x".into()),
        ] {
            assert!(!error.to_string().is_empty());
        }
    }
}

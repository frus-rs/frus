// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Audio playback** (milestone 902, feature `audio`): [`AudioPlayer`] plays a sound from the
//! application's bytes, a file or the network: music, a podcast, a voice note, a sound effect.
//!
//! ```no_run
//! use frus_shell::AudioPlayer;
//!
//! let note = AudioPlayer::file("voice-note.m4a");
//! note.play(); // opens it, and plays as soon as it is open
//! ```
//!
//! It is the platform's own media player, the one [`VideoPlayerController`] drives, with no
//! picture: Android's `MediaPlayer`, Windows's media engine, Linux's
//! GStreamer, the page's media element. So the
//! formats are the platform's (MP3, AAC/M4A and WAV play everywhere; Ogg, Opus and FLAC where
//! the platform has them, as Android does), and so are streaming, seeking and the speed. macOS
//! and iOS answer [`AudioError::Unsupported`] for now.
//!
//! Nothing runs before the first [`play`](AudioPlayer::play) or
//! [`initialize`](AudioPlayer::initialize), nor after [`dispose`](AudioPlayer::dispose) or the
//! last handle is dropped. Like a video, a sound pauses when the application goes to the
//! background and plays again when it comes back, unless
//! [`allow_background_playback`](AudioPlayer::allow_background_playback) keeps it going.
//!
//! [`AudioPlayer`] is [`Listenable`]: hand it to a builder that listens, and the interface is
//! built again as the position moves (four times a second while it plays) and on every change
//! of state.

use std::future::Future;
use std::path::PathBuf;
use std::time::Duration;

use frus_widgets::{Listenable, Subscription};

use crate::video::{DataSource, DurationRange, VideoError, VideoPlayerController};

/// Why a sound cannot be played: the error a video would give, for the same reasons.
pub type AudioError = VideoError;

/// A sound, played by the platform's media player.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioPlayer {
    controller: VideoPlayerController,
}

/// Everything known of a sound at one moment: what [`AudioPlayer::value`] answers.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioPlayerValue {
    /// How long the sound is; zero until it is open, and for a live stream.
    pub duration: Duration,
    /// Where the playback is.
    pub position: Duration,
    /// What has been downloaded ahead, as the platform reports it.
    pub buffered: Vec<DurationRange>,
    /// Whether it is open and its duration known.
    pub is_initialized: bool,
    /// Whether it plays (or will, as soon as it is open).
    pub is_playing: bool,
    /// Whether it starts again from the beginning when it ends.
    pub is_looping: bool,
    /// Whether it waits for data.
    pub is_buffering: bool,
    /// Whether it reached its end (and is not looping).
    pub is_completed: bool,
    /// The volume, 0 to 1.
    pub volume: f32,
    /// How fast it plays: 1 is normal speed.
    pub playback_speed: f32,
    /// What went wrong, in the platform's words, if anything did.
    pub error_description: Option<String>,
}

impl AudioPlayerValue {
    /// How far through it the playback is, 0 to 1; 0 while the duration is unknown.
    pub fn progress(&self) -> f32 {
        if self.duration.is_zero() {
            0.0
        } else {
            (self.position.as_secs_f64() / self.duration.as_secs_f64()).clamp(0.0, 1.0) as f32
        }
    }
}

impl AudioPlayer {
    /// A sound built into the application: `AudioPlayer::asset(include_bytes!("ding.mp3"))`.
    /// The bytes are written to the cache folder the first time (the platform players read
    /// files); on the web they become a `blob:` address.
    pub fn asset(bytes: &'static [u8]) -> Self {
        Self::new(DataSource::Asset(bytes))
    }

    /// A file on the device: a recording, a download.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::new(DataSource::File(path.into()))
    }

    /// An address on the network: a file, or a live stream. On Android the application needs
    /// the `INTERNET` permission; on the web the server must allow the page's origin.
    pub fn network_url(url: impl Into<String>) -> Self {
        Self::new(DataSource::Network(url.into()))
    }

    /// A player for `source`. Nothing is opened yet.
    pub fn new(source: DataSource) -> Self {
        Self {
            controller: VideoPlayerController::new(source),
        }
    }

    /// Keeps playing while the application is in the background: music, a podcast. Off by
    /// default, and Android may still stop a background application that plays without a
    /// foreground service.
    pub fn allow_background_playback(self, allow: bool) -> Self {
        Self {
            controller: self.controller.allow_background_playback(allow),
        }
    }

    /// Where the sound comes from.
    pub fn data_source(&self) -> &DataSource {
        self.controller.data_source()
    }

    /// **Opens the sound**, without playing it: the future answers once its duration is known,
    /// or with why it cannot be played. Opening ahead makes the first [`play`](Self::play)
    /// start at once. Dropping the future does not stop the opening.
    pub fn initialize(&self) -> impl Future<Output = Result<(), AudioError>> + 'static {
        self.controller.initialize()
    }

    /// **Plays**, from where it is, or from the beginning once it has ended. Opens the sound
    /// first if nothing did, and plays as soon as it is open.
    pub fn play(&self) {
        // The opening runs on its own; what it answers is in the value.
        drop(self.controller.initialize());
        self.controller.play();
    }

    /// **Pauses**, staying where it is.
    pub fn pause(&self) {
        self.controller.pause();
    }

    /// **Stops**: pauses and goes back to the beginning.
    pub fn stop(&self) {
        self.controller.pause();
        self.controller.seek_to(Duration::ZERO);
    }

    /// **Moves the playback to `position`**, kept within the sound.
    pub fn seek_to(&self, position: Duration) {
        self.controller.seek_to(position);
    }

    /// The volume, 0 (silent) to 1 (full).
    pub fn set_volume(&self, volume: f32) {
        self.controller.set_volume(volume);
    }

    /// Whether it starts again from the beginning when it ends.
    pub fn set_looping(&self, looping: bool) {
        self.controller.set_looping(looping);
    }

    /// How fast it plays: 1 is normal; a speed that is not above zero is refused. Android
    /// changes the speed from Android 6.
    pub fn set_playback_speed(&self, speed: f32) -> Result<(), AudioError> {
        self.controller.set_playback_speed(speed)
    }

    /// Where the playback is.
    pub fn position(&self) -> Duration {
        self.controller.position()
    }

    /// How long the sound is; zero until it is open.
    pub fn duration(&self) -> Duration {
        self.controller.with_value(|v| v.duration)
    }

    /// Whether it plays.
    pub fn is_playing(&self) -> bool {
        self.controller.with_value(|v| v.is_playing)
    }

    /// What is known of the sound now.
    pub fn value(&self) -> AudioPlayerValue {
        self.controller.with_value(|v| AudioPlayerValue {
            duration: v.duration,
            position: v.position,
            buffered: v.buffered.clone(),
            is_initialized: v.is_initialized,
            is_playing: v.is_playing,
            is_looping: v.is_looping,
            is_buffering: v.is_buffering,
            is_completed: v.is_completed,
            volume: v.volume,
            playback_speed: v.playback_speed,
            error_description: v.error_description.clone(),
        })
    }

    /// **Releases the player** now, rather than when the last handle is dropped.
    pub fn dispose(&self) {
        self.controller.dispose();
    }

    /// Whether [`dispose`](Self::dispose) was called.
    pub fn is_disposed(&self) -> bool {
        self.controller.is_disposed()
    }
}

impl Listenable for AudioPlayer {
    fn add_listener(&self, listener: impl Fn() + 'static) -> Subscription {
        self.controller.add_listener(listener)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_player_opens_nothing_and_takes_settings_ahead() {
        let player = AudioPlayer::file("voice-note.m4a");
        assert!(!player.value().is_initialized);
        player.set_looping(true);
        player.set_volume(0.5);
        assert!(player.set_playback_speed(0.0).is_err());
        assert!(player.set_playback_speed(1.25).is_ok());
        let value = player.value();
        assert!(value.is_looping);
        assert_eq!(value.volume, 0.5);
        assert_eq!(value.playback_speed, 1.25);
        assert!(!player.is_playing());
        assert!(matches!(player.data_source(), DataSource::File(_)));
    }

    #[test]
    fn stopping_pauses_and_goes_back_to_the_start() {
        let player = AudioPlayer::file("voice-note.m4a");
        player.seek_to(Duration::from_secs(3));
        player.stop();
        assert!(!player.is_playing());
        assert_eq!(player.position(), Duration::ZERO);
    }

    #[test]
    fn progress_is_a_fraction_of_a_known_duration() {
        let mut value = AudioPlayer::file("a.mp3").value();
        assert_eq!(value.progress(), 0.0);
        value.duration = Duration::from_secs(10);
        value.position = Duration::from_secs(4);
        assert!((value.progress() - 0.4).abs() < 1e-6);
        value.position = Duration::from_secs(12);
        assert_eq!(value.progress(), 1.0);
    }

    #[test]
    fn a_disposed_player_says_so() {
        let player = AudioPlayer::file("a.mp3");
        let other = player.clone();
        assert_eq!(player, other);
        player.dispose();
        assert!(other.is_disposed());
    }
}

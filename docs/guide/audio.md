# Playing and recording sound

An `AudioPlayer` plays one sound (built into the application, a file, or an address on the
network) with the platform's own media player: music, a podcast, a voice note, a sound
effect. An `AudioRecorder` records from the microphone. Both are the `audio` feature of the
`frus` crate:

```toml
frus = { version = "0.9", features = ["audio"] }
```

| | Android | Windows | Linux | Web | macOS, iOS |
| --- | --- | --- | --- | --- | --- |
| Player | `MediaPlayer` | Media Foundation | GStreamer | the page's media element | — (`AudioError::Unsupported`) |
| Built-in sound, file | ✓, ✓ | ✓, ✓ | ✓, ✓ | ✓, — | |
| `http(s)` file, live stream | ✓, ✓ | ✓, ✓ | ✓, ✓ | ✓, where the browser plays it | |

MP3, AAC (`.m4a`) and WAV play everywhere; Ogg, Opus and FLAC where the platform has them, as
Android and Linux do. On Linux the formats are those of the GStreamer plugins installed (see
[video](video.md#linux)). The player is the one [video](video.md) uses, with no picture, and the `audio`
feature turns `video` on.

## Playing

`play` opens the sound if nothing did and plays as soon as it is open. Keep the player where
the screen keeps its state, and drop it (or call `dispose`) when the screen goes:

```rust,no_run
use frus::{AudioPlayer, Button, Widget};

fn ring(player: &AudioPlayer) -> Box<dyn Widget> {
    let player = player.clone();
    Box::new(Button::new("Ring").on_press(move || player.play()))
}

let bell = AudioPlayer::file("bell.mp3");
# let _ = ring(&bell);
```

`AudioPlayer::asset(include_bytes!("bell.mp3"))` plays a sound built into the application:
the bytes are written to the cache folder the first time (the platform players read files),
and on the web they become a `blob:` address.

`AudioPlayer::file(path)` plays a file on the device (a recording, a download) and
`AudioPlayer::network_url(url)` an address; on Android that needs the `INTERNET` permission,
and on the web the server must allow the page's origin. `initialize().await` opens the sound
without playing it, so that the first `play` starts at once, and answers why it cannot be
played if it cannot.

## Driving it

`pause`, `stop` (pause and back to the beginning), `seek_to(position)`, `set_volume(0.0..=1.0)`,
`set_looping(true)` and `set_playback_speed(1.5)` work before the sound is open too: they are
applied once it is. `value()` says where it is: `position`, `duration`, `is_playing`,
`is_buffering`, `is_completed`, `error_description`, and `progress()` from 0 to 1.

The player is `Listenable`: a builder that listens to it is built again as the position moves
(four times a second while it plays) and on every change, which is what a progress bar needs.

## The application in the background

A sound playing pauses when the application goes to the background and plays again when it
comes back. `AudioPlayer::allow_background_playback(true)` keeps it going, while the system
lets the application run. On Android a long background playback (music) needs a foreground
service, which frus does not start: the system may stop the application after a while.

## Recording

An `AudioRecorder` records from the microphone into a file: AAC in an `.m4a`, which every
platform plays back, at 44.1 kHz, mono, 128 kbit/s unless a `RecordConfig` says otherwise
(16 kHz and 32 kbit/s are plenty for speech). Ask for the microphone first, and declare it
with the reason the person reads:

```toml
[package.metadata.frus.permissions]
microphone = "Records your voice notes."
```

```rust,no_run
use frus::{AudioRecorder, Permission, PermissionStatus, RecordError};

async fn note(recorder: &AudioRecorder) -> Result<(), RecordError> {
    if Permission::Microphone.request().await != PermissionStatus::Granted {
        return Err(RecordError::PermissionDenied);
    }
    let path = frus::app_data_dir().expect("a data folder").join("note.m4a");
    recorder.start(path).await?;
    Ok(())
}

async fn done(recorder: &AudioRecorder) -> Result<(), RecordError> {
    let recording = recorder.stop().await?;
    recording.player().play();
    let bytes = recording.bytes().await?; // to send it
    # let _ = bytes;
    Ok(())
}
```

`pause().await` and `resume().await` go on in the same file; `cancel().await` stops and
deletes it. `is_recording()`, `is_paused()` and `elapsed()` (pauses left out) say where it
stands, and `amplitude()`, read a few times a second, gives the microphone's level from 0 to 1
for a meter. A finished `Recording` has its `path()`, `duration()`, `mime_type()`, a
`player()` and its `bytes()`.

| | Android | Windows | Linux | Web | macOS, iOS |
| --- | --- | --- | --- | --- | --- |
| Recorder | `MediaRecorder` | `MediaCapture` | GStreamer | the browser's `MediaRecorder` | — (`RecordError::Unsupported`) |
| Format | AAC (`.m4a`) | AAC (`.m4a`) | AAC (`.m4a`) | the browser's: AAC in MP4 on Safari, Opus in WebM elsewhere | |
| Level meter | ✓ | — (`None`) | ✓ | ✓ | |

On **Android** the manifest must name `RECORD_AUDIO` (the `microphone` key writes it) and the
person must have granted it, or `start` answers `RecordError::PermissionDenied`. On
**Windows** the privacy settings must let desktop applications use the microphone. On
**Linux** the desktop's chosen microphone is used, and one of GStreamer's AAC encoders must be
installed (`gstreamer1.0-libav` on Debian and Ubuntu); the error says so otherwise. On the
**web** the page must be secure; the browser asks the person when the recording starts, and
the recording stays in the page's memory: the path is not used, `path()` is `None`, and the
player plays it from there.

## What it costs

Nothing until the first `play` or `initialize`: no thread, no timer. While it plays, the
platform decodes the sound and the player hears of the position four times a second; paused,
nothing runs. A recorder holds the microphone from `start` to `stop` and nothing else; on
Android its code is in the same 9 KB dex as the player's.

# Playing sound

An `AudioPlayer` plays one sound (built into the application, a file, or an address on the
network) with the platform's own media player: music, a podcast, a voice note, a sound
effect. It is the `audio` feature of the `frus` crate:

```toml
frus = { version = "0.6", features = ["audio"] }
```

| | Android | Windows | Web | macOS, Linux, iOS |
| --- | --- | --- | --- | --- |
| Player | `MediaPlayer` | Media Foundation | the page's media element | — (`AudioError::Unsupported`) |
| Built-in sound, file | ✓, ✓ | ✓, ✓ | ✓, — | |
| `http(s)` file, live stream | ✓, ✓ | ✓, ✓ | ✓, where the browser plays it | |

MP3, AAC (`.m4a`) and WAV play everywhere; Ogg, Opus and FLAC where the platform has them, as
Android does. The player is the one [video](video.md) uses, with no picture, and the `audio`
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

## What it costs

Nothing until the first `play` or `initialize`: no thread, no timer. While it plays, the
platform decodes the sound and the player hears of the position four times a second; paused,
nothing runs.

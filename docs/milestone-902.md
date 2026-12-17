# Milestone 902 — Playing sound

Audit item T-33, its first half. frus could play a video's sound and nothing else: no music, no
voice note, no sound effect without a video controller and its texture.

## Decision: the video's players, with no picture

The video feature (milestone 797) already drives each platform's own media player (Android's
`MediaPlayer`, Windows's Media Foundation media engine, the page's media element) and was
built for a clip with no picture: its size stays zero, no texture is made, nothing is drawn
(Android and the web check the size before making one; Windows's frame copy finds no video
stream). Those players play MP3, AAC, WAV and more, stream from the network, seek and change
speed. A second engine for sound alone would duplicate all of that.

The alternative weighed was a Rust decoder and output (a pure-Rust decoder feeding the
system's audio output). It would play the same formats on every platform, macOS and Linux
included, but it adds megabytes of decoders to every application that plays a sound, does
its own streaming, and does not get the platform's handling of audio focus, Bluetooth
headsets and the hardware decoders. It stays possible for the platforms the media players do
not cover yet.

So `AudioPlayer` is a thin type over `VideoPlayerController`, with names for sound:

- `AudioPlayer::asset(bytes)`, `file(path)`, `network_url(url)`, `new(DataSource)`;
- `play()` opens the sound if nothing did (a sound effect is one line), `pause`, `stop`
  (pause and back to the start), `seek_to`, `set_volume`, `set_looping`, `set_playback_speed`;
- `initialize().await` opens ahead; `value()` → `AudioPlayerValue`, the video's value without
  the picture's size, with `progress()`; `position()`, `duration()`, `is_playing()`;
- `Listenable`, `dispose`, `allow_background_playback`;
- `AudioError` is `VideoError`, by alias: the same reasons.

The `audio` feature turns `video` on. Its cost over nothing is the video's: the bindings, and
on Android a 7 KB dex.

## Checked

- **Windows (this PC)**: a 2-second WAV, played from a test that pumps the local tasks: open
  after 1.4 s on a cold start, the position reported four times a second, `is_completed` at
  2 s.
- **The phone** (EMUI 10): the same WAV built into Dio Lab with `AudioPlayer::asset`: the
  position from 0 to 2 s four times a second, then completed; `dumpsys audio` lists the
  application's `MediaPlayer` as `started`, usage media, while it plays.
- **The web**: compiled for wasm; the media element is the video's, checked in milestone 797.

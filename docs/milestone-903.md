# Milestone 903 — Recording sound

Audit item T-33, its second half: the microphone permission existed, but nothing captured
sound. A voice note, a memo or a voice message needed a plugin.

## API

`AudioRecorder` (feature `audio`, with the player of milestone 902):

- `start(path).await` / `start_with(path, RecordConfig { sample_rate, channels, bit_rate })`:
  AAC in an `.m4a`, 44.1 kHz mono 128 kbit/s by default. The folder is made, a file there is
  replaced.
- `pause().await`, `resume().await`, `stop().await` → `Recording`, `cancel().await` (stop and
  delete).
- `is_recording()`, `is_paused()`, `elapsed()` (pauses left out), `amplitude()` → `Option<f32>`
  from 0 to 1, the loudest since the last read, for a level meter.
- `Recording`: `path()`, `duration()`, `mime_type()`, `data_source()`, `player()` (an
  `AudioPlayer` on it), `bytes().await`.
- `RecordError`: `PermissionDenied`, `NoMicrophone`, `AlreadyRecording`, `NotRecording`, `Empty`
  (stopped before any sound), `Unsupported`, `Failed(message)`.

One format, AAC in MPEG-4, because it is the one every platform both records and plays: the
recording can go straight to an `AudioPlayer`, to a server, to another phone. The web is the
exception, as its recorder records what the browser chooses.

`elapsed()` is the recorder's own clock. It stops when `pause` is asked and runs again once the
platform has resumed: started when `resume` was called, it counted the platform's resume time
(0.4 s on Windows) as recorded.

## Platforms

- **Android**: `FrusRecorder.java`, `MediaRecorder` with the MIC source, MPEG-4 and AAC. It
  rides in the video's dex (now 8.6 KB), which the video bridge now loads with a reference to
  its class loader kept, so another class of it can be found (`video::dex_class`). An
  application without `audio` carries none of it. `start` checks the `RECORD_AUDIO` permission
  first (`PermissionDenied`) rather than letting `MediaRecorder` throw. Stopping too soon makes
  `MediaRecorder.stop` throw: the file is deleted and the answer is `Empty`.
  `getMaxAmplitude` over 32 767 is the level.
- **Windows**: `MediaCapture` initialised for audio only, `PrepareLowLagRecordToStorageFileAsync`
  with `MediaEncodingProfile::CreateM4a`, the profile's audio set from the config. The file is
  made with `std::fs` and opened with `StorageFile::GetFileFromPathAsync`, which avoids the
  `StorageFolder` bindings. `MediaCapture` and `LowLagMediaRecording` are not agile in the
  bindings, so not `Send`: they are only ever made and called on threads of the blocking pool,
  each of which joins the multithreaded apartment first, and the wrapper says so with
  `unsafe impl Send`. `E_ACCESSDENIED` (the privacy settings) becomes `PermissionDenied`. No
  level: `amplitude()` is `None`.
- **The web**: `getUserMedia` and `MediaRecorder` through `js_sys::Reflect`. The first type
  the browser records among `audio/mp4`, `audio/webm;codecs=opus`, `audio/webm` and
  `audio/ogg;codecs=opus`, MP4 first so that a recording plays everywhere. The chunks become a
  `Blob` and a `blob:` address, which `Recording::player` plays. Stopping waits for the
  recorder's `stop` event (the last chunk comes just before it) and stops the tracks, so the
  browser's microphone indicator goes off. The level comes from an `AnalyserNode`.
- **macOS, iOS, Linux**: `Unsupported`.

## Checked

- **Windows (this PC)**: recorded 1 s, paused 0.5 s, recorded 1 s: a 54 KB `.m4a` that
  `AudioPlayer` plays for 2.01 s, the pause left out; `elapsed()` said 2.00 s.
- **The phone** (EMUI 10): without `RECORD_AUDIO` granted, `start` answers
  `PermissionDenied`. Granted: recorded, paused, resumed and stopped from Dio Lab's timers; a
  29 KB `.m4a` that `Recording::player` plays to its end. The level reads 0 in a quiet room
  (the phone's noise gate) and up to 0.13 while the speaker plays a tone. Starting takes
  0.2 to 0.7 s on that phone (`MediaRecorder.prepare`).
- **The web**: compiled and linted for wasm, not run in a browser.

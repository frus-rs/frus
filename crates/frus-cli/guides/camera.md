# The camera and code scanning

frus opens the device's camera, shows its preview, takes pictures, records videos, hands you
its frames, and reads QR codes and barcodes from it. Three cargo features turn it on:

```toml
[dependencies]
frus = { version = "0.9", features = ["camera"] }    # the camera
# or
frus = { version = "0.9", features = ["video-recording"] }   # the camera, and its videos
# or
frus = { version = "0.9", features = ["scanner"] }   # the camera and the QR code reader
```

| | Android | Windows | Linux | Web | macOS, iOS |
| --- | --- | --- | --- | --- | --- |
| Preview, pictures, frames | ✓ Camera2 | ✓ webcams (Media Foundation) | ✓ webcams (V4L2) | ✓ `getUserMedia` | `Unsupported` |
| Videos, with their sound | ✓ | ✓ | ✓ GStreamer | ✓ `MediaRecorder` | — |
| Flash, torch, zoom, focus point | ✓ | — | — | — | — |
| Front and back camera | ✓ | every webcam | every webcam | every camera | — |
| Reading codes | ✓ | ✓ | ✓ | ✓ | — |

Where something is not available, the call answers `CameraError::Unsupported` with the
reason: nothing panics, and nothing pretends it worked.

**Android** needs the camera permission in the manifest. With `frus build` and `frus run`,
declare it once and the manifest entry is written for you:

```toml
[package.metadata.frus.permissions]
camera = "Scans the code on your ticket."
microphone = "Records the sound of your videos."   # only to record videos with sound
```

## Showing the camera

`available_cameras()` lists the cameras; a `CameraController` opens one; `CameraPreview`
shows it. `initialize` asks for the permission the first time, so call it from an `async`
handler or task:

```rust,no_run
use frus::{
    available_cameras, CameraController, CameraLensDirection, CameraPreview, ResolutionPreset,
    State, StateContext, StatefulWidget, Text, Widget,
};

struct CameraPage;

#[derive(Default)]
struct CameraPageState {
    camera: Option<CameraController>,
    error: Option<String>,
}

impl StatefulWidget for CameraPage {
    type State = CameraPageState;
    fn create_state(&self) -> CameraPageState {
        CameraPageState::default()
    }
}

impl State for CameraPageState {
    type Widget = CameraPage;

    fn init_state(&mut self, cx: &StateContext<Self>) {
        let state = cx.handle();
        state.clone().spawn(async move {
            let opened = async {
                let cameras = available_cameras().await?;
                let back = cameras
                    .iter()
                    .find(|c| c.lens_direction == CameraLensDirection::Back)
                    .or(cameras.first())
                    .cloned()
                    .ok_or(frus::CameraError::NotFound)?;
                let camera = CameraController::new(back, ResolutionPreset::High);
                camera.initialize().await?;
                Ok::<_, frus::CameraError>(camera)
            }
            .await;
            state.set_state(|s| match opened {
                Ok(camera) => s.camera = Some(camera),
                Err(err) => s.error = Some(err.to_string()),
            });
        });
    }

    fn dispose(&mut self) {
        // Closes the camera; dropping the last controller does too.
        if let Some(camera) = self.camera.take() {
            camera.dispose();
        }
    }

    fn build(&self, _cx: &StateContext<Self>) -> Box<dyn Widget> {
        match (&self.camera, &self.error) {
            (Some(camera), _) => Box::new(CameraPreview::new(camera)),
            (None, Some(error)) => Box::new(Text::new(error.clone())),
            (None, None) => Box::new(CameraPreview::empty()),
        }
    }
}
```

The preview takes the room it is given and shows the whole frame, upright, with black bars
around it; `.fit(BoxFit::Cover)` fills the room and crops instead, `.background(color)`
changes the bars. On a phone the frame is turned on the GPU to follow the sensor's mounting
and the screen's rotation, and the front camera is mirrored, as a mirror shows a face.

`ResolutionPreset` picks the size: `Low` (about 320×240), `Medium` (720×480), `High`
(1280×720, the default), `VeryHigh` (1920×1080), `UltraHigh` (3840×2160) or `Max`. Pictures
are taken at the size of the preset too; use `Max` for the sensor's full resolution.

## Pictures, flash, zoom and focus

```rust,no_run
use frus::{CameraController, FlashMode};

async fn shoot(camera: &CameraController) -> Result<(), frus::CameraError> {
    camera.set_flash_mode(FlashMode::Auto)?;   // Off, Auto, Always, Torch
    camera.set_zoom_level(2.0)?;               // between min_zoom_level() and max_zoom_level()
    camera.set_focus_point(Some((0.5, 0.5)))?; // in 0..1 of the preview; None: the whole picture
    let picture = camera.take_picture().await?;
    // JPEG bytes, and where they were saved in the application's cache folder.
    println!("{} bytes at {:?}", picture.bytes.len(), picture.path);
    Ok(())
}
```

On Android the JPEG is the camera's own, turned upright by its EXIF orientation. To show it
on the screen, keep an `ImageBytes::from(picture.bytes)` and give it to `Image::bytes`.

### Making a picture smaller before sending it

A phone's photograph has some 12 million pixels and 3 to 8 MB. A screen shows 2 million of them.

```rust,no_run
use frus::{ImageBytes, ImageReduction};

async fn shrink(photo: Vec<u8>) -> Result<(), Box<dyn std::error::Error>> {
    let photo = ImageBytes::from(photo);
    let sent = ImageReduction::new().max_side(1600).quality(80).apply(&photo).await?;
    // A JPEG, or a PNG when part of it is transparent.
    println!("{}: {} by {}, {} bytes", sent.mime_type, sent.width, sent.height, sent.bytes.len());
    Ok(())
}
```

- The picture may come from the camera, from `FilePicker` or from anywhere else. It is never
  enlarged, and its proportions stay.
- **The new file holds only the picture.** It stands upright by itself, and what the camera wrote
  beside it is gone: the date, the model, and **the place where it was taken**. Its colour profile
  stays, except in a browser, which converts the colours to sRGB.
- The work is done on another thread, or by the browser: the interface goes on.
- An animated picture is given back as it is.
- **A HEIC**, as an iPhone and some Android phones write, is read where the system reads it:
  Android 9 and later, a Windows with Microsoft's HEIF and HEVC extensions, a Linux with libheif and
  its HEVC decoder or with one in GStreamer, and Safari. Elsewhere it is an error. On Android, Windows and Linux, `Image`
  shows it too.
- It belongs to the `images` feature, on by default.

`set_description(other)` switches to another camera (the front one) and keeps the preview;
`pause_preview()` and `resume_preview()` close it and open it again. You do not need either
for the application's lifecycle: **the camera closes by itself when the application goes to
the background, and opens again when it comes back.**

## Videos

With the `video-recording` feature, the camera records what its preview shows, with the
microphone's sound:

```rust,no_run
use frus::{CameraController, VideoPlayerController};

async fn start(camera: &CameraController) -> Result<(), frus::CameraError> {
    // Asks for the microphone the first time.
    camera.start_video_recording().await
}

async fn stop(camera: &CameraController) -> Result<VideoPlayerController, frus::CameraError> {
    let video = camera.stop_video_recording().await?;
    // A file of the application's cache folder: keep it, send it, or play it.
    println!("{:?}, {:?}, {}", video.path(), video.duration(), video.mime_type());
    Ok(video.player())
}
```

While it records, the preview, the pictures, the image stream and the camera's settings go on
as before. `pause_video_recording()` and `resume_video_recording()` leave a stretch out of the
file, `is_recording_video()` and `is_video_recording_paused()` say where it stands, and
`video_recording_elapsed()` is the counter to show.

`start_video_recording_with` takes a `VideoRecordConfig`:

```rust,no_run
# async fn f(camera: frus::CameraController) -> Result<(), frus::CameraError> {
let config = frus::VideoRecordConfig {
    audio: false,                  // no microphone, and no question about it
    bit_rate: Some(1_500_000),     // lighter to send; by default it follows the size
    path: Some(frus::app_data_dir().unwrap().join("clip.mp4")), // kept by the application
    ..Default::default()
};
camera.start_video_recording_with(config).await?;
# Ok(()) }
```

The size is the preview's: choose it with the `ResolutionPreset`.

- **The file** is an MPEG-4 with H.264 pictures and AAC sound. A browser that cannot write one
  (Firefox), and a Linux desktop without an H.264 encoder, make a WebM instead:
  `mime_type()` says which. On the web the video stays in the page's memory: `path()` is `None`,
  and `bytes()` or `player()` reach it.
- **Held one way.** The video stands the way the device was held when the recording started.
  The front camera is recorded as others see the person, not mirrored as its preview is.
- **Changing cameras** with `set_description` goes on in the same file, except in a browser.
  The new camera's frames are turned and scaled to fit the picture the file began with.
- **When the camera closes** (the application goes to the background, `pause_preview()`,
  `dispose()`), the recording ends and its file is closed there and then, so nothing filmed is
  lost. `is_recording_video()` is then `false`, and `stop_video_recording()` still hands the
  video over.
- **Too fast for the encoder**, a frame is left out rather than kept waiting: the preview never
  slows down, and the video keeps its length.

On Linux the encoders are GStreamer's plugins: `gstreamer1.0-plugins-good` writes WebM;
`gstreamer1.0-plugins-ugly` (x264) and `gstreamer1.0-libav` (AAC) write MPEG-4.

frus records; it does not trim, join or filter a video afterwards.

## The frames themselves

`start_image_stream` hands every frame to a closure **on the camera's thread**, borrowed for
the time of the call: copy what you keep, and return quickly, or frames are dropped. The
frame says its layout (`Yuv420` on Android, `Nv12` on Windows, `Nv12` or `Rgba8` on Linux,
`Rgba8` on the web), its
planes with their strides, and how it must turn to stand upright. The colours are BT.601's: over
the full range (0 to 255) in `Yuv420`, over the limited one (16 to 235) in `Nv12`.

```rust,no_run
use frus::CameraController;

fn watch_brightness(camera: &CameraController) -> Result<(), frus::CameraError> {
    camera.start_image_stream(|image| {
        let mut luma = Vec::new();
        // The brightness, shrunk until no side is longer than 160 pixels.
        let (w, h, _factor) = image.luma_plane(160, &mut luma);
        let mean = luma.iter().map(|&v| v as u64).sum::<u64>() / (w as u64 * h as u64).max(1);
        println!("brightness {mean}");
    })
}
```

`stop_image_stream()` stops it. While no stream listens, the frames are not even looked at.

## Reading QR codes and barcodes

The `scanner` feature adds the `Scanner` widget: the camera's preview, reading the codes it
sees and calling `on_detect` with them, on the interface's thread:

```rust,no_run
use frus::{Scanner, StatefulWidget, Widget};

fn scan(on_code: impl Fn(String) + 'static) -> Box<dyn Widget> {
    Box::new(
        Scanner::new()
            .on_detect(move |capture| {
                for code in &capture.barcodes {
                    // The format, the text, and the corners in the preview's pixels.
                    if let Some(value) = &code.raw_value {
                        on_code(value.clone());
                    }
                }
            })
            .on_error(|err| eprintln!("no scanner: {err}"))
            .into_widget(),
    )
}
```

The widget opens the camera when it enters the tree and closes it when it leaves. A
`ScannerController` given with `.controller(..)` sets what it reads and lets you act while it
runs:

```rust,no_run
use std::time::Duration;
use frus::{BarcodeFormat, CameraLensDirection, DetectionSpeed, ScannerController};

let controller = ScannerController::new()
    .facing(CameraLensDirection::Back)
    .formats([BarcodeFormat::QrCode])
    .detection_speed(DetectionSpeed::NoDuplicates) // a code once, until another is seen
    .detection_timeout(Duration::from_millis(250)) // the least time between two reads
    .torch_enabled(false);
// Later: controller.set_torch(true), controller.switch_camera().await, controller.stop().
# let _ = controller;
```

`DetectionSpeed::Normal` reports every read (at most once per timeout) and `Unrestricted`
reads every frame the reader is free for. `BarcodeCapture::size` is the size of the upright
frame the corners are given in, for drawing a box over the code.

The `scanner` feature reads **QR codes**. `scanner-all-formats` adds every format the reader
knows — EAN-8 and EAN-13, UPC-A and UPC-E, Code 39, 93 and 128, ITF, Codabar, Data Matrix,
PDF417, Aztec — for about a megabyte more in a release build.

`decode_luma(&brightness, width, height, &formats)` reads the codes of any picture you have
the brightness of, a file's or a screenshot's.

### What scanning costs

The scanner is built to weigh little on a phone:

- its camera opens at `ResolutionPreset::Medium`, with no picture stream;
- a frame is read only when the reader is idle **and** the detection timeout has passed: its
  brightness (at most 720 pixels a side) is copied and decoded on a thread of the scanner's
  own, so neither the camera nor the interface waits for a decode;
- the reader is pure Rust ([rxing](https://crates.io/crates/rxing)): nothing to install,
  and the same on every platform;
- before `start` and after `stop` nothing runs: no thread, no camera, no texture.

On the web there is no thread to decode on: the frame is decoded where it arrives, still no
more often than the timeout says.

## Platform notes

- **Android**: Camera2 through the NDK, looked up when the first camera is listed, so an
  application that never opens one loads nothing. The preview streams into a
  `TextureSurface` (see [textures](textures.md)). Pictures in `Auto` or `Always` flash wait
  for the exposure to measure with the flash first (about 0.4 s).
- **Windows**: the webcams Media Foundation lists, NV12 at the size closest to the preset. A
  picture is the next frame, encoded as JPEG. Webcams answer `Unsupported` for the flash, the
  zoom and the focus point.
- **Linux**: Video4Linux2, the kernel's own interface: the `/dev/video*` nodes that capture
  video, nothing to install. The size closest to the preset is read uncompressed (NV12 or
  YUYV, the frames handed over as `Nv12`) unless the webcam gives it much faster as MJPEG,
  as many do for 720p and up; MJPEG frames are decoded and handed over as `Rgba8`. A picture
  is the next frame, encoded as JPEG. A webcam another application holds answers that it is
  busy; one the person may not open (outside the `video` group on some distributions)
  answers `PermissionDenied(Blocked)`. No flash, zoom or focus point, as on Windows.
- **The web**: `getUserMedia`, which browsers allow on secure pages only (`https`, or
  `localhost` while developing). A picture is the latest frame, encoded by the browser.

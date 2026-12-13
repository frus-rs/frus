# Milestone 950 — The camera on Linux

## Objective

The stability audit (T-36) lists the camera among the features that answer `Unsupported` on
macOS, Linux and iOS. Android, Windows and the web had it since milestone 798. This milestone
gives it to Linux, through Video4Linux2 (V4L2), the kernel's own interface to webcams. The
macOS and iOS backends (AVFoundation) need a Mac and stay open.

## What was built

`crates/frus-shell/src/camera_linux.rs` is the Linux `platform` module of `camera.rs`, with
the same shape as the Windows one:

- **Listing.** `available_cameras` lists the `/dev/video*` nodes whose `VIDIOC_QUERYCAP` says
  they capture video and stream it. A USB webcam also makes a metadata node, and that node is
  left out. Every webcam is `External`, at 0°.
- **Opening.** A thread of the session's own opens the node. It lists the formats frus reads
  (NV12, YUYV, MJPEG), their sizes, and the best frame rate of each size. `choose_size` picks
  the size closest to the preset, as on Windows and Android. At that size the uncompressed
  format is read, unless it is under 20 frames a second and MJPEG is faster. Webcams often
  give their large uncompressed frames at 5 or 10 a second, because USB is too narrow.
  After that the thread maps four of the driver's buffers and streams.
- **Frames.**
  - NV12 is pushed as it comes.
  - YUYV is repacked into NV12 on the CPU (a copy; each pair of rows' chroma is averaged)
    and converted to RGB on the GPU, as on Windows.
  - MJPEG is decoded with `image`, which frus already depends on, and pushed as RGBA.
  - The image stream gets `Nv12` or `Rgba8` frames.
- **Pictures.** A picture is the next frame, encoded as JPEG. An MJPEG frame is encoded again
  rather than handed over, because webcams often leave out the Huffman tables a JPEG file
  must carry.
- **Stopping.** The thread polls with a 100 ms timeout, so a session closes within a tenth
  of a second of being dropped.
- **Errors.**
  - A node another program holds (`EBUSY`) says it is busy.
  - A node the person may not open (`EACCES`; outside the `video` group on some distributions)
    answers `PermissionDenied(Blocked)`: only the system's settings change that.
  - A node that is gone answers `NotFound`.
  - Flash, zoom and focus answer `Unsupported`, as on Windows.

There are no new dependencies. `libc` is already used by the Linux game controllers, and
`image` by Windows' camera pictures.

## Tests

- **Unit tests** (`camera::platform::tests`):
  - the kernel structures have the sizes of `linux/videodev2.h` on a 64-bit system;
  - the `ioctl` numbers match the kernel's;
  - YUYV becomes NV12 with averaged chroma, and a short buffer is refused;
  - the format choice reads uncompressed frames, unless they are far slower than MJPEG.
- **The real webcam.** The laptop's built-in webcam, a UVC device, was passed to WSL 2 with
  usbipd-win. Its kernel's `uvcvideo` driver made four nodes: two cameras (colour and
  infrared) and their metadata nodes. Then:
  - **Listing.** A probe using only the public API listed `/dev/video0` and `/dev/video2`.
  - **Preset `High`.** It opened at 1280×720 in MJPEG (YUYV is 10 fps there) and gave 34 frames
    in 3.1 s. `v4l2-ctl` gave 14 to 16 fps on the same device under a long manual exposure.
  - **Preset `VeryHigh`.** It opened at 1920×1080 in MJPEG.
  - **Brightness.** The probe's `luma_plane` brightness (66, 68) matched the brightness of the
    frames `v4l2-ctl` captured (68).
  - **Pictures.** Pictures were valid JPEG files, saved in the cache folder.
  - **Errors.** A second controller on the held node answered "busy". A missing node answered
    `NotFound`.
  - **Closing.** Closing took 40 to 130 ms.
  - **On screen.** `frus-demo`'s camera page under WSLg showed the live preview at 1280×720
    in its window.
- **Limit of the setup.** Under usbip, `v4l2-ctl` got no YUYV frames either. Its isochronous
  transfers at that bandwidth do not reach WSL. So the YUYV and NV12 paths were proven by the
  unit tests only, not on hardware. A Linux machine with a webcam on its own USB port should
  run the probe (or the demo's camera page at `ResolutionPreset::Medium`) once.

Clippy passes for Linux, with and without the feature, and for Android.

## Left open

- macOS and iOS: AVFoundation, which needs a Mac.
- The rest of T-36 (video, in-app purchases, haptics on those platforms) is unchanged.

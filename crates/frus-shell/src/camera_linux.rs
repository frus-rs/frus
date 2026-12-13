// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The camera on **Linux** (milestone 950): Video4Linux2, the kernel's own interface to
//! webcams, reached through its `ioctl`s. No library to install.
//!
//! The cameras are the `/dev/video*` nodes that capture video and stream it (a USB webcam
//! makes a second node for its metadata, which is left out). A thread of the session's own
//! opens the node, sets the size closest to the preset in the best format the camera offers
//! at that size, maps four of the driver's buffers and reads them one after the other:
//!
//! - **NV12** frames go to the preview's texture as they are;
//! - **YUYV** frames (what nearly every webcam offers) are repacked into NV12 on the CPU, a
//!   copy, then shown the same way (converted to RGB on the GPU);
//! - **MJPEG** frames (what webcams offer for their large sizes at full speed) are decoded.
//!
//! A picture is the next frame, encoded as JPEG on that thread. The thread checks every
//! tenth of a second whether it must stop, so a session closes quickly.
//!
//! Webcams have no flash, zoom or focus point that V4L2 reaches the same way on every model:
//! those answer [`CameraError::Unsupported`].
//!
//! A camera another application holds answers that it is busy. One the person may not open
//! (outside the `video` group on some distributions) answers
//! [`CameraError::PermissionDenied`] with [`PermissionStatus::Blocked`](crate::PermissionStatus):
//! only the system's settings change that.

use std::ffi::CString;
use std::os::raw::{c_ulong, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use frus_widgets::{ExternalTexture, FrameOrientation, TextureId, YuvColorSpace, YuvPlane};

use super::{
    lock, CameraDescription, CameraError, CameraImage, CameraImageFormat, CameraLensDirection,
    CameraPlane, FlashMode, ResolutionPreset, Settings, Sink,
};

// The kernel's structures, from `linux/videodev2.h`. `repr(C)` with the platform's own
// `timeval` and `c_ulong` gives each the size and layout the kernel expects, and the `ioctl`
// numbers below are computed from those sizes.

#[repr(C)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

#[repr(C)]
struct FmtDesc {
    index: u32,
    kind: u32,
    flags: u32,
    description: [u8; 32],
    pixelformat: u32,
    mbus_code: u32,
    reserved: [u32; 3],
}

#[repr(C)]
struct FrmSizeEnum {
    index: u32,
    pixel_format: u32,
    kind: u32,
    /// `discrete` (width, height) or `stepwise` (min, max, step of each).
    sizes: [u32; 6],
    reserved: [u32; 2],
}

#[repr(C)]
struct FrmIvalEnum {
    index: u32,
    pixel_format: u32,
    width: u32,
    height: u32,
    kind: u32,
    /// `discrete` (numerator, denominator) or `stepwise` (min, max, step).
    intervals: [u32; 6],
    reserved: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PixFormat {
    width: u32,
    height: u32,
    pixelformat: u32,
    field: u32,
    bytesperline: u32,
    sizeimage: u32,
    colorspace: u32,
    private: u32,
    flags: u32,
    ycbcr_enc: u32,
    quantization: u32,
    xfer_func: u32,
}

/// The union of formats is 200 bytes, aligned as its widest member (`v4l2_window` holds
/// pointers).
#[repr(C)]
union FormatUnion {
    pix: PixFormat,
    raw: [u8; 200],
    _align: [*mut c_void; 0],
}

#[repr(C)]
struct Format {
    kind: u32,
    fmt: FormatUnion,
}

#[repr(C)]
struct RequestBuffers {
    count: u32,
    kind: u32,
    memory: u32,
    capabilities: u32,
    flags: u8,
    reserved: [u8; 3],
}

#[repr(C)]
struct Timecode {
    kind: u32,
    flags: u32,
    frames: u8,
    seconds: u8,
    minutes: u8,
    hours: u8,
    userbits: [u8; 4],
}

#[repr(C)]
union BufferM {
    offset: u32,
    userptr: c_ulong,
    planes: *mut c_void,
    fd: i32,
}

#[repr(C)]
struct Buffer {
    index: u32,
    kind: u32,
    bytesused: u32,
    flags: u32,
    field: u32,
    timestamp: libc::timeval,
    timecode: Timecode,
    sequence: u32,
    memory: u32,
    m: BufferM,
    length: u32,
    reserved2: u32,
    request_fd: i32,
}

const BUF_TYPE_VIDEO_CAPTURE: u32 = 1;
const MEMORY_MMAP: u32 = 1;
const FIELD_ANY: u32 = 0;
const FRMSIZE_TYPE_DISCRETE: u32 = 1;
const FRMIVAL_TYPE_DISCRETE: u32 = 1;
const CAP_VIDEO_CAPTURE: u32 = 0x0000_0001;
const CAP_STREAMING: u32 = 0x0400_0000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;

const fn fourcc(code: &[u8; 4]) -> u32 {
    (code[0] as u32) | (code[1] as u32) << 8 | (code[2] as u32) << 16 | (code[3] as u32) << 24
}

const NV12: u32 = fourcc(b"NV12");
const YUYV: u32 = fourcc(b"YUYV");
const MJPG: u32 = fourcc(b"MJPG");

/// `_IOC(dir, 'V', nr, size)`, in the layout of x86, Arm and RISC-V.
const fn ioc(dir: u32, nr: u32, size: usize) -> c_ulong {
    ((dir << 30) | ((size as u32) << 16) | ((b'V' as u32) << 8) | nr) as c_ulong
}
const fn ior<T>(nr: u32) -> c_ulong {
    ioc(2, nr, std::mem::size_of::<T>())
}
const fn iow<T>(nr: u32) -> c_ulong {
    ioc(1, nr, std::mem::size_of::<T>())
}
const fn iowr<T>(nr: u32) -> c_ulong {
    ioc(3, nr, std::mem::size_of::<T>())
}

const VIDIOC_QUERYCAP: c_ulong = ior::<Capability>(0);
const VIDIOC_ENUM_FMT: c_ulong = iowr::<FmtDesc>(2);
const VIDIOC_S_FMT: c_ulong = iowr::<Format>(5);
const VIDIOC_REQBUFS: c_ulong = iowr::<RequestBuffers>(8);
const VIDIOC_QUERYBUF: c_ulong = iowr::<Buffer>(9);
const VIDIOC_QBUF: c_ulong = iowr::<Buffer>(15);
const VIDIOC_DQBUF: c_ulong = iowr::<Buffer>(17);
const VIDIOC_STREAMON: c_ulong = iow::<i32>(18);
const VIDIOC_STREAMOFF: c_ulong = iow::<i32>(19);
const VIDIOC_ENUM_FRAMESIZES: c_ulong = iowr::<FrmSizeEnum>(74);
const VIDIOC_ENUM_FRAMEINTERVALS: c_ulong = iowr::<FrmIvalEnum>(75);

/// A zeroed kernel structure: every one of them is plain integers, arrays and unions of
/// those, for which all-zero bytes are a valid value.
fn zeroed<T>() -> T {
    // SAFETY: only called for the `repr(C)` structures above, all valid when zeroed.
    unsafe { std::mem::zeroed() }
}

/// An `ioctl`, retried when a signal interrupts it.
fn xioctl<T>(fd: i32, request: c_ulong, arg: &mut T) -> std::io::Result<()> {
    loop {
        // SAFETY: `arg` is the structure `request` names, its size encoded in the request.
        let r = unsafe { libc::ioctl(fd, request as _, arg as *mut T) };
        if r >= 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

/// An open device node, closed when dropped.
struct Fd(i32);

impl Fd {
    fn open(path: &str) -> std::io::Result<Self> {
        let c = CString::new(path).map_err(|_| std::io::ErrorKind::InvalidInput)?;
        // SAFETY: a valid, NUL-terminated path.
        let fd = unsafe {
            libc::open(
                c.as_ptr(),
                libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(Self(fd))
        }
    }
}

impl Drop for Fd {
    fn drop(&mut self) {
        // SAFETY: opened by `Fd::open`, closed once.
        unsafe { libc::close(self.0) };
    }
}

fn os_error(path: &str, what: &str, err: std::io::Error) -> CameraError {
    match err.raw_os_error() {
        Some(libc::EACCES) | Some(libc::EPERM) => {
            CameraError::PermissionDenied(crate::PermissionStatus::Blocked)
        }
        Some(libc::ENOENT) | Some(libc::ENODEV) | Some(libc::ENXIO) => CameraError::NotFound,
        Some(libc::EBUSY) => {
            CameraError::Platform(format!("{path} is busy: another application uses it"))
        }
        _ => CameraError::Platform(format!("{path}: {what}: {err}")),
    }
}

/// Whether the node at `path` captures video and streams it, and its card's name.
fn capture_node(path: &str) -> Option<String> {
    let fd = Fd::open(path).ok()?;
    let mut cap: Capability = zeroed();
    xioctl(fd.0, VIDIOC_QUERYCAP, &mut cap).ok()?;
    let caps = if cap.capabilities & CAP_DEVICE_CAPS != 0 {
        cap.device_caps
    } else {
        cap.capabilities
    };
    if caps & CAP_VIDEO_CAPTURE == 0 || caps & CAP_STREAMING == 0 {
        return None;
    }
    let end = cap
        .card
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(cap.card.len());
    Some(String::from_utf8_lossy(&cap.card[..end]).into_owned())
}

pub(super) fn cameras() -> Result<Vec<CameraDescription>, CameraError> {
    let mut nodes: Vec<(u32, String)> = std::fs::read_dir("/dev")
        .map_err(|e| CameraError::Platform(format!("/dev: {e}")))?
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let number = name.strip_prefix("video")?.parse().ok()?;
            Some((number, format!("/dev/{name}")))
        })
        .collect();
    nodes.sort();
    Ok(nodes
        .into_iter()
        .filter_map(|(_, path)| {
            let card = capture_node(&path)?;
            log::debug!("camera: {path} is {card}");
            Some(CameraDescription {
                name: path,
                lens_direction: CameraLensDirection::External,
                sensor_orientation: 0,
            })
        })
        .collect())
}

/// The preview's texture, kept from one session to the next.
pub(super) struct Preview {
    texture: Arc<ExternalTexture>,
}

impl Preview {
    pub(super) fn new() -> Result<Self, CameraError> {
        Ok(Self {
            texture: Arc::new(frus_widgets::textures().create()),
        })
    }

    pub(super) fn id(&self) -> TextureId {
        self.texture.id()
    }
}

/// An open webcam: the thread reading it.
pub(super) struct Session {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    size: (u32, u32),
    /// Where the next frame goes as a picture, when one is wanted.
    picture: Arc<Mutex<Option<mpsc::Sender<Vec<u8>>>>>,
}

impl Session {
    pub(super) fn open(
        description: &CameraDescription,
        preset: ResolutionPreset,
        preview: &Preview,
        sink: Arc<Sink>,
        _stills: bool,
    ) -> Result<Self, CameraError> {
        let stop = Arc::new(AtomicBool::new(false));
        let picture: Arc<Mutex<Option<mpsc::Sender<Vec<u8>>>>> = Arc::default();
        let (ready, opened) = mpsc::channel();
        let path = description.name.clone();
        let texture = preview.texture.clone();
        let (stopping, wanted) = (stop.clone(), picture.clone());
        let thread = std::thread::Builder::new()
            .name("frus-camera".into())
            .spawn(move || {
                let stream = match Stream::open(&path, preset) {
                    Ok(stream) => {
                        let _ = ready.send(Ok((
                            stream.format.width,
                            stream.format.height,
                            stream.format.pixelformat,
                        )));
                        stream
                    }
                    Err(err) => {
                        let _ = ready.send(Err(err));
                        return;
                    }
                };
                stream.read(&texture, &sink, &stopping, &wanted);
            })
            .map_err(|e| CameraError::Platform(e.to_string()))?;
        let (width, height, format) = opened
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| CameraError::Platform("the webcam did not open".into()))??;
        let code = format.to_le_bytes();
        log::info!(
            "camera {} open: {width}×{height} {}",
            description.name,
            String::from_utf8_lossy(&code)
        );
        Ok(Self {
            stop,
            thread: Some(thread),
            size: (width, height),
            picture,
        })
    }

    pub(super) fn preview_size(&self) -> (u32, u32) {
        self.size
    }

    pub(super) fn orientation(&self) -> FrameOrientation {
        FrameOrientation::UPRIGHT
    }

    pub(super) fn zoom_range(&self) -> (f32, f32) {
        (1.0, 1.0)
    }

    pub(super) fn apply(&self, settings: &Settings) -> Result<(), CameraError> {
        if matches!(settings.flash, FlashMode::Always | FlashMode::Torch) {
            return Err(CameraError::Unsupported("a webcam has no flash"));
        }
        if settings.zoom != 1.0 {
            return Err(CameraError::Unsupported("no zoom on a webcam yet"));
        }
        if settings.focus.is_some() {
            return Err(CameraError::Unsupported("no focus point on a webcam yet"));
        }
        Ok(())
    }

    pub(super) fn take_picture(&self, _settings: &Settings) -> Result<Vec<u8>, CameraError> {
        let (sender, receiver) = mpsc::channel();
        *lock(&self.picture) = Some(sender);
        receiver
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| CameraError::Platform("no frame came for the picture".into()))
    }

    pub(super) fn display_changed(&self) {}
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        log::info!("camera closed");
    }
}

/// A format the camera offers at one size, and how fast.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Offer {
    format: u32,
    size: (u32, u32),
    /// Frames per second at best; `0.0` when the camera does not say.
    fps: f32,
}

/// The formats and sizes `fd` offers, among those frus reads.
fn offers(fd: i32) -> Vec<Offer> {
    let mut found = Vec::new();
    for index in 0.. {
        let mut desc: FmtDesc = zeroed();
        desc.index = index;
        desc.kind = BUF_TYPE_VIDEO_CAPTURE;
        if xioctl(fd, VIDIOC_ENUM_FMT, &mut desc).is_err() {
            break;
        }
        if ![NV12, YUYV, MJPG].contains(&desc.pixelformat) {
            continue;
        }
        for size_index in 0.. {
            let mut size: FrmSizeEnum = zeroed();
            size.index = size_index;
            size.pixel_format = desc.pixelformat;
            if xioctl(fd, VIDIOC_ENUM_FRAMESIZES, &mut size).is_err() {
                break;
            }
            // A stepwise or continuous range: its smallest and its largest.
            let sizes = if size.kind == FRMSIZE_TYPE_DISCRETE {
                vec![(size.sizes[0], size.sizes[1])]
            } else {
                vec![
                    (size.sizes[0], size.sizes[2]),
                    (size.sizes[1], size.sizes[3]),
                ]
            };
            for s in sizes {
                found.push(Offer {
                    format: desc.pixelformat,
                    size: s,
                    fps: best_fps(fd, desc.pixelformat, s),
                });
            }
            if size.kind != FRMSIZE_TYPE_DISCRETE {
                break;
            }
        }
    }
    found
}

/// The most frames per second `fd` offers in `format` at `size`; `0.0` when it does not say.
fn best_fps(fd: i32, format: u32, (width, height): (u32, u32)) -> f32 {
    let mut best = 0.0f32;
    for index in 0..64 {
        let mut ival: FrmIvalEnum = zeroed();
        ival.index = index;
        ival.pixel_format = format;
        ival.width = width;
        ival.height = height;
        if xioctl(fd, VIDIOC_ENUM_FRAMEINTERVALS, &mut ival).is_err() {
            break;
        }
        // The shortest interval: the discrete one, or a range's minimum.
        let (num, den) = (ival.intervals[0], ival.intervals[1]);
        if num > 0 {
            best = best.max(den as f32 / num as f32);
        }
        if ival.kind != FRMIVAL_TYPE_DISCRETE {
            break;
        }
    }
    best
}

/// The size closest to `preset` and the format to read it in: NV12 or YUYV, which cost no
/// decoding, unless the camera gives them much slower than MJPEG there (webcams often give
/// their large uncompressed frames at a few per second, USB being too narrow).
fn choose(offers: &[Offer], preset: ResolutionPreset) -> Option<Offer> {
    let sizes: Vec<_> = offers.iter().map(|o| o.size).collect();
    let size = super::choose_size(&sizes, preset, None)?;
    let at = |format: u32| {
        offers
            .iter()
            .filter(|o| o.size == size && o.format == format)
            .max_by(|a, b| a.fps.total_cmp(&b.fps))
            .copied()
    };
    let raw = at(NV12).or_else(|| at(YUYV));
    match (raw, at(MJPG)) {
        (Some(raw), Some(mjpg)) if raw.fps < 20.0 && mjpg.fps > raw.fps => Some(mjpg),
        (Some(raw), _) => Some(raw),
        (None, mjpg) => mjpg,
    }
}

/// A mapped buffer of the driver.
struct Mapped {
    ptr: *mut c_void,
    len: usize,
}

/// The device, streaming into its mapped buffers.
struct Stream {
    fd: Fd,
    format: PixFormat,
    buffers: Vec<Mapped>,
}

impl Stream {
    fn open(path: &str, preset: ResolutionPreset) -> Result<Self, CameraError> {
        let fd = Fd::open(path).map_err(|e| os_error(path, "open", e))?;
        let offers = offers(fd.0);
        let offer = choose(&offers, preset).ok_or(CameraError::Unsupported(
            "the camera offers no format frus reads (NV12, YUYV or MJPEG)",
        ))?;
        let mut format: Format = zeroed();
        format.kind = BUF_TYPE_VIDEO_CAPTURE;
        let mut wanted: PixFormat = zeroed();
        wanted.width = offer.size.0;
        wanted.height = offer.size.1;
        wanted.pixelformat = offer.format;
        wanted.field = FIELD_ANY;
        format.fmt.pix = wanted;
        xioctl(fd.0, VIDIOC_S_FMT, &mut format).map_err(|e| os_error(path, "VIDIOC_S_FMT", e))?;
        // SAFETY: a capture format, filled by the driver.
        let pix = unsafe { format.fmt.pix };
        let mut request: RequestBuffers = zeroed();
        request.count = 4;
        request.kind = BUF_TYPE_VIDEO_CAPTURE;
        request.memory = MEMORY_MMAP;
        xioctl(fd.0, VIDIOC_REQBUFS, &mut request)
            .map_err(|e| os_error(path, "VIDIOC_REQBUFS", e))?;
        let mut stream = Self {
            fd,
            format: pix,
            buffers: Vec::new(),
        };
        for index in 0..request.count {
            let mut buffer: Buffer = zeroed();
            buffer.index = index;
            buffer.kind = BUF_TYPE_VIDEO_CAPTURE;
            buffer.memory = MEMORY_MMAP;
            xioctl(stream.fd.0, VIDIOC_QUERYBUF, &mut buffer)
                .map_err(|e| os_error(path, "VIDIOC_QUERYBUF", e))?;
            // SAFETY: the offset and length the driver gave for this buffer.
            let ptr = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    buffer.length as usize,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED,
                    stream.fd.0,
                    buffer.m.offset as libc::off_t,
                )
            };
            if ptr == libc::MAP_FAILED {
                return Err(os_error(path, "mmap", std::io::Error::last_os_error()));
            }
            stream.buffers.push(Mapped {
                ptr,
                len: buffer.length as usize,
            });
            xioctl(stream.fd.0, VIDIOC_QBUF, &mut buffer)
                .map_err(|e| os_error(path, "VIDIOC_QBUF", e))?;
        }
        let mut kind = BUF_TYPE_VIDEO_CAPTURE as i32;
        xioctl(stream.fd.0, VIDIOC_STREAMON, &mut kind)
            .map_err(|e| os_error(path, "VIDIOC_STREAMON", e))?;
        Ok(stream)
    }

    /// Reads frames until `stop`.
    fn read(
        &self,
        texture: &ExternalTexture,
        sink: &Sink,
        stop: &AtomicBool,
        picture: &Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    ) {
        let mut frame = Frame::default();
        while !stop.load(Ordering::Acquire) {
            let mut poll = libc::pollfd {
                fd: self.fd.0,
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid `pollfd`.
            let ready = unsafe { libc::poll(&mut poll, 1, 100) };
            if ready < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                log::warn!("camera: {err}");
                break;
            }
            if ready == 0 {
                continue;
            }
            if poll.revents & (libc::POLLERR | libc::POLLHUP) != 0 {
                log::warn!("camera: the webcam went away");
                break;
            }
            let mut buffer: Buffer = zeroed();
            buffer.kind = BUF_TYPE_VIDEO_CAPTURE;
            buffer.memory = MEMORY_MMAP;
            match xioctl(self.fd.0, VIDIOC_DQBUF, &mut buffer) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(err) => {
                    log::warn!("camera: {err}");
                    break;
                }
            }
            if let Some(mapped) = self.buffers.get(buffer.index as usize) {
                let used = (buffer.bytesused as usize).min(mapped.len);
                // SAFETY: the driver handed this buffer back; it is ours until queued again.
                let bytes = unsafe { std::slice::from_raw_parts(mapped.ptr as *const u8, used) };
                frame.show(&self.format, bytes, texture, sink, picture);
            }
            if let Err(err) = xioctl(self.fd.0, VIDIOC_QBUF, &mut buffer) {
                log::warn!("camera: {err}");
                break;
            }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut kind = BUF_TYPE_VIDEO_CAPTURE as i32;
        let _ = xioctl(self.fd.0, VIDIOC_STREAMOFF, &mut kind);
        for mapped in &self.buffers {
            // SAFETY: mapped by `Stream::open`, unmapped once.
            unsafe { libc::munmap(mapped.ptr, mapped.len) };
        }
    }
}

/// The buffers a frame is converted into, kept from one frame to the next.
#[derive(Default)]
struct Frame {
    y: Vec<u8>,
    uv: Vec<u8>,
}

impl Frame {
    fn show(
        &mut self,
        format: &PixFormat,
        bytes: &[u8],
        texture: &ExternalTexture,
        sink: &Sink,
        picture: &Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    ) {
        let (w, h) = (format.width, format.height);
        let stride = format.bytesperline as usize;
        let (y, uv, pitch): (&[u8], &[u8], usize) = match format.pixelformat {
            NV12 => {
                let pitch = stride.max(w as usize);
                let luma = pitch * h as usize;
                if bytes.len() < luma + pitch * h.div_ceil(2) as usize {
                    return;
                }
                let (y, uv) = bytes.split_at(luma);
                (y, uv, pitch)
            }
            YUYV => {
                if !yuyv_to_nv12(
                    bytes,
                    stride.max(w as usize * 2),
                    w,
                    h,
                    &mut self.y,
                    &mut self.uv,
                ) {
                    return;
                }
                (&self.y, &self.uv, w as usize)
            }
            MJPG => {
                self.show_jpeg(bytes, texture, sink, picture);
                return;
            }
            _ => return,
        };
        let _ = texture.push_nv12(
            w,
            h,
            YuvPlane::packed(y, pitch),
            YuvPlane::packed(uv, pitch),
            YuvColorSpace::Bt601Limited,
        );
        let planes = [
            CameraPlane {
                bytes: y,
                row_stride: pitch,
                pixel_stride: 1,
            },
            CameraPlane {
                bytes: uv,
                row_stride: pitch,
                pixel_stride: 2,
            },
        ];
        sink.deliver(&CameraImage {
            width: w,
            height: h,
            format: CameraImageFormat::Nv12,
            planes: &planes,
            orientation: FrameOrientation::UPRIGHT,
        });
        if let Some(sender) = lock(picture).take() {
            let _ = sender.send(super::nv12_to_jpeg(y, uv, w, h, pitch));
        }
    }

    fn show_jpeg(
        &mut self,
        bytes: &[u8],
        texture: &ExternalTexture,
        sink: &Sink,
        picture: &Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    ) {
        let decoded = match image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg) {
            Ok(decoded) => decoded.to_rgba8(),
            Err(err) => {
                // A torn frame now and then is normal over USB: the next one comes.
                log::debug!("camera: a frame was not decoded ({err})");
                return;
            }
        };
        let (w, h) = decoded.dimensions();
        let _ = texture.push_rgba(w, h, &decoded);
        let planes = [CameraPlane {
            bytes: &decoded,
            row_stride: w as usize * 4,
            pixel_stride: 4,
        }];
        sink.deliver(&CameraImage {
            width: w,
            height: h,
            format: CameraImageFormat::Rgba8,
            planes: &planes,
            orientation: FrameOrientation::UPRIGHT,
        });
        if let Some(sender) = lock(picture).take() {
            // Encoded again rather than handed over: a webcam's MJPEG frames often leave out
            // the tables a JPEG file must carry.
            let rgb = image::DynamicImage::ImageRgba8(decoded).to_rgb8();
            let mut out = Vec::new();
            let encoded = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode(
                &rgb,
                w,
                h,
                image::ExtendedColorType::Rgb8,
            );
            if let Err(err) = encoded {
                log::warn!("camera: the picture was not encoded ({err})");
            }
            let _ = sender.send(out);
        }
    }
}

/// Repacks a YUYV frame (`Y0 U Y1 V` for each pair of pixels, rows `stride` bytes apart) into
/// NV12, the chroma of each pair of rows averaged. `false` when `src` is too short.
fn yuyv_to_nv12(
    src: &[u8],
    stride: usize,
    width: u32,
    height: u32,
    y: &mut Vec<u8>,
    uv: &mut Vec<u8>,
) -> bool {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || src.len() < stride * (h - 1) + w * 2 {
        return false;
    }
    let pairs = w.div_ceil(2);
    y.clear();
    y.reserve(w * h);
    for row in 0..h {
        let line = &src[row * stride..row * stride + w * 2];
        y.extend(line.iter().step_by(2));
    }
    uv.clear();
    uv.reserve(pairs * 2 * h.div_ceil(2));
    for row in (0..h).step_by(2) {
        let top = &src[row * stride..];
        let below = if row + 1 < h {
            &src[(row + 1) * stride..]
        } else {
            top
        };
        for pair in 0..pairs {
            let at = pair * 4;
            let mean = |i: usize| {
                let (a, b) = (top.get(at + i), below.get(at + i));
                match (a, b) {
                    (Some(&a), Some(&b)) => (u16::from(a) + u16::from(b)).div_ceil(2) as u8,
                    _ => 128,
                }
            };
            uv.push(mean(1));
            uv.push(mean(3));
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernel_structures_have_the_kernels_sizes() {
        // From `linux/videodev2.h` on a 64-bit system.
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(std::mem::size_of::<Capability>(), 104);
            assert_eq!(std::mem::size_of::<FmtDesc>(), 64);
            assert_eq!(std::mem::size_of::<FrmSizeEnum>(), 44);
            assert_eq!(std::mem::size_of::<FrmIvalEnum>(), 52);
            assert_eq!(std::mem::size_of::<Format>(), 208);
            assert_eq!(std::mem::size_of::<RequestBuffers>(), 20);
            assert_eq!(std::mem::size_of::<Buffer>(), 88);
            // The request numbers the kernel's headers give.
            assert_eq!(VIDIOC_QUERYCAP, 0x8068_5600);
            assert_eq!(VIDIOC_S_FMT, 0xc0d0_5605);
            assert_eq!(VIDIOC_QBUF, 0xc058_560f);
            assert_eq!(VIDIOC_DQBUF, 0xc058_5611);
            assert_eq!(VIDIOC_STREAMON, 0x4004_5612);
        }
        assert_eq!(YUYV, 0x5659_5559);
    }

    #[test]
    fn yuyv_becomes_nv12_with_the_chroma_of_two_rows_averaged() {
        // 4×2 pixels: two pairs a row, rows padded to 10 bytes.
        let src = [
            10, 100, 11, 200, 12, 50, 13, 60, 0xEE, 0xEE, //
            20, 110, 21, 210, 22, 70, 23, 80, 0xEE, 0xEE,
        ];
        let (mut y, mut uv) = (Vec::new(), Vec::new());
        assert!(yuyv_to_nv12(&src, 10, 4, 2, &mut y, &mut uv));
        assert_eq!(y, [10, 11, 12, 13, 20, 21, 22, 23]);
        assert_eq!(uv, [105, 205, 60, 70]);
        assert!(
            !yuyv_to_nv12(&src[..12], 10, 4, 2, &mut y, &mut uv),
            "too short"
        );
    }

    #[test]
    fn an_uncompressed_format_is_read_unless_it_is_far_slower() {
        let offer = |format, size, fps| Offer { format, size, fps };
        let offers = [
            offer(YUYV, (640, 480), 30.0),
            offer(MJPG, (640, 480), 30.0),
            offer(YUYV, (1280, 720), 10.0),
            offer(MJPG, (1280, 720), 30.0),
        ];
        assert_eq!(choose(&offers, ResolutionPreset::Medium), Some(offers[0]));
        assert_eq!(choose(&offers, ResolutionPreset::High), Some(offers[3]));
        // Only MJPEG there.
        assert_eq!(
            choose(&offers[3..], ResolutionPreset::High),
            Some(offers[3])
        );
        // A camera that does not say how fast: the uncompressed frames.
        let quiet = [offer(YUYV, (640, 480), 0.0), offer(MJPG, (640, 480), 0.0)];
        assert_eq!(choose(&quiet, ResolutionPreset::Medium), Some(quiet[0]));
        assert_eq!(choose(&[], ResolutionPreset::Medium), None);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

use super::super::{
    preview_orientation, CameraDescription, CameraLensDirection, CameraPlane, ResolutionPreset,
};
use super::*;

/// A YUV 4:2:0 picture whose luma counts up, in padded rows, its chroma as Android lays it
/// out: interleaved, each plane one byte short.
struct Frame {
    size: (u32, u32),
    luma: Vec<u8>,
    chroma: Vec<u8>,
}

const PAD: usize = 6;

impl Frame {
    fn new(w: u32, h: u32) -> Self {
        let mut luma = Vec::new();
        for y in 0..h {
            luma.extend((0..w).map(|x| (y * w + x) as u8));
            luma.extend([0xEE; PAD]);
        }
        let mut chroma = Vec::new();
        for y in 0..h / 2 {
            chroma.extend((0..w / 2).flat_map(|x| [(100 + y * w / 2 + x) as u8, (200 + x) as u8]));
            chroma.extend([0xEE; PAD]);
        }
        chroma.truncate(chroma.len() - PAD);
        Self {
            size: (w, h),
            luma,
            chroma,
        }
    }

    fn with<T>(
        &self,
        format: CameraImageFormat,
        orientation: FrameOrientation,
        work: impl FnOnce(&CameraImage<'_>) -> T,
    ) -> T {
        let row_stride = self.size.0 as usize + PAD;
        let plane = |bytes, pixel_stride| CameraPlane {
            bytes,
            row_stride,
            pixel_stride,
        };
        let planes = match format {
            CameraImageFormat::Yuv420 => vec![
                plane(&self.luma[..], 1),
                plane(&self.chroma[..self.chroma.len() - 1], 2),
                plane(&self.chroma[1..], 2),
            ],
            _ => vec![plane(&self.luma[..], 1), plane(&self.chroma[..], 2)],
        };
        work(&CameraImage {
            width: self.size.0,
            height: self.size.1,
            format,
            planes: &planes,
            orientation,
        })
    }
}

#[test]
fn a_frame_of_the_files_shape_is_copied_as_it_is() {
    let frame = Frame::new(6, 4);
    for format in [CameraImageFormat::Yuv420, CameraImageFormat::Nv12] {
        let mut out = Vec::new();
        frame.with(format, FrameOrientation::UPRIGHT, |image| {
            fit(image, 0, (6, 4), 8, false, &mut out)
        });
        assert_eq!(out.len(), 8 * 6, "{format:?}");
        assert_eq!(out[..6], [0, 1, 2, 3, 4, 5], "{format:?}");
        assert_eq!(out[24..30], [18, 19, 20, 21, 22, 23], "{format:?}");
        assert_eq!(out[32..38], [100, 200, 101, 201, 102, 202], "{format:?}");
        assert_eq!(out[40..46], [103, 200, 104, 201, 105, 202], "{format:?}");
    }
}

/// A phone's other camera, half a turn away: the colours turn with the light.
#[test]
fn half_a_turn_is_the_same_picture_upside_down() {
    let frame = Frame::new(6, 6);
    let picture = |turns| {
        let mut out = Vec::new();
        frame.with(CameraImageFormat::Yuv420, FrameOrientation::UPRIGHT, |i| {
            fit(i, turns, (6, 6), 8, false, &mut out)
        });
        out
    };
    let (upright, turned) = (picture(0), picture(2));
    for y in 0..6 {
        for x in 0..6 {
            assert_eq!(
                turned[y * 8 + x],
                upright[(5 - y) * 8 + 5 - x],
                "({x}, {y})"
            );
        }
    }
    let colour = |of: &[u8], x: usize, y: usize| {
        let at = 48 + y * 8 + x * 2;
        [of[at], of[at + 1]]
    };
    for y in 0..3 {
        for x in 0..3 {
            assert_eq!(
                colour(&turned, x, y),
                colour(&upright, 2 - x, 2 - y),
                "({x}, {y})"
            );
        }
    }
}

/// The other ways Android may lay the colours out: V first, or each in a plane of its own.
#[test]
fn the_colours_come_out_in_order_whatever_the_layout() {
    let luma = [50u8; 4 * 4];
    let expected = [1, 11, 2, 12, 3, 13, 4, 14];
    let plane = |bytes, pixel_stride, row_stride| CameraPlane {
        bytes,
        row_stride,
        pixel_stride,
    };
    let vu = [11u8, 1, 12, 2, 13, 3, 14, 4];
    let uv = [1u8, 11, 2, 12, 3, 13, 4, 14];
    let (u, v) = ([1u8, 2, 3, 4], [11u8, 12, 13, 14]);
    let layouts = [
        ("V first", plane(&vu[1..], 2, 4), plane(&vu[..7], 2, 4)),
        ("U first", plane(&uv[..7], 2, 4), plane(&uv[1..], 2, 4)),
        ("apart", plane(&u[..], 1, 2), plane(&v[..], 1, 2)),
    ];
    for (name, u, v) in layouts {
        let planes = [plane(&luma[..], 1, 4), u, v];
        let image = CameraImage {
            width: 4,
            height: 4,
            format: CameraImageFormat::Yuv420,
            planes: &planes,
            orientation: FrameOrientation::UPRIGHT,
        };
        let mut out = Vec::new();
        fit(&image, 0, (4, 4), 4, false, &mut out);
        assert_eq!(out[16..], expected, "{name}");
    }
}

#[test]
fn an_odd_frame_loses_its_last_row_and_column() {
    let frame = Frame::new(7, 5);
    let mut out = Vec::new();
    frame.with(CameraImageFormat::Nv12, FrameOrientation::UPRIGHT, |i| {
        fit(i, 0, (6, 4), 8, false, &mut out)
    });
    assert_eq!(out[..6], [0, 1, 2, 3, 4, 5]);
    assert_eq!(out[8..14], [7, 8, 9, 10, 11, 12]);
}

#[test]
fn another_cameras_frame_is_turned_into_the_files_picture() {
    // 0 1 2 3
    // 4 5 6 7
    let frame = Frame::new(4, 2);
    let turned = |turns, size: (u32, u32)| {
        let mut out = Vec::new();
        frame.with(CameraImageFormat::Nv12, FrameOrientation::UPRIGHT, |i| {
            fit(i, turns, size, size.0 as usize, false, &mut out)
        });
        out.truncate((size.0 * size.1) as usize);
        out
    };
    assert_eq!(turned(1, (2, 4)), [4, 0, 5, 1, 6, 2, 7, 3]);
    assert_eq!(turned(2, (4, 2)), [7, 6, 5, 4, 3, 2, 1, 0]);
    assert_eq!(turned(3, (2, 4)), [3, 7, 2, 6, 1, 5, 0, 4]);
}

#[test]
fn a_frame_of_another_shape_is_scaled_onto_black() {
    let frame = Frame::new(4, 2);
    let mut out = Vec::new();
    frame.with(CameraImageFormat::Nv12, FrameOrientation::UPRIGHT, |i| {
        fit(i, 0, (4, 4), 4, false, &mut out)
    });
    assert_eq!(out[..4], [16; 4], "black above");
    assert_eq!(out[4..12], [0, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(out[12..16], [16; 4], "black below");
    // Twice as large: each pixel four times.
    frame.with(CameraImageFormat::Nv12, FrameOrientation::UPRIGHT, |i| {
        fit(i, 0, (8, 4), 8, false, &mut out)
    });
    assert_eq!(out[..8], [0, 0, 1, 1, 2, 2, 3, 3]);
    assert_eq!(out[24..32], [4, 4, 5, 5, 6, 6, 7, 7]);
    assert_eq!(out[32..40], [100, 200, 100, 200, 101, 201, 101, 201]);
}

#[test]
fn colours_become_yuv() {
    let near = |rgb: [u8; 3], expected: [u8; 3]| {
        let px = [rgb[0], rgb[1], rgb[2], 255].repeat(4);
        let planes = [CameraPlane {
            bytes: &px,
            row_stride: 8,
            pixel_stride: 4,
        }];
        let image = CameraImage {
            width: 2,
            height: 2,
            format: CameraImageFormat::Rgba8,
            planes: &planes,
            orientation: FrameOrientation::UPRIGHT,
        };
        let mut out = Vec::new();
        fit(&image, 0, (2, 2), 4, false, &mut out);
        let got = [out[0], out[8], out[9]];
        for (got, expected) in got.iter().zip(expected) {
            assert!(got.abs_diff(expected) <= 1, "{rgb:?}: {got:?}, {expected}");
        }
    };
    near([255, 255, 255], [235, 128, 128]);
    near([0, 0, 0], [16, 128, 128]);
    near([255, 0, 0], [81, 90, 240]);
    near([0, 0, 255], [41, 240, 110]);
}

#[test]
fn the_file_is_turned_as_a_picture_is_not_as_the_mirrored_preview() {
    for lens in [CameraLensDirection::Front, CameraLensDirection::Back] {
        for sensor in [0, 90, 270] {
            for display in [0, 90, 180, 270] {
                assert_eq!(
                    upright_turns(preview_orientation(lens, sensor, display)) * 90,
                    super::super::picture_degrees(lens, sensor, display),
                    "{lens:?}, sensor {sensor}, display {display}"
                );
            }
        }
    }
}

#[test]
fn the_rate_follows_the_size() {
    assert_eq!(bit_rate_for(1280, 720), 3_686_400);
    assert_eq!(bit_rate_for(160, 120), 600_000);
    assert_eq!(bit_rate_for(7680, 4320), 40_000_000);
}

fn unopened() -> CameraController {
    CameraController::new(
        CameraDescription {
            name: "0".into(),
            lens_direction: CameraLensDirection::Back,
            sensor_orientation: 90,
        },
        ResolutionPreset::Low,
    )
}

#[test]
fn nothing_is_recorded_without_a_camera() {
    use futures_lite::future::block_on;
    let camera = unopened();
    assert_eq!(
        block_on(camera.start_video_recording()),
        Err(CameraError::NotInitialized)
    );
    assert_eq!(
        block_on(camera.stop_video_recording()).err(),
        Some(CameraError::NotRecording)
    );
    assert_eq!(
        camera.pause_video_recording(),
        Err(CameraError::NotRecording)
    );
    assert!(!camera.is_recording_video());
    assert!(!camera.is_video_recording_paused());
    assert_eq!(camera.video_recording_elapsed(), Duration::ZERO);
}

#[test]
fn a_recording_that_ended_with_its_camera_is_handed_over_once() {
    use futures_lite::future::block_on;
    let camera = unopened();
    *lock(&camera.inner.recording) = Slot::Ended(Ok(VideoRecording {
        source: DataSource::File("a.mp4".into()),
        duration: Duration::from_secs(3),
        mime_type: "video/mp4".into(),
    }));
    assert!(!camera.is_recording_video());
    let video = block_on(camera.stop_video_recording()).expect("the video");
    assert_eq!(video.path(), Some(Path::new("a.mp4")));
    assert_eq!(video.duration(), Duration::from_secs(3));
    assert_eq!(
        block_on(camera.stop_video_recording()).err(),
        Some(CameraError::NotRecording)
    );
}

/// Closing the camera again, as leaving the screen does, must not lose the video.
#[test]
fn a_camera_closed_twice_keeps_the_video() {
    let camera = unopened();
    let refused = CameraError::NothingRecorded;
    *lock(&camera.inner.recording) = Slot::Ended(Err(refused.clone()));
    camera.inner.end_recording();
    assert_eq!(
        futures_lite::future::block_on(camera.stop_video_recording()).err(),
        Some(refused)
    );
}

#[test]
fn a_recording_that_failed_leaves_no_file() {
    let broken = CameraError::Platform("the encoder died".into());
    for (frames, failure, expected) in [
        (0, None, CameraError::NothingRecorded),
        (3, Some(broken.clone()), broken),
    ] {
        let path = std::env::temp_dir().join(format!("frus-failed-{frames}.mp4"));
        std::fs::write(&path, "half").expect("a file");
        let active = Active {
            path: path.clone(),
            format: Format {
                extension: "mp4",
                mime_type: "video/mp4",
            },
            clock: Arc::new(Mutex::new(Clock::waiting())),
            feed: Mutex::new(Feed {
                encoder: None,
                size: (2, 2),
                stride: 4,
                file_turns: 0,
                turns: None,
                paused: false,
                frames,
                spent: Duration::ZERO,
                picture: Vec::new(),
                failure,
            }),
        };
        let ended = active.finish(&unopened().inner);
        assert_eq!(ended.err(), Some(expected));
        assert!(!path.exists());
    }
}

#[test]
fn a_start_given_up_leaves_the_controller_free() {
    let camera = unopened();
    *lock(&camera.inner.recording) = Slot::Busy;
    drop(Claim(camera.inner.clone()));
    assert!(matches!(*lock(&camera.inner.recording), Slot::Idle));
}

/// The whole path but the camera: two cameras' frames through a real encoder, a pause between
/// them, and the file it makes.
#[cfg(any(windows, target_os = "linux"))]
pub(super) fn record_two_cameras(encoder: platform::Encoder, spec: &Spec) -> VideoRecording {
    let clock = Arc::new(Mutex::new(Clock::waiting()));
    let active = Arc::new(Active {
        path: spec.path.clone(),
        format: MP4,
        clock,
        feed: Mutex::new(Feed {
            encoder: Some(encoder),
            size: (spec.width, spec.height),
            stride: spec.stride(),
            file_turns: 0,
            turns: None,
            paused: false,
            frames: 0,
            spent: Duration::ZERO,
            picture: Vec::new(),
            failure: None,
        }),
    });
    let camera = unopened();
    camera.inner.sink.record(Some(active.clone()));
    // How long it really took: a system's sleep is longer than asked.
    let film = |frame: &Frame, orientation, count| {
        let since = Instant::now();
        for _ in 0..count {
            frame.with(CameraImageFormat::Nv12, orientation, |image| {
                camera.inner.sink.deliver(image)
            });
            std::thread::sleep(Duration::from_millis(33));
        }
        since.elapsed()
    };
    assert_eq!(active.elapsed(), Duration::ZERO, "waits for a picture");
    let first = film(&Frame::new(320, 240), FrameOrientation::UPRIGHT, 30);
    active.pause().expect("paused");
    assert!(active.is_paused());
    let at = active.elapsed();
    film(&Frame::new(320, 240), FrameOrientation::UPRIGHT, 20);
    assert_eq!(active.elapsed(), at, "the pause left out");
    active.resume().expect("resumed");
    active.camera_changed();
    let second = film(&Frame::new(240, 320), FrameOrientation::new(1, false), 30);
    assert_eq!(lock(&active.feed).turns, Some(1), "the other camera's turn");
    let video = active.finish(&camera.inner).expect("a file");
    assert!(!camera.inner.sink.wants_frames());
    let long = video.duration();
    assert!(
        long.abs_diff(first + second) < Duration::from_millis(200),
        "{long:?}, filmed {first:?} and {second:?}"
    );
    video
}

#[cfg(any(windows, target_os = "linux"))]
pub(super) fn spec(name: &str, audio: Option<u32>) -> Spec {
    let folder = std::env::temp_dir().join("frus \"camera\" é".replace('"', "'"));
    std::fs::create_dir_all(&folder).expect("a folder");
    Spec {
        path: folder.join(name),
        width: 320,
        height: 240,
        degrees: 0,
        bit_rate: 800_000,
        audio,
    }
}

#[test]
fn full_range_becomes_limited() {
    assert_eq!([0, 128, 255].map(limited_luma), [16, 126, 235]);
    assert_eq!([0, 128, 255].map(limited_chroma), [16, 128, 240]);

    // A white picture with a colour: copied, turned, and scaled on black bars.
    let (y, u, v) = ([255u8; 16], [0u8; 4], [255u8; 4]);
    let plane = |bytes, row_stride| CameraPlane {
        bytes,
        row_stride,
        pixel_stride: 1,
    };
    let planes = [plane(&y[..], 4), plane(&u[..], 2), plane(&v[..], 2)];
    let image = CameraImage {
        width: 4,
        height: 4,
        format: CameraImageFormat::Yuv420,
        planes: &planes,
        orientation: FrameOrientation::UPRIGHT,
    };
    let mut out = Vec::new();
    for turns in 0..4 {
        fit(&image, turns, (4, 4), 4, true, &mut out);
        assert_eq!(out[..16], [235; 16], "{turns} turns");
        assert_eq!(out[16..], [16, 240, 16, 240, 16, 240, 16, 240]);
    }
    out.clear();
    fit(&image, 0, (8, 4), 8, true, &mut out);
    assert_eq!(out[..8], [16, 16, 235, 235, 235, 235, 16, 16], "black bars");
}

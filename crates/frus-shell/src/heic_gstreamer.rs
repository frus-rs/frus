// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! HEIC pictures on **Linux** by GStreamer (milestone 1052), for a system whose libheif is missing
//! or has no HEVC decoder while the video player has one. `frus-image` reads the file; GStreamer is
//! handed bare HEVC.

use std::ffi::{c_int, c_void, CStr};
use std::ptr::null_mut;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use frus_image::{HeicPicture, HevcPicture};

use crate::gstreamer::{self as gst, AppSinkCallbacks, Ptr};

/// Decoders of HEVC, the ones in software first: a tile is small, and a graphics card's decoder
/// takes longer to open than to use.
const DECODERS: [&CStr; 8] = [
    c"avdec_h265",
    c"libde265dec",
    c"vah265dec",
    c"vaapih265dec",
    c"nvh265dec",
    c"qsvh265dec",
    c"v4l2slh265dec",
    c"v4l2h265dec",
];

/// How long all the tiles of a picture may take.
const LONGEST: Duration = Duration::from_secs(20);

const CAPS: &CStr = c"video/x-raw,format=(string)I420";

type Taken = Mutex<Vec<HevcPicture>>;

/// The first decoder there is.
fn decoder() -> Option<&'static str> {
    static FOUND: OnceLock<Option<&'static str>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        let api = gst::api()?;
        let found = DECODERS.iter().find(|name| gst::has(api, name));
        if found.is_none() {
            log::info!("HEIC pictures: GStreamer has no HEVC decoder either");
        }
        found.and_then(|name| name.to_str().ok())
    })
}

pub(crate) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    frus_image::heic_dimensions(bytes).filter(|_| decoder().is_some())
}

pub(crate) fn decode(bytes: &[u8]) -> Option<HeicPicture> {
    let name = decoder()?;
    frus_image::decode_heic(bytes, |pictures| run(name, pictures))
}

/// Every picture of `pictures`, in order, by `decoder`.
fn run(decoder: &str, pictures: &[Vec<u8>]) -> Option<Vec<HevcPicture>> {
    let api = gst::api()?;
    // A bare stream gives its pictures no time; a rate lets the elements number them.
    let source = "appsrc name=in format=time caps=video/x-h265,stream-format=(string)byte-stream,\
                  alignment=(string)au,framerate=(fraction)25/1";
    // Before a decoder that needs the size said, where there is a parser to say it.
    let parser = match gst::has(api, c"h265parse") {
        true => "! h265parse",
        false => "",
    };
    let line = format!(
        "{source} {parser} ! {decoder} ! videoconvert ! appsink name=out sync=false max-buffers=0"
    );
    let refused = |why: String| log::debug!("GStreamer does not read this picture: {why}");
    let pipeline = api.parse(&line).map_err(|why| refused(why.text)).ok()?;
    let (input, output) = (pipeline.element(c"in")?, pipeline.element(c"out")?);
    let taken = Box::new(Taken::default());
    let callbacks = AppSinkCallbacks {
        eos: None,
        new_preroll: None,
        new_sample: Some(arrived),
        rest: [null_mut(); 4],
    };
    // SAFETY: `taken` outlives the pipeline's last state, set below.
    unsafe {
        output.collect(
            CAPS,
            callbacks,
            std::ptr::from_ref(&*taken).cast_mut().cast(),
        )
    };
    let bus = pipeline.bus();
    let mut went = pipeline.set_state(gst::STATE_PLAYING);
    for picture in pictures {
        went = went && input.push(picture);
    }
    input.end();
    if went {
        match bus.next_message(gst::MESSAGE_EOS | gst::MESSAGE_ERROR, LONGEST) {
            Some(message) if message.kind() == gst::MESSAGE_ERROR => {
                refused(message.refusal().text);
                went = false;
            }
            Some(_) => {}
            None => {
                refused("it does not answer".into());
                went = false;
            }
        }
    }
    // Waits for GStreamer's threads: no callback runs after it.
    pipeline.set_state(gst::STATE_NULL);
    let pictures = std::mem::take(&mut *taken.lock().unwrap_or_else(|e| e.into_inner()));
    went.then_some(pictures)
}

unsafe extern "C" fn arrived(sink: Ptr, user: *mut c_void) -> c_int {
    let taken = &*user.cast::<Taken>();
    gst::picture(sink, false, |picture, data| {
        let Some(planes) = packed(picture.width as usize, picture.height as usize, data) else {
            return;
        };
        let (matrix, transfer, full_range) = colours(picture.colorimetry);
        let mut taken = taken.lock().unwrap_or_else(|e| e.into_inner());
        taken.push(HevcPicture {
            width: picture.width,
            height: picture.height,
            planes,
            transfer,
            matrix,
            full_range,
        });
    });
    gst::FLOW_OK
}

/// GStreamer's I420 without what pads its rows: to a multiple of 4 bytes, and the luma to an even
/// number of rows.
fn packed(width: usize, height: usize, data: &[u8]) -> Option<Vec<u8>> {
    let (half_width, half_height) = (width.div_ceil(2), height.div_ceil(2));
    let (stride, half_stride) = (width.next_multiple_of(4), half_width.next_multiple_of(4));
    let luma = stride * height.next_multiple_of(2);
    let chroma = half_stride * half_height;
    let mut out = Vec::with_capacity(width * height + 2 * half_width * half_height);
    for (start, stride, width, rows) in [
        (0, stride, width, height),
        (luma, half_stride, half_width, half_height),
        (luma + chroma, half_stride, half_width, half_height),
    ] {
        for row in 0..rows {
            let at = start + row * stride;
            out.extend_from_slice(data.get(at..at + width)?);
        }
    }
    Some(out)
}

/// The matrix and the transfer, by their numbers in a file, and whether the range is full: `bt709`,
/// `bt601` and the like, or GStreamer's four numbers `range:matrix:transfer:primaries`.
fn colours(colorimetry: &str) -> (u16, u16, bool) {
    let mut numbers = colorimetry.split(':');
    let (range, matrix, transfer) = (numbers.next(), numbers.next(), numbers.next());
    let matrix = match (matrix, colorimetry) {
        (Some("3"), _) | (None, "bt709") => 1,
        (Some("6"), _) | (None, "bt2020" | "bt2020-10" | "bt2100-pq" | "bt2100-hlg") => 9,
        // As pictures are when nothing is said.
        _ => 6,
    };
    let transfer = match (transfer, colorimetry) {
        (Some("14"), _) | (None, "bt2100-pq") => 16,
        (Some("15"), _) | (None, "bt2100-hlg") => 18,
        _ => 2,
    };
    let full = colorimetry.contains(':') && range == Some("1");
    (matrix, transfer, full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_numbered_as_in_a_file() {
        assert_eq!(colours("bt709"), (1, 2, false));
        assert_eq!(colours("bt601"), (6, 2, false));
        assert_eq!(colours("1:4:7:1"), (6, 2, true));
        assert_eq!(colours("2:3:5:1"), (1, 2, false));
        assert_eq!(colours("1:6:0:0"), (9, 2, true));
        assert_eq!(colours("bt2100-pq"), (9, 16, false));
        assert_eq!(colours("1:6:15:7"), (9, 18, true));
        assert_eq!(colours(""), (6, 2, false));
    }

    /// 6 by 2 is 8 bytes of luma a row, and 3 of chroma are 4.
    #[test]
    fn the_padding_of_rows_is_left_out() {
        let mut data = vec![1u8; 24];
        for at in [6, 7, 14, 15, 19, 23] {
            data[at] = 0;
        }
        assert_eq!(packed(6, 2, &data), Some(vec![1; 18]));
        assert_eq!(packed(6, 2, &data[..20]), None);
    }

    /// The two pictures the system's decoder is tried with, by GStreamer alone.
    #[test]
    #[ignore = "needs GStreamer and a decoder of HEVC"]
    fn gstreamer_reads_a_heic() {
        let turned = include_bytes!("../testdata/turned.heic");
        assert_eq!(dimensions(turned), Some((96, 128)));
        let image = decode(turned).unwrap().image;
        assert_eq!((image.width(), image.height()), (96, 128));
        for (x, y, colour) in [
            (16, 16, [0, 0, 255]),
            (80, 16, [255, 0, 0]),
            (16, 112, [255, 255, 255]),
            (80, 112, [0, 255, 0]),
        ] {
            let at = (y * 96 + x) * 4;
            let found = &image.rgba()[at..at + 3];
            let near = found.iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 12);
            assert!(near, "{found:?} at {x},{y}, for {colour:?}");
        }
        // A photograph of a phone is a grid of tiles: this one of 3 by 2, each another grey.
        let tiles = include_bytes!("../testdata/tiles.heic");
        let image = decode(tiles).unwrap().image;
        assert_eq!((image.width(), image.height()), (180, 120));
        for tile in 0..6 {
            let (x, y) = (tile % 3 * 64 + 20, tile / 3 * 64 + 20);
            let found = image.rgba()[(y * 180 + x) * 4];
            assert!(
                found.abs_diff(tile as u8 * 40 + 20) < 6,
                "{found} in {tile}"
            );
        }
        assert!(decode(&turned[..turned.len() / 2]).is_none());
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **AVIF**: an AV1 still picture in a HEIF container (milestone 973).
//!
//! The container is read by [`crate::heif`]: the primary item, its properties (size, colour, rotation,
//! mirroring), the alpha item that refers to it, and the tiles of a grid. Each AV1 item is
//! decoded by rav1d, the Rust port of the dav1d decoder, and its YUV planes turned into
//! RGBA with the matrix and range the file gives (its `colr` box first, then the AV1
//! sequence header). An HDR one, PQ or HLG, is brought to sRGB (see [`crate::hdr`]).

use std::ffi::c_int;
use std::ptr::NonNull;

use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::include::dav1d::headers::{
    DAV1D_PIXEL_LAYOUT_I400, DAV1D_PIXEL_LAYOUT_I420, DAV1D_PIXEL_LAYOUT_I422,
};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_get_picture,
    dav1d_open, dav1d_picture_unref, dav1d_send_data,
};

use crate::heif::{File, Kind, Rgba};
use crate::planes::Planes;

/// The largest picture decoded, in pixels: past it a file is refused rather than taking the
/// memory (a grid can name any size).
const MAX_PIXELS: u64 = 1 << 28;

/// The container, when it holds an AV1 picture.
fn read(bytes: &[u8]) -> Result<File<'_>, String> {
    let file = File::read(bytes)?;
    match file.items.get(&file.primary) {
        Some(Some(item)) if item.kind != Kind::Hevc => {}
        Some(_) => {
            return Err(
                "this is a HEIF picture that is not AV1 (a HEIC): frus decodes \
                AVIF only; convert it to AVIF, WebP, JPEG or PNG"
                    .into(),
            )
        }
        None => return Err("this AVIF has no primary picture (an animated AVIF?)".into()),
    }
    Ok(file)
}

/// Decodes an AVIF file.
pub(crate) fn decode(bytes: &[u8]) -> Result<Rgba, String> {
    let file = read(bytes)?;
    let primary = file.item(file.primary)?;
    let (width, height) = file.size(file.primary)?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!(
            "this AVIF is too large to decode: {width}x{height}"
        ));
    }
    let colour = file.colour(file.primary);
    let mut out = match primary.kind {
        Kind::Av01 => {
            let threads = threads_for(width, height);
            let data = file.data(file.primary)?;
            let picture = decode_av1(&data, file.config(file.primary), threads)?;
            picture.to_rgba(colour)
        }
        Kind::Hevc => return Err("this is a HEIC".into()),
        Kind::Grid => file.grid(file.primary, width, height, |data, config| {
            decode_av1(data, config, 1).map(|p| p.to_rgba(colour))
        })?,
    };
    if let Some(alpha) = file.alpha {
        let range = file.colour(alpha);
        let plane = match file.item(alpha)?.kind {
            Kind::Av01 => {
                let threads = threads_for(out.width, out.height);
                decode_av1(&file.data(alpha)?, file.config(alpha), threads)?.to_alpha(range)
            }
            Kind::Grid => {
                let (w, h) = file.size(alpha)?;
                file.grid(alpha, w, h, |data, config| {
                    decode_av1(data, config, 1).map(|p| p.to_alpha(range))
                })?
            }
            Kind::Hevc => return Err("an AVIF whose alpha is HEVC".into()),
        };
        out.set_alpha(&plane, file.premultiplied);
    }
    Ok(out.transformed(&file.transforms(file.primary)))
}

/// The width and height an AVIF file is shown at, from its container.
pub(crate) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let file = read(bytes).ok()?;
    file.upright_size().ok()
}

/// Whether an ISO media file says it holds AVIF, rather than another HEIF picture (HEIC):
/// one of its `ftyp` brands is `avif` or `avis`.
pub(crate) fn is_avif(bytes: &[u8]) -> bool {
    // Only the first box is read, so a file cut short still says what it is.
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let ftyp = &bytes[8..size.clamp(8, bytes.len())];
    // The major brand, a version, then the compatible brands.
    let (compatible, _) = ftyp.get(8..).unwrap_or(&[]).as_chunks::<4>();
    let major = ftyp.first_chunk::<4>();
    major
        .into_iter()
        .chain(compatible)
        .any(|b| b == b"avif" || b == b"avis")
}

// --- AV1 ---

/// The threads one AV1 picture is decoded with: one below a megapixel, where more cost
/// more than they save, else up to four (a 6-megapixel photo decodes in about two thirds
/// of the time).
fn threads_for(width: u32, height: u32) -> c_int {
    if u64::from(width) * u64::from(height) < 1 << 20 {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4) as c_int)
}

/// Decodes one AV1 picture: `config` (the item's configuration OBUs) then `data`, with
/// `threads` threads.
fn decode_av1(data: &[u8], config: &[u8], threads: c_int) -> Result<Planes, String> {
    let stream: Vec<u8> = if data.starts_with(config) || config.is_empty() {
        data.to_vec()
    } else {
        [config, data].concat()
    };
    // SAFETY: the dav1d API is used as its documentation says: settings filled by
    // `dav1d_default_settings` before `dav1d_open`; a data buffer made by
    // `dav1d_data_create` of the length then written; every picture got is unreferenced,
    // the data unreferenced and the context closed on every path out.
    unsafe {
        let mut settings = std::mem::MaybeUninit::<Dav1dSettings>::uninit();
        dav1d_default_settings(NonNull::new(settings.as_mut_ptr()).unwrap());
        let mut settings = settings.assume_init();
        settings.n_threads = threads;
        settings.max_frame_delay = 1;
        let mut context: Option<Dav1dContext> = None;
        if dav1d_open(NonNull::new(&mut context), NonNull::new(&mut settings)).0 != 0 {
            return Err("the AV1 decoder could not start".into());
        }
        let mut buffer = Dav1dData::default();
        let target = dav1d_data_create(NonNull::new(&mut buffer), stream.len());
        if target.is_null() {
            dav1d_close(NonNull::new(&mut context));
            return Err("the AV1 decoder could not take the picture".into());
        }
        std::ptr::copy_nonoverlapping(stream.as_ptr(), target, stream.len());
        let mut picture = Dav1dPicture::default();
        let mut got = false;
        for _ in 0..64 {
            if buffer.sz > 0 {
                dav1d_send_data(context, NonNull::new(&mut buffer));
            }
            if dav1d_get_picture(context, NonNull::new(&mut picture)).0 == 0 {
                got = true;
                break;
            }
            if buffer.sz == 0 {
                // Everything was sent: one more ask for what was decoded from it.
                if dav1d_get_picture(context, NonNull::new(&mut picture)).0 == 0 {
                    got = true;
                }
                break;
            }
        }
        let planes = if got {
            Some(read_planes(&picture))
        } else {
            None
        };
        if got {
            dav1d_picture_unref(NonNull::new(&mut picture));
        }
        dav1d_data_unref(NonNull::new(&mut buffer));
        dav1d_close(NonNull::new(&mut context));
        planes.ok_or_else(|| "the AV1 picture could not be decoded".to_string())
    }
}

/// The planes of a picture dav1d gave.
///
/// # Safety
///
/// `picture` was filled by `dav1d_get_picture` and not unreferenced yet.
unsafe fn read_planes(picture: &Dav1dPicture) -> Planes {
    let p = &picture.p;
    let (width, height) = (p.w.max(0) as usize, p.h.max(0) as usize);
    let depth = p.bpc as u32;
    let chroma = match p.layout {
        DAV1D_PIXEL_LAYOUT_I400 => None,
        DAV1D_PIXEL_LAYOUT_I420 => Some((1, 1)),
        DAV1D_PIXEL_LAYOUT_I422 => Some((1, 0)),
        _ => Some((0, 0)),
    };
    // SAFETY: the sequence header lives as long as the picture.
    let header = picture.seq_hdr.map(|header| unsafe { header.as_ref() });
    let [primaries, transfer, matrix] = header.map_or([2; 3], |said| {
        [said.pri as u16, said.trc as u16, said.mtrx as u16]
    });
    let full_range = header.is_some_and(|said| said.color_range != 0);
    let read = |plane: usize, w: usize, h: usize| -> Vec<u16> {
        let Some(data) = picture.data[plane] else {
            return Vec::new();
        };
        let stride = picture.stride[plane.min(1)];
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            // SAFETY: each row of a plane is `stride` bytes from the last, and holds `w`
            // samples of one byte (8 bits) or two (more).
            unsafe {
                let row = data.as_ptr().cast::<u8>().offset(y as isize * stride);
                if depth > 8 {
                    let row = row.cast::<u16>();
                    out.extend((0..w).map(|x| row.add(x).read_unaligned()));
                } else {
                    out.extend((0..w).map(|x| u16::from(*row.add(x))));
                }
            }
        }
        out
    };
    let (cw, ch) = match chroma {
        Some((sx, sy)) => ((width + sx) >> sx, (height + sy) >> sy),
        None => (0, 0),
    };
    Planes {
        width: width as u32,
        height: height as u32,
        depth,
        chroma: chroma.map(|(x, y)| (x as u32, y as u32)),
        y: read(0, width, height),
        u: if chroma.is_some() {
            read(1, cw, ch)
        } else {
            Vec::new()
        },
        v: if chroma.is_some() {
            read(2, cw, ch)
        } else {
            Vec::new()
        },
        chroma_width: cw,
        primaries,
        transfer,
        matrix,
        full_range,
    }
}

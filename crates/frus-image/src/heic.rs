// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **HEIC** for a decoder of HEVC that knows nothing of pictures (milestone 1052): the container
//! is read here, the decoder is handed bare HEVC, and what it gives is put together, cropped,
//! turned and made RGBA here. frus holds no decoder of HEVC: see [`crate::set_system_decoder`].

use frus_core::ImageData;

use crate::heif::{File, Kind, Rgba};
use crate::planes::Planes;

/// The largest picture decoded, in pixels: past it a file is refused rather than taking the
/// memory (a grid can name any size).
const MAX_PIXELS: u64 = 1 << 28;

/// One picture a decoder of HEVC gave.
#[derive(Clone, Debug)]
pub struct HevcPicture {
    /// The width, in pixels.
    pub width: u32,
    /// The height, in pixels.
    pub height: u32,
    /// The luma, then the two planes of chroma, half as wide and as high, rounded up (4:2:0):
    /// 8 bits a sample, no padding.
    pub planes: Vec<u8>,
    /// The number of what its values stand for (16 for PQ, 18 for HLG, 2 when it is not known), when
    /// the file does not say.
    pub transfer: u16,
    /// The number of the matrix that made it (1 for BT.709, 6 for BT.601, 9 for BT.2020), when
    /// the file does not say.
    pub matrix: u16,
    /// Whether its values take all of 0 to 255, when the file does not say.
    pub full_range: bool,
}

/// A HEIC, decoded: upright, not premultiplied, in its own colours, or in sRGB for an HDR one.
#[derive(Debug)]
pub struct HeicPicture {
    /// The pixels.
    pub image: ImageData,
    /// The ICC profile of its colours, when it holds one.
    pub profile: Option<Vec<u8>>,
    /// The number of its primaries (1 for sRGB's, 12 for Display P3's), when it says.
    pub primaries: Option<u16>,
}

/// The size of the HEIC in `bytes`, upright; `None` for another kind of file.
pub fn heic_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let file = File::read(bytes).ok()?;
    // Its first tile, for a grid: nothing is copied here.
    let first = match file.item(file.primary).ok()?.kind {
        Kind::Grid => *file.tiles(file.primary).ok()?.1.first()?,
        _ => file.primary,
    };
    let hevc = file.item(first).ok()?.kind == Kind::Hevc && file.property(first, b"hvcC").is_some();
    hevc.then(|| file.upright_size().ok()).flatten()
}

/// Reads the HEIC in `bytes` with `decode`, which is given pictures that follow one another, each
/// a whole one with what a decoder needs to start there (HEVC's byte stream, "Annex B"), and
/// answers as many, in order.
pub fn decode_heic(
    bytes: &[u8],
    decode: impl Fn(&[Vec<u8>]) -> Option<Vec<HevcPicture>>,
) -> Option<HeicPicture> {
    let file = File::read(bytes).ok()?;
    let id = file.primary;
    let (mut out, hdr) = item(&file, id, false, &decode)?;
    if let Some(alpha) = file.alpha {
        if let Some((plane, _)) = item(&file, alpha, true, &decode) {
            out.set_alpha(&plane, file.premultiplied);
        }
    }
    let out = out.transformed(&file.transforms(id));
    Some(HeicPicture {
        image: ImageData::from_rgba(out.width, out.height, out.pixels),
        profile: file.profile(id).filter(|_| !hdr).map(<[u8]>::to_vec),
        primaries: if hdr {
            Some(1)
        } else {
            file.colour(id).primaries
        },
    })
}

/// The HEVC pictures item `id` is made of, one or the tiles of a grid.
fn streams(file: &File<'_>, id: u32) -> Option<Vec<Vec<u8>>> {
    match file.item(id).ok()?.kind {
        Kind::Hevc => Some(vec![stream(file, id)?]),
        Kind::Grid => {
            let (_, tiles) = file.tiles(id).ok()?;
            tiles.iter().map(|tile| stream(file, *tile)).collect()
        }
        Kind::Av01 => None,
    }
}

/// Item `id` decoded: its colours, or its luma as an alpha; and whether it was HDR.
fn item(
    file: &File<'_>,
    id: u32,
    alpha: bool,
    decode: &impl Fn(&[Vec<u8>]) -> Option<Vec<HevcPicture>>,
) -> Option<(Rgba, bool)> {
    let (width, height) = file.size(id).ok()?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let sent = streams(file, id)?;
    let decoded = decode(&sent)?;
    if decoded.len() != sent.len() {
        return None;
    }
    let colour = file.colour(id);
    let mut hdr = false;
    let mut pieces = Vec::with_capacity(decoded.len());
    for picture in decoded {
        let planes = Planes::from_i420(picture)?;
        hdr |= planes.hdr(colour).is_some();
        pieces.push(match alpha {
            true => planes.to_alpha(colour),
            false => planes.to_rgba(colour),
        });
    }
    // A decoder may give the rows and columns HEVC adds to fill its last blocks.
    let columns = match file.item(id).ok()?.kind {
        Kind::Grid => file.tiles(id).ok()?.0,
        _ => 1,
    };
    Some((Rgba::assembled(width, height, columns, &pieces), hdr))
}

/// Item `id` as a byte stream: its parameter sets, then its slices, each after a start code
/// where the file puts lengths.
fn stream(file: &File<'_>, id: u32) -> Option<Vec<u8>> {
    if file.item(id).ok()?.kind != Kind::Hevc {
        return None;
    }
    let config = file.property(id, b"hvcC")?;
    let length = usize::from(config.get(21)? & 3) + 1;
    let mut out = Vec::new();
    let mut unit = |data: &[u8]| {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(data);
    };
    let mut at = 23;
    for _ in 0..*config.get(22)? {
        let count = u16::from_be_bytes(config.get(at + 1..at + 3)?.try_into().ok()?);
        at += 3;
        for _ in 0..count {
            let long = u16::from_be_bytes(config.get(at..at + 2)?.try_into().ok()?);
            at += 2;
            unit(config.get(at..at + usize::from(long))?);
            at += usize::from(long);
        }
    }
    let data = file.data(id).ok()?;
    let mut rest = data.as_slice();
    while !rest.is_empty() {
        let long = rest.get(..length)?.iter();
        let long = long.fold(0usize, |long, byte| long << 8 | usize::from(*byte));
        rest = &rest[length..];
        unit(rest.get(..long)?);
        rest = &rest[long..];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TURNED: &[u8] = include_bytes!("../../frus-shell/testdata/turned.heic");

    /// The parameter sets come first, each after a start code, and the slice is last.
    #[test]
    fn a_heic_becomes_a_byte_stream() {
        let file = File::read(TURNED).unwrap();
        let stream = streams(&file, file.primary).unwrap().remove(0);
        let kinds: Vec<u8> = stream
            .windows(5)
            .filter(|w| w[..4] == [0, 0, 0, 1])
            .map(|w| w[4] >> 1 & 0x3F)
            .collect();
        assert!(kinds.starts_with(&[32, 33, 34]), "VPS, SPS, PPS: {kinds:?}");
        let slice = *kinds.last().unwrap();
        assert!(
            (16..=21).contains(&slice),
            "a picture to start from: {slice}"
        );
    }

    /// What the decoder gives is turned as the file says.
    #[test]
    fn a_heic_is_put_upright() {
        assert_eq!(heic_dimensions(TURNED), Some((96, 128)));
        // Lying: the left half black, the right half white.
        let picture = decode_heic(TURNED, |pictures| {
            assert_eq!(pictures.len(), 1);
            let mut planes: Vec<u8> = (0..128 * 96)
                .map(|i| if i % 128 < 64 { 0 } else { 255 })
                .collect();
            planes.resize(128 * 96 * 3 / 2, 128);
            Some(vec![HevcPicture {
                width: 128,
                height: 96,
                planes,
                transfer: 2,
                matrix: 6,
                full_range: true,
            }])
        })
        .unwrap();
        let image = &picture.image;
        assert_eq!((image.width(), image.height()), (96, 128));
        let at = |x: usize, y: usize| image.rgba()[(y * 96 + x) * 4];
        assert_eq!(at(48, 10).abs_diff(at(48, 120)), 255, "one above the other");
        assert_eq!(at(2, 10), at(93, 10));
    }

    #[test]
    fn what_is_not_whole_is_refused() {
        assert_eq!(heic_dimensions(b"not one"), None);
        assert!(decode_heic(&TURNED[..TURNED.len() - 9], |_| panic!("not all there")).is_none());
        assert!(decode_heic(TURNED, |_| None).is_none());
        assert!(decode_heic(TURNED, |_| Some(Vec::new())).is_none());
        let short = |_: &[Vec<u8>]| {
            Some(vec![HevcPicture {
                width: 128,
                height: 96,
                planes: vec![0; 10],
                transfer: 2,
                matrix: 6,
                full_range: true,
            }])
        };
        assert!(decode_heic(TURNED, short).is_none());
    }

    /// One that says it is HDR, in the file or by its decoder, comes in sRGB (milestone 1054).
    #[test]
    fn an_hdr_picture_is_brought_to_srgb() {
        let grey = |file: &[u8], transfer: u16| {
            let picture = decode_heic(file, |_| {
                let mut planes = vec![148; 128 * 96];
                planes.resize(128 * 96 * 3 / 2, 128);
                Some(vec![HevcPicture {
                    width: 128,
                    height: 96,
                    planes,
                    transfer,
                    matrix: 9,
                    full_range: true,
                }])
            })
            .unwrap();
            (picture.image.rgba()[0], picture.primaries)
        };
        assert_eq!(grey(TURNED, 2), (148, Some(1)));
        // The file is what is believed.
        assert_eq!(grey(TURNED, 16), (148, Some(1)));
        let mut hdr = TURNED.to_vec();
        let said = hdr.windows(4).position(|name| name == b"nclx").unwrap() + 4;
        hdr[said + 1] = 9;
        assert_eq!(grey(&hdr, 2), (148, Some(9)));
        hdr[said + 3] = 16;
        let (page, primaries) = grey(&hdr, 2);
        assert!((234..242).contains(&page), "{page}");
        assert_eq!(primaries, Some(1));
        hdr[said + 3] = 2;
        assert_eq!(grey(&hdr, 16).0, page);
    }
}

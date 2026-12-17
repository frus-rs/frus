// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **AVIF**: an AV1 still picture in a HEIF container (milestone 973).
//!
//! The container is read here: the primary item, its properties (size, colour, rotation,
//! mirroring), the alpha item that refers to it, and the tiles of a grid. Each AV1 item is
//! decoded by rav1d, the Rust port of the dav1d decoder, and its YUV planes turned into
//! RGBA with the matrix and range the file gives (its `colr` box first, then the AV1
//! sequence header). HDR transfer functions are not tone-mapped: such a picture is shown
//! with its values read as sRGB.

use std::collections::HashMap;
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

/// The largest picture decoded, in pixels: past it a file is refused rather than taking the
/// memory (a grid can name any size).
const MAX_PIXELS: u64 = 1 << 28;

/// The decoded picture, RGBA8 and straight alpha.
pub(crate) struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Decodes an AVIF file.
pub(crate) fn decode(bytes: &[u8]) -> Result<Rgba, String> {
    let file = File::read(bytes)?;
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
        };
        if (plane.width, plane.height) == (out.width, out.height) {
            let (pixels, _) = out.pixels.as_chunks_mut::<4>();
            for (pixel, a) in pixels.iter_mut().zip(plane.pixels.as_chunks::<4>().0) {
                let a = a[0];
                pixel[3] = a;
                if file.premultiplied && a > 0 && a < 255 {
                    for c in &mut pixel[..3] {
                        *c = (u32::from(*c) * 255 / u32::from(a)).min(255) as u8;
                    }
                }
            }
        }
    }
    for transform in &file.transforms(file.primary) {
        out = match *transform {
            Transform::Crop(x, y, w, h) => cropped(out, x, y, w, h),
            Transform::Rotate(quarters) => rotated(out, quarters),
            Transform::Mirror(axis) => mirrored(out, axis),
        };
    }
    Ok(out)
}

/// The width and height an AVIF file is shown at, from its container.
pub(crate) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let file = File::read(bytes).ok()?;
    let mut size = file.size(file.primary).ok()?;
    for transform in file.transforms(file.primary) {
        match transform {
            Transform::Crop(_, _, w, h) => size = (w, h),
            Transform::Rotate(q) if q % 2 == 1 => size = (size.1, size.0),
            _ => {}
        }
    }
    Some(size)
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

// --- The container ---

/// A box's type and its contents.
type IsoBox<'a> = ([u8; 4], &'a [u8]);

/// The boxes in `data`, in order.
fn boxes(mut data: &[u8]) -> Result<Vec<IsoBox<'_>>, String> {
    let mut out = Vec::new();
    while data.len() >= 8 {
        let size32 = u32::from_be_bytes(data[..4].try_into().unwrap()) as u64;
        let kind: [u8; 4] = data[4..8].try_into().unwrap();
        let (header, size) = match size32 {
            0 => (8, data.len() as u64),
            1 => {
                let large = data
                    .get(8..16)
                    .ok_or("a box is cut short")?
                    .try_into()
                    .unwrap();
                (16, u64::from_be_bytes(large))
            }
            n => (8, n),
        };
        if size < header as u64 || size > data.len() as u64 {
            return Err("a box is longer than the file".into());
        }
        out.push((kind, &data[header..size as usize]));
        data = &data[size as usize..];
    }
    Ok(out)
}

/// Big-endian fields read one after another.
struct Fields<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Fields<'a> {
    fn new(data: &'a [u8]) -> Self {
        Fields { data, at: 0 }
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let out = self
            .data
            .get(self.at..self.at + n)
            .ok_or_else(|| "a box is cut short".to_string())?;
        self.at += n;
        Ok(out)
    }

    /// An unsigned number of `n` bytes (0 to 8).
    fn uint(&mut self, n: usize) -> Result<u64, String> {
        Ok(self
            .bytes(n)?
            .iter()
            .fold(0, |v, b| (v << 8) | u64::from(*b)))
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.uint(1)? as u8)
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(self.uint(2)? as u16)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(self.uint(4)? as u32)
    }

    /// A full box's version, and its flags.
    fn full(&mut self) -> Result<(u8, u32), String> {
        let v = self.u32()?;
        Ok(((v >> 24) as u8, v & 0x00FF_FFFF))
    }

    fn rest(&self) -> &'a [u8] {
        &self.data[self.at.min(self.data.len())..]
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Av01,
    Grid,
}

struct Item {
    kind: Kind,
}

/// Where an item's bytes are: in the file, or in the `meta` box's own data (`idat`).
struct Extent {
    in_idat: bool,
    offset: u64,
    length: u64,
}

#[derive(Clone, Copy)]
enum Transform {
    /// The clean aperture, the part of the picture shown: `x, y, width, height`.
    Crop(u32, u32, u32, u32),
    /// Quarter turns, anticlockwise.
    Rotate(u8),
    /// 0: about the vertical axis (left and right swap), 1: about the horizontal one.
    Mirror(u8),
}

/// The matrix and range a picture's YUV values are read with, when the file says.
#[derive(Clone, Copy, Default)]
struct Colour {
    matrix: Option<u16>,
    full_range: Option<bool>,
}

struct File<'a> {
    bytes: &'a [u8],
    idat: &'a [u8],
    primary: u32,
    items: HashMap<u32, Option<Item>>,
    locations: HashMap<u32, Vec<Extent>>,
    /// The properties, in the order `ipco` holds them.
    properties: Vec<([u8; 4], &'a [u8])>,
    /// Each item's properties, by index into `properties`, in order.
    associations: HashMap<u32, Vec<usize>>,
    /// `(type, from, to)` references.
    references: Vec<([u8; 4], u32, Vec<u32>)>,
    alpha: Option<u32>,
    premultiplied: bool,
}

impl<'a> File<'a> {
    fn read(bytes: &'a [u8]) -> Result<File<'a>, String> {
        let top = boxes(bytes)?;
        let meta = top
            .iter()
            .find(|(k, _)| k == b"meta")
            .ok_or("an ISO media file with no meta box")?
            .1;
        let meta = boxes(meta.get(4..).ok_or("a meta box is cut short")?)?;
        let mut file = File {
            bytes,
            idat: &[],
            primary: 0,
            items: HashMap::new(),
            locations: HashMap::new(),
            properties: Vec::new(),
            associations: HashMap::new(),
            references: Vec::new(),
            alpha: None,
            premultiplied: false,
        };
        for (kind, body) in &meta {
            let mut f = Fields::new(body);
            match kind {
                b"pitm" => {
                    let (v, _) = f.full()?;
                    file.primary = if v == 0 {
                        u32::from(f.u16()?)
                    } else {
                        f.u32()?
                    };
                }
                b"idat" => file.idat = body,
                b"iinf" => {
                    let (v, _) = f.full()?;
                    let _count = if v == 0 {
                        u32::from(f.u16()?)
                    } else {
                        f.u32()?
                    };
                    for (kind, infe) in boxes(f.rest())? {
                        if &kind != b"infe" {
                            continue;
                        }
                        let mut g = Fields::new(infe);
                        let (v, _) = g.full()?;
                        if v < 2 {
                            continue;
                        }
                        let id = if v == 2 {
                            u32::from(g.u16()?)
                        } else {
                            g.u32()?
                        };
                        let _protection = g.u16()?;
                        let item = match g.bytes(4)? {
                            b"av01" => Some(Item { kind: Kind::Av01 }),
                            b"grid" => Some(Item { kind: Kind::Grid }),
                            _ => None,
                        };
                        file.items.insert(id, item);
                    }
                }
                b"iloc" => file.locations = locations(body)?,
                b"iref" => {
                    let (v, _) = f.full()?;
                    for (kind, reference) in boxes(f.rest())? {
                        let mut g = Fields::new(reference);
                        let id = |g: &mut Fields| -> Result<u32, String> {
                            if v == 0 {
                                Ok(u32::from(g.u16()?))
                            } else {
                                g.u32()
                            }
                        };
                        let from = id(&mut g)?;
                        let count = g.u16()?;
                        let to = (0..count).map(|_| id(&mut g)).collect::<Result<_, _>>()?;
                        file.references.push((kind, from, to));
                    }
                }
                b"iprp" => {
                    for (kind, inner) in boxes(body)? {
                        match &kind {
                            b"ipco" => file.properties = boxes(inner)?,
                            b"ipma" => {
                                let mut g = Fields::new(inner);
                                let (v, flags) = g.full()?;
                                for _ in 0..g.u32()? {
                                    let id = if v < 1 { u32::from(g.u16()?) } else { g.u32()? };
                                    let n = g.u8()?;
                                    let mut list = Vec::new();
                                    for _ in 0..n {
                                        let index = if flags & 1 == 1 {
                                            usize::from(g.u16()? & 0x7FFF)
                                        } else {
                                            usize::from(g.u8()? & 0x7F)
                                        };
                                        if index > 0 {
                                            list.push(index - 1);
                                        }
                                    }
                                    file.associations.entry(id).or_default().extend(list);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        match file.items.get(&file.primary) {
            Some(Some(_)) => {}
            Some(None) => {
                return Err(
                    "this is a HEIF picture that is not AV1 (a HEIC): frus decodes \
                    AVIF only; convert it to AVIF, WebP, JPEG or PNG"
                        .into(),
                )
            }
            None => return Err("this AVIF has no primary picture (an animated AVIF?)".into()),
        }
        // The alpha: an auxiliary item of the primary whose type says alpha.
        file.alpha = file
            .references
            .iter()
            .filter(|(kind, _, to)| kind == b"auxl" && to.contains(&file.primary))
            .map(|(_, from, _)| *from)
            .find(|id| {
                file.property(*id, b"auxC").is_some_and(|aux| {
                    let urn = aux.get(4..).unwrap_or_default();
                    urn.starts_with(b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha")
                        || urn.starts_with(b"urn:mpeg:hevc:2015:auxid:1")
                })
            })
            .filter(|id| matches!(file.items.get(id), Some(Some(_))));
        file.premultiplied = file.references.iter().any(|(kind, from, to)| {
            kind == b"prem" && *from == file.primary && file.alpha.is_some_and(|a| to.contains(&a))
        });
        Ok(file)
    }

    fn item(&self, id: u32) -> Result<&Item, String> {
        self.items
            .get(&id)
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("item {id} is not an AV1 picture"))
    }

    /// The first property of `kind` associated with `id`.
    fn property(&self, id: u32, kind: &[u8; 4]) -> Option<&'a [u8]> {
        self.associations
            .get(&id)?
            .iter()
            .filter_map(|&i| self.properties.get(i))
            .find(|(k, _)| k == kind)
            .map(|(_, body)| *body)
    }

    fn size(&self, id: u32) -> Result<(u32, u32), String> {
        let ispe = self
            .property(id, b"ispe")
            .ok_or("an AVIF picture with no size")?;
        let mut f = Fields::new(ispe);
        f.full()?;
        Ok((f.u32()?, f.u32()?))
    }

    /// The configuration OBUs an AV1 item's `av1C` property carries, put before its data.
    fn config(&self, id: u32) -> &'a [u8] {
        self.property(id, b"av1C")
            .and_then(|c| c.get(4..))
            .unwrap_or_default()
    }

    fn colour(&self, id: u32) -> Colour {
        let Some(colr) = self.property(id, b"colr") else {
            return Colour::default();
        };
        let mut f = Fields::new(colr);
        match f.bytes(4) {
            Ok(b"nclx") => {
                let _primaries = f.u16();
                let _transfer = f.u16();
                let matrix = f.u16().ok();
                let full = f.u8().ok().map(|b| b & 0x80 != 0);
                Colour {
                    matrix,
                    full_range: full,
                }
            }
            _ => Colour::default(),
        }
    }

    /// The crop, rotation and mirroring of `id`, in the order its properties give them (the
    /// format puts the crop first).
    fn transforms(&self, id: u32) -> Vec<Transform> {
        let Some(list) = self.associations.get(&id) else {
            return Vec::new();
        };
        list.iter()
            .filter_map(|&i| self.properties.get(i))
            .filter_map(|(kind, body)| match kind {
                b"clap" => self.clean_aperture(id, body),
                b"irot" => Some(Transform::Rotate(body.first()? & 3)),
                b"imir" => Some(Transform::Mirror(body.first()? & 1)),
                _ => None,
            })
            .collect()
    }

    /// The crop a `clap` box asks for, as libavif reads it: a size, and an offset of its
    /// centre from the picture's. `None`, and the whole picture shown, when the crop is not
    /// a whole number of pixels or does not fit.
    fn clean_aperture(&self, id: u32, body: &[u8]) -> Option<Transform> {
        let (w, h) = self.size(id).ok()?;
        let mut f = Fields::new(body);
        let mut fraction = || -> Option<(i64, i64)> {
            let n = i64::from(f.u32().ok()? as i32);
            let d = i64::from(f.u32().ok()? as i32);
            (d > 0).then_some((n, d))
        };
        let (width, height, x_off, y_off) = (fraction()?, fraction()?, fraction()?, fraction()?);
        // A whole number `n / d`, or `None`.
        let whole = |n: i64, d: i64| (n % d == 0).then(|| n / d);
        let crop_w = whole(width.0, width.1)?;
        let crop_h = whole(height.0, height.1)?;
        // The left edge: half the picture, plus the offset, less half the crop, all over
        // `2 * d` to stay in whole numbers.
        let x = whole(
            i64::from(w) * x_off.1 + 2 * x_off.0 - crop_w * x_off.1,
            2 * x_off.1,
        )?;
        let y = whole(
            i64::from(h) * y_off.1 + 2 * y_off.0 - crop_h * y_off.1,
            2 * y_off.1,
        )?;
        let fits = x >= 0
            && y >= 0
            && crop_w > 0
            && crop_h > 0
            && x + crop_w <= i64::from(w)
            && y + crop_h <= i64::from(h);
        fits.then_some(Transform::Crop(
            x as u32,
            y as u32,
            crop_w as u32,
            crop_h as u32,
        ))
    }

    /// An item's bytes, its extents joined.
    fn data(&self, id: u32) -> Result<Vec<u8>, String> {
        let extents = self
            .locations
            .get(&id)
            .ok_or_else(|| format!("item {id} has no location"))?;
        let mut out = Vec::new();
        for extent in extents {
            let source = if extent.in_idat {
                self.idat
            } else {
                self.bytes
            };
            let start = usize::try_from(extent.offset).map_err(|_| "an offset past the file")?;
            let end = if extent.length == 0 {
                source.len()
            } else {
                start.saturating_add(extent.length as usize)
            };
            out.extend_from_slice(
                source
                    .get(start..end)
                    .ok_or("an item past the file's end")?,
            );
        }
        Ok(out)
    }

    /// A grid: its tiles, each decoded by `tile`, laid row by row and cut to the grid's size.
    fn grid(
        &self,
        id: u32,
        width: u32,
        height: u32,
        tile: impl Fn(&[u8], &[u8]) -> Result<Rgba, String>,
    ) -> Result<Rgba, String> {
        let descriptor = self.data(id)?;
        let mut f = Fields::new(&descriptor);
        let _version = f.u8()?;
        let flags = f.u8()?;
        let rows = usize::from(f.u8()?) + 1;
        let columns = usize::from(f.u8()?) + 1;
        let tiles = self
            .references
            .iter()
            .find(|(kind, from, _)| kind == b"dimg" && *from == id)
            .map(|(_, _, to)| to.clone())
            .ok_or("an AVIF grid with no tiles")?;
        if tiles.len() != rows * columns {
            return Err("an AVIF grid whose tiles do not fill it".into());
        }
        let _ = flags;
        let mut out = Rgba {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        };
        for (k, tile_id) in tiles.iter().enumerate() {
            let piece = tile(&self.data(*tile_id)?, self.config(*tile_id))?;
            let (x0, y0) = (
                (k % columns) as u32 * piece.width,
                (k / columns) as u32 * piece.height,
            );
            for y in 0..piece.height {
                let oy = y0 + y;
                if oy >= height {
                    break;
                }
                let w = piece.width.min(width.saturating_sub(x0)) as usize;
                if w == 0 {
                    continue;
                }
                let src = (y * piece.width) as usize * 4;
                let dst = (oy * width + x0) as usize * 4;
                out.pixels[dst..dst + w * 4].copy_from_slice(&piece.pixels[src..src + w * 4]);
            }
        }
        Ok(out)
    }
}

/// The `iloc` box: every item's extents.
fn locations(body: &[u8]) -> Result<HashMap<u32, Vec<Extent>>, String> {
    let mut f = Fields::new(body);
    let (v, _) = f.full()?;
    let sizes = f.u16()?;
    let (offset_size, length_size, base_size) = (
        usize::from(sizes >> 12),
        usize::from((sizes >> 8) & 15),
        usize::from((sizes >> 4) & 15),
    );
    let index_size = if v >= 1 { usize::from(sizes & 15) } else { 0 };
    let count = if v < 2 { u32::from(f.u16()?) } else { f.u32()? };
    let mut out = HashMap::new();
    for _ in 0..count {
        let id = if v < 2 { u32::from(f.u16()?) } else { f.u32()? };
        let method = if v >= 1 { f.u16()? & 15 } else { 0 };
        let _reference = f.u16()?;
        let base = f.uint(base_size)?;
        let extents = f.u16()?;
        let mut list = Vec::new();
        for _ in 0..extents {
            if index_size > 0 {
                f.uint(index_size)?;
            }
            let offset = f.uint(offset_size)?;
            let length = f.uint(length_size)?;
            list.push(Extent {
                in_idat: method == 1,
                offset: base + offset,
                length,
            });
        }
        if method <= 1 {
            out.insert(id, list);
        }
    }
    Ok(out)
}

// --- AV1 ---

/// One decoded AV1 picture's planes, each sample widened to 16 bits.
struct Planes {
    width: u32,
    height: u32,
    depth: u32,
    /// Chroma subsampling, horizontal and vertical, as shifts; `None` for monochrome.
    chroma: Option<(u32, u32)>,
    y: Vec<u16>,
    u: Vec<u16>,
    v: Vec<u16>,
    chroma_width: usize,
    matrix: u16,
    full_range: bool,
}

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
    let (matrix, full_range) = picture
        .seq_hdr
        .map(|h| unsafe { (h.as_ref().mtrx as u16, h.as_ref().color_range != 0) })
        .unwrap_or((2, false));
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
        matrix,
        full_range,
    }
}

impl Planes {
    /// The picture in RGBA8, opaque, with the matrix and range `colour` gives or, failing
    /// that, the AV1 stream's own.
    fn to_rgba(&self, colour: Colour) -> Rgba {
        let matrix = colour.matrix.unwrap_or(self.matrix);
        let full = colour.full_range.unwrap_or(self.full_range);
        let max = ((1u32 << self.depth) - 1) as f32;
        let scale = (1u32 << self.depth.saturating_sub(8)) as f32;
        let luma = |y: u16| -> f32 {
            if full {
                f32::from(y) / max
            } else {
                (f32::from(y) - 16.0 * scale) / (219.0 * scale)
            }
        };
        let chroma = |c: u16| -> f32 {
            if full {
                (f32::from(c) - (max + 1.0) / 2.0) / max
            } else {
                (f32::from(c) - 128.0 * scale) / (224.0 * scale)
            }
        };
        // The luma weights of red and blue.
        let (kr, kb) = match matrix {
            1 => (0.2126, 0.0722),
            4 => (0.30, 0.11),
            7 => (0.212, 0.087),
            9 | 10 => (0.2627, 0.0593),
            _ => (0.299, 0.114),
        };
        let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let (w, h) = (self.width as usize, self.height as usize);
        let mut pixels = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let ly = luma(self.y[y * w + x]);
                let rgb = match self.chroma {
                    None => [ly, ly, ly],
                    Some((sx, sy)) => {
                        let k = (y >> sy) * self.chroma_width + (x >> sx);
                        let (u, v) = (self.u[k], self.v[k]);
                        match matrix {
                            // Identity: the planes are green, blue and red.
                            0 => [luma(v), ly, luma(u)],
                            // YCgCo.
                            8 => {
                                let (cg, co) = (chroma(u), chroma(v));
                                let t = ly - cg;
                                [t + co, ly + cg, t - co]
                            }
                            _ => {
                                let (cb, cr) = (chroma(u), chroma(v));
                                let r = ly + (2.0 - 2.0 * kr) * cr;
                                let b = ly + (2.0 - 2.0 * kb) * cb;
                                let g = (ly - kr * r - kb * b) / (1.0 - kr - kb);
                                [r, g, b]
                            }
                        }
                    }
                };
                pixels.extend_from_slice(&[to8(rgb[0]), to8(rgb[1]), to8(rgb[2]), 255]);
            }
        }
        Rgba {
            width: self.width,
            height: self.height,
            pixels,
        }
    }

    /// The picture's luma as an alpha plane, in the red channel of an RGBA picture.
    fn to_alpha(&self, colour: Colour) -> Rgba {
        let full = colour.full_range.unwrap_or(self.full_range);
        let max = ((1u32 << self.depth) - 1) as f32;
        let scale = (1u32 << self.depth.saturating_sub(8)) as f32;
        let pixels = self
            .y
            .iter()
            .flat_map(|&a| {
                let a = if full {
                    f32::from(a) / max
                } else {
                    (f32::from(a) - 16.0 * scale) / (219.0 * scale)
                };
                let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
                [a, a, a, 255]
            })
            .collect();
        Rgba {
            width: self.width,
            height: self.height,
            pixels,
        }
    }
}

// --- Crop, rotation and mirroring ---

/// The `w` by `h` part of `image` whose top-left corner is at `(x, y)`.
fn cropped(image: Rgba, x: u32, y: u32, w: u32, h: u32) -> Rgba {
    let stride = image.width as usize * 4;
    let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
    for row in y as usize..(y + h) as usize {
        let start = row * stride + x as usize * 4;
        pixels.extend_from_slice(&image.pixels[start..start + w as usize * 4]);
    }
    Rgba {
        width: w,
        height: h,
        pixels,
    }
}

/// `image` turned anticlockwise by `quarters` quarter turns.
fn rotated(image: Rgba, quarters: u8) -> Rgba {
    let (w, h) = (image.width as usize, image.height as usize);
    let at = |x: usize, y: usize| &image.pixels[(y * w + x) * 4..(y * w + x) * 4 + 4];
    match quarters % 4 {
        0 => image,
        2 => {
            let mut pixels = Vec::with_capacity(image.pixels.len());
            for y in (0..h).rev() {
                for x in (0..w).rev() {
                    pixels.extend_from_slice(at(x, y));
                }
            }
            Rgba { pixels, ..image }
        }
        q => {
            // A quarter anticlockwise: the new picture's row `y` is the old column
            // `w - 1 - y`, read down; three quarters: the old column `y`, read up.
            let mut pixels = Vec::with_capacity(image.pixels.len());
            for ny in 0..w {
                for nx in 0..h {
                    let (x, y) = if q == 1 {
                        (w - 1 - ny, nx)
                    } else {
                        (ny, h - 1 - nx)
                    };
                    pixels.extend_from_slice(at(x, y));
                }
            }
            Rgba {
                width: image.height,
                height: image.width,
                pixels,
            }
        }
    }
}

/// `image` mirrored: about its vertical axis (`0`, left and right swapped) or its
/// horizontal one (`1`, top and bottom).
fn mirrored(image: Rgba, axis: u8) -> Rgba {
    let (w, h) = (image.width as usize, image.height as usize);
    let mut pixels = Vec::with_capacity(image.pixels.len());
    for y in 0..h {
        let sy = if axis == 1 { h - 1 - y } else { y };
        for x in 0..w {
            let sx = if axis == 0 { w - 1 - x } else { x };
            let k = (sy * w + sx) * 4;
            pixels.extend_from_slice(&image.pixels[k..k + 4]);
        }
    }
    Rgba { pixels, ..image }
}

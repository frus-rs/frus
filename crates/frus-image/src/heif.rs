// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The HEIF container, which an AVIF and a HEIC share: the items, where their bytes are, and how
//! the picture is cropped, turned and mirrored. What an item is compressed with is not read here.

// Without the AVIF decoder, its tiles are not asked for.
#![cfg_attr(not(avif), allow(dead_code))]

use std::collections::HashMap;

/// The decoded picture, RGBA8 and straight alpha.
pub(crate) struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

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
pub(crate) struct Fields<'a> {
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
pub(crate) enum Kind {
    Av01,
    Hevc,
    Grid,
}

pub(crate) struct Item {
    pub kind: Kind,
}

/// Where an item's bytes are: in the file, or in the `meta` box's own data (`idat`).
pub(crate) struct Extent {
    in_idat: bool,
    offset: u64,
    length: u64,
}

#[derive(Clone, Copy)]
pub(crate) enum Transform {
    /// The clean aperture, the part of the picture shown: `x, y, width, height`.
    Crop(u32, u32, u32, u32),
    /// Quarter turns, anticlockwise.
    Rotate(u8),
    /// 0: about the vertical axis (left and right swap), 1: about the horizontal one.
    Mirror(u8),
}

/// The matrix and range a picture's YUV values are read with, when the file says.
#[derive(Clone, Copy, Default)]
pub(crate) struct Colour {
    /// The number of its primaries; 2 says nothing, and is `None`.
    pub primaries: Option<u16>,
    /// How its values stand for light: 16 is PQ and 18 HLG.
    pub transfer: Option<u16>,
    pub matrix: Option<u16>,
    pub full_range: Option<bool>,
}

pub(crate) struct File<'a> {
    bytes: &'a [u8],
    idat: &'a [u8],
    pub primary: u32,
    pub items: HashMap<u32, Option<Item>>,
    locations: HashMap<u32, Vec<Extent>>,
    /// The properties, in the order `ipco` holds them.
    properties: Vec<([u8; 4], &'a [u8])>,
    /// Each item's properties, by index into `properties`, in order.
    associations: HashMap<u32, Vec<usize>>,
    /// `(type, from, to)` references.
    references: Vec<([u8; 4], u32, Vec<u32>)>,
    pub alpha: Option<u32>,
    pub premultiplied: bool,
}

impl<'a> File<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<File<'a>, String> {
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
                            b"hvc1" => Some(Item { kind: Kind::Hevc }),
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

    pub fn item(&self, id: u32) -> Result<&Item, String> {
        self.items
            .get(&id)
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("item {id} is not a picture"))
    }

    /// The first property of `kind` associated with `id`.
    pub fn property(&self, id: u32, kind: &[u8; 4]) -> Option<&'a [u8]> {
        self.associations
            .get(&id)?
            .iter()
            .filter_map(|&i| self.properties.get(i))
            .find(|(k, _)| k == kind)
            .map(|(_, body)| *body)
    }

    pub fn size(&self, id: u32) -> Result<(u32, u32), String> {
        let ispe = self.property(id, b"ispe").ok_or("a picture with no size")?;
        let mut f = Fields::new(ispe);
        f.full()?;
        Ok((f.u32()?, f.u32()?))
    }

    /// The configuration OBUs an AV1 item's `av1C` property carries, put before its data.
    pub fn config(&self, id: u32) -> &'a [u8] {
        self.property(id, b"av1C")
            .and_then(|c| c.get(4..))
            .unwrap_or_default()
    }

    /// The `colr` properties of `id`, by their kind: a picture may have its numbers and an ICC
    /// profile.
    fn colours(&self, id: u32) -> impl Iterator<Item = (&'a [u8], &'a [u8])> + '_ {
        let list = self.associations.get(&id).into_iter().flatten();
        list.filter_map(|&i| self.properties.get(i))
            .filter(|(kind, _)| kind == b"colr")
            .filter_map(|(_, body)| body.split_at_checked(4))
    }

    pub fn colour(&self, id: u32) -> Colour {
        let Some((_, said)) = self.colours(id).find(|(kind, _)| kind == b"nclx") else {
            return Colour::default();
        };
        let mut f = Fields::new(said);
        let mut number = || f.u16().ok().filter(|n| *n != 2);
        let (primaries, transfer, matrix) = (number(), number(), number());
        Colour {
            primaries,
            transfer,
            matrix,
            full_range: f.u8().ok().map(|b| b & 0x80 != 0),
        }
    }

    /// The ICC profile of `id`'s colours.
    pub fn profile(&self, id: u32) -> Option<&'a [u8]> {
        self.colours(id)
            .find(|(kind, _)| matches!(*kind, b"prof" | b"rICC"))
            .map(|(_, profile)| profile)
    }

    /// The size of the picture as it is shown: cropped and turned.
    pub fn upright_size(&self) -> Result<(u32, u32), String> {
        let mut size = self.size(self.primary)?;
        for transform in self.transforms(self.primary) {
            match transform {
                Transform::Crop(_, _, w, h) => size = (w, h),
                Transform::Rotate(q) if q % 2 == 1 => size = (size.1, size.0),
                _ => {}
            }
        }
        Ok(size)
    }

    /// The crop, rotation and mirroring of `id`, in the order its properties give them (the
    /// format puts the crop first).
    pub fn transforms(&self, id: u32) -> Vec<Transform> {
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
    pub fn data(&self, id: u32) -> Result<Vec<u8>, String> {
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

    /// A grid's tiles, row by row, and how many there are in a row.
    pub fn tiles(&self, id: u32) -> Result<(usize, &[u32]), String> {
        let descriptor = self.data(id)?;
        let mut f = Fields::new(&descriptor);
        let (_version, _flags) = (f.u8()?, f.u8()?);
        let rows = usize::from(f.u8()?) + 1;
        let columns = usize::from(f.u8()?) + 1;
        let (_, _, tiles) = self
            .references
            .iter()
            .find(|(kind, from, _)| kind == b"dimg" && *from == id)
            .ok_or("a grid with no tiles")?;
        if tiles.len() != rows * columns {
            return Err("a grid whose tiles do not fill it".into());
        }
        Ok((columns, tiles))
    }

    /// A grid: its tiles, each decoded by `tile`, laid row by row and cut to the grid's size.
    pub fn grid(
        &self,
        id: u32,
        width: u32,
        height: u32,
        tile: impl Fn(&[u8], &[u8]) -> Result<Rgba, String>,
    ) -> Result<Rgba, String> {
        let (columns, tiles) = self.tiles(id)?;
        let pieces = tiles
            .iter()
            .map(|id| tile(&self.data(*id)?, self.config(*id)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Rgba::assembled(width, height, columns, &pieces))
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

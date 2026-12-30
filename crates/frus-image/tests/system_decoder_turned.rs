// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A system that leaves a photograph lying, as Android's does (milestone 1044): it is turned here
//! as the file says. The decoder is one for the whole program, so this is a program of its own.

use frus_core::{DecodeSize, ImageData};
use frus_image::{decode, decode_at, dimensions, set_system_decoder, SystemDecoder};

fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32 + 8).to_be_bytes().to_vec();
    out.extend(kind);
    out.extend(body);
    out
}

/// The container of a HEIC of 40 by 20 with these properties, and no pixels. Its last byte is
/// what the system says of it: 1, that it turned it already.
fn heic(turns: &[Vec<u8>], turned: bool) -> Vec<u8> {
    let mut size = vec![0; 4];
    size.extend(40u32.to_be_bytes());
    size.extend(20u32.to_be_bytes());
    let mut properties = boxed(b"ispe", &size);
    // One item, the first, whose properties are all of them in order.
    let mut held = vec![0, 0, 0, 0, 0, 0, 0, 1, 0, 1, turns.len() as u8 + 1, 1];
    for (at, turn) in turns.iter().enumerate() {
        properties.extend(turn);
        held.push(at as u8 + 2);
    }
    let mut both = boxed(b"ipco", &properties);
    both.extend(boxed(b"ipma", &held));
    let mut meta = vec![0; 4];
    meta.extend(boxed(b"pitm", &[0, 0, 0, 0, 0, 1]));
    meta.extend(boxed(b"iprp", &both));
    let mut file = boxed(b"ftyp", b"heic\0\0\0\0mif1heic");
    file.extend(boxed(b"meta", &meta));
    file.extend(boxed(b"mdat", &[turned.into()]));
    file
}

const COLOURS: [[u8; 4]; 4] = [
    [255, 0, 0, 255],
    [0, 255, 0, 255],
    [0, 0, 255, 255],
    [255, 255, 255, 255],
];

fn given(bytes: &[u8]) -> Option<(u32, u32)> {
    Some(match bytes.last() {
        Some(1) => (20, 40),
        _ => (40, 20),
    })
}

/// Red and green over blue and white, at half the size when that is enough.
fn read(bytes: &[u8], size: DecodeSize) -> Option<ImageData> {
    let (width, height) = given(bytes)?;
    let half = size.target(width, height).0 * 2 <= width;
    let (width, height) = if half {
        (width / 2, height / 2)
    } else {
        (width, height)
    };
    let pixels = (0..width * height).flat_map(|i| {
        let right = i % width >= width / 2;
        let below = i / width >= height / 2;
        COLOURS[usize::from(right) + 2 * usize::from(below)]
    });
    Some(ImageData::from_rgba(width, height, pixels.collect()))
}

/// The colour of each quarter, by its place in `COLOURS`.
fn quarters(picture: &ImageData) -> [usize; 4] {
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    [(1, 1), (3, 1), (1, 3), (3, 3)].map(|(x, y)| {
        let at = (y * height / 4 * width + x * width / 4) * 4;
        let found = &picture.rgba()[at..at + 4];
        // Made smaller, a colour takes a little of its neighbour's.
        let near = |colour: &[u8; 4]| found.iter().zip(colour).all(|(a, b)| a.abs_diff(*b) < 64);
        COLOURS.iter().position(near).unwrap()
    })
}

#[test]
fn a_photograph_the_system_leaves_lying_is_turned() {
    set_system_decoder(SystemDecoder {
        upright: false,
        dimensions: given,
        decode: read,
    });
    let turn = |quarters: u8| boxed(b"irot", &[quarters]);
    let mirror = |axis: u8| boxed(b"imir", &[axis]);
    let lying = (40, 20);
    let standing = (20, 40);
    for (turns, size, colours) in [
        (vec![], lying, [0, 1, 2, 3]),
        // Anticlockwise: what was at the right is at the top.
        (vec![turn(1)], standing, [1, 3, 0, 2]),
        (vec![turn(2)], lying, [3, 2, 1, 0]),
        (vec![turn(3)], standing, [2, 0, 3, 1]),
        (vec![mirror(0)], lying, [1, 0, 3, 2]),
        (vec![mirror(1)], lying, [2, 3, 0, 1]),
        // In the file's order.
        (vec![turn(1), mirror(0)], standing, [3, 1, 2, 0]),
    ] {
        let photo = heic(&turns, false);
        assert_eq!(dimensions(&photo), Some(size), "{turns:?}");
        let whole = decode(&photo).unwrap();
        assert_eq!((whole.width(), whole.height()), size, "{turns:?}");
        assert_eq!(quarters(&whole), colours, "{turns:?}");
        // The width asked for is that of the picture upright.
        let small = decode_at(&photo, DecodeSize::new(Some(8), None)).unwrap();
        let share = (8, 8 * size.1 / size.0);
        assert_eq!((small.width(), small.height()), share, "{turns:?}");
        assert_eq!(quarters(&small), colours, "{turns:?}");
        let most = decode_at(&photo, DecodeSize::new(Some(size.0 - 1), None)).unwrap();
        assert_eq!(most.width(), size.0 - 1, "{turns:?}");
    }

    // Turned already, whatever was announced: left as it is.
    let photo = heic(&[turn(1)], true);
    assert_eq!(dimensions(&photo), Some(standing));
    assert_eq!(quarters(&decode(&photo).unwrap()), [0, 1, 2, 3]);
}

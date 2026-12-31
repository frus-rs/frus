// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **HDR pictures on a screen that is not** (milestone 1054): the light their values stand for, PQ's
//! or HLG's, brought to sRGB. Up to 60 % of white it is kept as it is; what is brighter, up to the
//! sun, is held in what is left, and keeps its hue.

use std::sync::OnceLock;

/// The light of a white page, in candelas a square metre (ITU-R BT.2408): sRGB's white.
const WHITE: f32 = 203.0;
/// Where the light starts being held, white being 1.
const KNEE: f32 = 0.6;
/// The steps of the tables: as many as 12 bits have.
const STEPS: usize = 4096;

/// How the values of an HDR picture are read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hdr {
    light: &'static [f32],
    /// HLG's values are what the camera saw; what a screen shows of it depends on its luminance.
    scene: bool,
    /// Its primaries to sRGB's.
    gamut: [[f32; 3]; 3],
}

fn table(slot: &'static OnceLock<Vec<f32>>, value: impl Fn(f32) -> f32) -> &'static [f32] {
    slot.get_or_init(|| {
        let last = (STEPS - 1) as f32;
        (0..STEPS).map(|i| value(i as f32 / last)).collect()
    })
}

fn at(table: &[f32], v: f32) -> f32 {
    table[(v.clamp(0.0, 1.0) * (STEPS - 1) as f32).round() as usize]
}

/// PQ (SMPTE ST 2084), white being 1.
fn pq(v: f32) -> f32 {
    let p = v.powf(32.0 / 2523.0);
    let light = ((p - 0.835_937_5).max(0.0) / (18.851_563 - 18.6875 * p)).powf(8192.0 / 1305.0);
    light * 10_000.0 / WHITE
}

/// HLG (ARIB STD-B67): the light of the scene, its brightest being 1.
fn hlg(v: f32) -> f32 {
    if v <= 0.5 {
        v * v / 3.0
    } else {
        (((v - 0.559_910_7) / 0.178_832_77).exp() + 0.284_668_92) / 12.0
    }
}

/// sRGB's curve, over the square root of the light: the dark has more of the steps.
fn srgb(root: f32) -> f32 {
    let v = root * root;
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn held(light: f32) -> f32 {
    if light <= KNEE {
        light
    } else {
        let room = 1.0 - KNEE;
        KNEE + room * (1.0 - (-(light - KNEE) / room).exp())
    }
}

impl Hdr {
    /// For the numbers of a file (ITU-T H.273): `None` when its transfer is not PQ (16) nor
    /// HLG (18). Primaries that are not said are BT.2020's, as almost all such pictures' are.
    pub fn of(transfer: Option<u16>, primaries: Option<u16>) -> Option<Self> {
        static PQ: OnceLock<Vec<f32>> = OnceLock::new();
        static HLG: OnceLock<Vec<f32>> = OnceLock::new();
        let (light, scene) = match transfer? {
            16 => (table(&PQ, pq), false),
            18 => (table(&HLG, hlg), true),
            _ => return None,
        };
        let gamut = match primaries {
            Some(1) => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            Some(12) => [
                [1.224_940_2, -0.224_940_2, 0.0],
                [-0.042_056_9, 1.042_056_9, 0.0],
                [-0.019_637_6, -0.078_636_1, 1.098_273_7],
            ],
            _ => [
                [1.660_491, -0.587_641_1, -0.072_849_9],
                [-0.124_550_5, 1.132_899_9, -0.008_349_4],
                [-0.018_150_8, -0.100_578_9, 1.118_729_7],
            ],
        };
        Some(Self {
            light,
            scene,
            gamut,
        })
    }

    /// One colour, its values from 0 to 1, in sRGB.
    pub fn to_srgb(self, rgb: [f32; 3]) -> [u8; 3] {
        static SRGB: OnceLock<Vec<f32>> = OnceLock::new();
        let mut light = rgb.map(|v| at(self.light, v));
        if self.scene {
            // The curve of a screen of 1000 candelas (BT.2100).
            let seen = 0.2627 * light[0] + 0.678 * light[1] + 0.0593 * light[2];
            let gain = seen.powf(0.2) * 1000.0 / WHITE;
            light = light.map(|v| v * gain);
        }
        let own = self.gamut.map(|row| {
            let sum: f32 = row.iter().zip(light).map(|(k, v)| k * v).sum();
            sum.max(0.0)
        });
        let most = own[0].max(own[1]).max(own[2]);
        let gain = if most > KNEE { held(most) / most } else { 1.0 };
        let curve = table(&SRGB, srgb);
        own.map(|v| (at(curve, (v * gain).sqrt()) * 255.0).round() as u8)
    }
}

/// Brings the RGBA `pixels` of an HDR picture to sRGB, for a decoder of the system that leaves them
/// as the file has them. `transfer` and `primaries` are the file's numbers (ITU-T H.273); `false`,
/// and nothing changed, when they are not an HDR picture's: PQ (16) or HLG (18).
pub fn hdr_to_srgb(pixels: &mut [u8], transfer: u16, primaries: u16) -> bool {
    let Some(hdr) = Hdr::of(Some(transfer), Some(primaries)) else {
        return false;
    };
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let rgb = [pixel[0], pixel[1], pixel[2]].map(|v| f32::from(v) / 255.0);
        pixel[..3].copy_from_slice(&hdr.to_srgb(rgb));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values the standards give for a page's white and a grey card (BT.2408, table 1).
    #[test]
    fn light_is_read_as_the_standards_say() {
        assert!((pq(0.58) - 1.0).abs() < 0.02, "{}", pq(0.58));
        assert!((pq(0.38) * WHITE - 26.0).abs() < 1.0, "{}", pq(0.38));
        assert!((pq(1.0) * WHITE - 10_000.0).abs() < 20.0);
        assert_eq!(pq(0.0), 0.0);
        // HLG: three quarters are the white, on a screen of 1000 candelas.
        let seen = |v: f32| hlg(v).powf(1.2) * 1000.0;
        assert!((seen(0.75) - 203.0).abs() < 2.0, "{}", seen(0.75));
        assert!((seen(1.0) - 1000.0).abs() < 2.0);
        assert!((hlg(0.5) - hlg(0.500_1)).abs() < 0.001);
    }

    /// Greys stay grey and in order, from black to the brightest; a card is the grey it is in
    /// sRGB, and a page is nearly white.
    #[test]
    fn greys_stay_in_order() {
        for (transfer, card, page) in [(16, 0.38, 0.58), (18, 0.38, 0.75)] {
            let hdr = Hdr::of(Some(transfer), None).unwrap();
            let grey = |v: f32| {
                let [r, g, b] = hdr.to_srgb([v; 3]);
                assert!(r.abs_diff(g) < 2 && b.abs_diff(g) < 2, "{r} {g} {b}");
                g
            };
            let all: Vec<u8> = (0..=100).map(|i| grey(i as f32 / 100.0)).collect();
            assert!(all.is_sorted(), "{all:?}");
            assert_eq!(all[0], 0);
            assert!(all[100] > 252, "{all:?}");
            assert!((234..242).contains(&grey(page)), "{}", grey(page));
            assert!((95..112).contains(&grey(card)), "{}", grey(card));
        }
    }

    /// Bright and saturated, a colour keeps its hue; one that sRGB has not is its nearest.
    #[test]
    fn a_bright_colour_keeps_its_hue() {
        let hdr = Hdr::of(Some(16), Some(1)).unwrap();
        let [r, g, b] = hdr.to_srgb([0.8, 0.7, 0.0]);
        assert!(r > 250 && (150..190).contains(&g) && b == 0, "{r} {g} {b}");
        let wide = Hdr::of(Some(16), Some(9)).unwrap();
        assert_eq!(wide.to_srgb([0.0, 0.5, 0.0])[0], 0);
    }

    #[test]
    fn only_hdr_pictures_are_touched() {
        let mut pixels = [148, 148, 148, 7];
        assert!(!hdr_to_srgb(&mut pixels, 13, 9));
        assert_eq!(pixels, [148, 148, 148, 7]);
        assert!(hdr_to_srgb(&mut pixels, 16, 9));
        assert!(
            (234..242).contains(&pixels[0]) && pixels[3] == 7,
            "{pixels:?}"
        );
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`TextureCompression`]: the compressed textures this GPU reads (milestone 1067).

use std::sync::atomic::{AtomicU8, Ordering};

const BC: u8 = 1;
const ETC2: u8 = 2;
const ASTC: u8 = 4;
const ASTC_HDR: u8 = 8;
/// A device was opened: none of the others is an answer too.
const KNOWN: u8 = 128;

/// What the application's device reads, for [`texture_compression`].
static OPENED: AtomicU8 = AtomicU8::new(0);

/// **The compressed textures a GPU reads**, as they are: 4 to 8 times smaller in its memory than
/// four bytes a pixel, and with nothing to decode before the upload.
///
/// No family is everywhere. Desktop GPUs read BC, phones ETC2 and nearly always ASTC, and some
/// (Apple's, some drivers) several. An application that draws many textures of its own in a
/// `GpuPass`, such as map tiles or a scene's materials, keeps them in two or three formats and asks
/// which one to load:
///
/// ```
/// use frus_gpu::wgpu::{AstcBlock, AstcChannel, TextureFormat};
/// use frus_gpu::TextureCompression;
///
/// /// The best first, and one every GPU reads last.
/// const TILES: [TextureFormat; 4] = [
///     TextureFormat::Bc7RgbaUnormSrgb,
///     TextureFormat::Astc { block: AstcBlock::B4x4, channel: AstcChannel::UnormSrgb },
///     TextureFormat::Etc2Rgba8UnormSrgb,
///     TextureFormat::Rgba8UnormSrgb,
/// ];
///
/// let none = TextureCompression::default();
/// assert_eq!(none.first_of(&TILES), Some(TextureFormat::Rgba8UnormSrgb));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct TextureCompression {
    /// BC1 to BC7 (also called DXT, S3TC, RGTC and BPTC): desktop GPUs.
    pub bc: bool,
    /// ETC2 and EAC: phones, and Apple's own GPUs.
    pub etc2: bool,
    /// ASTC, its 8-bit profile: recent phones, and Apple's own GPUs.
    pub astc: bool,
    /// ASTC, its floating-point profile too. Never through WebGPU, which has no name for it yet.
    pub astc_hdr: bool,
}

impl TextureCompression {
    /// What `device` reads. frus's own is opened with every family its GPU has.
    pub fn of(device: &wgpu::Device) -> Self {
        Self::from_features(device.features())
    }

    fn from_features(features: wgpu::Features) -> Self {
        Self {
            bc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC),
            etc2: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ETC2),
            astc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC),
            astc_hdr: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC_HDR),
        }
    }

    fn features(self) -> wgpu::Features {
        let mut features = wgpu::Features::empty();
        features.set(wgpu::Features::TEXTURE_COMPRESSION_BC, self.bc);
        features.set(wgpu::Features::TEXTURE_COMPRESSION_ETC2, self.etc2);
        features.set(wgpu::Features::TEXTURE_COMPRESSION_ASTC, self.astc);
        features.set(wgpu::Features::TEXTURE_COMPRESSION_ASTC_HDR, self.astc_hdr);
        features
    }

    /// Whether a two-dimensional texture of `format` can be made and read. True of a format that
    /// is not compressed and that every GPU has, such as `Rgba8UnormSrgb`; false of one that needs
    /// something else from the device.
    pub fn supports(self, format: wgpu::TextureFormat) -> bool {
        self.features().contains(format.required_features())
    }

    /// The first of `formats` that [can be read](Self::supports): put the best first, and one that
    /// is not compressed last.
    pub fn first_of(self, formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
        formats
            .iter()
            .copied()
            .find(|format| self.supports(*format))
    }

    fn bits(self) -> u8 {
        [
            (self.bc, BC),
            (self.etc2, ETC2),
            (self.astc, ASTC),
            (self.astc_hdr, ASTC_HDR),
        ]
        .into_iter()
        .filter(|(has, _)| *has)
        .fold(KNOWN, |bits, (_, bit)| bits | bit)
    }

    fn from_bits(bits: u8) -> Option<Self> {
        (bits & KNOWN != 0).then_some(Self {
            bc: bits & BC != 0,
            etc2: bits & ETC2 != 0,
            astc: bits & ASTC != 0,
            astc_hdr: bits & ASTC_HDR != 0,
        })
    }
}

/// **The compressed textures the application's GPU reads**, from any thread: what a thread that
/// loads tiles asks before it chooses which file to fetch. `None` until the GPU is open, a moment
/// after the first window. Inside a `GpuPass`,
/// [`GpuPassContext::compression`](crate::GpuPassContext::compression) says it of the device in
/// hand.
///
/// ```
/// use frus_gpu::wgpu::TextureFormat;
///
/// let tiles = [TextureFormat::Bc7RgbaUnormSrgb, TextureFormat::Rgba8UnormSrgb];
/// let format = frus_gpu::texture_compression().and_then(|reads| reads.first_of(&tiles));
/// # let _ = format;
/// ```
pub fn texture_compression() -> Option<TextureCompression> {
    TextureCompression::from_bits(OPENED.load(Ordering::Relaxed))
}

/// The families `adapter` has, to open its device with. Asking for one costs nothing until a
/// texture of it is made.
pub(crate) fn wanted(adapter: &wgpu::Adapter) -> wgpu::Features {
    adapter.features()
        & (wgpu::Features::TEXTURE_COMPRESSION_BC
            | wgpu::Features::TEXTURE_COMPRESSION_BC_SLICED_3D
            | wgpu::Features::TEXTURE_COMPRESSION_ETC2
            | wgpu::Features::TEXTURE_COMPRESSION_ASTC
            | wgpu::Features::TEXTURE_COMPRESSION_ASTC_SLICED_3D
            | wgpu::Features::TEXTURE_COMPRESSION_ASTC_HDR)
}

/// The application's device is `device`.
pub(crate) fn opened(device: &wgpu::Device) {
    let reads = TextureCompression::of(device);
    OPENED.store(reads.bits(), Ordering::Relaxed);
    log::info!(
        "compressed textures: BC {}, ETC2 {}, ASTC {}{}",
        reads.bc,
        reads.etc2,
        reads.astc,
        if reads.astc_hdr { ", HDR too" } else { "" }
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::{AstcBlock, AstcChannel, TextureFormat as Format};

    const BLOCK: AstcBlock = AstcBlock::B4x4;

    fn astc(channel: AstcChannel) -> Format {
        let block = BLOCK;
        Format::Astc { block, channel }
    }

    #[test]
    fn the_first_that_can_be_read_is_chosen() {
        let formats = [
            Format::Bc7RgbaUnormSrgb,
            astc(AstcChannel::UnormSrgb),
            Format::Etc2Rgba8UnormSrgb,
            Format::Rgba8UnormSrgb,
        ];
        let desktop = TextureCompression {
            bc: true,
            ..Default::default()
        };
        let phone = TextureCompression {
            etc2: true,
            astc: true,
            ..Default::default()
        };
        let old_phone = TextureCompression {
            etc2: true,
            ..Default::default()
        };
        assert_eq!(desktop.first_of(&formats), Some(formats[0]));
        assert_eq!(phone.first_of(&formats), Some(formats[1]));
        assert_eq!(old_phone.first_of(&formats), Some(formats[2]));
        assert_eq!(old_phone.first_of(&formats[..2]), None);
        assert!(!phone.supports(astc(AstcChannel::Hdr)), "another profile");
        assert!(!desktop.supports(Format::R16Unorm), "needs something else");
    }

    #[test]
    fn what_is_known_is_kept_whole() {
        assert_eq!(TextureCompression::from_bits(0), None, "no device yet");
        for bits in 0..16u8 {
            let reads = TextureCompression::from_bits(KNOWN | bits).unwrap();
            assert_eq!(reads.bits(), KNOWN | bits);
            assert_eq!(TextureCompression::from_features(reads.features()), reads);
        }
    }
}

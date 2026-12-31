// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! HEIC pictures on **Linux** (milestone 1049): libheif, where the system has it, opened when the
//! first such picture is read. Nothing of it is linked or shipped: it is under the LGPL, and HEVC
//! under patents. Its HEVC decoder is often a package of its own.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use frus_widgets::{DecodeSize, ImageData};
use moxcms::{ColorProfile, Layout, TransformOptions};

type Ptr = *mut c_void;

/// `heif_error`, given by value.
#[repr(C)]
struct Outcome {
    code: c_int,
    detail: c_int,
    message: *const c_char,
}

impl Outcome {
    /// Nothing when it went well; else why not, for the log.
    fn ok(self) -> Option<()> {
        if self.code == 0 {
            return Some(());
        }
        // SAFETY: libheif's messages end with a NUL, and outlive the picture they are about.
        let message = (!self.message.is_null())
            .then(|| unsafe { CStr::from_ptr(self.message) }.to_string_lossy());
        log::debug!(
            "libheif does not read this picture: {} ({}, {})",
            message.unwrap_or_default(),
            self.code,
            self.detail,
        );
        None
    }
}

/// The start of `heif_decoding_options`, which libheif makes and may be longer.
#[repr(C)]
struct Options {
    version: u8,
    ignore_transformations: u8,
    progress: [*const c_void; 4],
    /// From version 2.
    eight_bits: u8,
}

const HEVC: c_int = 1;
const AV1: c_int = 4;
const RGB: c_int = 1;
const RGBA: c_int = 11;
const INTERLEAVED: c_int = 10;
const NCLX: u32 = u32::from_be_bytes(*b"nclx");
const DISPLAY_P3: c_int = 12;

/// `heif_color_profile_nclx`, as far as it is read.
#[repr(C)]
struct Nclx {
    version: u8,
    primaries: c_int,
    transfer: c_int,
}

macro_rules! functions {
    ($($name:ident($($argument:ty),*) $(-> $result:ty)?;)*) => {
        struct Api {
            $($name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
        }

        impl Api {
            /// # Safety
            /// `library` is libheif, and stays open.
            unsafe fn look_up(library: Ptr) -> Option<Self> {
                Some(Self {
                    $($name: {
                        let name = concat!(stringify!($name), "\0");
                        let found = libc::dlsym(library, name.as_ptr().cast());
                        if found.is_null() {
                            log::info!("libheif: no {}, it is too old", stringify!($name));
                            return None;
                        }
                        std::mem::transmute::<Ptr, unsafe extern "C" fn($($argument),*) $(-> $result)?>(found)
                    },)*
                })
            }
        }
    };
}

functions! {
    heif_have_decoder_for_format(c_int) -> c_int;
    heif_context_alloc() -> Ptr;
    heif_context_free(Ptr);
    heif_context_read_from_memory_without_copy(Ptr, *const c_void, usize, *const c_void) -> Outcome;
    heif_context_get_primary_image_handle(Ptr, *mut Ptr) -> Outcome;
    heif_image_handle_release(*const c_void);
    heif_image_handle_get_width(*const c_void) -> c_int;
    heif_image_handle_get_height(*const c_void) -> c_int;
    heif_image_handle_get_color_profile_type(*const c_void) -> u32;
    heif_image_handle_get_raw_color_profile_size(*const c_void) -> usize;
    heif_image_handle_get_raw_color_profile(*const c_void, *mut c_void) -> Outcome;
    heif_image_handle_get_nclx_color_profile(*const c_void, *mut *mut Nclx) -> Outcome;
    heif_nclx_color_profile_free(*mut Nclx);
    heif_decoding_options_alloc() -> *mut Options;
    heif_decoding_options_free(*mut Options);
    heif_decode_image(*const c_void, *mut Ptr, c_int, c_int, *const Options) -> Outcome;
    heif_image_release(*const c_void);
    heif_image_get_width(*const c_void, c_int) -> c_int;
    heif_image_get_height(*const c_void, c_int) -> c_int;
    heif_image_get_plane_readonly(*const c_void, c_int, *mut c_int) -> *const u8;
}

/// libheif, opened and ready; `None` where it is not installed.
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: the library stays open for the life of the process; each function is declared
        // as its headers declare it.
        unsafe {
            let library = libc::dlopen(c"libheif.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if library.is_null() {
                log::info!("HEIC pictures: libheif is not installed");
                return None;
            }
            // From 1.13, it looks for its decoders here; before, they are part of it.
            let init = libc::dlsym(library, c"heif_init".as_ptr());
            if !init.is_null() {
                let init: unsafe extern "C" fn(Ptr) -> Outcome = std::mem::transmute(init);
                init(null_mut()).ok()?;
            }
            let api = Api::look_up(library)?;
            if (api.heif_have_decoder_for_format)(HEVC) == 0 {
                log::info!(
                    "HEIC pictures: libheif is installed without its HEVC decoder (the package \
                     libheif-plugin-libde265 on Debian and Ubuntu)"
                );
            }
            Some(api)
        }
    })
    .as_ref()
}

/// The first picture of a file, which stays in memory while this is used.
struct Picture<'a> {
    api: &'static Api,
    context: Ptr,
    handle: Ptr,
    _file: &'a [u8],
}

impl Drop for Picture<'_> {
    fn drop(&mut self) {
        // SAFETY: made by libheif, and let go once. Null is let go too.
        unsafe {
            (self.api.heif_image_handle_release)(self.handle);
            (self.api.heif_context_free)(self.context);
        }
    }
}

impl<'a> Picture<'a> {
    fn open(file: &'a [u8]) -> Option<Self> {
        let api = api()?;
        // An AVIF is AV1; a HEIC is HEVC, and so may be a file that says neither.
        let av1 = matches!(file.get(8..12), Some(b"avif" | b"avis"));
        // SAFETY: `file` outlives the context, which `Picture` lets go.
        unsafe {
            if (api.heif_have_decoder_for_format)(if av1 { AV1 } else { HEVC }) == 0 {
                return None;
            }
            let context = (api.heif_context_alloc)();
            if context.is_null() {
                return None;
            }
            let mut picture = Self {
                api,
                context,
                handle: null_mut(),
                _file: file,
            };
            (api.heif_context_read_from_memory_without_copy)(
                context,
                file.as_ptr().cast(),
                file.len(),
                null(),
            )
            .ok()?;
            (api.heif_context_get_primary_image_handle)(context, &mut picture.handle).ok()?;
            Some(picture)
        }
    }

    /// Its size, upright.
    fn size(&self) -> Option<(u32, u32)> {
        // SAFETY: the handle is this picture's.
        let (width, height) = unsafe {
            (
                (self.api.heif_image_handle_get_width)(self.handle),
                (self.api.heif_image_handle_get_height)(self.handle),
            )
        };
        (width > 0 && height > 0).then_some((width as u32, height as u32))
    }

    /// Its pixels, upright, 8 bits a colour, in its own colours.
    fn pixels(&self) -> Option<(u32, u32, Vec<u8>)> {
        let api = self.api;
        // SAFETY: libheif's own objects, let go here; the plane is read inside the size and the
        // stride it says.
        unsafe {
            let options = (api.heif_decoding_options_alloc)();
            if !options.is_null() && (*options).version >= 2 {
                (*options).eight_bits = 1;
            }
            let mut image = null_mut();
            let decoded = (api.heif_decode_image)(self.handle, &mut image, RGB, RGBA, options).ok();
            (api.heif_decoding_options_free)(options);
            decoded?;
            let mut stride = 0;
            let plane = (api.heif_image_get_plane_readonly)(image, INTERLEAVED, &mut stride);
            let width = (api.heif_image_get_width)(image, INTERLEAVED);
            let height = (api.heif_image_get_height)(image, INTERLEAVED);
            let sound = !plane.is_null() && width > 0 && height > 0 && stride >= width * 4;
            let pixels = sound.then(|| {
                let (row, rows) = (width as usize * 4, height as usize);
                let mut pixels = Vec::with_capacity(row * rows);
                for y in 0..rows {
                    let start = plane.add(y * stride as usize);
                    pixels.extend_from_slice(std::slice::from_raw_parts(start, row));
                }
                (width as u32, height as u32, pixels)
            });
            (api.heif_image_release)(image);
            pixels
        }
    }

    /// The numbers of its transfer and of its primaries, when it says them.
    fn numbers(&self) -> Option<(u16, u16)> {
        let mut said = null_mut();
        // SAFETY: what libheif makes is let go once read.
        unsafe {
            (self.api.heif_image_handle_get_nclx_color_profile)(self.handle, &mut said).ok()?;
            if said.is_null() {
                return None;
            }
            let numbers = ((*said).transfer as u16, (*said).primaries as u16);
            (self.api.heif_nclx_color_profile_free)(said);
            Some(numbers)
        }
    }

    /// The colours it is written in, when it says so and they are not sRGB's.
    fn colours(&self) -> Option<ColorProfile> {
        let api = self.api;
        // SAFETY: the profile is as long as libheif says, and what it makes is let go.
        unsafe {
            match (api.heif_image_handle_get_color_profile_type)(self.handle) {
                0 => None,
                NCLX => {
                    let mut said = null_mut();
                    (api.heif_image_handle_get_nclx_color_profile)(self.handle, &mut said).ok()?;
                    let wide = !said.is_null() && (*said).primaries == DISPLAY_P3;
                    (api.heif_nclx_color_profile_free)(said);
                    wide.then(ColorProfile::new_display_p3)
                }
                _ => {
                    let long = (api.heif_image_handle_get_raw_color_profile_size)(self.handle);
                    let mut profile = vec![0u8; long];
                    (api.heif_image_handle_get_raw_color_profile)(
                        self.handle,
                        profile.as_mut_ptr().cast(),
                    )
                    .ok()?;
                    ColorProfile::new_from_slice(&profile).ok()
                }
            }
        }
    }
}

/// `pixels`, brought from the colours of `from` to sRGB: a phone's are often wider, and dull if
/// taken as they are. As they were when the profile cannot be used.
pub(crate) fn in_srgb(pixels: Vec<u8>, from: &ColorProfile) -> Vec<u8> {
    let turned = from
        .create_transform_8bit(
            Layout::Rgba,
            &ColorProfile::new_srgb(),
            Layout::Rgba,
            TransformOptions::default(),
        )
        .and_then(|transform| {
            let mut out = vec![0; pixels.len()];
            transform.transform(&pixels, &mut out)?;
            Ok(out)
        });
    turned.unwrap_or_else(|why| {
        log::debug!("the colours of this picture are taken as they are: {why}");
        pixels
    })
}

pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    Picture::open(bytes)?.size()
}

pub fn decode(bytes: &[u8], _: DecodeSize) -> Option<ImageData> {
    let picture = Picture::open(bytes)?;
    let (width, height, mut pixels) = picture.pixels()?;
    // An HDR picture is brought to sRGB at once, whatever its ICC profile says of it.
    let numbers = picture.numbers();
    if numbers.is_some_and(|(transfer, primaries)| {
        frus_image::hdr_to_srgb(&mut pixels, transfer, primaries)
    }) {
        return Some(ImageData::from_rgba(width, height, pixels));
    }
    if let Some(own) = picture.colours() {
        pixels = in_srgb(pixels, &own);
    }
    Some(ImageData::from_rgba(width, height, pixels))
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! HEIC pictures, read by the system (feature `images`, milestone 1044): by Android 9 and later,
//! by a Windows that has Microsoft's HEIF and HEVC extensions, as most have, and by a Linux that
//! has libheif with its HEVC decoder (milestone 1049), or one in GStreamer (milestone 1052). Elsewhere, and in a file the system refuses,
//! a HEIC stays an error that names it.

/// Tells the image decoder how, once.
pub(crate) fn install() {
    #[cfg(any(android, windows, target_os = "linux"))]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            frus_image::set_system_decoder(frus_image::SystemDecoder {
                // Android leaves the turning to its caller.
                upright: !cfg!(android),
                dimensions: system::dimensions,
                decode: system::decode,
            });
        });
    }
}

#[cfg(windows)]
mod system {
    //! The Windows Imaging Component.

    use frus_widgets::{DecodeSize, ImageData};
    use windows::core::{Interface, Result};
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICBitmapFrameDecode,
        IWICBitmapSource, IWICColorContext, IWICImagingFactory, WICBitmapDitherTypeNone,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };

    /// Runs `work` with COM ready on this thread, which may be any.
    fn with_com<T>(work: impl FnOnce() -> Result<T>) -> Option<T> {
        // SAFETY: undone below, when it was done here: a thread already set another way says so
        // by an error, and serves as well.
        let ours = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        // Logged here: what it says is an object of COM's too.
        let made = work()
            .map_err(|why| log::debug!("Windows does not read this picture: {why}"))
            .ok();
        if ours {
            // SAFETY: matches the successful call above, and what `work` made is gone.
            unsafe { CoUninitialize() };
        }
        made
    }

    /// The first picture of `bytes`, which stay where they are while it is used.
    fn frame(bytes: &[u8]) -> Result<(IWICImagingFactory, IWICBitmapFrameDecode)> {
        // SAFETY: plain COM calls; the caller keeps `bytes` alive past what is returned.
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = factory.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )?;
            Ok((factory, decoder.GetFrame(0)?))
        }
    }

    pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
        with_com(|| {
            let (_factory, frame) = frame(bytes)?;
            let (mut width, mut height) = (0, 0);
            // SAFETY: two numbers to write to.
            unsafe { frame.GetSize(&mut width, &mut height)? };
            Ok((width, height))
        })
        .filter(|(width, height)| *width > 0 && *height > 0)
    }

    pub fn decode(bytes: &[u8], _: DecodeSize) -> Option<ImageData> {
        with_com(|| {
            let (factory, frame) = frame(bytes)?;
            let source = in_srgb(&factory, &frame).unwrap_or(frame.cast()?);
            let (mut width, mut height) = (0, 0);
            // SAFETY: the buffer is as long as the size and the stride say.
            let pixels = unsafe {
                let rgba = factory.CreateFormatConverter()?;
                rgba.Initialize(
                    &source,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )?;
                rgba.GetSize(&mut width, &mut height)?;
                let mut pixels = vec![0; width as usize * height as usize * 4];
                rgba.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
                pixels
            };
            Ok(ImageData::from_rgba(width, height, pixels))
        })
    }

    /// The picture's colours brought to sRGB, when it says which ones it has: a phone's are
    /// often wider, and dull if taken as they are.
    fn in_srgb(
        factory: &IWICImagingFactory,
        frame: &IWICBitmapFrameDecode,
    ) -> Option<IWICBitmapSource> {
        const SRGB: u32 = 1;
        // SAFETY: plain COM calls, on objects that live here.
        unsafe {
            let own: IWICColorContext = factory.CreateColorContext().ok()?;
            let mut count = 0;
            frame
                .GetColorContexts(&mut [Some(own.clone())], &mut count)
                .ok()?;
            if count == 0 {
                return None;
            }
            let srgb = factory.CreateColorContext().ok()?;
            srgb.InitializeFromExifColorSpace(SRGB).ok()?;
            let turned = factory.CreateColorTransformer().ok()?;
            turned
                .Initialize(frame, &own, &srgb, &GUID_WICPixelFormat32bppRGBA)
                .ok()?;
            turned.cast().ok()
        }
    }
}

#[cfg(target_os = "linux")]
mod system {
    //! libheif, and GStreamer for what it does not read (milestone 1052).

    use frus_widgets::{DecodeSize, ImageData};
    use moxcms::ColorProfile;

    use crate::{heic_gstreamer, libheif};

    const DISPLAY_P3: u16 = 12;

    pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
        libheif::dimensions(bytes).or_else(|| heic_gstreamer::dimensions(bytes))
    }

    pub fn decode(bytes: &[u8], size: DecodeSize) -> Option<ImageData> {
        libheif::decode(bytes, size).or_else(|| {
            let read = heic_gstreamer::decode(bytes)?;
            let own = match &read.profile {
                Some(profile) => ColorProfile::new_from_slice(profile).ok(),
                None => (read.primaries == Some(DISPLAY_P3)).then(ColorProfile::new_display_p3),
            };
            let Some(own) = own else {
                return Some(read.image);
            };
            let (width, height) = (read.image.width(), read.image.height());
            let pixels = libheif::in_srgb(read.image.rgba().to_vec(), &own);
            Some(ImageData::from_rgba(width, height, pixels))
        })
    }
}

#[cfg(android)]
use android as system;
#[cfg(android)]
pub(crate) mod android {
    //! `BitmapFactory`, whose classes need no loader of the application's.

    use frus_widgets::{DecodeSize, ImageData};
    use jni::errors::Result;
    use jni::objects::{JObject, JValue};
    use jni::{JNIEnv, JavaVM};

    const OPTIONS: &str = "android/graphics/BitmapFactory$Options";

    /// Runs `work` on this thread, which may be any, and leaves no Java exception behind it.
    pub(crate) fn with_env<T>(work: impl FnOnce(&mut JNIEnv) -> Result<Option<T>>) -> Option<T> {
        let context = std::panic::catch_unwind(ndk_context::android_context).ok()?;
        // SAFETY: the VM of this process, which the activity's start put there.
        let vm = unsafe { JavaVM::from_raw(context.vm().cast()) }.ok()?;
        let mut env = vm.attach_current_thread_permanently().ok()?;
        // The thread is never detached: what is made here is let go here.
        let made = env.with_local_frame(24, |env| {
            let made = work(env);
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            made
        });
        made.unwrap_or_else(|why| {
            log::debug!("Android does not read this picture: {why}");
            None
        })
    }

    /// The picture's size, once its bytes are in `file`.
    fn bounds(env: &mut JNIEnv, file: &JObject, length: i32) -> Result<Option<(u32, u32)>> {
        let options = env.new_object(OPTIONS, "()V", &[])?;
        env.set_field(&options, "inJustDecodeBounds", "Z", JValue::Bool(1))?;
        read(env, file, length, &options)?;
        let width = env.get_field(&options, "outWidth", "I")?.i()?;
        let height = env.get_field(&options, "outHeight", "I")?.i()?;
        // Minus one, when it is not a picture.
        Ok((width > 0 && height > 0).then_some((width as u32, height as u32)))
    }

    fn read<'a>(
        env: &mut JNIEnv<'a>,
        file: &JObject,
        length: i32,
        options: &JObject,
    ) -> Result<JObject<'a>> {
        env.call_static_method(
            "android/graphics/BitmapFactory",
            "decodeByteArray",
            "([BIILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;",
            &[
                JValue::Object(file),
                JValue::Int(0),
                JValue::Int(length),
                JValue::Object(options),
            ],
        )?
        .l()
    }

    pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
        with_env(|env| {
            let file: JObject = env.byte_array_from_slice(bytes)?.into();
            bounds(env, &file, bytes.len() as i32)
        })
    }

    pub fn decode(bytes: &[u8], size: DecodeSize) -> Option<ImageData> {
        with_env(|env| {
            let file: JObject = env.byte_array_from_slice(bytes)?.into();
            let length = bytes.len() as i32;
            let Some((width, height)) = bounds(env, &file, length)? else {
                return Ok(None);
            };
            let options = env.new_object(OPTIONS, "()V", &[])?;
            // Halved as long as it covers what is asked: a photograph whole is 48 MB.
            let (wanted, _) = size.target(width, height);
            let mut sample = 1;
            while width / (sample * 2) >= wanted.max(1) {
                sample *= 2;
            }
            env.set_field(&options, "inSampleSize", "I", JValue::Int(sample as i32))?;
            env.set_field(&options, "inPremultiplied", "Z", JValue::Bool(0))?;
            let srgb = env
                .get_static_field(
                    "android/graphics/ColorSpace$Named",
                    "SRGB",
                    "Landroid/graphics/ColorSpace$Named;",
                )?
                .l()?;
            let srgb = env
                .call_static_method(
                    "android/graphics/ColorSpace",
                    "get",
                    "(Landroid/graphics/ColorSpace$Named;)Landroid/graphics/ColorSpace;",
                    &[JValue::Object(&srgb)],
                )?
                .l()?;
            env.set_field(
                &options,
                "inPreferredColorSpace",
                "Landroid/graphics/ColorSpace;",
                JValue::Object(&srgb),
            )?;
            let bitmap = read(env, &file, length, &options)?;
            if bitmap.is_null() {
                return Ok(None);
            }
            pixels(env, bitmap)
        })
    }

    /// What `bitmap` shows, which is not used after.
    pub(crate) fn pixels(env: &mut JNIEnv, bitmap: JObject) -> Result<Option<ImageData>> {
        let size = |env: &mut JNIEnv, bitmap: &JObject| -> Result<(u32, u32, usize)> {
            let mut number = |name| env.call_method(bitmap, name, "()I", &[])?.i();
            let (width, height) = (number("getWidth")?, number("getHeight")?);
            Ok((
                width as u32,
                height as u32,
                number("getByteCount")? as usize,
            ))
        };
        let (width, height, count) = size(env, &bitmap)?;
        let mut pixels = vec![0; width as usize * height as usize * 4];
        // Four bytes a pixel, or it is brought to that: an older Android gives a video's pictures
        // in two.
        let bitmap = if count == pixels.len() {
            bitmap
        } else {
            let config = "android/graphics/Bitmap$Config";
            let kind = "Landroid/graphics/Bitmap$Config;";
            let four = env.get_static_field(config, "ARGB_8888", kind)?.l()?;
            let copy = env
                .call_method(
                    &bitmap,
                    "copy",
                    "(Landroid/graphics/Bitmap$Config;Z)Landroid/graphics/Bitmap;",
                    &[JValue::Object(&four), JValue::Bool(0)],
                )?
                .l()?;
            env.call_method(&bitmap, "recycle", "()V", &[])?;
            if copy.is_null() {
                return Ok(None);
            }
            copy
        };
        let whole = size(env, &bitmap)?.2 == pixels.len();
        if whole {
            // SAFETY: `pixels` outlives the buffer, which ends with this call's frame.
            let buffer = unsafe { env.new_direct_byte_buffer(pixels.as_mut_ptr(), pixels.len()) }?;
            env.call_method(
                &bitmap,
                "copyPixelsToBuffer",
                "(Ljava/nio/Buffer;)V",
                &[JValue::Object(&buffer)],
            )?;
        }
        // Its pixels are outside Java's memory: not left to the collector.
        env.call_method(&bitmap, "recycle", "()V", &[])?;
        Ok(whole.then(|| ImageData::from_rgba(width, height, pixels)))
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use crate::ImageReduction;
    use frus_widgets::ImageBytes;

    /// A HEIC of 128 by 96, red and green over blue and white, held a quarter clockwise. A
    /// system without the decoder reads none: a server has none, and is let off.
    fn turned() -> Option<ImageBytes> {
        install();
        let photo = ImageBytes::from(include_bytes!("../testdata/turned.heic").to_vec());
        if photo.dimensions().is_none() {
            eprintln!("this system reads no HEIC: nothing is checked");
            return None;
        }
        Some(photo)
    }

    /// Microsoft's decoder gives its own shade of green, 216 for 255, whoever asks: the colours
    /// are told apart, not measured.
    #[test]
    fn the_system_reads_a_heic_upright() {
        let Some(photo) = turned() else {
            return;
        };
        assert_eq!(photo.dimensions(), Some((96, 128)));
        let how = ImageReduction::new().max_side(64);
        let sent = pollster::block_on(how.apply(&photo)).unwrap();
        assert_eq!((sent.width, sent.height), (48, 64));
        let shown = frus_image::decode(&sent.bytes).unwrap();
        for (x, y, colour) in [
            (8, 8, [0, 0, 255]),
            (40, 8, [255, 0, 0]),
            (8, 56, [255, 255, 255]),
            (40, 56, [0, 255, 0]),
        ] {
            let at = (y * 48 + x) * 4;
            let found = &shown.rgba()[at..at + 3];
            let near = found.iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 48);
            assert!(near, "{found:?} at {x},{y}, for {colour:?}");
        }
        // Cut short, it is an error and not a crash.
        let cut = ImageBytes::from(photo[..photo.len() / 2].to_vec());
        assert!(pollster::block_on(how.apply(&cut)).is_err());
    }

    /// A picture in Display P3, as an iPhone writes them, all of the red that sRGB ends at: taken
    /// for sRGB it would be a duller one, 234, 51, 35.
    #[test]
    fn a_wide_heic_keeps_its_colours() {
        if turned().is_none() {
            return;
        }
        let shown = frus_image::decode(include_bytes!("../testdata/wide.heic")).unwrap();
        assert_eq!((shown.width(), shown.height()), (64, 48));
        let at = (20 * 64 + 30) * 4;
        let found = &shown.rgba()[at..at + 4];
        let near = found
            .iter()
            .zip([255, 0, 0, 255])
            .all(|(a, b)| a.abs_diff(b) < 30);
        assert!(near, "{found:?}");
    }

    /// An HDR one is brought to sRGB on Linux, whichever library reads it (milestone 1054): a grey
    /// that PQ means for the light of a page in the shade.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_hdr_heic_is_brought_to_srgb() {
        if turned().is_none() {
            return;
        }
        let mut file = include_bytes!("../testdata/tiles.heic").to_vec();
        let said = file.windows(4).position(|name| name == b"nclx").unwrap() + 4;
        let grey = |file: &[u8]| frus_image::decode(file).unwrap().rgba()[(80 * 180 + 20) * 4];
        assert!(grey(&file).abs_diff(140) < 6);
        file[said + 1] = 9;
        file[said + 3] = 16;
        let hdr = grey(&file);
        assert!((205..235).contains(&hdr), "{hdr}");
    }

    /// Where Linux has the library, run by CI: what the two above check is then libheif's.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs libheif and its HEVC decoder"]
    fn libheif_reads() {
        let photo = include_bytes!("../testdata/turned.heic");
        assert_eq!(crate::libheif::dimensions(photo), Some((96, 128)));
    }

    /// Without it, the error says what to install.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_linux_without_the_decoder_says_what_to_install() {
        if turned().is_some() {
            return;
        }
        let error = frus_image::decode(include_bytes!("../testdata/turned.heic")).unwrap_err();
        assert!(error.message().contains("libheif"), "{error}");
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Windows**: Media Foundation's source reader, which decodes without a player: from the
//! picture before the moment that stands by itself, up to the one that is shown then.

use std::time::Duration;

use frus_widgets::ImageData;
use windows::core::{Interface, Result, GUID, HSTRING};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

use super::{Place, VideoError};

const PICTURES: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

pub(super) fn take(place: &Place, at: Duration) -> std::result::Result<ImageData, VideoError> {
    let address = match place {
        Place::File(path) => HSTRING::from(path.as_os_str()),
        Place::Address(url) => HSTRING::from(url.as_str()),
    };
    // SAFETY: COM and Media Foundation are up on this thread for as long as `read` runs, and
    // everything it makes is released when it returns.
    let taken = unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let taken = MFStartup(MF_VERSION, MFSTARTUP_FULL).and_then(|()| {
            let taken = read(&address, at);
            let _ = MFShutdown();
            taken
        });
        // Said here: an error is an object of COM's too.
        let taken = taken.map_err(|why| format!("Media Foundation: {why}"));
        if com {
            CoUninitialize();
        }
        taken
    };
    taken
        .and_then(|picture| picture.ok_or_else(|| "there is no picture in it".to_owned()))
        .map_err(VideoError::Source)
}

unsafe fn read(address: &HSTRING, at: Duration) -> Result<Option<ImageData>> {
    let mut attributes = None;
    MFCreateAttributes(&mut attributes, 1)?;
    let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
    // The decoder's colours made red, green and blue by the reader.
    attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
    let reader = MFCreateSourceReaderFromURL(address, &attributes)?;
    reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
    reader.SetStreamSelection(PICTURES, true)?;
    // Before the reader changes the type: how the video was held.
    let held = reader
        .GetNativeMediaType(PICTURES, 0)
        .and_then(|native| native.GetUINT32(&MF_MT_VIDEO_ROTATION))
        .unwrap_or(0);
    let wanted = MFCreateMediaType()?;
    wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
    reader.SetCurrentMediaType(PICTURES, None, &wanted)?;

    let at = i64::try_from(at.as_nanos() / 100).unwrap_or(i64::MAX);
    if at > 0 {
        let whole = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()
            .and_then(|whole| u64::try_from(&whole).ok())
            .and_then(|whole| i64::try_from(whole).ok());
        let at = whole.map_or(at, |whole| at.min(whole.saturating_sub(1)));
        // A source that cannot be sought is read from its start.
        let _ = reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at));
    }
    let mut shown = None;
    loop {
        let (mut flags, mut from, mut sample) = (0, 0i64, None);
        reader.ReadSample(
            PICTURES,
            0,
            None,
            Some(&mut flags),
            Some(&mut from),
            Some(&mut sample),
        )?;
        let ended = MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0;
        if flags & ended as u32 != 0 {
            break;
        }
        let Some(sample) = sample else { continue };
        // The first one there is, or the last one begun by then.
        if from > at && shown.is_some() {
            break;
        }
        shown = Some(sample);
        if from >= at {
            break;
        }
    }
    let Some(sample) = shown else {
        return Ok(None);
    };
    let picture = pixels(&reader.GetCurrentMediaType(PICTURES)?, &sample)?;
    // Held at so many degrees anticlockwise: turned back.
    Ok(picture.map(|picture| frus_image::turn(picture, (held / 90) as u8)))
}

/// What a sample shows, of the type `kind`.
unsafe fn pixels(kind: &IMFMediaType, sample: &IMFSample) -> Result<Option<ImageData>> {
    let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
    let (width, height) = ((size >> 32) as usize, size as u32 as usize);
    // The part that is the picture: a decoder's rows go on to a multiple of sixteen.
    let mut area = [0u8; size_of::<MFVideoArea>()];
    let area = kind
        .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None)
        .ok()
        // SAFETY: as many bytes as the structure has, which holds plain numbers.
        .map(|()| std::ptr::read_unaligned(area.as_ptr().cast::<MFVideoArea>()))
        .map(|area| {
            let whole = |n: i32| usize::try_from(n).unwrap_or(0);
            (
                whole(area.OffsetX.value.into()),
                whole(area.OffsetY.value.into()),
                whole(area.Area.cx),
                whole(area.Area.cy),
            )
        })
        .filter(|(x, y, w, h)| *w > 0 && *h > 0 && x + w <= width && y + h <= height)
        .unwrap_or((0, 0, width, height));

    let buffer = sample.GetBufferByIndex(0)?;
    let mut rgba = Vec::with_capacity(area.2 * area.3 * 4);
    // SAFETY: `first` is the start of the top row, and each row is `pitch` after the one above:
    // before it, when the picture is stored from the bottom.
    let mut copy = |first: *const u8, pitch: isize| {
        for y in area.1..area.1 + area.3 {
            let row = first.offset(y as isize * pitch).add(area.0 * 4);
            let row = std::slice::from_raw_parts(row, area.2 * 4);
            rgba.extend(
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|&[b, g, r, _]| [r, g, b, 255]),
            );
        }
    };
    if let Ok(plane) = buffer.cast::<IMF2DBuffer>() {
        let (mut first, mut pitch) = (std::ptr::null_mut(), 0);
        plane.Lock2D(&mut first, &mut pitch)?;
        if !first.is_null() && pitch.unsigned_abs() as usize >= width * 4 {
            copy(first, pitch as isize);
        }
        plane.Unlock2D()?;
    } else {
        // Signed, whatever the attribute's type says.
        let pitch = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|n| n as i32);
        let pitch = pitch.unwrap_or(width as i32 * 4) as isize;
        let (mut data, mut len) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut data, None, Some(&mut len))?;
        if !data.is_null()
            && pitch.unsigned_abs() >= width * 4
            && len as usize >= pitch.unsigned_abs() * height
        {
            let first = if pitch < 0 {
                (height - 1) as isize * -pitch
            } else {
                0
            };
            copy(data.offset(first), pitch);
        }
        buffer.Unlock()?;
    }
    let whole = !rgba.is_empty();
    Ok(whole.then(|| ImageData::from_rgba(area.2 as u32, area.3 as u32, rgba)))
}

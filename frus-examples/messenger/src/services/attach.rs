//! Turns what the camera, the microphone and the file picker give into messages.

use std::time::Duration;

use frus::{
    DataSource, FilePicker, ImageBytes, ImageReduction, PickError, PickedFile, Recording,
    VideoPlayerController, VideoRecording, VideoReduction, VideoStill,
};
use messenger_protocol::{Body, Preview};

use super::media::{self, extension};
use super::sync::{new_id, Sync};
use crate::models::message::Local;

/// Why nothing was sent, in words for the person.
type Refused = &'static str;

const NOT_A_PICTURE: Refused = "This kind of picture cannot be sent";
const UNREADABLE: Refused = "This file could not be read";

/// The longest side of a photo that is sent, in pixels: more than a phone shows, less than a
/// tenth of what its camera writes.
const PHOTO_SIDE: u32 = 1600;

/// Sends a picture, made smaller, and without the place it was taken at.
pub async fn photo(sync: &Sync, peer: &str, picture: &ImageBytes) -> Result<(), Refused> {
    let reduction = ImageReduction::new().max_side(PHOTO_SIDE);
    let sent = reduction.apply(picture).await.map_err(|why| {
        frus::log::warn!("{why}");
        NOT_A_PICTURE
    })?;
    let (width, height) = (sent.width, sent.height);
    let id = new_id();
    let local = media::keep(&id, sent.bytes.to_vec(), sent.mime_type).await;
    let body = Body::Photo {
        media: String::new(),
        width,
        height,
    };
    sync.write(id, peer, body, Some(local));
    Ok(())
}

/// The longest side of a video's preview: it travels in the message.
const PREVIEW_SIDE: u32 = 360;

/// What a video looks like, a second in: many begin in the dark. Without it, the message goes
/// all the same.
async fn preview(video: &Local) -> Option<Preview> {
    let still = VideoStill::new()
        .at(Duration::from_secs(1))
        .max_side(PREVIEW_SIDE)
        .quality(60);
    let taken = match (&video.path, &video.bytes) {
        (Some(path), _) => still.of(&DataSource::File(path.clone())).await,
        (None, Some(bytes)) => still.of_bytes(bytes.to_vec()).await,
        (None, None) => return None,
    };
    match taken {
        Ok(taken) => Some(Preview {
            jpeg: taken.bytes.to_vec(),
            width: taken.width,
            height: taken.height,
        }),
        Err(why) => {
            frus::log::warn!("{why}");
            None
        }
    }
}

/// Sends what the camera filmed. `id` named its file.
pub async fn video(
    sync: &Sync,
    peer: &str,
    id: String,
    video: &VideoRecording,
) -> Result<(), Refused> {
    let mime = video.mime_type().to_owned();
    let local = match video.path() {
        Some(path) => Local {
            path: Some(path.to_owned()),
            mime: mime.clone(),
            bytes: None,
        },
        None => media::keep(&id, video.bytes().await.map_err(|_| UNREADABLE)?, &mime).await,
    };
    let body = Body::Video {
        media: String::new(),
        mime,
        seconds: seconds(video.duration()),
        preview: preview(&local).await,
    };
    sync.write(id, peer, body, Some(local));
    Ok(())
}

/// Sends a voice message. `id` named its file.
pub async fn voice(sync: &Sync, peer: &str, id: String, note: &Recording) -> Result<(), Refused> {
    let mime = note.mime_type().to_owned();
    let local = match note.path() {
        Some(path) => Local {
            path: Some(path.to_owned()),
            mime: mime.clone(),
            bytes: None,
        },
        None => media::keep(&id, note.bytes().await.map_err(|_| UNREADABLE)?, &mime).await,
    };
    let body = Body::Voice {
        media: String::new(),
        mime,
        seconds: seconds(note.duration()),
    };
    sync.write(id, peer, body, Some(local));
    Ok(())
}

/// The longest side of a video that is sent: what a phone shows of it, at a fraction of what its
/// camera writes.
const VIDEO_SIDE: u32 = 1280;

/// In a browser a video is made smaller in the time it lasts: worth it for a heavy one only.
const HEAVY: usize = 8 * 1024 * 1024;

/// Asks for photos and videos already on the device, and sends those that were chosen. `progress`
/// hears how far each video is, and `None` once it is ready.
pub async fn picked(
    sync: &Sync,
    peer: &str,
    progress: impl Fn(Option<f32>),
) -> Result<(), Refused> {
    let files = match FilePicker::new().media().multiple().pick().await {
        Ok(files) => files,
        Err(PickError::Unsupported) => return Err("Files cannot be chosen here"),
        Err(why) => {
            frus::log::warn!("{why}");
            return Err(UNREADABLE);
        }
    };
    for file in files {
        let mime = file.mime_type().unwrap_or_default().to_owned();
        if !mime.starts_with("video/") {
            let bytes = file.read().await.map_err(|_| UNREADABLE)?;
            photo(sync, peer, &ImageBytes::from(bytes)).await?;
            continue;
        }
        let id = new_id();
        let ready = ready(&id, &file, mime, &progress).await;
        progress(None);
        let (local, seconds) = ready?;
        let body = Body::Video {
            media: String::new(),
            mime: local.mime.clone(),
            seconds,
            preview: preview(&local).await,
        };
        sync.write(id, peer, body, Some(local));
    }
    Ok(())
}

/// The video that is sent for `file`, and its length: made smaller, or as it is when it cannot be.
async fn ready(
    id: &str,
    file: &PickedFile,
    mime: String,
    progress: impl Fn(Option<f32>),
) -> Result<(Local, u32), Refused> {
    let smaller = VideoReduction::new().max_side(VIDEO_SIDE);
    let heard = |done| progress(Some(done));
    let Some(folder) = media::folder() else {
        let bytes = file.read().await.map_err(|_| UNREADABLE)?;
        if bytes.len() > HEAVY {
            progress(Some(0.0));
            match smaller.of_bytes(bytes.clone(), heard).await {
                Ok(video) => {
                    let bytes = video.bytes().await.map_err(|_| UNREADABLE)?;
                    let local = media::keep(id, bytes, video.mime_type()).await;
                    return Ok((local, seconds(video.duration())));
                }
                Err(why) => frus::log::warn!("{why}"),
            }
        }
        return Ok((media::keep(id, bytes, &mime).await, 0));
    };
    // A video is copied, never held in memory.
    let path = folder.join(format!("{id}.{}", extension(&mime)));
    file.save_to(path.clone()).await.map_err(|_| UNREADABLE)?;
    progress(Some(0.0));
    let source = DataSource::File(path.clone());
    match smaller.of_with(&source, heard).await {
        Ok(video) => {
            let _ = std::fs::remove_file(&path);
            let mime = video.mime_type().to_owned();
            let path = folder.join(format!("{id}.{}", extension(&mime)));
            let made = video.path().ok_or(UNREADABLE)?;
            std::fs::rename(made, &path).map_err(|_| UNREADABLE)?;
            let local = Local {
                path: Some(path),
                mime,
                bytes: None,
            };
            Ok((local, seconds(video.duration())))
        }
        Err(why) => {
            frus::log::warn!("{why}");
            let player = VideoPlayerController::file(path.clone());
            let opened = player.initialize().await.is_ok();
            let length = opened.then(|| seconds(player.value().duration));
            player.dispose();
            let local = Local {
                path: Some(path),
                mime,
                bytes: None,
            };
            Ok((local, length.unwrap_or(0)))
        }
    }
}

/// To the nearest second, and never none: what lasts half a second was filmed.
fn seconds(duration: std::time::Duration) -> u32 {
    (duration.as_secs_f32().round() as u32).max(1)
}

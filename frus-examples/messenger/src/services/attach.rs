//! Turns what the camera, the microphone and the file picker give into messages.

use std::time::Duration;

use frus::{
    DataSource, FilePicker, ImageBytes, ImageReduction, PickError, Recording,
    VideoPlayerController, VideoRecording, VideoStill,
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

/// Asks for photos and videos already on the device, and sends those that were chosen.
pub async fn picked(sync: &Sync, peer: &str) -> Result<(), Refused> {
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
        let mut length = 0;
        let local = match media::folder() {
            // A video is copied, never held in memory.
            Some(folder) => {
                let path = folder.join(format!("{id}.{}", extension(&mime)));
                file.save_to(path.clone()).await.map_err(|_| UNREADABLE)?;
                let player = VideoPlayerController::file(path.clone());
                if player.initialize().await.is_ok() {
                    length = seconds(player.value().duration);
                }
                player.dispose();
                Local {
                    path: Some(path),
                    mime: mime.clone(),
                    bytes: None,
                }
            }
            None => {
                let bytes = file.read().await.map_err(|_| UNREADABLE)?;
                media::keep(&id, bytes, &mime).await
            }
        };
        let body = Body::Video {
            media: String::new(),
            mime,
            seconds: length,
            preview: preview(&local).await,
        };
        sync.write(id, peer, body, Some(local));
    }
    Ok(())
}

/// To the nearest second, and never none: what lasts half a second was filmed.
fn seconds(duration: std::time::Duration) -> u32 {
    (duration.as_secs_f32().round() as u32).max(1)
}

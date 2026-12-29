//! Turns what the camera, the microphone and the file picker give into messages.

use frus::{FilePicker, ImageBytes, PickError, Recording, VideoPlayerController, VideoRecording};
use messenger_protocol::Body;

use super::media::{self, extension};
use super::sync::{new_id, Sync};
use crate::models::message::Local;

/// Why nothing was sent, in words for the person.
type Refused = &'static str;

const NOT_A_PICTURE: Refused = "This kind of picture cannot be sent";
const UNREADABLE: Refused = "This file could not be read";

/// Sends a picture: its file as it is.
pub async fn photo(sync: &Sync, peer: &str, bytes: &ImageBytes, mime: &str) -> Result<(), Refused> {
    let (width, height) = bytes.dimensions().ok_or(NOT_A_PICTURE)?;
    let id = new_id();
    let local = media::keep(&id, bytes.to_vec(), mime).await;
    let body = Body::Photo {
        media: String::new(),
        width,
        height,
    };
    sync.write(id, peer, body, Some(local));
    Ok(())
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
            photo(sync, peer, &ImageBytes::from(bytes), &mime).await?;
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
        };
        sync.write(id, peer, body, Some(local));
    }
    Ok(())
}

/// To the nearest second, and never none: what lasts half a second was filmed.
fn seconds(duration: std::time::Duration) -> u32 {
    (duration.as_secs_f32().round() as u32).max(1)
}

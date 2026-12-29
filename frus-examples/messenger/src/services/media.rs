//! The files of messages: made here, picked, or received.

use std::path::PathBuf;

use frus::{AudioPlayer, ImageBytes, VideoPlayerController};
use messenger_protocol::Body;

use super::api::{Api, ApiError};
use crate::common::tasks::off_thread;
use crate::models::message::{Local, Message};
use crate::models::messenger::Account;

/// The folder this device keeps the messages' files in. `None` in a browser.
pub fn folder() -> Option<PathBuf> {
    let folder = frus::app_data_dir()?.join("media");
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// The extension players go by.
pub fn extension(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or(mime).trim() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "audio/webm" => "weba",
        "audio/mp4" => "m4a",
        _ => "bin",
    }
}

/// Keeps `bytes` as the file of the message `id`: in the folder, or in the page.
pub async fn keep(id: &str, bytes: Vec<u8>, mime: &str) -> Local {
    let mime = mime.to_owned();
    let Some(folder) = folder() else {
        return Local {
            bytes: Some(ImageBytes::from(bytes)),
            mime,
            path: None,
        };
    };
    let path = folder.join(format!("{id}.{}", extension(&mime)));
    let to = path.clone();
    let written = off_thread(move || std::fs::write(to, bytes)).await;
    if !matches!(written, Some(Ok(()))) {
        frus::log::warn!("{} could not be written", path.display());
    }
    Local {
        path: Some(path),
        bytes: None,
        mime,
    }
}

/// The file of a message to send. `None` when it is gone.
pub async fn read(local: &Local) -> Option<Vec<u8>> {
    if let Some(bytes) = &local.bytes {
        return Some(bytes.to_vec());
    }
    let path = local.path.clone()?;
    off_thread(move || std::fs::read(path)).await?.ok()
}

/// What plays: a file, or an address.
enum Source {
    File(PathBuf),
    Address(String),
}

/// Where the sound or the pictures of `message` are, fetched first if they have to be. The
/// players of some platforms do not read a plain `http://` address, and a file fetched once
/// plays again without the network; a browser has no files, and plays the address.
async fn source(message: &Message, account: &Account) -> Result<Source, ApiError> {
    if let Some(path) = message.local.as_ref().and_then(|local| local.path.clone()) {
        if path.exists() {
            return Ok(Source::File(path));
        }
    }
    let (Body::Video { media, mime, .. } | Body::Voice { media, mime, .. }) = &message.body else {
        return Err(ApiError::Refused);
    };
    if media.is_empty() {
        return Err(ApiError::Refused);
    }
    let Some(folder) = folder() else {
        return Ok(Source::Address(Api::media_url(&account.server, media)));
    };
    let path = folder.join(format!("{media}.{}", extension(mime)));
    if !path.exists() {
        Api::new(account).download(media, path.clone()).await?;
    }
    Ok(Source::File(path))
}

pub async fn voice(message: &Message, account: &Account) -> Result<AudioPlayer, ApiError> {
    Ok(match source(message, account).await? {
        Source::File(path) => AudioPlayer::file(path),
        Source::Address(url) => AudioPlayer::network_url(url),
    })
}

pub async fn video(
    message: &Message,
    account: &Account,
) -> Result<VideoPlayerController, ApiError> {
    Ok(match source(message, account).await? {
        Source::File(path) => VideoPlayerController::file(path),
        Source::Address(url) => VideoPlayerController::network_url(url),
    })
}

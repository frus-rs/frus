// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Picking files and photos, everywhere** (feature `file-picker`, milestone 907).
//!
//! [`FilePicker`] asks the person for files with the system's own picker and answers the
//! files they chose, as [`PickedFile`]s to read. One API on every platform:
//!
//! ```no_run
//! # async fn f() -> Result<(), Box<dyn std::error::Error>> {
//! use frus_shell::FilePicker;
//!
//! let photos = FilePicker::new().images().multiple().pick().await?;
//! for photo in &photos {
//!     let bytes = photo.read().await?;
//!     println!("{}: {} bytes", photo.name(), bytes.len());
//! }
//! # Ok(())
//! # }
//! ```
//!
//! Nothing chosen (the person cancelled) is an empty list.
//!
//! - **Android**: the document picker (`ACTION_OPEN_DOCUMENT`); for pictures and videos from
//!   Android 13, the photo picker. Neither needs a permission: the person's choice is the
//!   permission, for that file. A file is a `content://` address, read through the system.
//! - **The web**: an `<input type="file">`, clicked for the person; the browser's picker, and
//!   on a phone its camera and gallery choices.
//! - **Windows, macOS, Linux**: the system's open dialog ([`FileDialog`](crate::FileDialog)),
//!   shown from a thread made for waiting. A file is a path.
//! - **iOS**: [`PickError::Unsupported`] for now.

use std::fmt;
use std::path::{Path, PathBuf};

/// What a picker offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileKind {
    /// Any file; narrowed by [`FilePicker::extensions`] when given.
    #[default]
    Any,
    /// Pictures.
    Images,
    /// Videos.
    Videos,
    /// Pictures and videos.
    Media,
}

/// The extensions each kind stands for where a picker filters by extension (the desktops).
#[cfg_attr(not(any(desktop, test)), allow(dead_code))]
fn kind_extensions(kind: &FileKind) -> &'static [&'static str] {
    const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "heif"];
    const VIDEOS: &[&str] = &["mp4", "mov", "m4v", "webm", "mkv", "avi", "3gp"];
    const MEDIA: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "heif", "mp4", "mov", "m4v", "webm",
        "mkv", "avi", "3gp",
    ];
    match kind {
        FileKind::Any => &[],
        FileKind::Images => IMAGES,
        FileKind::Videos => VIDEOS,
        FileKind::Media => MEDIA,
    }
}

/// The `accept` of a web page's file input.
#[cfg_attr(not(any(web, test)), allow(dead_code))]
fn accept(kind: &FileKind, extensions: &[String]) -> String {
    match kind {
        FileKind::Images => "image/*".into(),
        FileKind::Videos => "video/*".into(),
        FileKind::Media => "image/*,video/*".into(),
        FileKind::Any => extensions
            .iter()
            .map(|e| format!(".{e}"))
            .collect::<Vec<_>>()
            .join(","),
    }
}

/// The system's picker, described; [`pick`](FilePicker::pick) shows it.
#[derive(Clone, Debug, Default)]
pub struct FilePicker {
    kind: FileKind,
    extensions: Vec<String>,
    multiple: bool,
    title: Option<String>,
}

impl FilePicker {
    /// Any one file.
    pub fn new() -> Self {
        Self::default()
    }

    /// Pictures only; the photo picker where the platform has one.
    pub fn images(mut self) -> Self {
        self.kind = FileKind::Images;
        self
    }

    /// Videos only.
    pub fn videos(mut self) -> Self {
        self.kind = FileKind::Videos;
        self
    }

    /// Pictures and videos.
    pub fn media(mut self) -> Self {
        self.kind = FileKind::Media;
        self
    }

    /// Files with these extensions only (`"pdf"`, `"csv"`, without the dot). On Android each
    /// becomes its type; an extension the system knows no type for is left out.
    pub fn extensions(mut self, extensions: &[&str]) -> Self {
        self.kind = FileKind::Any;
        self.extensions = extensions
            .iter()
            .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
            .collect();
        self
    }

    /// Lets the person choose several.
    pub fn multiple(mut self) -> Self {
        self.multiple = true;
        self
    }

    /// The dialog's title, where the platform shows one (the desktops).
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// What it offers.
    pub fn kind(&self) -> &FileKind {
        &self.kind
    }

    #[cfg_attr(not(android), allow(dead_code))]
    pub(crate) fn extension_list(&self) -> &[String] {
        &self.extensions
    }

    #[cfg_attr(not(android), allow(dead_code))]
    pub(crate) fn is_multiple(&self) -> bool {
        self.multiple
    }

    /// Shows the picker and waits for the person: the files chosen, none when they cancelled.
    pub async fn pick(self) -> Result<Vec<PickedFile>, PickError> {
        platform::pick(self).await
    }
}

/// Why a picker could not be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PickError {
    /// No picker frus reaches on this platform (or, on the desktops, without the feature's
    /// dialogs).
    Unsupported,
    /// Another picker is already open.
    Busy,
    /// The platform refused, for the reason given.
    Failed(String),
}

impl fmt::Display for PickError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PickError::Unsupported => f.write_str("no file picker on this platform"),
            PickError::Busy => f.write_str("a file picker is already open"),
            PickError::Failed(why) => write!(f, "the file picker failed: {why}"),
        }
    }
}

impl std::error::Error for PickError {}

/// Where a picked file's bytes are.
#[derive(Clone)]
enum Source {
    #[cfg_attr(not(desktop), allow(dead_code))]
    Path(PathBuf),
    #[cfg_attr(not(android), allow(dead_code))]
    Uri(String),
    #[cfg(web)]
    Web(web_sys::File),
}

/// A file the person chose.
#[derive(Clone)]
pub struct PickedFile {
    name: String,
    size: Option<u64>,
    mime_type: Option<String>,
    source: Source,
}

impl fmt::Debug for PickedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PickedFile")
            .field("name", &self.name)
            .field("size", &self.size)
            .field("mime_type", &self.mime_type)
            .finish_non_exhaustive()
    }
}

impl PickedFile {
    /// A file the Android picker answered.
    #[cfg_attr(not(android), allow(dead_code))]
    pub(crate) fn from_uri(
        uri: String,
        name: String,
        size: Option<u64>,
        mime_type: Option<String>,
    ) -> Self {
        PickedFile {
            name,
            size,
            mime_type,
            source: Source::Uri(uri),
        }
    }

    /// Its name, as the person saw it (`holiday.jpg`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its size in bytes, when the platform says.
    pub fn size(&self) -> Option<u64> {
        self.size
    }

    /// Its type (`image/jpeg`), when the platform says; on the desktops, from the extension.
    pub fn mime_type(&self) -> Option<&str> {
        self.mime_type.as_deref()
    }

    /// Where it is on the disk: the desktops only.
    pub fn path(&self) -> Option<&Path> {
        match &self.source {
            Source::Path(path) => Some(path),
            _ => None,
        }
    }

    /// Its `content://` address: Android only.
    pub fn uri(&self) -> Option<&str> {
        match &self.source {
            Source::Uri(uri) => Some(uri),
            _ => None,
        }
    }

    /// All its bytes.
    pub async fn read(&self) -> std::io::Result<Vec<u8>> {
        match &self.source {
            Source::Path(path) => read_path(path.clone()).await,
            Source::Uri(uri) => platform::read_uri(uri.clone()).await,
            #[cfg(web)]
            Source::Web(file) => web::read(file).await,
        }
    }

    /// Copies it to `path` without holding it all in memory, as an application keeps what it
    /// was given (the web has no files to copy to: [`std::io::ErrorKind::Unsupported`]).
    pub async fn save_to(&self, path: impl Into<PathBuf>) -> std::io::Result<()> {
        let to = path.into();
        match &self.source {
            Source::Path(from) => copy_path(from.clone(), to).await,
            Source::Uri(uri) => platform::save_uri(uri.clone(), to).await,
            #[cfg(web)]
            Source::Web(_) => Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "a page has no files to copy to",
            )),
        }
    }
}

/// A file on the disk, read from a thread made for waiting.
#[cfg(not(web))]
async fn read_path(path: PathBuf) -> std::io::Result<Vec<u8>> {
    blocking::unblock(move || std::fs::read(path)).await
}

#[cfg(not(web))]
async fn copy_path(from: PathBuf, to: PathBuf) -> std::io::Result<()> {
    blocking::unblock(move || std::fs::copy(from, to).map(drop)).await
}

/// A page has no paths: never reached, as its files are its own.
#[cfg(web)]
async fn read_path(_path: PathBuf) -> std::io::Result<Vec<u8>> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(web)]
async fn copy_path(_from: PathBuf, _to: PathBuf) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// The type a path's extension says.
#[cfg_attr(not(any(desktop, test)), allow(dead_code))]
fn mime_from_extension(path: &Path) -> Option<String> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let mime = match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "3gp" => "video/3gpp",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "zip" => "application/zip",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        _ => return None,
    };
    Some(mime.to_owned())
}

/// The desktops: the system's open dialog, from a thread made for waiting.
#[cfg(desktop)]
mod platform {
    use std::path::PathBuf;

    use super::{
        kind_extensions, mime_from_extension, FileKind, FilePicker, PickError, PickedFile, Source,
    };

    pub(super) async fn pick(picker: FilePicker) -> Result<Vec<PickedFile>, PickError> {
        let paths = blocking::unblock(move || {
            let mut dialog = crate::FileDialog::new();
            if let Some(title) = &picker.title {
                dialog = dialog.title(title.clone());
            }
            let (name, extensions): (&str, Vec<&str>) = match &picker.kind {
                FileKind::Any => (
                    "Files",
                    picker.extensions.iter().map(String::as_str).collect(),
                ),
                FileKind::Images => ("Pictures", kind_extensions(&picker.kind).to_vec()),
                FileKind::Videos => ("Videos", kind_extensions(&picker.kind).to_vec()),
                FileKind::Media => (
                    "Pictures and videos",
                    kind_extensions(&picker.kind).to_vec(),
                ),
            };
            if !extensions.is_empty() {
                dialog = dialog.filter(name, &extensions);
            }
            if picker.multiple {
                dialog.pick_files()
            } else {
                dialog.pick_file().into_iter().collect()
            }
        })
        .await;
        Ok(paths.into_iter().map(file).collect())
    }

    fn file(path: PathBuf) -> PickedFile {
        PickedFile {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: std::fs::metadata(&path).ok().map(|m| m.len()),
            mime_type: mime_from_extension(&path),
            source: Source::Path(path),
        }
    }

    pub(super) async fn read_uri(_uri: String) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub(super) async fn save_uri(_uri: String, _to: PathBuf) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(android)]
mod platform {
    pub(super) use crate::android_picker::{pick, read_uri, save_uri};
}

#[cfg(web)]
mod platform {
    use std::path::PathBuf;

    pub(super) use super::web::pick;

    pub(super) async fn read_uri(_uri: String) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub(super) async fn save_uri(_uri: String, _to: PathBuf) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(not(any(desktop, android, web)))]
mod platform {
    use std::path::PathBuf;

    use super::{FilePicker, PickError, PickedFile};

    pub(super) async fn pick(_picker: FilePicker) -> Result<Vec<PickedFile>, PickError> {
        Err(PickError::Unsupported)
    }

    pub(super) async fn read_uri(_uri: String) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub(super) async fn save_uri(_uri: String, _to: PathBuf) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

/// The web: a file input, clicked for the person.
#[cfg(web)]
mod web {
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;

    use super::{accept, FilePicker, PickError, PickedFile, Source};

    pub(super) async fn pick(picker: FilePicker) -> Result<Vec<PickedFile>, PickError> {
        let failed = |e: wasm_bindgen::JsValue| PickError::Failed(format!("{e:?}"));
        let document = web_sys::window()
            .and_then(|w| w.document())
            .ok_or(PickError::Unsupported)?;
        let input: web_sys::HtmlInputElement = document
            .create_element("input")
            .map_err(failed)?
            .dyn_into()
            .map_err(|_| PickError::Unsupported)?;
        input.set_type("file");
        input.set_multiple(picker.multiple);
        let accept = accept(&picker.kind, &picker.extensions);
        if !accept.is_empty() {
            input.set_accept(&accept);
        }
        // Answered by `change` when files were chosen, `cancel` when not.
        let (sender, receiver) = async_channel::bounded::<bool>(1);
        // The listeners, kept alive until the answer came.
        let mut listeners: Vec<Closure<dyn FnMut()>> = Vec::new();
        for (event, chosen) in [("change", true), ("cancel", false)] {
            let sender = sender.clone();
            let closure = Closure::<dyn FnMut()>::new(move || {
                let _ = sender.try_send(chosen);
            });
            input
                .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
                .map_err(failed)?;
            listeners.push(closure);
        }
        input.click();
        let chosen = receiver.recv().await.unwrap_or(false);
        drop(listeners);
        if !chosen {
            return Ok(Vec::new());
        }
        let Some(list) = input.files() else {
            return Ok(Vec::new());
        };
        Ok((0..list.length())
            .filter_map(|i| list.get(i))
            .map(|file| PickedFile {
                name: file.name(),
                size: Some(file.size() as u64),
                mime_type: Some(file.type_()).filter(|t| !t.is_empty()),
                source: Source::Web(file),
            })
            .collect())
    }

    pub(super) async fn read(file: &web_sys::File) -> std::io::Result<Vec<u8>> {
        let buffer = wasm_bindgen_futures::JsFuture::from(file.array_buffer())
            .await
            .map_err(|e| std::io::Error::other(format!("{e:?}")))?;
        Ok(js_sys::Uint8Array::new(&buffer).to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_s_input_accepts_what_the_picker_offers() {
        assert_eq!(accept(&FileKind::Images, &[]), "image/*");
        assert_eq!(accept(&FileKind::Media, &[]), "image/*,video/*");
        let picker = FilePicker::new().extensions(&[".PDF", "csv"]);
        assert_eq!(accept(picker.kind(), &picker.extensions), ".pdf,.csv");
        assert_eq!(accept(&FileKind::Any, &[]), "");
    }

    #[test]
    fn the_kinds_name_their_extensions() {
        assert!(kind_extensions(&FileKind::Images).contains(&"jpg"));
        assert!(!kind_extensions(&FileKind::Images).contains(&"mp4"));
        assert!(kind_extensions(&FileKind::Videos).contains(&"mov"));
        let media = kind_extensions(&FileKind::Media);
        assert!(media.contains(&"heic") && media.contains(&"webm"));
        assert!(kind_extensions(&FileKind::Any).is_empty());
    }

    #[test]
    fn a_path_s_type_comes_from_its_extension() {
        assert_eq!(
            mime_from_extension(Path::new("a/Holiday.JPG")).as_deref(),
            Some("image/jpeg")
        );
        assert_eq!(
            mime_from_extension(Path::new("notes.csv")).as_deref(),
            Some("text/csv")
        );
        assert_eq!(mime_from_extension(Path::new("README")), None);
        assert_eq!(mime_from_extension(Path::new("x.unknownext")), None);
    }

    #[test]
    fn the_last_kind_asked_wins() {
        let picker = FilePicker::new().extensions(&["pdf"]).images();
        assert_eq!(picker.kind(), &FileKind::Images);
        let picker = FilePicker::new().videos().extensions(&["pdf"]);
        assert_eq!(picker.kind(), &FileKind::Any);
        assert!(FilePicker::new().multiple().multiple);
    }
}

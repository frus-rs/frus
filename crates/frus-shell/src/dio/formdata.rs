// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`FormData`] and [`MultipartFile`]: fields and files sent as `multipart/form-data`.

use std::hash::{BuildHasher, RandomState};
use std::io::{self, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use super::headers::Headers;

/// Where a [`MultipartFile`]'s bytes come from.
#[derive(Clone)]
enum FileSource {
    /// Bytes held in memory, shared cheaply across clones.
    Bytes(Arc<Vec<u8>>),
    /// A file on disk, read lazily when the part is sent (streamed, never held whole in
    /// memory). Native only.
    #[cfg(not(web))]
    Path(std::path::PathBuf),
    /// A one-shot reader, consumed the first time the form is sent.
    Stream(Arc<Mutex<Option<Box<dyn Read + Send>>>>),
}

/// A file within a [`FormData`] body: its bytes, a filename, a content type, and any
/// per-part headers.
///
/// Make one from bytes, a string, a file on disk (streamed as it is sent), or a reader of a
/// known length:
///
/// ```no_run
/// use frus_shell::dio::MultipartFile;
///
/// # async fn run() -> std::io::Result<()> {
/// let from_bytes = MultipartFile::from_bytes(vec![0u8, 1, 2]).filename("blob.bin");
/// let from_text = MultipartFile::from_string("hello").filename("note.txt");
/// let from_disk = MultipartFile::from_file("/path/photo.jpg").await?;
/// # Ok(()) }
/// ```
#[non_exhaustive]
pub struct MultipartFile {
    source: FileSource,
    /// How many bytes the file holds.
    len: u64,
    /// The filename sent in the part's `Content-Disposition`, if any.
    pub filename: Option<String>,
    /// The part's `Content-Type`. `application/octet-stream` unless set.
    pub content_type: String,
    /// Extra headers sent with the part, besides `Content-Disposition` and `Content-Type`.
    pub headers: Headers,
}

impl Clone for MultipartFile {
    fn clone(&self) -> Self {
        Self {
            source: self.source.clone(),
            len: self.len,
            filename: self.filename.clone(),
            content_type: self.content_type.clone(),
            headers: self.headers.clone(),
        }
    }
}

impl std::fmt::Debug for MultipartFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MultipartFile")
            .field("len", &self.len)
            .field("filename", &self.filename)
            .field("content_type", &self.content_type)
            .finish_non_exhaustive()
    }
}

/// `application/octet-stream`: the content type of a file part that names none.
const OCTET_STREAM: &str = "application/octet-stream";

impl MultipartFile {
    /// A file made of `bytes` (`application/octet-stream` by default).
    pub fn from_bytes(bytes: impl Into<Vec<u8>>) -> Self {
        let bytes = bytes.into();
        Self {
            len: bytes.len() as u64,
            source: FileSource::Bytes(Arc::new(bytes)),
            filename: None,
            content_type: OCTET_STREAM.to_string(),
            headers: Headers::new(),
        }
    }

    /// A file made of the UTF-8 bytes of `text` (`text/plain; charset=utf-8` by default).
    pub fn from_string(text: impl Into<String>) -> Self {
        let bytes = text.into().into_bytes();
        Self {
            len: bytes.len() as u64,
            source: FileSource::Bytes(Arc::new(bytes)),
            filename: None,
            content_type: "text/plain; charset=utf-8".to_string(),
            headers: Headers::new(),
        }
    }

    /// A file read from `path` on disk, streamed as the request is sent rather than held in
    /// memory. The filename defaults to the path's last component. Native only.
    ///
    /// The file's **length is read now** (for the `Content-Length`) and its contents are read
    /// as the request is sent: if the file is resized between the two, the length sent will
    /// not match the bytes and the send fails or is truncated. Build the form just before
    /// sending it, over a file nothing else is writing.
    #[cfg(not(web))]
    pub async fn from_file(path: impl Into<std::path::PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let (len, name) = blocking::unblock({
            let path = path.clone();
            move || {
                let len = std::fs::metadata(&path)?.len();
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                io::Result::Ok((len, name))
            }
        })
        .await?;
        Ok(Self {
            source: FileSource::Path(path),
            len,
            filename: name,
            content_type: OCTET_STREAM.to_string(),
            headers: Headers::new(),
        })
    }

    /// A file read from `reader`, which must yield exactly `length` bytes. The reader is
    /// consumed the first time the form is sent; a second send fails (clone the
    /// [`FormData`] or rebuild it to send again).
    pub fn from_stream(reader: impl Read + Send + 'static, length: u64) -> Self {
        Self {
            source: FileSource::Stream(Arc::new(Mutex::new(Some(Box::new(reader))))),
            len: length,
            filename: None,
            content_type: OCTET_STREAM.to_string(),
            headers: Headers::new(),
        }
    }

    /// Sets the [`filename`](MultipartFile::filename).
    pub fn filename(mut self, name: impl Into<String>) -> Self {
        self.filename = Some(name.into());
        self
    }

    /// Sets the [`content_type`](MultipartFile::content_type).
    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = content_type.into();
        self
    }

    /// Adds a per-part header.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.set(name, value);
        self
    }

    /// How many bytes the file holds.
    pub fn length(&self) -> u64 {
        self.len
    }
}

/// Fields and files sent together as one `multipart/form-data` body.
///
/// Add text [`field`](FormData::field)s and [`file`](FormData::file)s, then send it as the
/// request's body. Its `Content-Type`, boundary and `Content-Length` are set for you.
///
/// ```no_run
/// use frus_shell::dio::{Dio, FormData, MultipartFile};
///
/// # async fn run() -> Result<(), frus_shell::dio::DioException> {
/// let form = FormData::new()
///     .field("title", "A photo")
///     .file("photo", MultipartFile::from_file("/path/photo.jpg").await.unwrap());
/// let response = Dio::new().post("https://example.com/upload").data(form).await?;
/// # let _ = response; Ok(()) }
/// ```
///
/// A `FormData` is **single-use** when it holds a file made with
/// [`MultipartFile::from_stream`] (the stream is read once); files from bytes, a string or
/// disk may be sent again. Clone it to keep the fields and the re-readable files.
#[derive(Clone)]
#[non_exhaustive]
pub struct FormData {
    /// The text fields, in order. A name may appear more than once.
    pub fields: Vec<(String, String)>,
    files: Vec<(String, MultipartFile)>,
    boundary: String,
}

impl Default for FormData {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for FormData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormData")
            .field("fields", &self.fields)
            .field(
                "files",
                &self.files.iter().map(|(n, _)| n).collect::<Vec<_>>(),
            )
            .field("boundary", &self.boundary)
            .finish()
    }
}

impl FormData {
    /// An empty form, with a fresh random boundary.
    pub fn new() -> Self {
        Self {
            fields: Vec::new(),
            files: Vec::new(),
            boundary: random_boundary(),
        }
    }

    /// Adds the text field `name = value`.
    pub fn field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((name.into(), value.into()));
        self
    }

    /// Adds a text field `name = value` in place.
    pub fn add_field(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.fields.push((name.into(), value.into()));
    }

    /// Adds the file `file` under the field `name`.
    pub fn file(mut self, name: impl Into<String>, file: MultipartFile) -> Self {
        self.files.push((name.into(), file));
        self
    }

    /// Adds the file `file` under the field `name` in place.
    pub fn add_file(&mut self, name: impl Into<String>, file: MultipartFile) {
        self.files.push((name.into(), file));
    }

    /// The files, in order.
    pub fn files(&self) -> impl Iterator<Item = (&str, &MultipartFile)> {
        self.files.iter().map(|(n, f)| (n.as_str(), f))
    }

    /// The boundary that separates the parts.
    pub fn boundary(&self) -> &str {
        &self.boundary
    }

    /// The `Content-Type` of the body, boundary included.
    pub fn content_type(&self) -> String {
        format!("multipart/form-data; boundary={}", self.boundary)
    }

    /// How many bytes the whole body is.
    pub fn content_length(&self) -> u64 {
        let mut total = 0u64;
        for (name, value) in &self.fields {
            total += field_header(&self.boundary, name).len() as u64;
            total += value.len() as u64;
            total += 2; // trailing CRLF
        }
        for (name, file) in &self.files {
            total += file_header(&self.boundary, name, file).len() as u64;
            total += file.len;
            total += 2; // trailing CRLF
        }
        total += self.boundary.len() as u64 + 6; // "--" boundary "--\r\n"
        total
    }

    /// The ordered pieces of the body: header bytes and file sources, moved out of the form.
    fn into_segments(self) -> Vec<Segment> {
        let mut segments = Vec::new();
        for (name, value) in self.fields {
            segments.push(Segment::Bytes(
                field_header(&self.boundary, &name).into_bytes(),
            ));
            segments.push(Segment::Bytes(value.into_bytes()));
            segments.push(Segment::Bytes(b"\r\n".to_vec()));
        }
        for (name, file) in self.files {
            segments.push(Segment::Bytes(
                file_header(&self.boundary, &name, &file).into_bytes(),
            ));
            segments.push(Segment::File(file.source));
            segments.push(Segment::Bytes(b"\r\n".to_vec()));
        }
        segments.push(Segment::Bytes(
            format!("--{}--\r\n", self.boundary).into_bytes(),
        ));
        segments
    }

    /// The body as a lazily-read stream, with its known length: the native request body.
    #[cfg(not(web))]
    pub(crate) fn into_request_body(self) -> super::adapter::RequestBody {
        let len = self.content_length();
        let segments = self.into_segments();
        super::adapter::RequestBody::from_stream(Some(len), move || {
            Ok(Box::new(MultipartReader::new(segments)))
        })
    }

    /// The whole body in memory: the web request body (no streaming from disk there), and
    /// what the tests check the stream against.
    #[cfg(any(web, test))]
    pub(crate) fn into_bytes(self) -> io::Result<Vec<u8>> {
        let capacity = self.content_length() as usize;
        let mut reader = MultipartReader::new(self.into_segments());
        let mut out = Vec::with_capacity(capacity);
        reader.read_to_end(&mut out)?;
        Ok(out)
    }
}

/// One ordered piece of a multipart body.
enum Segment {
    Bytes(Vec<u8>),
    File(FileSource),
}

/// The `Content-Disposition` header of a text field, including the leading boundary.
fn field_header(boundary: &str, name: &str) -> String {
    format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n",
        header_escape(name)
    )
}

/// The headers of a file part, including the leading boundary.
fn file_header(boundary: &str, name: &str, file: &MultipartFile) -> String {
    let mut head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"",
        header_escape(name)
    );
    if let Some(filename) = &file.filename {
        head.push_str(&format!("; filename=\"{}\"", header_escape(filename)));
    }
    head.push_str(&format!(
        "\r\nContent-Type: {}\r\n",
        no_crlf(&file.content_type)
    ));
    for (hname, values) in file.headers.iter() {
        for value in values {
            head.push_str(&format!("{}: {}\r\n", no_crlf(hname), no_crlf(value)));
        }
    }
    head.push_str("\r\n");
    head
}

/// Escapes a name or filename for a quoted header parameter: CR, LF and `"` percent-encoded,
/// the rest (unicode included) left as it is, as a browser does.
fn header_escape(s: &str) -> String {
    s.replace('\r', "%0D")
        .replace('\n', "%0A")
        .replace('"', "%22")
}

/// Strips CR and LF from an unquoted header value (a content type or a custom header), so it
/// cannot inject a line break and forge further MIME headers.
fn no_crlf(s: &str) -> String {
    s.replace('\r', "%0D").replace('\n', "%0A")
}

/// A random boundary unlikely to appear in any body.
fn random_boundary() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seed = RandomState::new();
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let a = seed.hash_one(n);
    let b = seed.hash_one(n.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29));
    format!("----frusFormBoundary{a:016x}{b:016x}")
}

/// Reads the segments of a multipart body one after another, opening a file only when its
/// part is reached.
struct MultipartReader {
    segments: std::collections::VecDeque<Segment>,
    current: Option<Box<dyn Read + Send>>,
}

impl MultipartReader {
    fn new(segments: Vec<Segment>) -> Self {
        Self {
            segments: segments.into(),
            current: None,
        }
    }

    /// Opens the next segment as a reader, if any.
    fn advance(&mut self) -> io::Result<bool> {
        let Some(segment) = self.segments.pop_front() else {
            return Ok(false);
        };
        self.current = Some(match segment {
            Segment::Bytes(bytes) => Box::new(io::Cursor::new(bytes)),
            Segment::File(FileSource::Bytes(bytes)) => Box::new(SharedCursor::new(bytes)),
            #[cfg(not(web))]
            Segment::File(FileSource::Path(path)) => Box::new(std::fs::File::open(path)?),
            Segment::File(FileSource::Stream(slot)) => {
                let reader = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
                match reader {
                    Some(reader) => reader,
                    None => {
                        return Err(io::Error::other(
                            "this FormData's file stream was already sent; clone the form or \
                             rebuild it to send again",
                        ))
                    }
                }
            }
        });
        Ok(true)
    }
}

impl Read for MultipartReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.current.is_none() && !self.advance()? {
                return Ok(0);
            }
            let reader = self.current.as_mut().expect("advance set a reader");
            let n = reader.read(buf)?;
            if n == 0 {
                self.current = None;
                continue;
            }
            return Ok(n);
        }
    }
}

/// A `Read` over bytes shared behind an `Arc`, so a file made from bytes can be sent again.
struct SharedCursor {
    bytes: Arc<Vec<u8>>,
    pos: usize,
}

impl SharedCursor {
    fn new(bytes: Arc<Vec<u8>>) -> Self {
        Self { bytes, pos: 0 }
    }
}

impl Read for SharedCursor {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let remaining = &self.bytes[self.pos..];
        let n = remaining.len().min(buf.len());
        buf[..n].copy_from_slice(&remaining[..n]);
        self.pos += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_length_matches_the_bytes() {
        let form = FormData::new()
            .field("title", "A photo")
            .field("tag", "sunset")
            .file(
                "photo",
                MultipartFile::from_bytes(vec![1u8, 2, 3, 4, 5]).filename("p.bin"),
            );
        let len = form.content_length();
        let bytes = form.into_bytes().unwrap();
        assert_eq!(len as usize, bytes.len());
    }

    #[test]
    fn the_body_has_the_parts_and_boundary() {
        let form = FormData::new().field("name", "Ada").file(
            "avatar",
            MultipartFile::from_string("pixels")
                .filename("a.txt")
                .content_type("text/plain"),
        );
        let boundary = form.boundary().to_string();
        let bytes = form.into_bytes().unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains(&format!("--{boundary}\r\n")));
        assert!(text.contains("Content-Disposition: form-data; name=\"name\"\r\n\r\nAda\r\n"));
        assert!(text.contains(
            "Content-Disposition: form-data; name=\"avatar\"; filename=\"a.txt\"\r\n\
             Content-Type: text/plain\r\n\r\npixels\r\n"
        ));
        assert!(text.ends_with(&format!("--{boundary}--\r\n")));
    }

    #[test]
    fn a_stream_file_is_single_use() {
        let form = FormData::new().file(
            "f",
            MultipartFile::from_stream(io::Cursor::new(b"abc".to_vec()), 3),
        );
        let clone = form.clone();
        assert!(form.into_bytes().is_ok());
        // The clone shares the one-shot stream, now consumed.
        assert!(clone.into_bytes().is_err());
    }

    #[test]
    fn crlf_in_a_content_type_or_header_cannot_inject() {
        let form = FormData::new().file(
            "f",
            MultipartFile::from_bytes(b"x".to_vec())
                .content_type("image/png\r\nX-Injected: ct")
                .header("X-Note", "a\r\nX-Injected: hdr"),
        );
        let text = String::from_utf8(form.into_bytes().unwrap()).unwrap();
        // The injected header names never appear on a line of their own.
        assert!(!text.contains("\r\nX-Injected:"));
        // The CRLF was percent-encoded in place instead.
        assert!(text.contains("Content-Type: image/png%0D%0AX-Injected: ct\r\n"));
        assert!(text.contains("X-Note: a%0D%0AX-Injected: hdr\r\n"));
    }

    #[test]
    fn unicode_filename_is_kept_and_quotes_escaped() {
        let form = FormData::new().file(
            "f",
            MultipartFile::from_bytes(b"x".to_vec()).filename("r\u{00e9}sum\u{00e9} \"1\".pdf"),
        );
        let text = String::from_utf8(form.into_bytes().unwrap()).unwrap();
        assert!(text.contains("filename=\"r\u{00e9}sum\u{00e9} %221%22.pdf\""));
    }
}

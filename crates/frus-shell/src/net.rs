// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Cross-platform HTTP, behind the `net` feature.
//!
//! Two levels of API, one of each for all three platforms — desktop, Android, Web:
//!
//! - [`fetch(url)`](fetch) — the **shortcut**: a text GET, to be `await`ed directly.
//! - [`Request`] — the **builder** for when more is needed: a method (`POST`, `PUT`,
//!   …), **headers**, a **body**, a **timeout**. Finish with [`Request::send`].
//!
//! ```ignore
//! use frus_shell::{Command, Request};
//!
//! // A plain GET.
//! Msg::Load => Command::perform_async(async {
//!     match frus_shell::fetch("https://example.com/api").await {
//!         Ok(body) => Msg::Loaded(body),
//!         Err(err) => Msg::Failed(err.to_string()),
//!     }
//! }),
//!
//! // A JSON POST with a header and a deadline.
//! Msg::Save(json) => Command::perform_async(async move {
//!     let res = Request::post("https://example.com/api")
//!         .header("Content-Type", "application/json")
//!         .body(json)
//!         .timeout(std::time::Duration::from_secs(10))
//!         .send()
//!         .await;
//!     match res { Ok(_) => Msg::Saved, Err(e) => Msg::Failed(e.to_string()) }
//! }),
//! ```
//!
//! - **Web**: the browser's `fetch` (`window.fetch`) through `web-sys`, natively
//!   asynchronous; the timeout is armed by an `AbortController` plus `setTimeout`.
//! - **Native**: the blocking `ureq` client, moved onto the blocking pool
//!   (`blocking::unblock`) and awaited from there, so the request occupies a thread
//!   sized for waiting rather than one of the executor's few workers. TLS included.
//!   Before milestone 303 every effect had a thread to itself and blocking it was
//!   harmless; that is no longer true, and this is where it stopped being true.
//!
//! **JSON** (the `json` feature): [`Request::json_body`] posts a `Serialize` value and
//! [`Request::send_json`] deserialises the response into a `T: DeserializeOwned` —
//! enough to surface a typed `RemoteData<T>` rather than a `RemoteData<String>` to
//! re-parse.

use std::fmt;
use std::time::Duration;

/// A [`Request`]'s HTTP method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `GET`: read a resource.
    Get,
    /// `POST`: send data for the server to process, most often to create something.
    Post,
    /// `PUT`: replace a resource with the body sent.
    Put,
    /// `DELETE`: remove a resource.
    Delete,
    /// `PATCH`: change part of a resource.
    Patch,
    /// `HEAD`: like `GET`, but answered with the headers and no body.
    Head,
}

impl Method {
    /// The HTTP verb spelled out (`"GET"`, `"POST"`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
            Method::Patch => "PATCH",
            Method::Head => "HEAD",
        }
    }
}

/// Why a request failed.
#[derive(Debug, Clone)]
pub enum FetchError {
    /// A network or transport failure: DNS, connection, TLS, timeout, a bad request.
    Network(String),
    /// The response carries a non-2xx **status code**.
    Status(u16),
    /// The response could not be read as text: invalid UTF-8, a non-textual body.
    Decode(String),
    /// Given up because nobody wanted the answer any more: an image that left the screen
    /// before its download ended (milestone 795).
    Cancelled,
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FetchError::Network(m) => write!(f, "network error: {m}"),
            FetchError::Status(c) => write!(f, "HTTP status {c}"),
            FetchError::Decode(m) => write!(f, "decode error: {m}"),
            FetchError::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for FetchError {}

/// An HTTP request to build, then [`send`](Request::send).
///
/// Built by chaining — the method first ([`get`](Request::get),
/// [`post`](Request::post), …), then headers, body and timeout as needed:
///
/// ```ignore
/// Request::post(url).header("Accept", "application/json").body(payload).send().await
/// ```
#[derive(Debug, Clone)]
pub struct Request {
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    timeout: Option<Duration>,
    /// A **deferred** error left behind by a fallible builder step — for instance
    /// [`json_body`](Request::json_body) when serialisation fails. [`send`](Request::send)
    /// surfaces it as is, which keeps the chaining fluent; `reqwest`'s builder does
    /// the same.
    error: Option<FetchError>,
}

impl Request {
    /// A request for `method` to `url`, with no header, body or timeout.
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: None,
            timeout: None,
            error: None,
        }
    }

    /// Shortcut: a `GET` request.
    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }
    /// Shortcut: a `POST` request.
    pub fn post(url: impl Into<String>) -> Self {
        Self::new(Method::Post, url)
    }
    /// Shortcut: a `PUT` request.
    pub fn put(url: impl Into<String>) -> Self {
        Self::new(Method::Put, url)
    }
    /// Shortcut: a `DELETE` request.
    pub fn delete(url: impl Into<String>) -> Self {
        Self::new(Method::Delete, url)
    }

    /// Adds a header; they accumulate, so calling this again overwrites nothing.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Sets the request's body, as text. The last call wins.
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// The deadline before giving up (`FetchError::Network`). Without this call the
    /// client imposes no deadline of its own.
    pub fn timeout(mut self, dur: Duration) -> Self {
        self.timeout = Some(dur);
        self
    }

    /// Serialises `body` to **JSON** as the request's body, and sets the
    /// `Content-Type: application/json` header (the `json` feature).
    ///
    /// The chaining stays fluent: a serialisation error, which is rare, is **deferred**
    /// and comes out of [`send`](Request::send) rather than breaking the call.
    ///
    /// ```ignore
    /// Request::post(url).json_body(&payload).send().await
    /// ```
    #[cfg(feature = "json")]
    pub fn json_body<B: serde::Serialize>(mut self, body: &B) -> Self {
        match serde_json::to_string(body) {
            Ok(json) => {
                self.headers
                    .push(("Content-Type".to_string(), "application/json".to_string()));
                self.body = Some(json);
            }
            Err(err) => self.error = Some(FetchError::Decode(err.to_string())),
        }
        self
    }

    /// Sends the request and **deserialises** the JSON response into `T` (the `json`
    /// feature).
    ///
    /// Equivalent to [`send`](Request::send) followed by `serde_json::from_str`; a body
    /// that cannot be read, or does not match `T`, yields a [`FetchError::Decode`].
    ///
    /// ```ignore
    /// let user: User = Request::get(url).send_json().await?;
    /// ```
    #[cfg(feature = "json")]
    pub async fn send_json<T: serde::de::DeserializeOwned>(self) -> Result<T, FetchError> {
        let body = self.send().await?;
        decode_json(&body)
    }

    /// Runs the request and returns the response's body as **text**.
    ///
    /// A convenience over [`send_bytes`](Request::send_bytes): a response is bytes, and
    /// this is the UTF-8 step. A body that is not valid UTF-8 is a
    /// [`FetchError::Decode`], which is the same answer it has always given.
    pub async fn send(self) -> Result<String, FetchError> {
        let bytes = self.send_bytes().await?;
        String::from_utf8(bytes).map_err(|e| FetchError::Decode(e.to_string()))
    }

    /// Runs the request and returns the response's body as **bytes**.
    ///
    /// What an image, a font, a PDF or a zip needs, and what the transport had all
    /// along — [`send`](Request::send) is this plus a UTF-8 conversion.
    ///
    /// The body is capped at [`MAX_RESPONSE_BYTES`]; a longer one is a
    /// [`FetchError::Decode`]. A client that reads an unbounded body from a server it
    /// does not control can be made to run out of memory by that server, which is why
    /// `ureq`'s own text reader has a limit and why this one does.
    ///
    /// **Native**: the blocking `ureq` client, run inside the future. **Web**:
    /// `window.fetch`.
    pub async fn send_bytes(self) -> Result<Vec<u8>, FetchError> {
        let response = self.send_response().await?;
        if response.status == 304 {
            // Only a request that asked with `If-None-Match` or `If-Modified-Since` gets
            // this, and then it wanted the status: `send_response` is the one for it.
            return Err(FetchError::Status(304));
        }
        Ok(response.body)
    }

    /// Runs the request and returns the whole [`Response`]: the status, the headers and
    /// the body (milestone 795).
    ///
    /// What a cache needs: the `Cache-Control`, `ETag` and `Last-Modified` headers, and a
    /// `304 Not Modified` told apart from a `200`. A status of 400 or more is still a
    /// [`FetchError::Status`], as it is for [`send`](Request::send).
    ///
    /// ```no_run
    /// # async fn run() -> Result<(), frus_shell::FetchError> {
    /// let response = frus_shell::Request::get("https://example.com/logo.png")
    ///     .send_response()
    ///     .await?;
    /// let etag = response.header("ETag").map(str::to_string);
    /// println!("{} bytes, {:?}", response.body().len(), etag);
    /// # Ok(()) }
    /// ```
    pub async fn send_response(self) -> Result<Response, FetchError> {
        self.send_response_while(|| true).await
    }

    /// [`send_response`](Request::send_response), giving up with
    /// [`FetchError::Cancelled`] as soon as `wanted` answers `false`: asked before the
    /// request is made and between the chunks of the body. How an image nobody shows any
    /// more stops its download.
    #[cfg(not(web))]
    pub(crate) async fn send_response_while(
        self,
        wanted: impl Fn() -> bool + Send + 'static,
    ) -> Result<Response, FetchError> {
        if let Some(err) = self.error {
            return Err(err);
        }
        // `ureq` is a **blocking** client, and this is an `async fn`: run it on the
        // blocking pool and await that, rather than calling it here.
        //
        // Calling it here would compile and work, and would quietly hold one of the
        // executor's four workers for the whole round trip — so five slow requests
        // would stop every other effect in the application, timers included. The
        // shape of the bug is the reason this crate exists: a call that blocks needs a
        // thread, and the point of milestone 303 is that *waiting* no longer does.
        blocking::unblock(move || {
            if !wanted() {
                return Err(FetchError::Cancelled);
            }
            // An agent per request: what it is configured with is this request's own —
            // its timeout over the whole exchange — and a status of 400 or more comes back
            // as an error, as `fetch` reports it.
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(self.timeout)
                .http_status_as_error(true)
                .tls_config(tls_config().build())
                .build()
                .into();
            let mut req = ureq::http::Request::builder()
                .method(self.method.as_str())
                .uri(&self.url);
            for (name, value) in &self.headers {
                req = req.header(name, value);
            }
            let malformed = |e: ureq::http::Error| FetchError::Network(e.to_string());
            let result = match self.body {
                Some(body) => agent.run(req.body(body).map_err(malformed)?),
                None => agent.run(req.body(()).map_err(malformed)?),
            };
            match result {
                Ok(mut resp) => {
                    use std::io::Read;
                    let status = resp.status().as_u16();
                    let headers = resp
                        .headers()
                        .iter()
                        .filter_map(|(name, value)| {
                            Some((name.as_str().to_string(), value.to_str().ok()?.to_string()))
                        })
                        .collect();
                    // In chunks, so that a download nobody wants any more stops here. One
                    // byte past the limit, so a body **at** the cap is not mistaken for one
                    // over it: `take(MAX)` fills exactly `MAX` for both.
                    let mut reader = resp
                        .body_mut()
                        .as_reader()
                        .take(MAX_RESPONSE_BYTES as u64 + 1);
                    let mut body = Vec::new();
                    let mut chunk = vec![0u8; 64 * 1024];
                    loop {
                        let read = reader
                            .read(&mut chunk)
                            .map_err(|e| FetchError::Decode(e.to_string()))?;
                        if read == 0 {
                            break;
                        }
                        body.extend_from_slice(&chunk[..read]);
                        if !wanted() {
                            return Err(FetchError::Cancelled);
                        }
                    }
                    if body.len() > MAX_RESPONSE_BYTES {
                        return Err(FetchError::Decode(format!(
                            "response body over {MAX_RESPONSE_BYTES} bytes"
                        )));
                    }
                    Ok(Response {
                        status,
                        headers,
                        body,
                    })
                }
                Err(ureq::Error::StatusCode(code)) => Err(FetchError::Status(code)),
                Err(e) => Err(FetchError::Network(e.to_string())),
            }
        })
        .await
    }

    /// The Web's twin of the native one above: `window.fetch`; the timeout is armed by an
    /// `AbortController` plus `setTimeout`, and disarmed as soon as the response arrives.
    /// `wanted` is asked before the request is made and once the body is in.
    #[cfg(web)]
    pub(crate) async fn send_response_while(
        self,
        wanted: impl Fn() -> bool + 'static,
    ) -> Result<Response, FetchError> {
        if let Some(err) = self.error {
            return Err(err);
        }
        if !wanted() {
            return Err(FetchError::Cancelled);
        }
        use wasm_bindgen::closure::Closure;
        use wasm_bindgen::{JsCast, JsValue};
        use wasm_bindgen_futures::JsFuture;

        let window = web_sys::window().ok_or_else(|| FetchError::Network("no window".into()))?;

        let init = web_sys::RequestInit::new();
        init.set_method(self.method.as_str());

        if !self.headers.is_empty() {
            let headers =
                web_sys::Headers::new().map_err(|e| FetchError::Network(format!("{e:?}")))?;
            for (name, value) in &self.headers {
                headers
                    .append(name, value)
                    .map_err(|e| FetchError::Network(format!("{e:?}")))?;
            }
            init.set_headers(&headers);
        }

        if let Some(b) = &self.body {
            init.set_body(&JsValue::from_str(b));
        }

        // The timeout: an AbortController whose signal is handed to the request, and
        // a setTimeout that calls `abort()` once the deadline passes.
        let controller = if self.timeout.is_some() {
            let c = web_sys::AbortController::new()
                .map_err(|e| FetchError::Network(format!("{e:?}")))?;
            init.set_signal(Some(&c.signal()));
            Some(c)
        } else {
            None
        };

        let request = web_sys::Request::new_with_str_and_init(&self.url, &init)
            .map_err(|e| FetchError::Network(format!("{e:?}")))?;

        // Arm the timer just before sending, and keep the `Closure` alive until the
        // request ends; it is disarmed before being freed.
        let mut _timer_closure = None;
        let timeout_handle = if let (Some(dur), Some(controller)) = (self.timeout, controller) {
            let ms = dur.as_millis().min(i32::MAX as u128) as i32;
            let closure = Closure::<dyn FnMut()>::new(move || controller.abort());
            let handle = window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    closure.as_ref().unchecked_ref(),
                    ms,
                )
                .map_err(|e| FetchError::Network(format!("{e:?}")))?;
            _timer_closure = Some(closure);
            Some(handle)
        } else {
            None
        };

        let resp_val = JsFuture::from(window.fetch_with_request(&request)).await;

        // Disarm the timer whatever the outcome, after which the `Closure` may die.
        if let Some(handle) = timeout_handle {
            window.clear_timeout_with_handle(handle);
        }

        let resp_val = resp_val.map_err(|e| FetchError::Network(format!("{e:?}")))?;
        let resp: web_sys::Response = resp_val
            .dyn_into()
            .map_err(|_| FetchError::Network("invalid response".into()))?;
        let status = resp.status();
        if !resp.ok() && status != 304 {
            return Err(FetchError::Status(status));
        }
        let mut headers = Vec::new();
        if let Ok(Some(iter)) = js_sys::try_iter(&resp.headers()) {
            for pair in iter.flatten() {
                let pair = js_sys::Array::from(&pair);
                if let (Some(name), Some(value)) =
                    (pair.get(0).as_string(), pair.get(1).as_string())
                {
                    headers.push((name, value));
                }
            }
        }
        // `arrayBuffer()` rather than `text()`: the same body without the browser
        // deciding it is a string. The UTF-8 step is `send`'s, and only when asked for.
        let buffer_promise = resp
            .array_buffer()
            .map_err(|e| FetchError::Decode(format!("{e:?}")))?;
        let buffer = JsFuture::from(buffer_promise)
            .await
            .map_err(|e| FetchError::Decode(format!("{e:?}")))?;
        let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(FetchError::Decode(format!(
                "response body over {MAX_RESPONSE_BYTES} bytes"
            )));
        }
        if !wanted() {
            return Err(FetchError::Cancelled);
        }
        Ok(Response {
            status,
            headers,
            body: bytes,
        })
    }
}

/// What a server answered: the status, the headers and the body. See
/// [`Request::send_response`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    /// A response put together by hand: for tests, and for a host that has its own client.
    ///
    /// ```
    /// use frus_shell::net::Response;
    /// let response = Response::new(200, vec![("ETag".into(), "v1".into())], b"hi".to_vec());
    /// assert_eq!(response.header("etag"), Some("v1"));
    /// ```
    pub fn new(status: u16, headers: Vec<(String, String)>, body: Vec<u8>) -> Self {
        Self {
            status,
            headers,
            body,
        }
    }

    /// The status code: `200`, or `304` for a conditional request the server says is
    /// still current.
    pub fn status(&self) -> u16 {
        self.status
    }

    /// The first header called `name`, whatever its case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Every header, in the order the transport handed them over.
    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    /// The body.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The body, owned.
    pub fn into_body(self) -> Vec<u8> {
        self.body
    }
}

/// Shortcut: GETs `url` and returns the body as text. Equivalent to
/// `Request::get(url).send().await`. See the module documentation.
pub async fn fetch(url: impl Into<String>) -> Result<String, FetchError> {
    Request::get(url).send().await
}

/// Shortcut: GETs `url` and returns the body as **bytes**. Equivalent to
/// `Request::get(url).send_bytes().await`.
pub async fn fetch_bytes(url: impl Into<String>) -> Result<Vec<u8>, FetchError> {
    Request::get(url).send_bytes().await
}

/// The largest response body either transport will hand back: **32 MiB**.
///
/// A client that reads an unbounded body from a server it does not control can be made
/// to run out of memory by that server, so there has to be a number. This one is large
/// enough for the things bytes are wanted for — a photograph, a font, a document — and
/// small enough to be a limit rather than a formality. Anything bigger is a download,
/// which wants streaming to a file rather than a `Vec` in memory, and that is a
/// different tool.
pub const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

/// The cryptography of every TLS connection: `ring`, which needs nothing but a C compiler. One for
/// all, as ureq gives a connection back only to a request that has the same.
///
/// rustls calls `ring` deprecated for having no post-quantum key exchange. The other choice,
/// `aws-lc-rs`, builds a large C library on the machine of everyone who makes an application.
#[cfg(not(web))]
#[allow(deprecated)]
pub(crate) fn tls_provider() -> std::sync::Arc<rustls::crypto::CryptoProvider> {
    use std::sync::{Arc, OnceLock};
    static PROVIDER: OnceLock<Arc<rustls::crypto::CryptoProvider>> = OnceLock::new();
    PROVIDER
        .get_or_init(|| Arc::new(rustls::crypto::ring::default_provider()))
        .clone()
}

/// What the TLS of a request begins with. An `https` request fails without the provider, as ureq
/// is built with none of its own.
#[cfg(not(web))]
pub(crate) fn tls_config() -> ureq::tls::TlsConfigBuilder {
    ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(tls_provider())
}

/// Deserialises a JSON body into `T`, a parse error becoming [`FetchError::Decode`].
/// Kept — and tested — apart from the network I/O. See [`Request::send_json`].
#[cfg(feature = "json")]
fn decode_json<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, FetchError> {
    serde_json::from_str(body).map_err(|err| FetchError::Decode(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_display_is_readable() {
        assert_eq!(FetchError::Status(404).to_string(), "HTTP status 404");
        assert!(FetchError::Network("dns".into())
            .to_string()
            .contains("dns"));
        assert!(FetchError::Decode("utf8".into())
            .to_string()
            .contains("utf8"));
    }

    #[test]
    fn method_verbs() {
        assert_eq!(Method::Get.as_str(), "GET");
        assert_eq!(Method::Post.as_str(), "POST");
        assert_eq!(Method::Delete.as_str(), "DELETE");
    }

    #[test]
    fn builder_accumulates_headers_body_and_timeout() {
        let r = Request::post("https://example.com/api")
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .body("{}")
            .timeout(Duration::from_secs(5));

        assert_eq!(r.method, Method::Post);
        assert_eq!(r.url, "https://example.com/api");
        assert_eq!(
            r.headers,
            vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Accept".to_string(), "application/json".to_string()),
            ]
        );
        assert_eq!(r.body.as_deref(), Some("{}"));
        assert_eq!(r.timeout, Some(Duration::from_secs(5)));
    }

    #[test]
    fn fetch_shortcut_is_a_bare_get() {
        // `fetch(url)` must add nothing: a GET, with no header, body or timeout.
        let r = Request::get("https://example.com");
        assert_eq!(r.method, Method::Get);
        assert!(r.headers.is_empty());
        assert!(r.body.is_none());
        assert!(r.timeout.is_none());
    }

    #[cfg(feature = "json")]
    #[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[cfg(feature = "json")]
    #[test]
    fn json_body_serializes_and_sets_content_type() {
        let r = Request::post("https://example.com").json_body(&Point { x: 1, y: 2 });
        assert_eq!(r.body.as_deref(), Some(r#"{"x":1,"y":2}"#));
        assert!(r
            .headers
            .iter()
            .any(|(k, v)| k == "Content-Type" && v == "application/json"));
        assert!(r.error.is_none());
    }

    #[cfg(feature = "json")]
    #[test]
    fn decode_json_maps_valid_and_invalid_bodies() {
        let ok: Point = decode_json(r#"{"x":3,"y":4}"#).expect("a valid JSON body");
        assert_eq!(ok, Point { x: 3, y: 4 });

        let bad = decode_json::<Point>("not json");
        assert!(
            matches!(bad, Err(FetchError::Decode(_))),
            "an unreadable body -> Decode"
        );
    }

    /// `fetch_bytes(url)` must add nothing either: the same bare GET as `fetch`, and
    /// the difference is only what comes back.
    #[test]
    fn the_bytes_shortcut_is_the_same_bare_get() {
        let r = Request::get("https://example.com");
        assert_eq!(r.method, Method::Get);
        assert!(r.headers.is_empty() && r.body.is_none() && r.timeout.is_none());
    }

    /// The cap's **value**, so changing it is a deliberate edit rather than a slip.
    ///
    /// What it does is not asserted here and could not usefully be: proving a 32 MiB
    /// limit takes a 32 MiB body. The behaviour that can be checked — that bytes
    /// come back at all, and come back unchanged — lives in `tests/fetch_bytes.rs`,
    /// over a real socket.
    #[test]
    fn the_response_cap_is_the_documented_one() {
        assert_eq!(MAX_RESPONSE_BYTES, 32 * 1024 * 1024);
    }
}

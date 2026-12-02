// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The native engine: [`IoHttpClientAdapter`], over `ureq`.

use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::adapter::{DioFuture, HttpClientAdapter, RequestBody};
use super::exception::DioException;
use super::headers::Headers;
use super::options::{positive, RequestOptions};
use super::params::resolve_location;
use super::response::{reason_phrase, RedirectRecord, ResponseBody};

/// The native engine (desktop, Android, iOS): a blocking HTTP/1.1 client with TLS, run on
/// the blocking pool so that a request never holds one of the executor's workers.
///
/// - **Timeouts**: [`connect_timeout`](super::BaseOptions::connect_timeout) bounds the
///   name lookup and the connection, TLS handshake included;
///   [`send_timeout`](super::BaseOptions::send_timeout) bounds sending the body;
///   [`receive_timeout`](super::BaseOptions::receive_timeout) bounds the wait for the
///   answer's headers, and each read of the socket after that (so also a pause in the
///   body).
/// - **Redirects** are followed here, one request at a time, which is how each is
///   recorded: `301`, `302`, `303`, `307` and `308` for a `GET` or a `HEAD`, and `303` for
///   a `POST` (which becomes a `GET`, its body dropped). Other methods get the redirect
///   itself as their answer. Going round in a circle, or past
///   [`max_redirects`](super::BaseOptions::max_redirects), is an
///   [`Unknown`](super::DioExceptionType::Unknown) failure.
/// - **Connections** are pooled and kept open between requests unless
///   [`persistent_connection`](super::BaseOptions::persistent_connection) is off.
/// - **Status text**: the server's own reason phrase is not kept by the client; the
///   [`status_message`](super::Response::status_message) is the standard text of the code.
/// - A **certificate** the platform's roots do not trust fails the request with a
///   [`BadCertificate`](super::DioExceptionType::BadCertificate).
pub struct IoHttpClientAdapter {
    agent: Mutex<Option<ureq::Agent>>,
    // Set by `close(true)`: the requests under way stop waiting at once. Closing a socket
    // does not wake a read blocked on it everywhere (Windows), so the future does not
    // rely on that.
    forced: Arc<async_lock::OnceCell<()>>,
}

impl Default for IoHttpClientAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for IoHttpClientAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IoHttpClientAdapter")
            .finish_non_exhaustive()
    }
}

impl IoHttpClientAdapter {
    /// An engine with its own pool of connections.
    pub fn new() -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // The status is the client's to judge, and the redirects are followed below,
            // one at a time, so that each can be recorded.
            .http_status_as_error(false)
            .max_redirects(0)
            // `QUERY`, and whatever else a server understands.
            .allow_non_standard_methods(true)
            .build()
            .into();
        Self {
            agent: Mutex::new(Some(agent)),
            forced: Arc::new(async_lock::OnceCell::new()),
        }
    }
}

impl HttpClientAdapter for IoHttpClientAdapter {
    fn fetch(
        &self,
        options: RequestOptions,
        body: Option<RequestBody>,
    ) -> DioFuture<Result<ResponseBody, DioException>> {
        let agent = self.agent.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let forced = self.forced.clone();
        Box::pin(async move {
            let Some(agent) = agent else {
                return Err(DioException::unknown(
                    options,
                    "Can't establish a connection after the adapter was closed.",
                ));
            };
            let body = body.and_then(RequestBody::into_bytes);
            let broken_off = options.clone();
            let exchange = blocking::unblock(move || run(&agent, options, body));
            let forced = async move {
                forced.wait().await;
                Err(DioException::connection_error(
                    broken_off,
                    "the client was closed with force while the request was under way",
                ))
            };
            futures_lite::future::or(exchange, forced).await
        })
    }

    fn close(&self, force: bool) {
        let agent = self.agent.lock().unwrap_or_else(|e| e.into_inner()).take();
        if force {
            let _ = self.forced.set_blocking(());
        }
        if let (Some(agent), true) = (agent, force) {
            // Breaks off the requests under way, which hold clones of the same pool.
            agent.shutdown();
        }
    }
}

/// Whether a response of `status` to `method` is a redirect to follow.
fn is_redirect(status: u16, method: &str) -> bool {
    match method {
        "GET" | "HEAD" => matches!(status, 301 | 302 | 303 | 307 | 308),
        "POST" => status == 303,
        _ => false,
    }
}

/// The whole exchange, redirects included: blocking.
fn run(
    agent: &ureq::Agent,
    options: RequestOptions,
    mut body: Option<Vec<u8>>,
) -> Result<ResponseBody, DioException> {
    let mut url = options.uri();
    let mut method = options.method.clone();
    let mut headers = options.headers.clone();
    if !options.persistent_connection && !headers.contains("connection") {
        headers.set("Connection", "close");
    }
    let mut redirects: Vec<RedirectRecord> = Vec::new();
    loop {
        let (status, response_headers, bytes) =
            exchange(agent, &options, &method, &url, &headers, body.as_deref())?;
        let location = response_headers.value("location").map(str::to_string);
        let redirect = is_redirect(status, &method);
        if let (true, true, Some(location)) = (options.follow_redirects, redirect, location) {
            if redirects.len() >= options.max_redirects as usize {
                return Err(DioException::unknown(options, "Redirect limit exceeded"));
            }
            let next = resolve_location(&url, &location);
            if next == url || redirects.iter().any(|r| r.location == next) {
                return Err(DioException::unknown(options, "Redirect loop detected"));
            }
            if status == 303 && method == "POST" {
                method = "GET".to_string();
                body = None;
                headers.remove_all(Headers::CONTENT_TYPE_HEADER);
                headers.remove_all(Headers::CONTENT_LENGTH_HEADER);
            }
            redirects.push(RedirectRecord::new(status, method.clone(), next.clone()));
            url = next;
            continue;
        }
        let mut response = ResponseBody::from_bytes(bytes, status).headers(response_headers);
        response.status_message = reason_phrase(status).map(str::to_string);
        response.is_redirect = redirect || !redirects.is_empty();
        response.redirects = redirects;
        return Ok(response);
    }
}

/// One request and its answer.
fn exchange(
    agent: &ureq::Agent,
    options: &RequestOptions,
    method: &str,
    url: &str,
    headers: &Headers,
    body: Option<&[u8]>,
) -> Result<(u16, Headers, Vec<u8>), DioException> {
    let mut builder = ureq::http::Request::builder().method(method).uri(url);
    for (name, values) in headers.iter() {
        for value in values {
            builder = builder.header(name, value);
        }
    }
    let malformed = |e: ureq::http::Error| DioException::unknown(options.clone(), e.to_string());
    let result = match body {
        Some(body) => {
            let request = builder.body(body).map_err(malformed)?;
            agent.run(configure(agent, options, request))
        }
        None => {
            let request = builder.body(()).map_err(malformed)?;
            agent.run(configure(agent, options, request))
        }
    };
    let mut response = result.map_err(|e| map_error(e, options))?;
    let status = response.status().as_u16();
    let mut response_headers = Headers::new();
    for (name, value) in response.headers() {
        response_headers.add(name.as_str(), String::from_utf8_lossy(value.as_bytes()));
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| map_error(ureq::Error::from(e), options))?;
    Ok((status, response_headers, bytes))
}

/// The request with this request's timeouts.
fn configure<S: ureq::AsSendBody>(
    agent: &ureq::Agent,
    options: &RequestOptions,
    request: ureq::http::Request<S>,
) -> ureq::http::Request<S> {
    let connect = positive(options.connect_timeout);
    let send = positive(options.send_timeout);
    let receive = positive(options.receive_timeout);
    agent
        .configure_request(request)
        .timeout_resolve(connect)
        .timeout_connect(connect)
        .timeout_send_body(send)
        .timeout_recv_response(receive)
        .timeout_per_read(receive)
        .build()
}

/// The client's error as a [`DioException`] of the right kind.
fn map_error(error: ureq::Error, options: &RequestOptions) -> DioException {
    use super::exception::DioExceptionType as Kind;
    use ureq::Timeout;
    let limit = |d: Option<Duration>| positive(d).unwrap_or_default();
    let options = options.clone();
    let exception = match &error {
        ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) => {
            DioException::connection_timeout(limit(options.connect_timeout), options)
        }
        ureq::Error::Timeout(Timeout::SendRequest | Timeout::SendBody | Timeout::PerWrite) => {
            DioException::send_timeout(limit(options.send_timeout), options)
        }
        ureq::Error::Timeout(Timeout::RecvResponse | Timeout::RecvBody | Timeout::PerRead) => {
            DioException::receive_timeout(limit(options.receive_timeout), options)
        }
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => {
            DioException::connection_timeout(limit(options.connect_timeout), options)
        }
        ureq::Error::Io(e) => DioException::connection_error(options, e),
        ureq::Error::HostNotFound => DioException::connection_error(options, "host not found"),
        ureq::Error::ConnectionFailed | ureq::Error::ConnectProxyFailed(_) => {
            DioException::connection_error(options, &error)
        }
        _ => {
            let text = error.to_string();
            let lower = text.to_ascii_lowercase();
            if lower.contains("certificate") || lower.contains("unknownissuer") {
                DioException::bad_certificate(options)
            } else if lower.contains("tls") || lower.contains("handshake") {
                DioException::connection_error(options, &text)
            } else {
                DioException::new(options).with_kind(Kind::Unknown)
            }
        }
    };
    exception.with_error(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_redirects_are_followed() {
        for status in [301, 302, 303, 307, 308] {
            assert!(is_redirect(status, "GET") && is_redirect(status, "HEAD"));
        }
        assert!(is_redirect(303, "POST"));
        assert!(!is_redirect(302, "POST") && !is_redirect(307, "PUT"));
        assert!(!is_redirect(200, "GET") && !is_redirect(304, "GET"));
    }

    #[test]
    fn timeouts_map_to_their_kind() {
        use crate::dio::DioExceptionType as Kind;
        let o = RequestOptions::new("");
        let kind = |t| map_error(ureq::Error::Timeout(t), &o).kind;
        assert_eq!(kind(ureq::Timeout::Connect), Kind::ConnectionTimeout);
        assert_eq!(kind(ureq::Timeout::Resolve), Kind::ConnectionTimeout);
        assert_eq!(kind(ureq::Timeout::SendBody), Kind::SendTimeout);
        assert_eq!(kind(ureq::Timeout::PerWrite), Kind::SendTimeout);
        assert_eq!(kind(ureq::Timeout::RecvResponse), Kind::ReceiveTimeout);
        assert_eq!(kind(ureq::Timeout::PerRead), Kind::ReceiveTimeout);
        assert_eq!(
            map_error(ureq::Error::HostNotFound, &o).kind,
            Kind::ConnectionError
        );
        assert_eq!(
            map_error(ureq::Error::BadUri("x".into()), &o).kind,
            Kind::Unknown
        );
    }
}

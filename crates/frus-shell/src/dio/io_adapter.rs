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
use super::params::{origin, resolve_location};
use super::response::{reason_phrase, RedirectRecord, ResponseBody};

/// The native engine (desktop, Android, iOS): a blocking HTTP/1.1 client with TLS, run on
/// the blocking pool so that a request never holds one of the executor's workers.
///
/// - **Timeouts**: [`connect_timeout`](super::BaseOptions::connect_timeout) bounds the
///   name lookup and the connection, TLS handshake included;
///   [`send_timeout`](super::BaseOptions::send_timeout) bounds sending the body;
///   [`receive_timeout`](super::BaseOptions::receive_timeout) bounds the wait for the
///   answer's headers, and each read of the socket after that (so also a pause in the
///   body). When the system itself gives up on a connection (no timeout set), the failure
///   is a [`ReceiveTimeout`](super::DioExceptionType::ReceiveTimeout) while the body is read,
///   and a [`ConnectionTimeout`](super::DioExceptionType::ConnectionTimeout) before the
///   answer's headers are in, whether it came from connecting, sending or waiting: the
///   client does not say which phase it was.
/// - **Redirects** are followed here, one request at a time, which is how each is
///   recorded: `301`, `302`, `303`, `307` and `308` for a `GET` or a `HEAD`, and `303` for
///   a `POST` (which becomes a `GET`, its body dropped). Other methods get the redirect
///   itself as their answer. Going round in a circle, or past
///   [`max_redirects`](super::BaseOptions::max_redirects), is an
///   [`Unknown`](super::DioExceptionType::Unknown) failure. A redirect to another origin
///   (scheme, host or port) does not carry the credentials along: `Authorization`,
///   `Proxy-Authorization`, `Cookie` and their kin are dropped.
/// - **Connections** are pooled and kept open between requests unless
///   [`persistent_connection`](super::BaseOptions::persistent_connection) is off.
/// - **Status text**: the server's own reason phrase is not kept by the client; the
///   [`status_message`](super::Response::status_message) is the standard text of the code.
/// - **Certificates** are checked against the system's trust store on Windows, macOS,
///   Linux and iOS, and against a bundled copy of the Mozilla root certificates on Android
///   (and wherever the system's cannot be read, a Linux without a CA bundle: a warning
///   says so once).
///   A certificate refused (unknown issuer, expired, another name) fails the request with a
///   [`BadCertificate`](super::DioExceptionType::BadCertificate).
/// - **`close(true)`** fails the requests under way at once and closes their sockets. On
///   Windows, closing a socket does not always wake a thread blocked reading it: without a
///   [`receive_timeout`](super::BaseOptions::receive_timeout), that thread of the blocking
///   pool stays until the server answers or drops the connection.
pub struct IoHttpClientAdapter {
    /// What new requests go through; `None` once closed.
    agent: Mutex<Option<ureq::Agent>>,
    /// The same pool, kept to shut it down even after `close(false)` took `agent`.
    pool: ureq::Agent,
    /// Set by `close(true)`: the requests under way stop waiting at once.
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

/// The trust store certificates are checked against: the system's where the platform
/// verifier is built in, the bundled roots elsewhere (Android).
fn tls_config() -> ureq::tls::TlsConfig {
    #[cfg(not(target_os = "android"))]
    let roots = if system_trust_store_readable() {
        ureq::tls::RootCerts::PlatformVerifier
    } else {
        ureq::tls::RootCerts::WebPki
    };
    #[cfg(target_os = "android")]
    let roots = ureq::tls::RootCerts::WebPki;
    ureq::tls::TlsConfig::builder().root_certs(roots).build()
}

/// Whether the system's verifier can be built: a Linux without a CA bundle has nothing to
/// load, and every `https` request would fail. Asked once; the answer is logged once.
#[cfg(not(target_os = "android"))]
fn system_trust_store_readable() -> bool {
    static READABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *READABLE.get_or_init(|| {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        match rustls_platform_verifier::Verifier::new(provider) {
            Ok(_) => true,
            Err(e) => {
                log::warn!(
                    "dio: the system's certificates cannot be read ({e}); using the bundled \
                     Mozilla root certificates instead"
                );
                false
            }
        }
    })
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
            .tls_config(tls_config())
            .build()
            .into();
        Self {
            agent: Mutex::new(Some(agent.clone())),
            pool: agent,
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
        self.agent.lock().unwrap_or_else(|e| e.into_inner()).take();
        if force {
            let _ = self.forced.set_blocking(());
            // Closes the sockets of the requests under way, which hold clones of the pool.
            self.pool.clone().shutdown();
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

/// The headers that carry credentials: never sent on to another origin.
const CREDENTIAL_HEADERS: [&str; 6] = [
    "authorization",
    "www-authenticate",
    "proxy-authorization",
    "proxy-authenticate",
    "cookie",
    "cookie2",
];

/// Drops the credentials from `headers` when a redirect leaves the origin of `from`.
fn strip_on_cross_origin(headers: &mut Headers, from: &str, to: &str) {
    // An address whose origin cannot be read counts as another origin.
    let same = matches!((origin(from), origin(to)), (Some(a), Some(b)) if a == b);
    if !same {
        for name in CREDENTIAL_HEADERS {
            headers.remove_all(name);
        }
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
            strip_on_cross_origin(&mut headers, &url, &next);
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

/// Where a failure happened: until the answer's headers are in, or while its body is read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Exchange,
    Body,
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
    let mut response = result.map_err(|e| map_error(e, options, Phase::Exchange))?;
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
        .map_err(|e| map_error(ureq::Error::from(e), options, Phase::Body))?;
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

/// Whether the TLS stack refused the server's certificate.
fn refused_certificate(error: &ureq::Error) -> bool {
    fn is_certificate(e: &rustls::Error) -> bool {
        matches!(
            e,
            rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented
        )
    }
    match error {
        ureq::Error::Rustls(e) => is_certificate(e),
        ureq::Error::Io(e) => {
            // The handshake's error travels inside an I/O error; follow its sources.
            let mut source: Option<&(dyn std::error::Error + 'static)> =
                e.get_ref().map(|inner| inner as _);
            while let Some(s) = source {
                if let Some(r) = s.downcast_ref::<rustls::Error>() {
                    return is_certificate(r);
                }
                if let Some(u) = s.downcast_ref::<ureq::Error>() {
                    return refused_certificate(u);
                }
                source = s.source();
            }
            false
        }
        _ => false,
    }
}

/// The client's error as a [`DioException`] of the right kind.
fn map_error(error: ureq::Error, options: &RequestOptions, phase: Phase) -> DioException {
    use super::exception::DioExceptionType as Kind;
    use ureq::Timeout;
    let limit = |d: Option<Duration>| positive(d).unwrap_or_default();
    let options = options.clone();
    let exception = match &error {
        _ if refused_certificate(&error) => DioException::bad_certificate(options),
        ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) => {
            DioException::connection_timeout(limit(options.connect_timeout), options)
        }
        ureq::Error::Timeout(Timeout::SendRequest | Timeout::SendBody | Timeout::PerWrite) => {
            DioException::send_timeout(limit(options.send_timeout), options)
        }
        ureq::Error::Timeout(Timeout::RecvResponse | Timeout::RecvBody | Timeout::PerRead) => {
            DioException::receive_timeout(limit(options.receive_timeout), options)
        }
        // The system gave up (no timeout of ours was set): by the phase it happened in.
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => match phase {
            Phase::Exchange => {
                DioException::connection_timeout(limit(options.connect_timeout), options)
            }
            Phase::Body => DioException::receive_timeout(limit(options.receive_timeout), options),
        },
        ureq::Error::Io(e) => DioException::connection_error(options, e),
        ureq::Error::HostNotFound => DioException::connection_error(options, "host not found"),
        ureq::Error::ConnectionFailed | ureq::Error::ConnectProxyFailed(_) => {
            DioException::connection_error(options, &error)
        }
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => {
            DioException::connection_error(options, &error)
        }
        _ => DioException::new(options).with_kind(Kind::Unknown),
    };
    exception.with_error(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dio::DioExceptionType as Kind;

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
        let o = RequestOptions::new("");
        let kind = |t| map_error(ureq::Error::Timeout(t), &o, Phase::Exchange).kind;
        assert_eq!(kind(ureq::Timeout::Connect), Kind::ConnectionTimeout);
        assert_eq!(kind(ureq::Timeout::Resolve), Kind::ConnectionTimeout);
        assert_eq!(kind(ureq::Timeout::SendBody), Kind::SendTimeout);
        assert_eq!(kind(ureq::Timeout::PerWrite), Kind::SendTimeout);
        assert_eq!(kind(ureq::Timeout::RecvResponse), Kind::ReceiveTimeout);
        assert_eq!(kind(ureq::Timeout::PerRead), Kind::ReceiveTimeout);
        assert_eq!(
            map_error(ureq::Error::HostNotFound, &o, Phase::Exchange).kind,
            Kind::ConnectionError
        );
        assert_eq!(
            map_error(ureq::Error::BadUri("x".into()), &o, Phase::Exchange).kind,
            Kind::Unknown
        );
    }

    #[test]
    fn a_system_timeout_is_told_by_its_phase() {
        let o = RequestOptions::new("");
        let timed_out = || ureq::Error::Io(std::io::Error::from(std::io::ErrorKind::TimedOut));
        assert_eq!(
            map_error(timed_out(), &o, Phase::Exchange).kind,
            Kind::ConnectionTimeout
        );
        assert_eq!(
            map_error(timed_out(), &o, Phase::Body).kind,
            Kind::ReceiveTimeout
        );
    }

    #[test]
    fn a_refused_certificate_inside_an_io_error_is_a_bad_certificate() {
        let o = RequestOptions::new("");
        let refused = rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer);
        let io = std::io::Error::new(std::io::ErrorKind::InvalidData, refused);
        assert_eq!(
            map_error(ureq::Error::Io(io), &o, Phase::Exchange).kind,
            Kind::BadCertificate
        );
        let other =
            std::io::Error::new(std::io::ErrorKind::InvalidData, rustls::Error::DecryptError);
        assert_eq!(
            map_error(ureq::Error::Io(other), &o, Phase::Exchange).kind,
            Kind::ConnectionError
        );
    }

    #[test]
    fn credentials_stay_within_their_origin() {
        let base: Headers = [
            ("Authorization", "Bearer x"),
            ("Cookie", "a=1"),
            ("Proxy-Authorization", "p"),
            ("Accept", "*/*"),
        ]
        .into();
        let mut same = base.clone();
        strip_on_cross_origin(&mut same, "http://a.com/x", "http://A.com:80/y");
        assert_eq!(same, base);
        for to in [
            "https://a.com/y",
            "http://b.com/y",
            "http://a.com:8080/y",
            "http://a.com:99999/y",
            "/no-origin",
        ] {
            let mut h = base.clone();
            strip_on_cross_origin(&mut h, "http://a.com/x", to);
            assert_eq!(h.len(), 1, "{to}");
            assert_eq!(h.value("accept"), Some("*/*"));
        }
    }
}

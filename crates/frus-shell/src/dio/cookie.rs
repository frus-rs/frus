// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Cookies: a [`Cookie`], a [`CookieJar`] to keep them, and the [`cookie_manager`]
//! interceptor that reads `Set-Cookie` from responses and sends `Cookie` on requests.
//!
//! A jar keeps the cookies a server set and hands back the ones a later request should
//! carry, following the domain, path, `Secure` and expiry rules a browser does. Add the
//! interceptor to a client and the cookies travel on their own:
//!
//! ```no_run
//! use std::sync::Arc;
//! use frus_shell::dio::{cookie_manager, Dio, DefaultCookieJar};
//!
//! let mut dio = Dio::new();
//! dio.interceptors.push(cookie_manager(Arc::new(DefaultCookieJar::new())));
//! // Every response's cookies are stored, and sent back to the hosts they belong to.
//! ```
//!
//! On the **web** the browser keeps the cookies itself (a request is made with
//! credentials); a jar there stores nothing and the browser's own cookies are used. The
//! jar is a native feature; see [`CookieJar`].

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::adapter::MaybeSendSync;
use super::exception::DioException;
use super::interceptor::{
    ErrorInterceptorHandler, Interceptor, InterceptorFuture, RequestInterceptorHandler,
    ResponseInterceptorHandler,
};
use super::options::RequestOptions;
use super::params::origin;
use super::response::Response;

/// How strictly a cookie is sent with a cross-site request. Parsed from the `SameSite`
/// attribute; kept for completeness (a client sends the cookies a jar hands it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SameSite {
    /// Sent with same-site requests only.
    Strict,
    /// Sent with same-site requests and top-level cross-site navigations.
    Lax,
    /// Sent with every request (requires `Secure`).
    None,
}

/// One HTTP cookie: its name and value, and the rules that say where and until when it is
/// sent (`Domain`, `Path`, `Secure`, `HttpOnly`, an expiry).
///
/// Parse one from a `Set-Cookie` header with [`from_set_cookie`](Cookie::from_set_cookie);
/// a [`CookieJar`] keeps them and [`header_value`](Cookie::header_value) is what goes on a
/// request's `Cookie` header.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Cookie {
    /// The cookie's name.
    pub name: String,
    /// The cookie's value.
    pub value: String,
    /// The host the cookie belongs to, lower-case and without a leading dot. Empty for a
    /// cookie parsed with no request address to default it from.
    pub domain: String,
    /// The path prefix the cookie is sent for. `/` by default.
    pub path: String,
    /// When the cookie stops being sent. `None` is a session cookie (kept until the jar
    /// is dropped, or the application closes for a persistent jar).
    pub expires: Option<SystemTime>,
    /// Whether the cookie is sent only over a secure connection (`https`).
    pub secure: bool,
    /// Whether the cookie is kept from scripts (it is still sent on requests).
    pub http_only: bool,
    /// Whether the cookie is sent only to its exact host (no `Domain` attribute was set),
    /// rather than to the host and its subdomains.
    pub host_only: bool,
    /// The `SameSite` attribute, when the server set one.
    pub same_site: Option<SameSite>,
}

impl Cookie {
    /// A session cookie `name=value`, host-only, path `/`, not secure.
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            domain: String::new(),
            path: "/".to_string(),
            expires: None,
            secure: false,
            http_only: false,
            host_only: true,
            same_site: None,
        }
    }

    /// Parses a `Set-Cookie` header value, filling the `Domain` and `Path` defaults from
    /// `request_uri` and rejecting a cookie whose `Domain` the request's host may not set
    /// (another host, or a public suffix). `None` when the header has no `name=value` or
    /// is not one this host is allowed to set.
    pub fn from_set_cookie(header: &str, request_uri: &str) -> Option<Cookie> {
        let (secure_request, host, request_path) = request_parts(request_uri)?;
        parse_set_cookie(header, &host, &request_path, secure_request)
    }

    /// `name=value`: what the cookie contributes to a request's `Cookie` header.
    pub fn header_value(&self) -> String {
        format!("{}={}", self.name, self.value)
    }

    /// Whether the cookie has passed its expiry at `now`.
    pub fn is_expired(&self, now: SystemTime) -> bool {
        matches!(self.expires, Some(e) if e <= now)
    }

    /// Whether the cookie should be sent to a request of `scheme`, `host` and `path`,
    /// following the domain, path and `Secure` rules (RFC 6265 §5.4).
    fn matches(&self, secure: bool, host: &str, path: &str) -> bool {
        if self.secure && !secure {
            return false;
        }
        domain_match(host, &self.domain, self.host_only) && path_match(path, &self.path)
    }
}

/// Where cookies are kept: what the [`cookie_manager`] interceptor reads a request's
/// cookies from and writes a response's cookies to. [`DefaultCookieJar`] keeps them in
/// memory; [`PersistCookieJar`] keeps them on disk.
///
/// Dio's `CookieJar`: [`save_from_response`](CookieJar::save_from_response) stores the
/// cookies a response set, [`load_for_request`](CookieJar::load_for_request) hands back
/// the ones a request should carry.
///
/// **The web keeps cookies in the browser**, which sends them with the request on its
/// own; a jar is not consulted there and a [`DefaultCookieJar`] stays empty. A jar is for
/// the native engine.
pub trait CookieJar: MaybeSendSync {
    /// Stores the `cookies` a response from `uri` set (already parsed and defaulted).
    fn save_from_response(&self, uri: &str, cookies: &[Cookie]);

    /// The cookies a request to `uri` should carry, in the order they go on the `Cookie`
    /// header (longer paths first, as RFC 6265 asks).
    fn load_for_request(&self, uri: &str) -> Vec<Cookie>;

    /// Removes the cookies set for `uri`. With `with_domain_shared`, the cookies a parent
    /// domain set (sent to this host as a subdomain) are removed too.
    fn delete(&self, uri: &str, with_domain_shared: bool);

    /// Removes every cookie.
    fn delete_all(&self);
}

/// An `Arc` of a jar is a jar, so one jar may serve several clients.
impl<J: CookieJar + ?Sized> CookieJar for Arc<J> {
    fn save_from_response(&self, uri: &str, cookies: &[Cookie]) {
        (**self).save_from_response(uri, cookies);
    }
    fn load_for_request(&self, uri: &str) -> Vec<Cookie> {
        (**self).load_for_request(uri)
    }
    fn delete(&self, uri: &str, with_domain_shared: bool) {
        (**self).delete(uri, with_domain_shared);
    }
    fn delete_all(&self) {
        (**self).delete_all();
    }
}

/// A cookie as stored, keyed by what makes it unique (name, domain, path).
#[derive(Clone)]
struct Stored {
    cookie: Cookie,
    created: SystemTime,
}

/// The in-memory store both jars share.
#[derive(Default)]
struct Store {
    cookies: Vec<Stored>,
}

impl Store {
    /// RFC 6265 §5.3: a cookie replaces one of the same name, domain and path, keeping the
    /// older one's creation time. An expired cookie removes the one it matches.
    fn insert(&mut self, cookie: Cookie, now: SystemTime) {
        let same = |s: &Stored| {
            s.cookie.name == cookie.name
                && s.cookie.domain.eq_ignore_ascii_case(&cookie.domain)
                && s.cookie.path == cookie.path
        };
        let created = self
            .cookies
            .iter()
            .find(|s| same(s))
            .map(|s| s.created)
            .unwrap_or(now);
        self.cookies.retain(|s| !same(s));
        if !cookie.is_expired(now) {
            self.cookies.push(Stored { cookie, created });
        }
    }

    /// Puts back a cookie read from the jar file, **keeping its stored creation time** rather
    /// than stamping it with now: the creation time orders cookies of equal path length when a
    /// request is built (RFC 6265 §5.4), so a reload that reset it would reorder the cookies a
    /// server is sent. Same name/domain/path replaces, as [`insert`](Self::insert).
    #[cfg(not(web))]
    fn restore(&mut self, cookie: Cookie, created: SystemTime, now: SystemTime) {
        let same = |s: &Stored| {
            s.cookie.name == cookie.name
                && s.cookie.domain.eq_ignore_ascii_case(&cookie.domain)
                && s.cookie.path == cookie.path
        };
        self.cookies.retain(|s| !same(s));
        if !cookie.is_expired(now) {
            self.cookies.push(Stored { cookie, created });
        }
    }

    fn purge_expired(&mut self, now: SystemTime) {
        self.cookies.retain(|s| !s.cookie.is_expired(now));
    }

    fn for_request(&self, secure: bool, host: &str, path: &str, now: SystemTime) -> Vec<Cookie> {
        let mut out: Vec<&Stored> = self
            .cookies
            .iter()
            .filter(|s| !s.cookie.is_expired(now) && s.cookie.matches(secure, host, path))
            .collect();
        // Longer paths first, then by creation time (RFC 6265 §5.4).
        out.sort_by(|a, b| {
            b.cookie
                .path
                .len()
                .cmp(&a.cookie.path.len())
                .then(a.created.cmp(&b.created))
        });
        out.into_iter().map(|s| s.cookie.clone()).collect()
    }
}

/// A [`CookieJar`] that keeps its cookies in memory, lost when it is dropped. The default
/// jar, and the one the web uses (where it stays empty: the browser holds the cookies).
///
/// ```
/// use frus_shell::dio::{Cookie, CookieJar, DefaultCookieJar};
///
/// let jar = DefaultCookieJar::new();
/// jar.save_from_response("https://api.example.com/", &[Cookie::from_set_cookie(
///     "session=1; Path=/",
///     "https://api.example.com/",
/// ).unwrap()]);
/// assert_eq!(jar.load_for_request("https://api.example.com/home").len(), 1);
/// assert!(jar.load_for_request("https://other.example.com/").is_empty());
/// ```
#[derive(Default)]
pub struct DefaultCookieJar {
    store: Mutex<Store>,
}

impl DefaultCookieJar {
    /// An empty jar.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl std::fmt::Debug for DefaultCookieJar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DefaultCookieJar")
            .field("cookies", &self.lock().cookies.len())
            .finish()
    }
}

impl CookieJar for DefaultCookieJar {
    fn save_from_response(&self, _uri: &str, cookies: &[Cookie]) {
        let now = SystemTime::now();
        let mut store = self.lock();
        for cookie in cookies {
            store.insert(cookie.clone(), now);
        }
    }

    fn load_for_request(&self, uri: &str) -> Vec<Cookie> {
        let Some((secure, host, path)) = request_parts(uri) else {
            return Vec::new();
        };
        let now = SystemTime::now();
        let mut store = self.lock();
        store.purge_expired(now);
        store.for_request(secure, &host, &path, now)
    }

    fn delete(&self, uri: &str, with_domain_shared: bool) {
        let Some((_, host, _)) = request_parts(uri) else {
            return;
        };
        let mut store = self.lock();
        store.cookies.retain(|s| {
            if with_domain_shared {
                !domain_match(&host, &s.cookie.domain, s.cookie.host_only)
            } else {
                !s.cookie.domain.eq_ignore_ascii_case(&host)
            }
        });
    }

    fn delete_all(&self) {
        self.lock().cookies.clear();
    }
}

/// A [`CookieJar`] that keeps its cookies in a file, so they survive the application being
/// closed. The file is `cookies.frus` in the folder given to
/// [`at`](PersistCookieJar::at), or the application's data folder for
/// [`new`](PersistCookieJar::new).
///
/// Only persistent cookies (those with an expiry) are written; session cookies are kept in
/// memory and lost on close, as a browser does. **On the web** there is no data folder,
/// so this stores only in memory, like [`DefaultCookieJar`] (and the browser holds the
/// real cookies anyway).
pub struct PersistCookieJar {
    store: Mutex<Store>,
    #[cfg_attr(web, allow(dead_code))]
    path: Option<std::path::PathBuf>,
}

impl PersistCookieJar {
    /// A jar that keeps its cookies in the application's data folder
    /// ([`app_data_dir`](crate::app_data_dir)). On the web, or where the folder is not
    /// known, it keeps them in memory only.
    pub fn new() -> Self {
        #[cfg(not(web))]
        let dir = crate::app_data_dir();
        #[cfg(web)]
        let dir: Option<std::path::PathBuf> = None;
        match dir {
            Some(dir) => Self::at(dir),
            None => Self {
                store: Mutex::default(),
                path: None,
            },
        }
    }

    /// A jar that keeps its cookies in `cookies.frus` under `dir`, loading what is already
    /// there.
    pub fn at(dir: impl Into<std::path::PathBuf>) -> Self {
        let path = dir.into().join("cookies.frus");
        // On the web there is no file to read, so `store` stays empty and unmutated.
        #[cfg_attr(web, allow(unused_mut))]
        let mut store = Store::default();
        #[cfg(not(web))]
        if let Ok(text) = std::fs::read_to_string(&path) {
            let now = SystemTime::now();
            for (cookie, created) in decode_file(&text) {
                store.restore(cookie, created, now);
            }
            store.purge_expired(now);
        }
        Self {
            store: Mutex::new(store),
            path: Some(path),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes the persistent cookies to the file (native; a no-op on the web).
    fn flush(&self, store: &Store) {
        #[cfg(not(web))]
        if let Some(path) = &self.path {
            let text = encode_file(store);
            // Whole or not at all: write a sibling and move it onto the file.
            let tmp = path.with_extension("frus.tmp");
            if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, path).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
        #[cfg(web)]
        let _ = store;
    }
}

impl Default for PersistCookieJar {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for PersistCookieJar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PersistCookieJar")
            .field("cookies", &self.lock().cookies.len())
            .field("path", &self.path)
            .finish()
    }
}

impl CookieJar for PersistCookieJar {
    fn save_from_response(&self, _uri: &str, cookies: &[Cookie]) {
        let now = SystemTime::now();
        let mut store = self.lock();
        for cookie in cookies {
            store.insert(cookie.clone(), now);
        }
        self.flush(&store);
    }

    fn load_for_request(&self, uri: &str) -> Vec<Cookie> {
        let Some((secure, host, path)) = request_parts(uri) else {
            return Vec::new();
        };
        let now = SystemTime::now();
        let mut store = self.lock();
        store.purge_expired(now);
        store.for_request(secure, &host, &path, now)
    }

    fn delete(&self, uri: &str, with_domain_shared: bool) {
        let Some((_, host, _)) = request_parts(uri) else {
            return;
        };
        let mut store = self.lock();
        store.cookies.retain(|s| {
            if with_domain_shared {
                !domain_match(&host, &s.cookie.domain, s.cookie.host_only)
            } else {
                !s.cookie.domain.eq_ignore_ascii_case(&host)
            }
        });
        self.flush(&store);
    }

    fn delete_all(&self) {
        let mut store = self.lock();
        store.cookies.clear();
        self.flush(&store);
    }
}

/// The interceptor [`cookie_manager`] returns: it sends a request's cookies and stores a
/// response's.
pub struct CookieManager {
    jar: Arc<dyn CookieJar>,
}

/// An interceptor that carries cookies for its [`CookieJar`]: it adds the matching
/// `Cookie` header to every request and stores the `Set-Cookie` of every response (the
/// redirects on the way included).
///
/// ```no_run
/// use std::sync::Arc;
/// use frus_shell::dio::{cookie_manager, Dio, PersistCookieJar};
///
/// let mut dio = Dio::new();
/// dio.interceptors.push(cookie_manager(Arc::new(PersistCookieJar::new())));
/// ```
pub fn cookie_manager(jar: Arc<dyn CookieJar>) -> CookieManager {
    CookieManager { jar }
}

impl CookieManager {
    /// Stores the cookies a response set: those of the final response, and those set on
    /// each redirect hop on the way (the engine follows redirects itself, so their
    /// `Set-Cookie` headers are carried on the [`redirects`](Response::redirects)).
    fn store(&self, response: &Response) {
        // Each redirect hop's cookies, against the address that hop was requested at.
        let mut source = response.request_options.uri();
        for record in &response.redirects {
            save_headers(&*self.jar, &source, &record.set_cookies);
            source = record.location.clone();
        }
        // The final response's cookies, against the address it came from.
        let final_uri = response.real_uri();
        let set_cookie: Vec<String> = response
            .headers
            .get("set-cookie")
            .map(<[String]>::to_vec)
            .unwrap_or_default();
        save_headers(&*self.jar, &final_uri, &set_cookie);
    }
}

/// Parses `headers` as `Set-Cookie` values against `uri` and saves the ones it may.
fn save_headers(jar: &dyn CookieJar, uri: &str, headers: &[String]) {
    if headers.is_empty() {
        return;
    }
    let cookies: Vec<Cookie> = headers
        .iter()
        .filter_map(|h| Cookie::from_set_cookie(h, uri))
        .collect();
    if !cookies.is_empty() {
        jar.save_from_response(uri, &cookies);
    }
}

impl Interceptor for CookieManager {
    fn on_request(
        &self,
        mut options: RequestOptions,
        handler: RequestInterceptorHandler,
    ) -> InterceptorFuture {
        let cookies = self.jar.load_for_request(&options.uri());
        if !cookies.is_empty() {
            let jar_part = cookies
                .iter()
                .map(Cookie::header_value)
                .collect::<Vec<_>>()
                .join("; ");
            // Keep a Cookie header the request already set, appending the jar's.
            let merged = match options.headers.value("cookie") {
                Some(existing) if !existing.trim().is_empty() => {
                    format!("{}; {jar_part}", existing.trim())
                }
                _ => jar_part,
            };
            options.headers.set("Cookie", merged);
        }
        handler.next(options);
        super::interceptor::done()
    }

    fn on_response(
        &self,
        response: Response,
        handler: ResponseInterceptorHandler,
    ) -> InterceptorFuture {
        self.store(&response);
        handler.next(response);
        super::interceptor::done()
    }

    fn on_error(&self, error: DioException, handler: ErrorInterceptorHandler) -> InterceptorFuture {
        if let Some(response) = &error.response {
            self.store(response);
        }
        handler.next(error);
        super::interceptor::done()
    }
}

// --- Parsing and matching ------------------------------------------------------------------

/// `(secure, host, path)` of a request address: `secure` when the scheme is `https`/`wss`,
/// `host` lower-case, `path` the address's path (`/` when none).
pub(crate) fn request_parts(url: &str) -> Option<(bool, String, String)> {
    let (scheme, host, _port) = origin(url)?;
    let secure = scheme == "https" || scheme == "wss";
    let after_scheme = url.split_once("://").map_or("", |(_, rest)| rest);
    let path = match after_scheme.find('/') {
        Some(i) => {
            let p = &after_scheme[i..];
            let end = p.find(['?', '#']).unwrap_or(p.len());
            &p[..end]
        }
        None => "/",
    };
    let path = if path.is_empty() { "/" } else { path };
    Some((secure, host, path.to_string()))
}

/// The default path of a cookie set by a request to `path` (RFC 6265 §5.1.4): the path up
/// to its last `/`, or `/`.
fn default_path(path: &str) -> String {
    if !path.starts_with('/') {
        return "/".to_string();
    }
    match path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(i) => path[..i].to_string(),
    }
}

/// Whether `host` is covered by a cookie's `domain` (RFC 6265 §5.1.3). A host-only cookie
/// matches its exact host; otherwise the host equals the domain or is a subdomain of it.
fn domain_match(host: &str, domain: &str, host_only: bool) -> bool {
    if domain.is_empty() {
        return false;
    }
    let host = host.to_ascii_lowercase();
    let domain = domain.to_ascii_lowercase();
    if host == domain {
        return true;
    }
    if host_only {
        return false;
    }
    // A subdomain: `host` ends with `.domain`, and the part before is a real label.
    host.len() > domain.len()
        && host.ends_with(&domain)
        && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
}

/// Whether a request `path` is covered by a cookie's `cookie_path` (RFC 6265 §5.1.4).
fn path_match(path: &str, cookie_path: &str) -> bool {
    if path == cookie_path {
        return true;
    }
    if !path.starts_with(cookie_path) {
        return false;
    }
    cookie_path.ends_with('/') || path.as_bytes().get(cookie_path.len()) == Some(&b'/')
}

/// A curated set of two-label public suffixes a `Domain` attribute may not be set to, so a
/// page on `shop.co.uk` cannot set a cookie for the whole `co.uk` registry and have it sent to
/// an unrelated `bank.co.uk`. The single-label TLDs (`com`, `uk`) are caught by the dot check;
/// these are the common registry second levels a dot check misses.
///
/// This is **not** the full Public Suffix List (that list is large and changes; bundling it
/// would weigh on every app). It covers the suffixes an ordinary app meets; a suffix outside
/// it is allowed with only the single-label guard, as a cookie scoped one label too broadly —
/// the pre-PSL browser behaviour. Widen it, or wire a real PSL, if an app needs more.
#[rustfmt::skip]
const TWO_LABEL_PUBLIC_SUFFIXES: &[&str] = &[
    "co.uk", "org.uk", "me.uk", "ltd.uk", "plc.uk", "net.uk", "sch.uk", "ac.uk", "gov.uk",
    "com.au", "net.au", "org.au", "edu.au", "gov.au", "id.au",
    "co.jp", "or.jp", "ne.jp", "ac.jp", "go.jp", "co.nz", "org.nz", "net.nz", "govt.nz",
    "co.in", "net.in", "org.in", "gen.in", "firm.in", "co.za", "org.za", "net.za",
    "com.br", "net.br", "org.br", "gov.br", "com.cn", "net.cn", "org.cn", "gov.cn",
    "com.mx", "com.ar", "com.sg", "com.hk", "com.tr", "com.tw", "com.my", "com.ua",
    "co.kr", "or.kr", "co.id", "co.il", "co.th", "or.th", "com.ng", "com.gh", "com.ke",
];

/// Whether a `Domain` attribute may be set by a request to `host`: the host must be covered by
/// it, and it must not be a public suffix a page is not allowed to claim a whole registry of —
/// a bare label (`com`), or one of [`TWO_LABEL_PUBLIC_SUFFIXES`] (`co.uk`) — unless it **is** the
/// host (a cookie for a host that happens to be a registry name is its own business).
fn domain_allowed(host: &str, domain: &str) -> bool {
    if domain == host {
        return true;
    }
    if !domain.contains('.') {
        // A single label (`com`, `localhost`): refused unless it is the host itself.
        return false;
    }
    if TWO_LABEL_PUBLIC_SUFFIXES
        .iter()
        .any(|s| domain.eq_ignore_ascii_case(s))
    {
        // `co.uk` and its kin: a page may not set a cookie for the whole registry.
        return false;
    }
    domain_match(host, domain, false)
}

/// Parses one `Set-Cookie` value against the request's `host`, `path` and whether it was
/// secure.
fn parse_set_cookie(
    header: &str,
    host: &str,
    request_path: &str,
    _secure_request: bool,
) -> Option<Cookie> {
    let mut parts = header.split(';');
    let first = parts.next()?;
    let (name, value) = first.split_once('=')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let value = value.trim();

    let mut cookie = Cookie::new(name, value);
    cookie.domain = host.to_ascii_lowercase();
    cookie.path = default_path(request_path);
    cookie.host_only = true;

    let mut max_age: Option<i64> = None;
    let mut expires: Option<SystemTime> = None;

    for attr in parts {
        let attr = attr.trim();
        let (key, val) = match attr.split_once('=') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (attr, ""),
        };
        match key.to_ascii_lowercase().as_str() {
            "domain" => {
                let domain = val.trim_start_matches('.').to_ascii_lowercase();
                if domain.is_empty() {
                    continue;
                }
                if !domain_allowed(host, &domain) {
                    // A Domain this host may not set: the whole cookie is rejected.
                    return None;
                }
                cookie.domain = domain;
                cookie.host_only = false;
            }
            "path" if val.starts_with('/') => cookie.path = val.to_string(),
            "secure" => cookie.secure = true,
            "httponly" => cookie.http_only = true,
            "max-age" => max_age = val.parse().ok(),
            "expires" => expires = parse_http_date(val),
            "samesite" => {
                cookie.same_site = match val.to_ascii_lowercase().as_str() {
                    "strict" => Some(SameSite::Strict),
                    "lax" => Some(SameSite::Lax),
                    "none" => Some(SameSite::None),
                    _ => None,
                }
            }
            _ => {}
        }
    }

    // Max-Age wins over Expires (RFC 6265 §5.3). A non-positive Max-Age is already expired.
    cookie.expires = match max_age {
        Some(seconds) if seconds <= 0 => Some(UNIX_EPOCH),
        Some(seconds) => Some(SystemTime::now() + Duration::from_secs(seconds as u64)),
        None => expires,
    };
    Some(cookie)
}

/// The month `name` as a number 1-12.
fn month(name: &str) -> Option<u64> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let name = name.get(..3)?.to_ascii_lowercase();
    MONTHS.iter().position(|m| *m == name).map(|i| i as u64 + 1)
}

/// Days from the Unix epoch (1970-01-01) to `year`-`month`-`day` (a civil-date algorithm,
/// Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: u64, day: u64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // [0, 399]
    let m = month as i64;
    let d = day as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146097 + doe - 719468
}

/// Parses an HTTP `Expires` date into a [`SystemTime`]. The common RFC 1123 form
/// (`Wed, 09 Jun 2021 10:18:14 GMT`) and the asctime form; a day, a month name, a year and
/// a `HH:MM:SS` time, which covers what servers send. `None` when it cannot be read.
fn parse_http_date(text: &str) -> Option<SystemTime> {
    // Tokenise on spaces and commas: [wday,] day mon year HH:MM:SS [GMT], in any of the
    // three HTTP date forms (the weekday and zone are ignored).
    // Split on spaces, commas, tabs and dashes: the dashes separate the RFC 850 date
    // (`06-Nov-94`); a time stays whole (`08:49:37`).
    let tokens: Vec<&str> = text
        .split([' ', ',', '\t', '-'])
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.len() < 4 {
        return None;
    }

    let mut day = None;
    let mut mon = None;
    let mut year = None;
    let mut time = None;
    for tok in &tokens {
        if time.is_none() && tok.contains(':') {
            let mut hms = tok.split(':');
            let h: u64 = hms.next()?.parse().ok()?;
            let mi: u64 = hms.next()?.parse().ok()?;
            let s: u64 = hms.next().unwrap_or("0").parse().ok()?;
            time = Some((h, mi, s));
        } else if mon.is_none() {
            if let Some(m) = month(tok) {
                mon = Some(m);
                continue;
            }
            if day.is_none() {
                if let Ok(d) = tok.parse::<u64>() {
                    if (1..=31).contains(&d) {
                        day = Some(d);
                        continue;
                    }
                }
            }
            if year.is_none() {
                if let Ok(y) = tok.parse::<i64>() {
                    year = Some(y);
                }
            }
        } else if day.is_none() && tok.parse::<u64>().is_ok() {
            let d: u64 = tok.parse().ok()?;
            if (1..=31).contains(&d) {
                day = Some(d);
            } else if year.is_none() {
                year = Some(d as i64);
            }
        } else if year.is_none() {
            if let Ok(y) = tok.parse::<i64>() {
                year = Some(y);
            }
        }
    }

    let (mut year, mon, day, (h, mi, s)) = (year?, mon?, day?, time?);
    if year < 100 {
        // Two-digit years (asctime/RFC 850): 70-99 → 1900s, 00-69 → 2000s.
        year += if year >= 70 { 1900 } else { 2000 };
    }
    if h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let days = days_from_civil(year, mon, day);
    let secs = days * 86_400 + (h * 3600 + mi * 60 + s) as i64;
    if secs < 0 {
        return Some(UNIX_EPOCH);
    }
    Some(UNIX_EPOCH + Duration::from_secs(secs as u64))
}

/// Encodes a jar's **persistent** cookies as a file: one cookie a line, fields separated by
/// a tab, values percent-escaped so a tab or newline in them cannot break the format.
#[cfg(not(web))]
fn encode_file(store: &Store) -> String {
    let now = SystemTime::now();
    let mut out = String::from("# frus cookies v1\n");
    for s in &store.cookies {
        let c = &s.cookie;
        let Some(expires) = c.expires else {
            continue; // session cookies are not written
        };
        if c.is_expired(now) {
            continue;
        }
        let expiry = expires
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let created = s
            .created
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            esc(&c.name),
            esc(&c.value),
            esc(&c.domain),
            esc(&c.path),
            expiry,
            created,
            u8::from(c.secure),
            u8::from(c.host_only),
        ));
    }
    out
}

/// Reads back what [`encode_file`] wrote, each cookie with the creation time it was stored
/// with (field 5): a reload that dropped it and re-stamped `now` would reorder equal-path
/// cookies in the request a server is sent (RFC 6265 §5.4).
#[cfg(not(web))]
fn decode_file(text: &str) -> Vec<(Cookie, SystemTime)> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 8 {
            continue;
        }
        let expiry: u64 = f[4].parse().unwrap_or(0);
        let created: u64 = f[5].parse().unwrap_or(0);
        let mut cookie = Cookie::new(unesc(f[0]), unesc(f[1]));
        cookie.domain = unesc(f[2]);
        cookie.path = unesc(f[3]);
        cookie.expires = Some(UNIX_EPOCH + Duration::from_secs(expiry));
        cookie.secure = f[6] == "1";
        cookie.host_only = f[7] == "1";
        out.push((cookie, UNIX_EPOCH + Duration::from_secs(created)));
    }
    out
}

/// Percent-escapes the bytes that would break the tab/newline file format.
#[cfg(not(web))]
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'\t' | b'\n' | b'\r' | b'%' => out.push_str(&format!("%{b:02X}")),
            _ => out.push(b as char),
        }
    }
    out
}

/// Reverses [`esc`].
#[cfg(not(web))]
fn unesc(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests;

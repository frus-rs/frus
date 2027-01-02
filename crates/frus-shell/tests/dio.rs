// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `dio` end to end, over real sockets: a small HTTP/1.1 server on a loopback port per
//! test, and the native engine talking to it. Nothing leaves the machine.

#![cfg(all(feature = "net", not(target_arch = "wasm32")))]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use frus_shell::dio::{
    cookie_manager, public_key_der, sha256, BaseOptions, CookieJar, DefaultCookieJar, Dio,
    DioException, DioExceptionType, DioFuture, Headers, HttpClientAdapter, Options, Parameters,
    RequestBody, RequestOptions, ResponseBody, ResponseData, ResponseType,
};

/// A request as the test server read it.
#[derive(Debug, Clone, Default)]
struct Seen {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn header_count(&self, name: &str) -> usize {
        self.headers
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .count()
    }
}

/// What the test server answers.
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// Waits this long before the status line.
    delay: Duration,
}

impl Reply {
    fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
            delay: Duration::ZERO,
        }
    }
    fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
    fn delay(mut self, d: Duration) -> Self {
        self.delay = d;
        self
    }
}

/// The requests a server saw, in order.
type Log = Arc<Mutex<Vec<Seen>>>;

fn read_request(reader: &mut BufReader<TcpStream>) -> Option<Seen> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).ok()?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        let (n, v) = h.split_once(':')?;
        headers.push((n.trim().to_string(), v.trim().to_string()));
    }
    let mut seen = Seen {
        method,
        target,
        headers,
        body: Vec::new(),
    };
    if seen.header("expect").is_some() {
        let stream = reader.get_mut();
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
    }
    let len: usize = seen
        .header("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; len];
    reader.read_exact(&mut body).ok()?;
    seen.body = body;
    Some(seen)
}

/// Serves on a loopback port until the test ends: every connection on its own thread,
/// requests answered one after another on it (the client keeps connections open).
fn serve(handler: impl Fn(&Seen) -> Reply + Send + Sync + 'static) -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let log: Log = Arc::default();
    let handler = Arc::new(handler);
    let log2 = log.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let handler = handler.clone();
            let log = log2.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                while let Some(seen) = read_request(&mut reader) {
                    log.lock().unwrap().push(seen.clone());
                    let reply = handler(&seen);
                    thread::sleep(reply.delay);
                    let reason = match reply.status {
                        200 => "OK",
                        404 => "Not Found",
                        _ => "Whatever",
                    };
                    let mut head = format!("HTTP/1.1 {} {reason}\r\n", reply.status);
                    for (n, v) in &reply.headers {
                        head.push_str(&format!("{n}: {v}\r\n"));
                    }
                    head.push_str(&format!("Content-Length: {}\r\n\r\n", reply.body.len()));
                    let stream = reader.get_mut();
                    if stream.write_all(head.as_bytes()).is_err() {
                        return;
                    }
                    if seen.method != "HEAD" && stream.write_all(&reply.body).is_err() {
                        return;
                    }
                    let _ = stream.flush();
                }
            });
        }
    });
    (base, log)
}

/// A server that echoes `METHOD target` and the body, as text.
fn echo() -> (String, Log) {
    serve(|seen| {
        let mut body = format!("{} {}\n", seen.method, seen.target).into_bytes();
        body.extend_from_slice(&seen.body);
        Reply::new(200, body).header("Content-Type", "text/plain")
    })
}

fn block<F: std::future::IntoFuture>(f: F) -> F::Output {
    futures_lite::future::block_on(f.into_future())
}

fn text(data: &Option<ResponseData>) -> &str {
    data.as_ref().and_then(ResponseData::as_text).unwrap_or("")
}

#[test]
fn every_method_reaches_the_server() {
    let (base, log) = echo();
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    for (request, verb) in [
        (dio.get("m"), "GET"),
        (dio.post("m").data("b"), "POST"),
        (dio.put("m").data("b"), "PUT"),
        (dio.patch("m").data("b"), "PATCH"),
        (dio.delete("m"), "DELETE"),
        (dio.query("m").data("b"), "QUERY"),
        (
            dio.request("m").options(Options::new().method("options")),
            "OPTIONS",
        ),
    ] {
        let response = block(request).expect("an answer");
        assert_eq!(response.status_code, Some(200));
        assert!(
            text(&response.data).starts_with(&format!("{verb} /m")),
            "{verb}"
        );
    }
    let seen = log.lock().unwrap();
    assert_eq!(seen[1].body, b"b");
    assert_eq!(seen.len(), 7);
}

#[test]
fn head_has_headers_and_no_body() {
    let (base, _) = serve(|_| Reply::new(200, "ignored").header("X-Kind", "head"));
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let response = block(dio.head("h")).unwrap();
    assert_eq!(response.status_code, Some(200));
    assert_eq!(response.headers.value("x-kind"), Some("head"));
    assert_eq!(text(&response.data), "");
    assert_eq!(response.request_options.method, "HEAD");
}

#[test]
fn base_url_and_query_parameters_merge() {
    let (base, log) = echo();
    let dio = Dio::with_options(
        BaseOptions::new()
            .base_url(format!("{base}api/"))
            .query_parameters(Parameters::from([("k", "base"), ("lang", "en")])),
    );
    let response = block(
        dio.get("items")
            .query("k", "request")
            .query("tags", vec!["a b", "c"])
            .query_parameters(Parameters::from([("page", 2)])),
    )
    .unwrap();
    let target = &log.lock().unwrap()[0].target;
    assert_eq!(
        target,
        "/api/items?k=request&lang=en&tags=a+b&tags=c&page=2"
    );
    assert!(response.real_uri().ends_with(target.as_str()));

    // An absolute address wins over the base address.
    let (other, other_log) = echo();
    block(dio.get_uri(format!("{other}elsewhere"))).unwrap();
    assert_eq!(
        other_log.lock().unwrap()[0].target,
        "/elsewhere?k=base&lang=en"
    );
}

#[test]
fn headers_merge_case_insensitively() {
    let (base, log) = serve(|_| Reply::new(200, "").header("X-Answer", "42"));
    let dio = Dio::with_options(
        BaseOptions::new()
            .base_url(base)
            .header("X-A", "base")
            .header("X-B", "base"),
    );
    let response = block(dio.get("").options(Options::new().header("x-a", "request"))).unwrap();
    let seen = &log.lock().unwrap()[0];
    assert_eq!(seen.header("x-a"), Some("request"));
    assert_eq!(seen.header_count("x-a"), 1);
    assert_eq!(seen.header("X-B"), Some("base"));
    assert_eq!(response.headers.value("x-answer"), Some("42"));
    assert_eq!(response.headers.value("X-ANSWER"), Some("42"));
}

#[test]
fn a_refused_status_is_a_bad_response_with_the_response() {
    let (base, _) =
        serve(|_| Reply::new(404, "no such thing").header("Content-Type", "text/plain"));
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let e = block(dio.get("missing")).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::BadResponse);
    let response = e.response.as_ref().expect("the response");
    assert_eq!(response.status_code, Some(404));
    assert_eq!(response.status_message.as_deref(), Some("Not Found"));
    assert_eq!(text(&response.data), "no such thing");
    assert!(e.to_string().contains("404"));

    // Without the body.
    let e = block(
        dio.get("missing")
            .options(Options::new().receive_data_when_status_error(false)),
    )
    .unwrap_err();
    assert!(e.response.as_ref().unwrap().data.is_none());

    // A typed request carries the body of a refused status as it would be read.
    let e = block(dio.get("missing").bytes()).unwrap_err();
    assert_eq!(
        e.response.as_ref().unwrap().data,
        Some(ResponseData::Bytes(b"no such thing".to_vec()))
    );

    // An application that handles 404 itself.
    let ok = block(
        dio.get("missing")
            .options(Options::new().validate_status(|s: u16| s < 500)),
    )
    .unwrap();
    assert_eq!(ok.status_code, Some(404));
}

#[test]
fn the_receive_timeout_is_a_receive_timeout() {
    let (base, _) = serve(|_| Reply::new(200, "late").delay(Duration::from_millis(1500)));
    let dio = Dio::with_options(
        BaseOptions::new()
            .base_url(base)
            .receive_timeout(Duration::from_millis(200)),
    );
    let e = block(dio.get("slow")).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::ReceiveTimeout, "{e}");
}

#[test]
fn the_connect_timeout_is_a_connection_timeout() {
    // A TLS handshake is part of connecting: a server that accepts and never speaks keeps
    // an `https` request connecting until the deadline.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let held = Arc::new(Mutex::new(Vec::new()));
    let held2 = held.clone();
    thread::spawn(move || {
        for s in listener.incoming().flatten() {
            held2.lock().unwrap().push(s);
        }
    });
    let dio = Dio::with_options(BaseOptions::new().connect_timeout(Duration::from_millis(300)));
    let started = std::time::Instant::now();
    let e = block(dio.get(format!("https://{addr}/"))).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::ConnectionTimeout, "{e}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn the_send_timeout_is_a_send_timeout() {
    // A server that reads the head and then nothing: a large body fills the socket's
    // buffers and the write waits until the deadline.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let held = Arc::new(Mutex::new(Vec::new()));
    let held2 = held.clone();
    thread::spawn(move || {
        for s in listener.incoming().flatten() {
            held2.lock().unwrap().push(s);
        }
    });
    let dio = Dio::with_options(BaseOptions::new().send_timeout(Duration::from_millis(300)));
    let body = vec![b'x'; 64 * 1024 * 1024];
    let e = block(
        dio.post(format!("http://{addr}/upload"))
            .data(body)
            .options(Options::new().content_type("application/octet-stream")),
    )
    .unwrap_err();
    assert_eq!(e.kind, DioExceptionType::SendTimeout, "{e}");
}

#[test]
fn a_refused_connection_is_a_connection_error() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let e = block(Dio::new().get(format!("http://127.0.0.1:{port}/"))).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::ConnectionError, "{e}");
    assert!(e.error.is_some());
}

fn redirecting() -> (String, Log) {
    serve(|seen| match seen.target.as_str() {
        "/r1" => Reply::new(302, "").header("Location", "/r2"),
        "/r2" => Reply::new(301, "").header("Location", "final"),
        "/see-other" => Reply::new(303, "").header("Location", "/final"),
        "/loop" => Reply::new(302, "").header("Location", "/loop2"),
        "/loop2" => Reply::new(302, "").header("Location", "/loop"),
        "/final" => Reply::new(200, format!("done by {}", seen.method)),
        _ => Reply::new(404, ""),
    })
}

#[test]
fn redirects_are_followed_and_recorded() {
    let (base, _) = redirecting();
    let dio = Dio::with_options(BaseOptions::new().base_url(base.clone()));
    let response = block(dio.get("r1")).unwrap();
    assert_eq!(text(&response.data), "done by GET");
    assert!(response.is_redirect);
    let hops: Vec<(u16, &str, String)> = response
        .redirects
        .iter()
        .map(|r| (r.status_code, r.method.as_str(), r.location.clone()))
        .collect();
    assert_eq!(
        hops,
        vec![
            (302, "GET", format!("{base}r2")),
            (301, "GET", format!("{base}final")),
        ]
    );
    assert_eq!(response.real_uri(), format!("{base}final"));

    // A POST answered with 303 is followed with a GET, its body dropped.
    let response = block(dio.post("see-other").data("payload")).unwrap();
    assert_eq!(text(&response.data), "done by GET");
    assert_eq!(response.redirects[0].method, "GET");
}

#[test]
fn redirects_are_limited() {
    let (base, _) = redirecting();
    let dio = Dio::with_options(BaseOptions::new().base_url(base).max_redirects(1));
    let e = block(dio.get("r1")).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Unknown);
    assert!(e.to_string().contains("Redirect limit exceeded"), "{e}");

    let dio = Dio::with_options(BaseOptions::new().base_url(e.request_options.base_url.clone()));
    let e = block(dio.get("loop")).unwrap_err();
    assert!(e.to_string().contains("Redirect loop"), "{e}");
}

#[test]
fn redirects_can_be_left_unfollowed() {
    let (base, log) = redirecting();
    let dio = Dio::with_options(BaseOptions::new().base_url(base).follow_redirects(false));
    // A 302 is not a success by default...
    let e = block(dio.get("r1")).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::BadResponse);
    let response = e.response.unwrap();
    assert_eq!(response.status_code, Some(302));
    assert!(response.is_redirect && response.redirects.is_empty());
    assert_eq!(response.headers.value("location"), Some("/r2"));
    // ...unless the application says it is.
    let response = block(
        dio.get("r1")
            .options(Options::new().validate_status(|s: u16| s < 400)),
    )
    .unwrap();
    assert_eq!(response.status_code, Some(302));
    assert_eq!(log.lock().unwrap().len(), 2, "nothing followed");

    // A POST answered with 302 is not followed even when redirects are.
    let dio = Dio::with_options(BaseOptions::new().base_url(e.request_options.base_url.clone()));
    let e = block(dio.post("r1").data("x")).unwrap_err();
    assert_eq!(e.response.unwrap().status_code, Some(302));
}

#[test]
fn bodies_decode_as_the_response_type_says() {
    let (base, _) = serve(|seen| match seen.target.as_str() {
        "/json" => Reply::new(200, r#"{"name":"Ada","n":[1,2]}"#)
            .header("Content-Type", "application/json; charset=utf-8"),
        "/empty-json" => Reply::new(200, "").header("Content-Type", "application/json"),
        "/text" => Reply::new(200, "[1,2]").header("Content-Type", "text/plain"),
        _ => Reply::new(200, vec![0xff, 0x00, 0x7f]),
    });
    let dio = Dio::with_options(BaseOptions::new().base_url(base));

    // Text that looks like JSON stays text when the server does not say it is JSON.
    let r = block(dio.get("text")).unwrap();
    assert_eq!(r.data, Some(ResponseData::Text("[1,2]".into())));
    // Bytes as they are.
    let r = block(
        dio.get("bytes")
            .options(Options::new().response_type(ResponseType::Bytes)),
    )
    .unwrap();
    assert_eq!(r.data, Some(ResponseData::Bytes(vec![0xff, 0x00, 0x7f])));
    let r = block(dio.get("bytes").bytes()).unwrap();
    assert_eq!(r.data, Some(vec![0xff, 0x00, 0x7f]));
    // Plain reads JSON as text.
    let r = block(dio.get("json").text()).unwrap();
    assert_eq!(r.data.as_deref(), Some(r#"{"name":"Ada","n":[1,2]}"#));
    assert_eq!(r.request_options.response_type, ResponseType::Plain);
    let r = block(
        dio.get("json")
            .options(Options::new().response_type(ResponseType::Plain)),
    )
    .unwrap();
    assert!(matches!(r.data, Some(ResponseData::Text(_))));

    #[cfg(feature = "json")]
    {
        let r = block(dio.get("json")).unwrap();
        assert_eq!(
            r.data,
            Some(ResponseData::Json(
                serde_json::json!({"name": "Ada", "n": [1, 2]})
            ))
        );
        let r = block(dio.get("empty-json")).unwrap();
        assert_eq!(r.data, None);

        #[derive(serde::Deserialize, Debug, PartialEq)]
        struct Person {
            name: String,
            n: Vec<u8>,
        }
        let r = block(dio.get("json").json::<Person>()).unwrap();
        assert_eq!(
            r.data,
            Some(Person {
                name: "Ada".into(),
                n: vec![1, 2]
            })
        );
        // Asked for as JSON, a body is read as JSON whatever its content type.
        let r = block(dio.get("text").json::<Vec<u8>>()).unwrap();
        assert_eq!(r.data, Some(vec![1, 2]));
        // A body that is not the type asked for.
        let e = block(dio.get("text").json::<Person>()).unwrap_err();
        assert_eq!(e.kind, DioExceptionType::Unknown);
        assert!(e.to_string().contains("not the JSON expected"), "{e}");
        // A response that says JSON and is not.
        let (bad, _) =
            serve(|_| Reply::new(200, "{oops").header("Content-Type", "application/json"));
        let e = block(Dio::new().get(bad)).unwrap_err();
        assert_eq!(e.kind, DioExceptionType::Unknown);
    }
}

#[test]
fn a_form_is_url_encoded() {
    let (base, log) = echo();
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    block(dio.post("form").data(Parameters::from([
        ("name", "Ada Lovelace"),
        ("lang", "rust&ui"),
    ])))
    .unwrap();
    let seen = &log.lock().unwrap()[0];
    assert_eq!(
        seen.header("content-type"),
        Some(Headers::FORM_URL_ENCODED_CONTENT_TYPE)
    );
    assert_eq!(seen.body, b"name=Ada+Lovelace&lang=rust%26ui");
}

#[test]
fn text_data_is_taken_for_json_unless_told_otherwise() {
    let (base, log) = echo();
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    block(dio.post("a").data(r#"{"x":1}"#)).unwrap();
    block(
        dio.post("b")
            .data("hello")
            .options(Options::new().content_type(Headers::TEXT_PLAIN_CONTENT_TYPE)),
    )
    .unwrap();
    block(dio.post("c").data(vec![1u8, 2])).unwrap();
    let seen = log.lock().unwrap();
    assert_eq!(seen[0].header("content-type"), Some("application/json"));
    assert_eq!(seen[1].header("content-type"), Some("text/plain"));
    assert_eq!(seen[1].body, b"hello");
    assert_eq!(seen[2].header("content-type"), None);
    assert_eq!(seen[2].body, [1, 2]);
}

#[cfg(feature = "json")]
#[test]
fn json_data_is_sent_as_json_or_as_a_form() {
    #[derive(serde::Serialize)]
    struct New {
        name: &'static str,
        tags: Vec<&'static str>,
    }
    let (base, log) = echo();
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    block(dio.post("j").data_json(&New {
        name: "Ada",
        tags: vec!["x"],
    }))
    .unwrap();
    block(
        dio.post("f")
            .data(serde_json::json!({"name": "Ada", "tags": ["x", "y"]}))
            .options(Options::new().content_type(Headers::FORM_URL_ENCODED_CONTENT_TYPE)),
    )
    .unwrap();
    let seen = log.lock().unwrap();
    assert_eq!(seen[0].header("content-type"), Some("application/json"));
    assert_eq!(seen[0].body, br#"{"name":"Ada","tags":["x"]}"#);
    assert_eq!(seen[1].body, b"name=Ada&tags=x&tags=y");
}

#[test]
fn persistent_connection_off_says_close() {
    let (base, log) = echo();
    let dio = Dio::with_options(
        BaseOptions::new()
            .base_url(base)
            .persistent_connection(false),
    );
    block(dio.get("x")).unwrap();
    assert_eq!(log.lock().unwrap()[0].header("connection"), Some("close"));
}

#[test]
fn a_closed_client_refuses_new_requests() {
    let (base, _) = echo();
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    block(dio.get("x")).unwrap();
    dio.close(false);
    let e = block(dio.get("x")).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::ConnectionError);
}

#[test]
fn close_with_force_breaks_off_requests_under_way() {
    let (base, _) = serve(|_| Reply::new(200, "late").delay(Duration::from_secs(3)));
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let pending = dio.get("slow").send();
    let closer = dio.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        closer.close(true);
    });
    let started = std::time::Instant::now();
    let e = block(pending).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::ConnectionError, "{e}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn fetch_sends_request_options_as_they_are() {
    let (base, log) = echo();
    let dio = Dio::with_options(BaseOptions::new().base_url("http://unused.invalid/"));
    let response = block(
        dio.fetch(
            RequestOptions::new("direct")
                .base_url(base)
                .method("PUT")
                .data("d")
                .query("q", "1"),
        ),
    )
    .unwrap();
    assert!(text(&response.data).starts_with("PUT /direct?q=1"));
    assert_eq!(log.lock().unwrap()[0].body, b"d");
}

#[test]
fn an_invalid_method_fails_before_sending() {
    let e = block(
        Dio::new()
            .request("http://127.0.0.1:9/")
            .options(Options::new().method("GE T")),
    )
    .unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Unknown);
}

/// The engine is swappable: a stand-in that answers without a network.
#[test]
fn the_engine_can_be_swapped() {
    struct Canned(Mutex<Vec<String>>);
    impl HttpClientAdapter for Canned {
        fn fetch(
            &self,
            options: RequestOptions,
            body: Option<RequestBody>,
        ) -> DioFuture<Result<ResponseBody, DioException>> {
            self.0.lock().unwrap().push(format!(
                "{} {} {:?}",
                options.method,
                options.uri(),
                body.and_then(RequestBody::into_bytes)
            ));
            Box::pin(async {
                Ok(ResponseBody::from_string("canned", 201).status_message("Created"))
            })
        }
        fn close(&self, _force: bool) {}
    }
    let canned = Arc::new(Canned(Mutex::new(Vec::new())));
    let mut dio = Dio::with_options(BaseOptions::new().base_url("https://api.test/"));
    dio.http_client_adapter = canned.clone();
    let r = block(dio.post("things").data(vec![7u8])).unwrap();
    assert_eq!(r.status_code, Some(201));
    assert_eq!(r.status_message.as_deref(), Some("Created"));
    assert_eq!(text(&r.data), "canned");
    assert_eq!(
        canned.0.lock().unwrap()[0],
        "POST https://api.test/things Some([7])"
    );
}

/// The futures are `Send`: what `Command::perform_async` needs natively.
#[test]
fn requests_are_send() {
    fn is_send<T: Send>(_: &T) {}
    let dio = Dio::new();
    is_send(&dio.get("x").send());
    is_send(&dio.get("x").text());
    is_send(&dio);
}

#[test]
fn credentials_do_not_follow_a_redirect_to_another_origin() {
    // Another origin: same machine, another host name and port.
    let (other, other_log) = echo();
    let other_port = other
        .trim_end_matches('/')
        .rsplit(':')
        .next()
        .unwrap()
        .to_string();
    let target = format!("http://localhost:{other_port}/landing");
    let (base, log) = serve(move |seen| match seen.target.as_str() {
        "/away" => Reply::new(302, "").header("Location", &target),
        "/here" => Reply::new(302, "").header("Location", "/stay"),
        _ => Reply::new(200, "stayed"),
    });
    let dio = Dio::with_options(
        BaseOptions::new()
            .base_url(base)
            .header("Authorization", "Bearer secret")
            .header("Cookie", "session=1")
            .header("X-Trace", "kept"),
    );
    block(dio.get("away")).unwrap();
    let landed = &other_log.lock().unwrap()[0];
    assert_eq!(landed.target, "/landing");
    assert_eq!(landed.header("authorization"), None);
    assert_eq!(landed.header("cookie"), None);
    assert_eq!(landed.header("x-trace"), Some("kept"));

    // The same origin keeps them.
    block(dio.get("here")).unwrap();
    let seen = log.lock().unwrap();
    let stayed = seen.iter().find(|s| s.target == "/stay").unwrap();
    assert_eq!(stayed.header("authorization"), Some("Bearer secret"));
    assert_eq!(stayed.header("cookie"), Some("session=1"));
}

#[test]
fn a_relative_location_with_an_address_in_its_query() {
    let (base, log) = serve(|seen| match seen.target.as_str() {
        "/protected" => Reply::new(302, "").header("Location", "/login?next=https://app.example/x"),
        _ => Reply::new(200, "login page"),
    });
    let dio = Dio::with_options(BaseOptions::new().base_url(base.clone()));
    let r = block(dio.get("protected")).unwrap();
    assert_eq!(text(&r.data), "login page");
    assert_eq!(
        r.real_uri(),
        format!("{base}login?next=https://app.example/x")
    );
    assert_eq!(
        log.lock().unwrap()[1].target,
        "/login?next=https://app.example/x"
    );
}

#[test]
fn paths_are_percent_encoded() {
    let (base, log) = echo();
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    block(dio.get("search/hello world")).unwrap();
    block(dio.get("users/Zoë")).unwrap();
    block(dio.get("kept%2Fescape").query("q", "a b")).unwrap();
    let seen = log.lock().unwrap();
    assert_eq!(seen[0].target, "/search/hello%20world");
    assert_eq!(seen[1].target, "/users/Zo%C3%AB");
    assert_eq!(seen[2].target, "/kept%2Fescape?q=a+b");
}

/// A TLS server on a loopback port whose certificate nobody trusts.
#[allow(deprecated)] // `ring`: see `net::tls_provider`.
fn untrusted_tls_server() -> String {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let cert: CertificateDer<'static> = certified.cert.der().clone();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(certified.key_pair.serialize_der()));
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)
    .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let config = config.clone();
            thread::spawn(move || {
                let Ok(conn) = rustls::ServerConnection::new(config) else {
                    return;
                };
                let mut tls = rustls::StreamOwned::new(conn, stream);
                let mut buf = [0u8; 1024];
                let _ = tls.read(&mut buf);
            });
        }
    });
    format!("https://localhost:{port}/")
}

#[test]
fn an_untrusted_certificate_is_a_bad_certificate() {
    let url = untrusted_tls_server();
    let e = block(
        Dio::with_options(BaseOptions::new().connect_timeout(Duration::from_secs(5))).get(url),
    )
    .unwrap_err();
    assert_eq!(e.kind, DioExceptionType::BadCertificate, "{e}");
}

/// The plain `fetch` has an engine of its own: its handshake goes as far as the certificate.
#[test]
fn fetch_checks_the_certificate_too() {
    let e = block(frus_shell::fetch(untrusted_tls_server())).unwrap_err();
    assert!(e.to_string().to_lowercase().contains("certificate"), "{e}");
}

// --- Cookies -------------------------------------------------------------------------------

#[test]
fn a_cookie_is_stored_and_sent_back() {
    let (base, log) = serve(|seen| {
        if seen.target == "/login" {
            Reply::new(200, "ok").header("Set-Cookie", "session=abc; Path=/")
        } else {
            Reply::new(200, "home")
        }
    });
    let mut dio = Dio::with_options(BaseOptions::new().base_url(base));
    dio.interceptors
        .push(cookie_manager(Arc::new(DefaultCookieJar::new())));
    block(dio.get("login")).unwrap();
    block(dio.get("home")).unwrap();
    let seen = log.lock().unwrap();
    assert_eq!(
        seen[0].header("cookie"),
        None,
        "the first request has no cookie"
    );
    assert_eq!(
        seen[1].header("cookie"),
        Some("session=abc"),
        "the second carries the cookie the server set"
    );
}

#[test]
fn a_cookie_set_on_a_redirect_hop_is_captured() {
    let (base, log) = serve(|seen| match seen.target.as_str() {
        "/start" => Reply::new(302, "")
            .header("Set-Cookie", "hop=1; Path=/")
            .header("Location", "/end"),
        _ => Reply::new(200, "end"),
    });
    let mut dio = Dio::with_options(BaseOptions::new().base_url(base.clone()));
    let jar = Arc::new(DefaultCookieJar::new());
    dio.interceptors.push(cookie_manager(jar.clone()));
    // The engine follows the 302 itself; the hop's Set-Cookie must still reach the jar.
    block(dio.get("start")).unwrap();
    assert_eq!(
        jar.load_for_request(&format!("{base}whatever")).len(),
        1,
        "the redirect's cookie was captured"
    );
    block(dio.get("end")).unwrap();
    assert_eq!(
        log.lock().unwrap().last().unwrap().header("cookie"),
        Some("hop=1")
    );
}

// --- Certificate pinning and the bad-certificate hook --------------------------------------

/// A self-signed TLS server on a loopback port that answers one `200`, returning its URL and
/// the certificate's DER bytes (to pin or to compare against).
#[allow(deprecated)] // `ring`: see `net::tls_provider`.
fn tls_server() -> (String, Vec<u8>) {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let cert: CertificateDer<'static> = certified.cert.der().clone();
    let cert_der = cert.as_ref().to_vec();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(certified.key_pair.serialize_der()));
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)
    .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let config = config.clone();
            thread::spawn(move || {
                let Ok(conn) = rustls::ServerConnection::new(config) else {
                    return;
                };
                let mut tls = rustls::StreamOwned::new(conn, stream);
                // Read the request headers, then answer a tiny body.
                let mut buf = [0u8; 2048];
                let _ = tls.read(&mut buf);
                let _ = tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi");
                let _ = tls.flush();
            });
        }
    });
    (format!("https://localhost:{port}/"), cert_der)
}

#[test]
fn a_pinned_request_succeeds_against_the_pinned_certificate() {
    let (url, cert_der) = tls_server();
    let dio = Dio::new().pin_certificates([cert_der]);
    let response = block(
        dio.get(url)
            .options(Options::new().connect_timeout(Duration::from_secs(5))),
    )
    .expect("the pinned certificate is accepted");
    assert_eq!(response.status_code, Some(200));
}

#[test]
fn a_pinned_request_refuses_a_different_valid_certificate() {
    let (url, _served_cert) = tls_server();
    // Pin a different self-signed certificate; the server presents its own.
    let other = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let other_der = other.cert.der().as_ref().to_vec();
    let dio = Dio::new().pin_certificates([other_der]);
    let e = block(
        dio.get(url)
            .options(Options::new().connect_timeout(Duration::from_secs(5))),
    )
    .unwrap_err();
    assert_eq!(e.kind, DioExceptionType::BadCertificate, "{e}");
}

#[test]
fn a_public_key_pin_accepts_the_matching_server() {
    let (url, cert_der) = tls_server();
    let spki = public_key_der(&cert_der).expect("the certificate's public key");
    let dio = Dio::new().pin_public_keys([sha256(&spki)]);
    let response = block(
        dio.get(url)
            .options(Options::new().connect_timeout(Duration::from_secs(5))),
    )
    .expect("the pinned public key is accepted");
    assert_eq!(response.status_code, Some(200));
    // A wrong public-key pin is refused.
    let (url2, _) = tls_server();
    let dio = Dio::new().pin_public_keys([[0u8; 32]]);
    let e = block(
        dio.get(url2)
            .options(Options::new().connect_timeout(Duration::from_secs(5))),
    )
    .unwrap_err();
    assert_eq!(e.kind, DioExceptionType::BadCertificate, "{e}");
}

#[test]
fn the_bad_certificate_hook_decides() {
    let (url, _) = tls_server();
    // Accepting the self-signed certificate lets the request through.
    let dio = Dio::new().on_bad_certificate(|cert: &[u8], _host: &str| !cert.is_empty());
    let response = block(
        dio.get(url.clone())
            .options(Options::new().connect_timeout(Duration::from_secs(5))),
    )
    .expect("the hook accepted the certificate");
    assert_eq!(response.status_code, Some(200));

    // Refusing it fails the request as a bad certificate.
    let (url2, _) = tls_server();
    let dio = Dio::new().on_bad_certificate(|_cert: &[u8], _host: &str| false);
    let e = block(
        dio.get(url2)
            .options(Options::new().connect_timeout(Duration::from_secs(5))),
    )
    .unwrap_err();
    assert_eq!(e.kind, DioExceptionType::BadCertificate, "{e}");
}

#[test]
fn fetch_after_close_is_a_connection_error() {
    let dio = Dio::new();
    dio.close(false);
    let e = block(dio.fetch(RequestOptions::new("http://127.0.0.1:9/"))).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::ConnectionError);
}

#[test]
fn close_with_force_after_a_plain_close_still_breaks_off() {
    // A server that reads the request, never answers, and watches for the client to close
    // the connection: what the pool's shutdown does, and what the future failing alone
    // does not.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let closed_after: Arc<Mutex<Option<Duration>>> = Arc::default();
    let closed2 = closed_after.clone();
    thread::spawn(move || {
        let Ok((stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(stream);
        if read_request(&mut reader).is_none() {
            return;
        }
        let stream = reader.get_mut();
        stream
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let started = std::time::Instant::now();
        let mut buf = [0u8; 64];
        while started.elapsed() < Duration::from_secs(5) {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => break,
            }
        }
        *closed2.lock().unwrap() = Some(started.elapsed());
    });
    let dio = Dio::new();
    let pending = dio.get(format!("http://{addr}/hang")).send();
    let closer = dio.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        closer.close(false);
        thread::sleep(Duration::from_millis(200));
        closer.close(true);
    });
    let e = block(pending).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::ConnectionError, "{e}");
    // The socket itself was closed, well before the server's 5 s watch ran out.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while closed_after.lock().unwrap().is_none() && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    let closed = closed_after
        .lock()
        .unwrap()
        .expect("the server saw the connection close");
    assert!(closed < Duration::from_secs(2), "closed after {closed:?}");
}

#[test]
fn a_dropped_request_leaves_the_client_working() {
    let (base, _) = serve(|seen| {
        if seen.target == "/slow" {
            Reply::new(200, "late").delay(Duration::from_millis(800))
        } else {
            Reply::new(200, "quick")
        }
    });
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    // Polled once, so that it is under way, then dropped.
    let mut pending = dio.get("slow").send();
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    assert!(pending.as_mut().poll(&mut cx).is_pending());
    drop(pending);
    let r = block(dio.get("quick")).unwrap();
    assert_eq!(text(&r.data), "quick");
}

// --- Interceptors and cancellation (milestone 873) -----------------------------------------

use frus_shell::dio::{
    CancelToken, InterceptorsWrapper, LogInterceptor, QueuedInterceptorsWrapper,
};
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn a_header_added_by_an_interceptor_reaches_the_server() {
    let (base, log) = echo();
    let mut dio = Dio::with_options(BaseOptions::new().base_url(base));
    dio.interceptors.push(
        InterceptorsWrapper::new().on_request(|mut options, handler| {
            options.headers.set("X-Signed", "yes");
            handler.next(options);
        }),
    );
    block(dio.get("x")).unwrap();
    assert_eq!(log.lock().unwrap()[0].header("x-signed"), Some("yes"));
}

#[test]
fn an_interceptor_answers_in_the_servers_place() {
    // Nothing listens there: the request is never sent.
    let mut dio = Dio::with_options(BaseOptions::new().base_url("http://127.0.0.1:9/"));
    dio.interceptors
        .push(InterceptorsWrapper::new().on_request(|options, handler| {
            let mut response = frus_shell::dio::Response::new(options);
            response.status_code = Some(200);
            response.data = Some(ResponseData::Text("cached".into()));
            handler.resolve(response, false);
        }));
    let r = block(dio.get("x").text()).unwrap();
    assert_eq!(r.data.as_deref(), Some("cached"));
}

/// The case `QueuedInterceptor` exists for: several requests refused at once with an
/// expired token, one refresh, every request retried.
#[test]
fn an_expired_token_is_refreshed_once_for_requests_refused_together() {
    let generation = Arc::new(AtomicUsize::new(1));
    let server_generation = generation.clone();
    let (base, log) = serve(move |seen| {
        let current = server_generation.load(Ordering::SeqCst);
        if seen.target == "/refresh" {
            let next = server_generation.fetch_add(1, Ordering::SeqCst) + 1;
            return Reply::new(200, format!("t{next}")).delay(Duration::from_millis(150));
        }
        if seen.header("authorization") == Some(&format!("Bearer t{current}")) {
            Reply::new(200, "data")
        } else {
            Reply::new(401, "expired")
        }
    });
    let token = Arc::new(Mutex::new(String::from("t0")));
    let refreshes = Arc::new(AtomicUsize::new(0));
    let refresher = Dio::with_options(BaseOptions::new().base_url(base.clone()));

    let mut dio = Dio::with_options(BaseOptions::new().base_url(base));
    let signing = token.clone();
    dio.interceptors.push(
        InterceptorsWrapper::new().on_request(move |mut options, handler| {
            let token = signing.lock().unwrap().clone();
            options
                .headers
                .set("Authorization", format!("Bearer {token}"));
            handler.next(options);
        }),
    );
    // Retries go through a client that signs but does not refresh: a refresh inside the
    // queue it is waiting on would wait for itself.
    let retry = dio.clone();
    let (current, counted) = (token.clone(), refreshes.clone());
    dio.interceptors
        .push(
            QueuedInterceptorsWrapper::new().on_error_async(move |error, handler| {
                let (current, counted) = (current.clone(), counted.clone());
                let (refresher, retry) = (refresher.clone(), retry.clone());
                async move {
                    let status = error.response.as_ref().and_then(|r| r.status_code);
                    if status != Some(401) {
                        handler.next(error);
                        return Ok(());
                    }
                    let sent = error.request_options.headers.value("authorization");
                    let now = format!("Bearer {}", current.lock().unwrap());
                    if sent == Some(now.as_str()) {
                        // Still the token that was refused: refresh it.
                        let fresh = refresher.post("refresh").text().await?;
                        counted.fetch_add(1, Ordering::SeqCst);
                        *current.lock().unwrap() = fresh.data.unwrap_or_default();
                    }
                    let response = retry.fetch(*error.request_options).await?;
                    handler.resolve(response);
                    Ok(())
                }
            }),
        );

    let threads: Vec<_> = (0..4)
        .map(|i| {
            let dio = dio.clone();
            thread::spawn(move || block(dio.get(format!("data/{i}")).text()))
        })
        .collect();
    for t in threads {
        let r = t.join().unwrap().unwrap();
        assert_eq!(r.data.as_deref(), Some("data"));
    }
    assert_eq!(refreshes.load(Ordering::SeqCst), 1);
    let seen = log.lock().unwrap();
    assert_eq!(seen.iter().filter(|s| s.target == "/refresh").count(), 1);
    assert_eq!(*token.lock().unwrap(), "t2");
}

#[test]
fn the_log_interceptor_writes_requests_responses_and_errors() {
    let (base, _) = serve(|seen| {
        if seen.target == "/missing" {
            Reply::new(404, "nope")
        } else {
            Reply::new(200, "hello\nworld").header("Content-Type", "text/plain")
        }
    });
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = lines.clone();
    let mut dio = Dio::with_options(BaseOptions::new().base_url(base.clone()));
    dio.interceptors.push(
        LogInterceptor::new()
            .request_body(true)
            .response_body(true)
            .log_print(move |line| sink.lock().unwrap().push(line.to_string())),
    );
    block(
        dio.post("greet")
            .data("ping")
            .options(Options::new().header("X-Trace", "7")),
    )
    .unwrap();
    let written = lines.lock().unwrap().clone();
    for expected in [
        "*** Request ***".to_string(),
        format!("uri: {base}greet"),
        "method: POST".to_string(),
        " X-Trace: 7".to_string(),
        " content-type: application/json".to_string(),
        "data:".to_string(),
        "ping".to_string(),
        "*** Response ***".to_string(),
        "statusCode: 200".to_string(),
        "statusMessage: OK".to_string(),
        "Response Text:".to_string(),
        "hello".to_string(),
        "world".to_string(),
    ] {
        assert!(
            written.contains(&expected),
            "{expected:?} not in {written:#?}"
        );
    }

    lines.lock().unwrap().clear();
    block(dio.get("missing")).unwrap_err();
    let written = lines.lock().unwrap().clone();
    assert!(written.contains(&"*** DioException ***:".to_string()));
    assert!(written
        .iter()
        .any(|l| l.starts_with("DioException [bad response]")));
    assert!(written.contains(&"statusCode: 404".to_string()));

    // Each part can be left out.
    lines.lock().unwrap().clear();
    let sink = lines.clone();
    let mut quiet = Dio::with_options(BaseOptions::new().base_url(base));
    quiet.interceptors.push(
        LogInterceptor::new()
            .request(false)
            .request_url(false)
            .request_header(false)
            .response_url(false)
            .response_header(false)
            .error(false)
            .log_print(move |line| sink.lock().unwrap().push(line.to_string())),
    );
    block(quiet.get("greet")).unwrap();
    block(quiet.get("missing")).unwrap_err();
    assert!(lines.lock().unwrap().is_empty());
}

/// A server that reads one request, never answers, and records when the client closes
/// the connection.
fn hanging_server() -> (String, Arc<Mutex<Option<Duration>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let closed_after: Arc<Mutex<Option<Duration>>> = Arc::default();
    let closed2 = closed_after.clone();
    thread::spawn(move || {
        let Ok((stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(stream);
        if read_request(&mut reader).is_none() {
            return;
        }
        let stream = reader.get_mut();
        stream
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let started = std::time::Instant::now();
        let mut buf = [0u8; 64];
        while started.elapsed() < Duration::from_secs(5) {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => break,
            }
        }
        *closed2.lock().unwrap() = Some(started.elapsed());
    });
    (base, closed_after)
}

#[test]
fn cancelling_a_request_under_way_breaks_off_its_connection() {
    let (base, closed_after) = hanging_server();
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let token = CancelToken::new();
    let pending = dio.get("hang").cancel_token(&token).send();
    let canceller = token.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        canceller.cancel("the user left");
    });
    let started = std::time::Instant::now();
    let e = block(pending).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Cancel, "{e}");
    assert!(CancelToken::is_cancel(&e));
    assert_eq!(e.error.as_ref().unwrap().to_string(), "the user left");
    assert!(e.request_options.uri().ends_with("/hang"));
    assert!(started.elapsed() < Duration::from_secs(2));
    // The socket was shut, well before the server's 5 s watch ran out: the engine let go
    // of the connection rather than leaving a thread blocked on it.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while closed_after.lock().unwrap().is_none() && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    let closed = closed_after
        .lock()
        .unwrap()
        .expect("the server saw the connection close");
    assert!(closed < Duration::from_secs(2), "closed after {closed:?}");
}

#[test]
fn a_cancelled_token_stops_requests_before_they_start() {
    let (base, log) = echo();
    let seen = Arc::new(AtomicUsize::new(0));
    let mut dio = Dio::with_options(BaseOptions::new().base_url(base));
    let (on_request, on_error) = (seen.clone(), seen.clone());
    dio.interceptors.push(
        InterceptorsWrapper::new()
            .on_request(move |o, h| {
                on_request.fetch_add(1, Ordering::SeqCst);
                h.next(o);
            })
            .on_error(move |e, h| {
                on_error.fetch_add(100, Ordering::SeqCst);
                h.next(e);
            }),
    );
    let token = CancelToken::new();
    token.cancel("too late");
    let e = block(dio.get("x").cancel_token(&token)).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Cancel);
    let e = block(dio.get("x").options(Options::new().cancel_token(&token))).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Cancel);
    // No interceptor ran and nothing was sent.
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    assert!(log.lock().unwrap().is_empty());

    // `fetch` still takes it through the error interceptors.
    let e = block(dio.fetch(RequestOptions::new("x").cancel_token(&token))).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Cancel);
    assert_eq!(seen.load(Ordering::SeqCst), 100);
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn one_token_cancels_many_requests() {
    let (base, _) = serve(|_| Reply::new(200, "late").delay(Duration::from_secs(3)));
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let token = CancelToken::new();
    let requests: Vec<_> = (0..3)
        .map(|i| {
            let request = dio.get(format!("slow/{i}")).cancel_token(&token);
            thread::spawn(move || block(request))
        })
        .collect();
    thread::sleep(Duration::from_millis(200));
    let started = std::time::Instant::now();
    token.cancel("all of them");
    for r in requests {
        assert_eq!(
            r.join().unwrap().unwrap_err().kind,
            DioExceptionType::Cancel
        );
    }
    assert!(started.elapsed() < Duration::from_secs(2));
    // A request not holding the token is not affected.
    let (base, _) = echo();
    let other = Dio::with_options(BaseOptions::new().base_url(base));
    assert!(block(other.get("x")).is_ok());
}

#[test]
fn a_client_keeps_working_after_a_cancellation() {
    let (base, _) = serve(|seen| {
        if seen.target == "/slow" {
            Reply::new(200, "late").delay(Duration::from_millis(800))
        } else {
            Reply::new(200, "quick")
        }
    });
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    // A first request, so that a pooled connection is reused by the cancelled one.
    assert_eq!(text(&block(dio.get("quick")).unwrap().data), "quick");
    let token = CancelToken::new();
    let pending = dio.get("slow").cancel_token(&token).send();
    let canceller = token.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        canceller.cancel("x");
    });
    assert_eq!(block(pending).unwrap_err().kind, DioExceptionType::Cancel);
    for _ in 0..3 {
        assert_eq!(text(&block(dio.get("quick")).unwrap().data), "quick");
    }
}

#[test]
fn typed_answers_go_through_the_interceptors() {
    let (base, _) = serve(|_| Reply::new(200, "body").header("Content-Type", "text/plain"));
    let mut dio = Dio::with_options(BaseOptions::new().base_url(base));
    dio.interceptors.push(
        InterceptorsWrapper::new().on_response(|mut response, handler| {
            if let Some(ResponseData::Text(text)) = &mut response.data {
                text.push('!');
            }
            handler.next(response);
        }),
    );
    assert_eq!(
        block(dio.get("x").text()).unwrap().data.as_deref(),
        Some("body!")
    );
    assert_eq!(
        block(dio.get("x").bytes()).unwrap().data,
        Some(b"body".to_vec())
    );
    #[cfg(feature = "json")]
    {
        let mut json = dio.clone();
        json.interceptors.clear();
        json.interceptors.push(
            InterceptorsWrapper::new().on_response(|mut response, handler| {
                response.data = Some(ResponseData::Json(serde_json::json!({"n": 3})));
                handler.next(response);
            }),
        );
        #[derive(serde::Deserialize, Debug, PartialEq)]
        struct N {
            n: u32,
        }
        let r = block(json.get("x").json::<N>()).unwrap();
        assert_eq!(r.data, Some(N { n: 3 }));
    }
}

#[test]
fn a_refused_status_reaches_the_error_interceptors_with_its_response() {
    let (base, _) = serve(|_| Reply::new(503, "busy"));
    let mut dio = Dio::with_options(BaseOptions::new().base_url(base));
    let statuses = Arc::new(Mutex::new(Vec::new()));
    let seen = statuses.clone();
    dio.interceptors
        .push(InterceptorsWrapper::new().on_error(move |e, h| {
            seen.lock()
                .unwrap()
                .push(e.response.as_ref().and_then(|r| r.status_code));
            h.next(e);
        }));
    let e = block(dio.get("x")).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::BadResponse);
    assert_eq!(*statuses.lock().unwrap(), vec![Some(503)]);
}

#[test]
fn intercepted_requests_are_send() {
    fn is_send<T: Send>(_: &T) {}
    let mut dio = Dio::new();
    dio.interceptors.push(LogInterceptor::new());
    is_send(&dio.get("x").send());
    is_send(&dio.fetch(RequestOptions::new("x")));
    is_send(&CancelToken::new().when_cancel());
}

/// A redirect hands its connection back to the pool while the next hop connects; another
/// request takes it. Cancelling the first request must not shut the second's connection.
#[test]
fn cancelling_a_request_spares_a_connection_it_handed_on() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let connections = Arc::new(AtomicUsize::new(0));
    let counted = connections.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            counted.fetch_add(1, Ordering::SeqCst);
            thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                while let Some(seen) = read_request(&mut reader) {
                    let reply = if seen.target == "/redirect" {
                        // A host that does not answer: the next hop stays connecting.
                        "HTTP/1.1 302 Found\r\nLocation: http://10.255.255.1:81/x\r\nContent-Length: 0\r\n\r\n"
                            .to_string()
                    } else {
                        // Answers late, and gives up on a client that closed its side
                        // meanwhile, as a real server does.
                        let stream = reader.get_mut();
                        stream
                            .set_read_timeout(Some(Duration::from_millis(20)))
                            .unwrap();
                        let started = std::time::Instant::now();
                        let mut one = [0u8; 1];
                        while started.elapsed() < Duration::from_millis(700) {
                            match stream.read(&mut one) {
                                Ok(0) => return,
                                Ok(_) => {}
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        std::io::ErrorKind::WouldBlock
                                            | std::io::ErrorKind::TimedOut
                                    ) => {}
                                Err(_) => return,
                            }
                        }
                        stream.set_read_timeout(None).unwrap();
                        "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nslow".to_string()
                    };
                    if reader.get_mut().write_all(reply.as_bytes()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    let dio = Dio::with_options(
        BaseOptions::new()
            .base_url(base)
            .connect_timeout(Duration::from_secs(4)),
    );
    let token = CancelToken::new();
    let first = dio.get("redirect").cancel_token(&token).send();
    let first = thread::spawn(move || block(first));
    thread::sleep(Duration::from_millis(300));
    let second = dio.get("slow").text();
    let second = thread::spawn(move || block(second));
    thread::sleep(Duration::from_millis(300));
    token.cancel("only the first");
    assert_eq!(
        first.join().unwrap().unwrap_err().kind,
        DioExceptionType::Cancel
    );
    let r = second
        .join()
        .unwrap()
        .expect("the second request was not cancelled");
    assert_eq!(r.data.as_deref(), Some("slow"));
    // The second request did reuse the first one's connection.
    assert_eq!(connections.load(Ordering::SeqCst), 1);
}

/// A refused status whose body is not the JSON its content type claims is still a bad
/// response carrying the status, with or without interceptors.
#[test]
fn a_refused_status_with_a_broken_json_body_is_a_bad_response() {
    let (base, _) = serve(|_| {
        Reply::new(401, "<html>expired</html>").header("Content-Type", "application/json")
    });
    let plain = Dio::with_options(BaseOptions::new().base_url(base));
    let mut intercepted = plain.clone();
    intercepted
        .interceptors
        .push(InterceptorsWrapper::new().on_request(|o, h| h.next(o)));
    for dio in [&plain, &intercepted] {
        // Only the `json` feature adds a second error.
        #[cfg_attr(not(feature = "json"), allow(unused_mut))]
        let mut errors = vec![block(dio.get("x")).unwrap_err()];
        #[cfg(feature = "json")]
        errors.push(block(dio.get("x").json::<serde_json::Value>()).unwrap_err());
        for e in errors {
            assert_eq!(e.kind, DioExceptionType::BadResponse, "{e}");
            let response = e.response.expect("the response");
            assert_eq!(response.status_code, Some(401));
            assert_eq!(text(&response.data), "<html>expired</html>");
        }
    }
}

// --- FormData, progress, download, streams, transformers (milestone 874) -------------------

use std::time::Instant;

use frus_shell::dio::{
    BackgroundTransformer, FormData, ListFormat, MultipartFile, SyncTransformer, Transformer,
};

/// A fresh temporary path that is cleaned up by the test.
fn temp_path(tag: &str) -> std::path::PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("frus_dio_{tag}_{}_{n}.bin", std::process::id()))
}

/// A server that answers every request with `body`.
fn serves(body: Vec<u8>) -> (String, Log) {
    serve(move |_| Reply::new(200, body.clone()).header("Content-Type", "application/octet-stream"))
}

#[test]
fn multipart_round_trips_fields_and_files() {
    let (base, log) = serve(|seen| Reply::new(200, format!("got {}", seen.body.len())));
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let binary = vec![0u8, 1, 2, 255, 254, 7, 8];
    let form = FormData::new()
        .field("title", "Sunset")
        .field("tag", "Z\u{00fc}rich")
        .file(
            "photo",
            MultipartFile::from_bytes(binary.clone())
                .filename("na\u{00ef}ve.png")
                .content_type("image/png")
                .header("X-Part", "1"),
        )
        .file(
            "note",
            MultipartFile::from_string("hello").filename("a.txt"),
        );
    let response = block(dio.post("upload").data(form)).unwrap();
    assert_eq!(response.status_code, Some(200));

    let seen = log.lock().unwrap()[0].clone();
    let ct = seen.header("content-type").unwrap();
    assert!(ct.starts_with("multipart/form-data; boundary="), "{ct}");
    let boundary = ct.split("boundary=").nth(1).unwrap();
    let text = String::from_utf8_lossy(&seen.body);
    assert_eq!(
        seen.header("content-length")
            .unwrap()
            .parse::<usize>()
            .unwrap(),
        seen.body.len()
    );
    assert!(text.contains(&format!("--{boundary}\r\n")));
    assert!(text.contains("Content-Disposition: form-data; name=\"title\"\r\n\r\nSunset\r\n"));
    assert!(text.contains("name=\"tag\"\r\n\r\nZ\u{00fc}rich\r\n"));
    assert!(text.contains("filename=\"na\u{00ef}ve.png\""));
    assert!(text.contains("Content-Type: image/png"));
    assert!(text.contains("X-Part: 1"));
    assert!(text.ends_with(&format!("--{boundary}--\r\n")));
    // The binary bytes went through unaltered, and the boundary did not collide with them.
    assert!(seen
        .body
        .windows(binary.len())
        .any(|w| w == binary.as_slice()));
}

#[test]
fn multipart_streams_a_file_from_disk() {
    let path = temp_path("upload_src");
    let data: Vec<u8> = (0..5000u32).map(|i| (i % 253) as u8).collect();
    std::fs::write(&path, &data).unwrap();
    let (base, log) = serve(|seen| Reply::new(200, format!("{}", seen.body.len())));
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let file = block(MultipartFile::from_file(&path)).unwrap();
    assert_eq!(file.length(), data.len() as u64);
    let form = FormData::new().field("k", "v").file("f", file);
    block(dio.post("x").data(form)).unwrap();
    let seen = log.lock().unwrap()[0].clone();
    assert!(seen.body.windows(data.len()).any(|w| w == data.as_slice()));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn send_and_receive_progress_are_monotonic_and_reach_total() {
    let (base, _) = serves(vec![b'y'; 40_000]);
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let sent = Arc::new(Mutex::new(Vec::<(u64, i64)>::new()));
    let recv = Arc::new(Mutex::new(Vec::<(u64, i64)>::new()));
    let s = sent.clone();
    let r = recv.clone();
    block(
        dio.post("x")
            .data(vec![b'a'; 50_000])
            .on_send_progress(move |c, t| s.lock().unwrap().push((c, t)))
            .on_receive_progress(move |c, t| r.lock().unwrap().push((c, t)))
            .bytes(),
    )
    .unwrap();

    let sent = sent.lock().unwrap();
    assert!(!sent.is_empty());
    assert!(sent.windows(2).all(|w| w[0].0 <= w[1].0), "{sent:?}");
    assert_eq!(sent.last().unwrap(), &(50_000, 50_000));

    let recv = recv.lock().unwrap();
    assert!(!recv.is_empty());
    assert!(recv.windows(2).all(|w| w[0].0 <= w[1].0), "{recv:?}");
    assert_eq!(recv.last().unwrap(), &(40_000, 40_000));
}

#[test]
fn download_writes_the_body_and_reports_progress() {
    let data = vec![b'z'; 40_000];
    let (base, _) = serves(data.clone());
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let path = temp_path("dl");
    let recv = Arc::new(Mutex::new(Vec::<(u64, i64)>::new()));
    let r = recv.clone();
    let response = block(
        dio.get("f")
            .on_receive_progress(move |c, t| r.lock().unwrap().push((c, t)))
            .download(&path),
    )
    .unwrap();
    assert_eq!(response.status_code, Some(200));
    assert!(response.data.is_none());
    assert_eq!(std::fs::read(&path).unwrap(), data);
    assert_eq!(recv.lock().unwrap().last().unwrap(), &(40_000, 40_000));
    let _ = std::fs::remove_file(&path);
}

/// A server that promises `claimed` bytes but sends only `actually`, then closes.
fn truncating_server(claimed: usize, actually: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            if read_request(&mut reader).is_none() {
                continue;
            }
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {claimed}\r\n\r\n");
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&vec![b'p'; actually]);
            let _ = stream.flush();
            // Drop the connection before the promised length: the client's read fails.
        }
    });
    base
}

/// The `<path>.fruspart` sibling a download streams into.
fn partial_of(path: &std::path::Path) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap().to_os_string();
    name.push(".fruspart");
    path.with_file_name(name)
}

#[test]
fn a_mid_stream_failure_deletes_the_partial_download() {
    let base = truncating_server(80_000, 20_000);
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let path = temp_path("dl_fail");
    // A pre-existing file at the target must survive a failed download untouched.
    std::fs::write(&path, b"ORIGINAL").unwrap();
    let e = block(dio.get("f").download(&path)).unwrap_err();
    assert_ne!(e.kind, DioExceptionType::BadResponse);
    assert!(
        !partial_of(&path).exists(),
        "the partial sibling was not deleted"
    );
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"ORIGINAL",
        "the target was clobbered"
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn delete_on_error_off_keeps_the_partial_download() {
    let base = truncating_server(80_000, 20_000);
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let path = temp_path("dl_keep");
    let _ = block(dio.get("f").delete_on_error(false).download(&path)).unwrap_err();
    // The target was never created; the partial is kept at <path>.fruspart.
    assert!(
        !path.exists(),
        "the target should not exist after a failure"
    );
    let partial = partial_of(&path);
    assert!(
        partial.exists(),
        "the partial sibling was deleted though the flag was off"
    );
    assert_eq!(std::fs::read(&partial).unwrap().len(), 20_000);
    let _ = std::fs::remove_file(&partial);
}

/// A server that sends the headers and a first slice, then holds the connection open,
/// recording when the client closes it.
fn slow_stream_server(claimed: usize, first: usize) -> (String, Arc<Mutex<Option<Duration>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let closed_after: Arc<Mutex<Option<Duration>>> = Arc::default();
    let closed2 = closed_after.clone();
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        if read_request(&mut reader).is_none() {
            return;
        }
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {claimed}\r\n\r\n");
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&vec![b's'; first]);
        let _ = stream.flush();
        stream
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let started = Instant::now();
        let mut buf = [0u8; 64];
        while started.elapsed() < Duration::from_secs(5) {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => break,
            }
        }
        *closed2.lock().unwrap() = Some(started.elapsed());
    });
    (base, closed_after)
}

#[test]
fn stream_yields_the_body_in_chunks() {
    let data = vec![b'c'; 40_000];
    let (base, _) = serves(data.clone());
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let response = block(dio.get("f").stream()).unwrap();
    assert_eq!(response.status_code, Some(200));
    let mut stream = response.data.unwrap();
    let (got, chunks) = block(async move {
        let mut got = Vec::new();
        let mut chunks = 0usize;
        while let Some(chunk) = stream.next().await {
            got.extend_from_slice(&chunk.unwrap());
            chunks += 1;
        }
        (got, chunks)
    });
    assert_eq!(got, data);
    assert!(chunks >= 2, "a 40 KB body came in {chunks} chunk(s)");
}

#[test]
fn a_refused_status_fails_a_stream_request() {
    let (base, _) = serve(|_| Reply::new(404, "nope"));
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let e = block(dio.get("missing").stream()).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::BadResponse);
    assert_eq!(e.response.as_ref().and_then(|r| r.status_code), Some(404));
}

#[test]
fn cancelling_a_stream_shuts_its_connection() {
    let (base, closed_after) = slow_stream_server(200_000, 20_000);
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let token = CancelToken::new();
    let response = block(dio.get("f").cancel_token(&token).stream()).unwrap();
    let mut stream = response.data.unwrap();
    let first = block(stream.next()).expect("a first chunk").unwrap();
    assert!(!first.is_empty());
    token.cancel("left the page");
    // The connection is shut: draining now returns at most the bytes already received (not
    // the server's full 200 KB, which it is holding back), then ends rather than blocking.
    let mut read = first.len();
    let mut ended = None;
    for _ in 0..64 {
        match block(stream.next()) {
            Some(Ok(chunk)) => read += chunk.len(),
            other => {
                ended = Some(other);
                break;
            }
        }
    }
    assert!(ended.is_some(), "the cancelled stream did not end");
    assert!(
        read <= 20_000,
        "the stream kept reading past the shut connection ({read} bytes)"
    );
    drop(stream);
    let deadline = Instant::now() + Duration::from_secs(3);
    while closed_after.lock().unwrap().is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    let closed = closed_after
        .lock()
        .unwrap()
        .expect("the server saw the connection close");
    assert!(closed < Duration::from_secs(2), "closed after {closed:?}");
}

/// A transformer that decodes the response body on a worker thread, recording which.
struct ThreadRecordingTransformer {
    thread: Arc<Mutex<Option<std::thread::ThreadId>>>,
}

impl Transformer for ThreadRecordingTransformer {
    fn transform_request(
        &self,
        _options: &RequestOptions,
    ) -> DioFuture<Result<Option<RequestBody>, DioException>> {
        // The test sends no body.
        Box::pin(async move { Ok(None) })
    }

    fn transform_response(
        &self,
        _options: &RequestOptions,
        _headers: &Headers,
        bytes: Vec<u8>,
    ) -> DioFuture<Result<Option<ResponseData>, DioException>> {
        let thread = self.thread.clone();
        Box::pin(async move {
            let handle = std::thread::spawn(move || {
                (
                    std::thread::current().id(),
                    String::from_utf8_lossy(&bytes).into_owned(),
                )
            });
            let (id, text) = handle.join().unwrap();
            *thread.lock().unwrap() = Some(id);
            Ok(Some(ResponseData::Text(text)))
        })
    }
}

#[test]
fn a_transformer_runs_the_decode_off_the_calling_thread() {
    let (base, _) = serve(|_| Reply::new(200, "payload").header("Content-Type", "text/plain"));
    let mut dio = Dio::with_options(BaseOptions::new().base_url(base));
    let thread = Arc::new(Mutex::new(None));
    dio.transformer = Arc::new(ThreadRecordingTransformer {
        thread: thread.clone(),
    });
    // A plain (dynamic) await goes through transform_response; the typed finishers decode the
    // bytes directly (that fast path is tested separately).
    let response = block(dio.get("x")).unwrap();
    assert_eq!(text(&response.data), "payload");
    let decoded_on = thread.lock().unwrap().expect("the transformer ran");
    assert_ne!(decoded_on, std::thread::current().id());
}

#[test]
fn the_transformer_is_pluggable_and_the_default_matches() {
    let (base, _) = serve(|_| Reply::new(200, "hi there").header("Content-Type", "text/plain"));
    for transformer in [
        Arc::new(SyncTransformer::new()) as Arc<dyn Transformer>,
        Arc::new(BackgroundTransformer::new()) as Arc<dyn Transformer>,
    ] {
        let mut dio = Dio::with_options(BaseOptions::new().base_url(base.clone()));
        dio.transformer = transformer;
        let r = block(dio.get("x").text()).unwrap();
        assert_eq!(r.data.as_deref(), Some("hi there"));
    }
}

#[test]
fn list_formats_and_nested_maps_reach_the_server() {
    let (base, log) = echo();
    let dio = Dio::with_options(BaseOptions::new().base_url(base));

    block(
        dio.get("a")
            .options(Options::new().list_format(ListFormat::Csv))
            .query("ids", vec!["1", "2"])
            .text(),
    )
    .unwrap();
    block(
        dio.get("b")
            .query_parameters(
                Parameters::new().with("filter", Parameters::new().with("city", "Paris")),
            )
            .text(),
    )
    .unwrap();

    let log = log.lock().unwrap();
    assert!(log[0].target.contains("ids=1,2"), "{}", log[0].target);
    assert!(
        log[1].target.contains("filter[city]=Paris"),
        "{}",
        log[1].target
    );
}

#[test]
fn cancelling_a_download_deletes_the_partial_file() {
    let (base, closed_after) = slow_stream_server(200_000, 20_000);
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let token = CancelToken::new();
    let path = temp_path("dl_cancel");
    let canceller = token.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        canceller.cancel("left the page");
    });
    let e = block(dio.get("f").cancel_token(&token).download(&path)).unwrap_err();
    assert_eq!(e.kind, DioExceptionType::Cancel, "{e}");
    assert!(!path.exists(), "a cancelled download left its partial file");
    // The connection was shut: the server saw it close.
    let deadline = Instant::now() + Duration::from_secs(3);
    while closed_after.lock().unwrap().is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        closed_after.lock().unwrap().is_some(),
        "the server saw no close"
    );
}

// --- J874 review fixes (round 2) ---------------------------------------------------------

#[cfg(feature = "json")]
#[test]
fn json_typed_decode_keeps_big_integer_precision() {
    // i128::MAX is beyond serde_json::Value's i64/u64, so a Value round-trip would lose or
    // reject it; the typed path parses the bytes straight into i128.
    let big = i128::MAX;
    let (base, _) = serve(move |_| {
        Reply::new(200, format!("{big}")).header("Content-Type", "application/json")
    });
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let r = block(dio.get("n").json::<i128>()).unwrap();
    assert_eq!(r.data, Some(i128::MAX));
}

/// Server 1 answers `/start` with a 307 to `/final` and echoes the body at `/final`.
fn resend_server() -> (String, Log) {
    serve(|seen| match seen.target.as_str() {
        "/start" => Reply::new(307, "").header("Location", "/final"),
        "/final" => {
            Reply::new(200, seen.body.clone()).header("Content-Type", "application/octet-stream")
        }
        _ => Reply::new(404, ""),
    })
}

#[test]
fn a_body_with_progress_survives_a_307_redirect() {
    let (base, log) = resend_server();
    let dio = Dio::with_options(BaseOptions::new().base_url(base));
    let sent = Arc::new(Mutex::new((0u64, 0i64)));
    let s = sent.clone();
    let body = vec![b'B'; 5000];
    // A 307 keeps the method and body; with a send-progress callback the in-memory body must
    // still be re-sendable on the second hop.
    let r = block(
        dio.get("start")
            .data(body.clone())
            .on_send_progress(move |c, t| *s.lock().unwrap() = (c, t))
            .bytes(),
    )
    .unwrap();
    assert_eq!(
        r.data.unwrap(),
        body,
        "the body was not re-sent whole after the redirect"
    );
    let log = log.lock().unwrap();
    assert_eq!(
        log.len(),
        2,
        "both the 307 and the followed request should carry the body"
    );
    assert_eq!(log[0].body, body);
    assert_eq!(log[1].body, body);
    assert_eq!(sent.lock().unwrap().0, 5000);
}

#[test]
fn cancelling_a_streamed_request_spares_a_reused_connection() {
    // Server 2 streams slowly and holds; server 1 redirects to it (handing its own connection
    // back to the pool) and also answers quickly. A streams through the redirect onto server
    // 2's connection; B reuses server 1's handed-back connection. Cancelling A must shut only
    // A's streaming connection, not the one B took (the J873 ownership rule, for streams).
    let (slow_base, _closed) = slow_stream_server(1_000_000, 20_000);
    let redirect_to = format!("{slow_base}slowstream");
    let (base, _log) = serve(move |seen| match seen.target.as_str() {
        "/redirect" => Reply::new(302, "").header("Location", &redirect_to),
        _ => Reply::new(200, "quick").header("Content-Type", "text/plain"),
    });
    let dio = Dio::with_options(
        BaseOptions::new()
            .base_url(base)
            .connect_timeout(Duration::from_secs(4)),
    );
    let token = CancelToken::new();
    let a_dio = dio.clone();
    let a_token = token.clone();
    let a = thread::spawn(move || {
        let Ok(resp) = block(a_dio.get("redirect").cancel_token(&a_token).stream()) else {
            return;
        };
        let Some(mut stream) = resp.data else { return };
        let _first = block(stream.next()); // hold the streaming connection
        let _ = block(stream.next()); // blocks until the cancel shuts it
    });
    thread::sleep(Duration::from_millis(400));
    // B reuses server 1's pooled connection while A is streaming on server 2's.
    let b = block(dio.get("quick").text());
    thread::sleep(Duration::from_millis(100));
    token.cancel("only A");
    let _ = a.join();
    assert_eq!(
        b.expect("B must survive A's stream cancellation")
            .data
            .as_deref(),
        Some("quick")
    );
    // The client is still usable after the cancelled stream.
    assert_eq!(
        block(dio.get("quick").text()).unwrap().data.as_deref(),
        Some("quick")
    );
}

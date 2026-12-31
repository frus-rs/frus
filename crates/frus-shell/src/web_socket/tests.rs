// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The client against a server written by others (`tungstenite`), and against servers that do
//! what they should not.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pollster::block_on;
use tungstenite::handshake::server::{Request, Response};
use tungstenite::protocol::{frame::coding::CloseCode, CloseFrame};
use tungstenite::{Message, WebSocket as Server};

use super::engine::{accept, Address, Engine};
use super::frames::{Broken, Decoder, Incoming, Outgoing};
use super::*;

/// Runs `serve` for one connection. Gives where it listens.
fn serving(serve: impl FnOnce(TcpStream) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}/", listener.local_addr().unwrap());
    std::thread::spawn(move || serve(listener.accept().unwrap().0));
    url
}

/// Sends back what it receives, until the client leaves.
fn echo<S: Read + Write>(mut server: Server<S>) {
    while let Ok(message) = server.read() {
        if message.is_text() || message.is_binary() {
            let _ = server.send(message);
        }
    }
}

fn echoing() -> String {
    serving(|tcp| echo(tungstenite::accept(tcp).unwrap()))
}

fn connect(url: &str) -> Result<WebSocket, WebSocketError> {
    block_on(WebSocket::connect(url))
}

fn next(socket: &WebSocket) -> Option<Result<WebSocketMessage, WebSocketError>> {
    block_on(socket.next())
}

#[test]
fn messages_of_every_size_go_and_come_back() {
    let socket = connect(&echoing()).unwrap();
    let texts = [0, 1, 125, 126, 127, 65_535, 65_536, 3_000_000];
    for length in texts {
        socket.send("é".repeat(length / 2)).unwrap();
    }
    let bytes: Vec<u8> = (0..=255).cycle().take(100_000).collect();
    socket.send(bytes.clone()).unwrap();
    for length in texts {
        let WebSocketMessage::Text(text) = next(&socket).unwrap().unwrap() else {
            panic!("a text of {length} came back as bytes");
        };
        assert_eq!(text, "é".repeat(length / 2));
    }
    assert_eq!(next(&socket), Some(Ok(WebSocketMessage::Binary(bytes))));
    assert_eq!(socket.buffered_amount(), 0);
}

#[test]
fn closing_sends_first_what_was_waiting() {
    let socket = connect(&echoing()).unwrap();
    for i in 0..10 {
        socket.send(i.to_string()).unwrap();
    }
    socket.close_with(4001, "enough").unwrap();
    assert!(!socket.is_open());
    assert_eq!(socket.send("late"), Err(WebSocketError::Closed));
    for i in 0..10 {
        assert_eq!(next(&socket), Some(Ok(i.to_string().into())));
    }
    assert_eq!(next(&socket), None);
    let close = socket.close_reason().unwrap();
    assert_eq!(close.code, Some(4001));
}

#[test]
fn the_server_says_why_it_closes() {
    let url = serving(|tcp| {
        let mut server = tungstenite::accept(tcp).unwrap();
        server.send(Message::text("bye")).unwrap();
        let frame = CloseFrame {
            code: CloseCode::Library(4100),
            reason: "maintenance".into(),
        };
        server.close(Some(frame)).unwrap();
        while server.read().is_ok() {}
    });
    let socket = connect(&url).unwrap();
    assert_eq!(next(&socket), Some(Ok("bye".into())));
    assert_eq!(next(&socket), None);
    let close = WebSocketClose {
        code: Some(4100),
        reason: "maintenance".into(),
    };
    assert_eq!(socket.close_reason(), Some(close));
}

#[test]
fn a_connection_that_breaks_is_an_error_once() {
    let url = serving(|tcp| drop(tungstenite::accept(tcp).unwrap()));
    let socket = connect(&url).unwrap();
    assert!(matches!(
        next(&socket),
        Some(Err(WebSocketError::Connection(_)))
    ));
    assert_eq!(next(&socket), None);
    assert_eq!(socket.close_reason(), None);
}

#[test]
fn dropping_it_closes_it() {
    let (left, leaves) = std::sync::mpsc::channel();
    let url = serving(move |tcp| {
        let mut server = tungstenite::accept(tcp).unwrap();
        let code = match server.read() {
            Ok(Message::Close(Some(frame))) => u16::from(frame.code),
            other => panic!("{other:?}"),
        };
        left.send(code).unwrap();
    });
    let socket = connect(&url).unwrap();
    drop(socket.clone());
    assert!(socket.is_open(), "a copy is left");
    drop(socket);
    assert_eq!(leaves.recv_timeout(Duration::from_secs(5)), Ok(1000));
}

#[test]
fn a_server_that_reads_nothing_can_be_left_too() {
    let url = serving(|tcp| {
        let server = tungstenite::accept(tcp).unwrap();
        std::thread::sleep(Duration::from_secs(60));
        drop(server);
    });
    let socket = connect(&url).unwrap();
    // Far more than the system takes for a server that reads nothing.
    socket.send(vec![7; 50_000_000]).unwrap();
    socket.close();
    let asked = Instant::now();
    assert_eq!(next(&socket), None);
    assert!(socket.buffered_amount() > 0);
    // Five seconds after the last piece the system took, which a busy computer takes late.
    assert!(asked.elapsed() < Duration::from_secs(40));
}

#[test]
fn a_server_that_answers_no_goodbye_is_left() {
    let url = serving(|tcp| {
        let server = tungstenite::accept(tcp).unwrap();
        std::thread::sleep(Duration::from_secs(20));
        drop(server);
    });
    let socket = connect(&url).unwrap();
    let asked = Instant::now();
    socket.close();
    assert_eq!(next(&socket), None);
    assert!(asked.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_silent_server_is_noticed_by_pings() {
    let url = serving(|tcp| {
        let server = tungstenite::accept(tcp).unwrap();
        // Reads nothing, so answers no ping.
        std::thread::sleep(Duration::from_secs(20));
        drop(server);
    });
    let options = WebSocketOptions::new(url).ping_interval(Duration::from_millis(200));
    let socket = block_on(options.connect()).unwrap();
    let asked = Instant::now();
    assert!(matches!(
        next(&socket),
        Some(Err(WebSocketError::Connection(_)))
    ));
    assert!(asked.elapsed() < Duration::from_secs(5));

    // One that answers them stays, however long nothing is said.
    let options = WebSocketOptions::new(echoing()).ping_interval(Duration::from_millis(100));
    let socket = block_on(options.connect()).unwrap();
    std::thread::sleep(Duration::from_millis(900));
    socket.send("still there").unwrap();
    assert_eq!(next(&socket), Some(Ok("still there".into())));
}

#[test]
fn the_server_chooses_a_protocol_and_reads_the_headers() {
    let url = serving(|tcp| {
        #[allow(clippy::result_large_err)]
        let choose = |request: &Request, mut response: Response| {
            let given = request.headers();
            assert_eq!(given["Sec-WebSocket-Protocol"], "v2, v1");
            assert_eq!(given["Authorization"], "Bearer abc");
            assert_eq!(request.uri(), "/");
            let chosen = "v1".parse().unwrap();
            response
                .headers_mut()
                .insert("Sec-WebSocket-Protocol", chosen);
            Ok(response)
        };
        echo(tungstenite::accept_hdr(tcp, choose).unwrap());
    });
    let options = WebSocketOptions::new(url)
        .protocol("v2")
        .protocol("v1")
        .header("Authorization", "Bearer abc");
    let socket = block_on(options.connect()).unwrap();
    assert_eq!(socket.protocol(), Some("v1"));
}

/// Answers the request with `answer`, `KEY` standing for what its key must be answered with.
fn answering(answer: &'static str) -> String {
    serving(move |mut tcp| {
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            tcp.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
        let request = String::from_utf8(request).unwrap();
        let key = request.split("Sec-WebSocket-Key: ").nth(1).unwrap();
        let key = accept(key.split("\r\n").next().unwrap());
        tcp.write_all(answer.replace("KEY", &key).as_bytes())
            .unwrap();
        // Whatever comes back, until the client leaves.
        let _ = tcp.read_to_end(&mut Vec::new());
    })
}

#[test]
fn an_answer_that_is_not_a_web_socket_s_is_refused() {
    let refused = connect(&answering(
        "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n",
    ));
    assert_eq!(refused.unwrap_err(), WebSocketError::Refused(403));
    for answer in [
        "SSH-2.0-OpenSSH\r\n\r\n",
        "HTTP/1.1 101 Fine\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: abc\r\n\r\n",
        "HTTP/1.1 101 Fine\r\nSec-WebSocket-Accept: KEY\r\n\r\n",
        "HTTP/1.1 101 Fine\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: KEY\r\n\
         Sec-WebSocket-Protocol: unasked\r\n\r\n",
    ] {
        let error = connect(&answering(answer)).unwrap_err();
        assert!(matches!(error, WebSocketError::Protocol(_)), "{error:?}");
    }
    // Frames that come with the answer are not lost: here the last one is of no known kind.
    let socket = connect(&answering(
        "HTTP/1.1 101 Fine\r\nupgrade: WebSocket\r\nsec-websocket-accept: KEY\r\n\r\n\
         \u{1}\u{2}he\0\u{3}llo\u{7}\u{0}",
    ));
    let error = next(&socket.unwrap()).unwrap().unwrap_err();
    assert_eq!(
        error,
        WebSocketError::Protocol("the server sent an unknown kind of frame".into())
    );
}

#[test]
fn connecting_does_not_wait_for_ever() {
    let url = serving(|tcp| {
        std::thread::sleep(Duration::from_secs(10));
        drop(tcp);
    });
    let asked = Instant::now();
    let options = WebSocketOptions::new(url).connect_timeout(Duration::from_millis(300));
    let error = block_on(options.connect()).unwrap_err();
    assert!(matches!(error, WebSocketError::Connection(_)), "{error:?}");
    assert!(asked.elapsed() < Duration::from_secs(5));
}

#[test]
fn what_makes_no_sense_is_said_before_connecting() {
    let invalid = |options: WebSocketOptions| {
        let error = block_on(options.connect()).unwrap_err();
        assert!(matches!(error, WebSocketError::Invalid(_)), "{error:?}");
    };
    for url in [
        "",
        "example.com",
        "https://example.com",
        "ws://",
        "ws://a b/",
        "ws://a:port/",
        "ws://ada@a/",
        "ws://[::1/",
        "ws://a/\r\nX: y",
    ] {
        invalid(WebSocketOptions::new(url));
    }
    let to = || WebSocketOptions::new("ws://127.0.0.1:9/");
    invalid(to().header("X", "a\r\nY: b"));
    invalid(to().header("Sec-WebSocket-Key", "mine"));
    invalid(to().protocol("a, b"));

    let read = |url: &str| Address::read(url).unwrap();
    let address = read("WSS://example.com?room=1#top");
    assert!(address.secure);
    assert_eq!((address.port, &*address.path), (443, "/?room=1"));
    assert_eq!(address.authority, "example.com");
    let address = read("ws://[::1]:8080/a");
    assert_eq!((&*address.host, address.port), ("::1", 8080));
    assert_eq!(address.authority, "[::1]:8080");
}

#[test]
fn it_goes_over_tls_and_refuses_a_certificate_nobody_knows() {
    let made = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let certificate = made.cert.der().clone();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(made.key_pair.serialize_der());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate.clone()], key.into())
        .unwrap();
    let config = Arc::new(config);
    let serve = || {
        let config = config.clone();
        let url = serving(move |tcp| {
            let tls = rustls::ServerConnection::new(config).unwrap();
            if let Ok(server) = tungstenite::accept(rustls::StreamOwned::new(tls, tcp)) {
                echo(server);
            }
        });
        url.replace("ws://127.0.0.1", "wss://localhost")
    };

    let error = connect(&serve()).unwrap_err();
    assert!(matches!(error, WebSocketError::Connection(_)), "{error:?}");

    let mut roots = rustls::RootCertStore::empty();
    roots.add(certificate).unwrap();
    let trusting = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let engine = Engine::open(&WebSocketOptions::new(serve()), || Arc::new(trusting));
    let socket = WebSocket {
        engine: Shared::new(engine.unwrap()),
    };
    // Both ways at once: neither side waits for the other to be done.
    let long = "x".repeat(200_000);
    for _ in 0..30 {
        socket.send(long.clone()).unwrap();
    }
    for _ in 0..30 {
        assert_eq!(next(&socket), Some(Ok(long.clone().into())));
    }
    socket.close();
    assert_eq!(next(&socket), None);
}

/// Everything `bytes` hold, given one at a time.
fn decoded(bytes: &[u8]) -> Result<Vec<Incoming>, Broken> {
    let mut decoder = Decoder::new(1000);
    let mut found = Vec::new();
    for byte in bytes {
        decoder.feed(&[*byte]);
        while let Some(incoming) = decoder.next()? {
            found.push(incoming);
        }
    }
    Ok(found)
}

#[test]
fn frames_are_put_together_and_the_wrong_ones_refused() {
    // The examples of RFC 6455, 5.7: a text in two frames, with a ping in between.
    let pieces = [
        0x01, 0x03, 0x48, 0x65, 0x6c, 0x89, 0x01, 0x21, 0x80, 0x02, 0x6c, 0x6f, 0x88, 0x02, 0x03,
        0xe8,
    ];
    assert_eq!(
        decoded(&pieces).unwrap(),
        [
            Incoming::Ping(b"!".to_vec()),
            Incoming::Message("Hello".into()),
            Incoming::Close(Some(1000), String::new()),
        ]
    );
    // And the same word from a client, under a mask.
    assert_eq!(
        Outgoing::Message("Hello".into()).frame([0x37, 0xfa, 0x21, 0x3d]),
        [0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58]
    );
    let wrong: [(&[u8], u16); 10] = [
        (&[0x81, 0x80, 0, 0, 0, 0], 1002), // masked
        (&[0xc1, 0x00], 1002),             // an extension
        (&[0x83, 0x00], 1002),             // no such kind
        (&[0x80, 0x00], 1002),             // continues nothing
        (&[0x01, 0x00, 0x81, 0x00], 1002), // begins inside another
        (&[0x09, 0x00], 1002),             // a ping in pieces
        (&[0x88, 0x01, 0x03], 1002),       // half a code
        (&[0x88, 0x02, 0x03, 0xed], 1002), // 1005 is never sent
        (&[0x81, 0x01, 0xff], 1007),       // not UTF-8
        (&[0x82, 0x7e, 0x03, 0xe9], 1009), // 1001 bytes, before they come
    ];
    for (bytes, code) in wrong {
        assert_eq!(decoded(bytes).unwrap_err().0, code, "{bytes:x?}");
    }
    // The key and the answer the RFC gives.
    assert_eq!(
        accept("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}

/// A server on the Internet, judged by the system's own certificates.
#[test]
#[ignore = "needs the network"]
fn a_public_server_answers() {
    let socket = connect("wss://echo.websocket.org").unwrap();
    assert!(next(&socket).unwrap().is_ok(), "its greeting");
    socket.send("hello from frus").unwrap();
    assert_eq!(next(&socket), Some(Ok("hello from frus".into())));
    socket.close();
    assert_eq!(next(&socket), None);
    assert_eq!(socket.close_reason().unwrap().code, Some(1000));
}

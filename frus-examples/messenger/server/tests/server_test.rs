//! The server, asked over the network as the application does.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use base64::{prelude::BASE64_URL_SAFE_NO_PAD as BASE64, Engine};
use messenger_protocol::*;
use messenger_server::Server;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM};
use ring::agreement::{self, agree_ephemeral, EphemeralPrivateKey, ECDH_P256};
use ring::rand::SystemRandom;
use ring::{hkdf, signature};
use serde::{de::DeserializeOwned, Serialize};

struct Client {
    base: String,
    token: String,
    agent: ureq::Agent,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into()
}

impl Client {
    fn join(server: &Server, name: &str) -> Self {
        let base = format!("http://{}", server.address());
        let agent = agent();
        let mut answer = agent
            .post(format!("{base}/join"))
            .send_json(Join { name: name.into() })
            .unwrap();
        let session: Session = answer.body_mut().read_json().unwrap();
        Self {
            base,
            token: session.token,
            agent,
        }
    }

    fn post<T: DeserializeOwned>(&self, path: &str, body: impl Serialize) -> Result<T, u16> {
        let mut answer = self
            .agent
            .post(format!("{}{path}", self.base))
            .header("Authorization", format!("Bearer {}", self.token))
            .send_json(body)
            .unwrap();
        match answer.status().as_u16() {
            200 => Ok(answer.body_mut().read_json().unwrap()),
            code => Err(code),
        }
    }

    fn news(&self, after: u64) -> News {
        let mut answer = self
            .agent
            .get(format!("{}/events?after={after}", self.base))
            .header("Authorization", format!("Bearer {}", self.token))
            .call()
            .unwrap();
        answer.body_mut().read_json().unwrap()
    }

    fn say(&self, id: &str, to: &str, text: &str) -> Result<Message, u16> {
        self.post(
            "/messages",
            Outgoing {
                id: id.into(),
                to: to.into(),
                body: Body::Text { text: text.into() },
            },
        )
    }
}

fn server() -> Server {
    Server::start(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap()
}

fn messages(news: &News) -> Vec<(&str, Status)> {
    news.events
        .iter()
        .filter_map(|event| match event {
            Event::Message(m) => Some((m.id.as_str(), m.status)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_message_goes_from_one_to_the_other_and_its_receipts_come_back() {
    let server = server();
    let ada = Client::join(&server, "Ada");
    let bob = Client::join(&server, "Bob");
    let start = ada.news(0);
    // Echo was there; Bob came after.
    assert_eq!(start.events.len(), 2);

    let sent = ada.say("m1", "bob", "Hello").unwrap();
    assert_eq!((sent.from.as_str(), sent.status), ("ada", Status::Sent));
    // Sent twice, it is one message.
    assert_eq!(ada.say("m1", "bob", "Hello"), Ok(sent));
    assert_eq!(messages(&bob.news(0)), [("m1", Status::Sent)]);

    let read = |status| Receipts {
        ids: vec!["m1".into()],
        status,
    };
    // Only the one it was written to says it was read, and nothing goes back.
    assert_eq!(ada.post::<()>("/receipts", read(Status::Read)), Err(204));
    assert_eq!(bob.post::<()>("/receipts", read(Status::Read)), Err(204));
    assert_eq!(
        bob.post::<()>("/receipts", read(Status::Delivered)),
        Err(204)
    );
    let news = ada.news(start.next);
    assert_eq!(messages(&news), [("m1", Status::Sent)]);
    assert_eq!(news.events[1..], [Event::Receipts(read(Status::Read))]);
}

#[test]
fn news_waits_for_something_to_happen() {
    let server = server();
    let ada = Client::join(&server, "Ada");
    let bob = Client::join(&server, "Bob");
    let next = bob.news(0).next;
    let sending = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        ada.say("m1", "bob", "Are you there?").unwrap();
    });
    let asked = Instant::now();
    let news = bob.news(next);
    assert!(asked.elapsed() >= Duration::from_millis(250));
    assert!(asked.elapsed() < Duration::from_secs(10));
    assert_eq!(messages(&news), [("m1", Status::Sent)]);
    assert_eq!(news.next, next + 1);
    sending.join().unwrap();
}

#[test]
fn writing_shows_until_the_message_comes() {
    let server = server();
    let ada = Client::join(&server, "Ada");
    let bob = Client::join(&server, "Bob");
    let next = bob.news(0).next;
    assert_eq!(
        ada.post::<()>("/typing", Typing { to: "bob".into() }),
        Err(204)
    );
    let hub = server.hub();
    let short = Duration::from_millis(50);
    // It began before the question: it is said at once.
    let asked = Instant::now();
    let writing = hub.news("bob", next, 0, Duration::from_secs(20)).unwrap();
    assert!(asked.elapsed() < Duration::from_secs(3));
    assert_eq!(writing.typing, ["ada"]);
    // Shown already: nothing new to say.
    let asked = Instant::now();
    hub.news("bob", next, writing.writing, short).unwrap();
    assert!(asked.elapsed() >= short);
    ada.say("m1", "bob", "Hello").unwrap();
    let after = hub.news("bob", next, writing.writing, short).unwrap();
    assert_eq!((after.typing.len(), after.writing), (0, 0));
}

#[test]
fn what_makes_no_sense_is_refused() {
    let server = server();
    let ada = Client::join(&server, "Ada");
    let bob = Client::join(&server, "Bob");
    assert_eq!(ada.say("m1", "carol", "Hello"), Err(404));
    assert_eq!(ada.say("m1", "bob", "  "), Err(400));
    assert_eq!(ada.say("m1", "ada", "Hello"), Err(400));
    ada.say("m1", "bob", "Hello").unwrap();
    // Someone else's id.
    assert_eq!(bob.say("m1", "ada", "Hello"), Err(400));
    let photo = Outgoing {
        id: "m2".into(),
        to: "bob".into(),
        body: Body::Photo {
            media: "nothing".into(),
            width: 1,
            height: 1,
        },
    };
    assert_eq!(ada.post::<Message>("/messages", photo), Err(404));
    for name in ["", "   ", "Echo", &"x".repeat(41)] {
        assert_eq!(
            ada.post::<Session>("/join", Join { name: name.into() }),
            Err(400)
        );
    }
    let stranger = Client {
        base: ada.base.clone(),
        token: "guess".into(),
        agent: agent(),
    };
    assert_eq!(stranger.say("m3", "bob", "Hello"), Err(401));
}

#[test]
fn a_file_comes_back_whole_or_in_parts() {
    let server = server();
    let ada = Client::join(&server, "Ada");
    let bytes: Vec<u8> = (0..100_000u32).map(|i| i as u8).collect();
    let media: Media = ada
        .agent
        .post(format!("{}/media", ada.base))
        .header("Authorization", format!("Bearer {}", ada.token))
        .header("Content-Type", "video/mp4")
        .send(&bytes[..])
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();
    let get = |range: Option<&str>| {
        let mut request = ada.agent.get(format!("{}/media/{}", ada.base, media.id));
        if let Some(range) = range {
            request = request.header("Range", range);
        }
        request.call().unwrap()
    };
    let mut whole = get(None);
    assert_eq!(whole.headers()["Content-Type"], "video/mp4");
    assert_eq!(whole.headers()["Content-Length"], "100000");
    assert_eq!(whole.body_mut().read_to_vec().unwrap(), bytes);
    let mut middle = get(Some("bytes=1000-1999"));
    assert_eq!(middle.status(), 206);
    assert_eq!(middle.headers()["Content-Range"], "bytes 1000-1999/100000");
    assert_eq!(middle.body_mut().read_to_vec().unwrap(), bytes[1000..2000]);
    assert_eq!(get(Some("bytes=100000-")).status(), 416);
    assert_eq!(
        ada.agent
            .get(format!("{}/media/none", ada.base))
            .call()
            .unwrap()
            .status(),
        404
    );
}

#[test]
fn echo_answers() {
    let server = server();
    let ada = Client::join(&server, "Ada");
    let mut next = ada.news(0).next;
    ada.say("m1", "echo", "Hello").unwrap();
    let mut back = None;
    let mut wrote = false;
    while back.is_none() {
        let news = ada.news(next);
        next = news.next;
        wrote |= news.typing == ["echo"];
        back = news.events.into_iter().find_map(|event| match event {
            Event::Message(m) if m.from == "echo" => Some(m.body),
            _ => None,
        });
    }
    assert!(wrote);
    assert_eq!(
        back,
        Some(Body::Text {
            text: "Hello".into()
        })
    );
}

/// A device a push service leads to: it has its keys, and reads one message.
struct Device {
    key: EphemeralPrivateKey,
    public: Vec<u8>,
    auth: [u8; 16],
}

impl Device {
    fn new() -> Self {
        let key = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new()).unwrap();
        let public = key.compute_public_key().unwrap().as_ref().to_vec();
        let auth = *b"sixteen bytes ok";
        Self { key, public, auth }
    }

    fn address(&self, endpoint: &str) -> String {
        serde_json::json!({
            "endpoint": endpoint,
            "expirationTime": null,
            "keys": { "p256dh": BASE64.encode(&self.public), "auth": BASE64.encode(self.auth) },
        })
        .to_string()
    }

    /// What RFC 8291 has a browser do, with ring's own HKDF.
    fn read(self, body: &[u8]) -> serde_json::Value {
        struct Length(usize);
        impl hkdf::KeyType for Length {
            fn len(&self) -> usize {
                self.0
            }
        }
        fn derive(salt: &[u8], secret: &[u8], info: &[&[u8]], length: usize) -> Vec<u8> {
            let mut made = vec![0; length];
            let key = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(secret);
            let made_of = key.expand(info, Length(length)).unwrap();
            made_of.fill(&mut made).unwrap();
            made
        }
        let (salt, rest) = body.split_at(16);
        let (size, rest) = rest.split_at(4);
        assert_eq!(size, 4096u32.to_be_bytes());
        assert_eq!(rest[0], 65);
        let (sender, record) = rest[1..].split_at(65);
        let peer = agreement::UnparsedPublicKey::new(&ECDH_P256, sender);
        let input = agree_ephemeral(self.key, &peer, |shared| {
            let info = [&b"WebPush: info\0"[..], &self.public, sender];
            derive(&self.auth, shared, &info, 32)
        })
        .unwrap();
        let key = derive(salt, &input, &[b"Content-Encoding: aes128gcm\0"], 16);
        let nonce = derive(salt, &input, &[b"Content-Encoding: nonce\0"], 12);
        let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key).unwrap());
        let nonce = Nonce::try_assume_unique_for_key(&nonce).unwrap();
        let mut record = record.to_vec();
        let text = key.open_in_place(nonce, Aad::empty(), &mut record).unwrap();
        let (end, text) = text.split_last().unwrap();
        assert_eq!(*end, 2);
        serde_json::from_slice(text).unwrap()
    }
}

/// What a push service was sent, and what it answers with.
struct PushService {
    http: tiny_http::Server,
    origin: String,
}

impl PushService {
    fn new() -> Self {
        let http = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", http.server_addr());
        Self { http, origin }
    }

    /// The next message: where it was sent, its headers and its bytes.
    fn next(&self, answer: u16) -> Option<(String, HashMap<String, String>, Vec<u8>)> {
        let waited = self.http.recv_timeout(Duration::from_secs(3)).unwrap();
        waited.map(|mut request| {
            let mut body = Vec::new();
            request.as_reader().read_to_end(&mut body).unwrap();
            let headers = request.headers().iter();
            let headers = headers
                .map(|h| {
                    let name = h.field.as_str().as_str().to_ascii_lowercase();
                    (name, h.value.to_string())
                })
                .collect();
            let path = request.url().to_owned();
            request.respond(tiny_http::Response::empty(answer)).unwrap();
            (path, headers, body)
        })
    }
}

fn reach(client: &Client, address: Option<String>) -> u16 {
    client
        .post::<()>("/push", PushAddress { address })
        .unwrap_err()
}

#[test]
fn a_closed_application_is_told_of_a_message() {
    let server = server();
    let ada = Client::join(&server, "Ada");
    let bob = Client::join(&server, "Bob");
    let service = PushService::new();
    let device = Device::new();
    let address = device.address(&format!("{}/bob", service.origin));
    assert_eq!(reach(&bob, Some(address)), 204);

    ada.say("m1", "bob", "Hello").unwrap();
    // Sent again because its answer was lost: it is not told of twice.
    ada.say("m1", "bob", "Hello").unwrap();
    let (path, headers, body) = service.next(201).unwrap();
    assert_eq!(path, "/bob");
    assert_eq!(headers["content-encoding"], "aes128gcm");
    assert_eq!(headers["ttl"], "86400");
    let told = device.read(&body);
    assert_eq!(told["id"], "m1");
    assert_eq!(told["collapse_key"], "ada");
    assert_eq!(told["notification"]["title"], "Ada");
    assert_eq!(told["notification"]["body"], "Hello");
    assert_eq!(told["data"][CONVERSATION], "ada");

    // Signed for this push service, with the key devices are given.
    let PushKey { key } = agent()
        .get(format!("{}/push", bob.base))
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();
    let authorization = headers["authorization"].strip_prefix("vapid t=").unwrap();
    let (token, shown) = authorization.split_once(", k=").unwrap();
    assert_eq!(shown, key);
    let (signed, signature) = token.rsplit_once('.').unwrap();
    let key = BASE64.decode(key).unwrap();
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, key)
        .verify(signed.as_bytes(), &BASE64.decode(signature).unwrap())
        .unwrap();
    let claims = BASE64.decode(signed.split_once('.').unwrap().1).unwrap();
    let claims: serde_json::Value = serde_json::from_slice(&claims).unwrap();
    assert_eq!(claims["aud"], service.origin);

    assert!(service.next(201).is_none());
}

#[test]
fn an_address_is_forgotten_when_it_leads_nowhere() {
    let server = server();
    let ada = Client::join(&server, "Ada");
    let bob = Client::join(&server, "Bob");
    let service = PushService::new();
    let device = |path: &str| Device::new().address(&format!("{}/{path}", service.origin));
    let next = |answer| service.next(answer).map(|(path, ..)| path);

    // Not when the service is only having a bad moment: the message is sent again.
    reach(&bob, Some(device("busy")));
    ada.say("m0", "bob", "Hello").unwrap();
    assert_eq!(next(503).as_deref(), Some("/busy"));
    assert_eq!(next(201).as_deref(), Some("/busy"));

    // The push service says so.
    reach(&bob, Some(device("gone")));
    ada.say("m1", "bob", "Hello").unwrap();
    assert_eq!(next(410).as_deref(), Some("/gone"));
    // A new address takes the place of the one before.
    reach(&bob, Some(device("old")));
    let shared = device("new");
    reach(&bob, Some(shared.clone()));
    ada.say("m2", "bob", "Hello").unwrap();
    assert_eq!(next(201).as_deref(), Some("/new"));
    // Someone else signs in on that device: it is not Bob's any more.
    let carol = Client::join(&server, "Carol");
    reach(&carol, Some(shared));
    ada.say("m3", "bob", "Hello").unwrap();
    ada.say("m4", "carol", "Hello").unwrap();
    assert_eq!(next(201).as_deref(), Some("/new"));
    // The person wants no more of them.
    assert_eq!(reach(&carol, None), 204);
    ada.say("m5", "carol", "Hello").unwrap();
    assert_eq!(next(201), None);

    for nonsense in [
        "",
        "hello",
        "{}",
        &Device::new().address("ftp://127.0.0.1/"),
    ] {
        assert_eq!(reach(&bob, Some(nonsense.into())), 400, "{nonsense}");
    }
}

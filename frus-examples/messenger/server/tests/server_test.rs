//! The server, asked over the network as the application does.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use messenger_protocol::*;
use messenger_server::Server;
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

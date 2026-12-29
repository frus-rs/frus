//! The application used as a person uses it, with a real server beside it: Ada has the screen,
//! Bob is the server's own functions.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use frus::{FrusApp, Tester};
use messenger_protocol::{Body, Event, Outgoing, Receipts, Status};
use messenger_server::hub::File;
use messenger_server::Server;

fn server() -> Server {
    Server::start(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap()
}

/// Lets the application live until `done`, as long as a slow machine may need.
fn until(tester: &mut Tester<FrusApp>, what: &str, done: impl Fn(&Tester<FrusApp>) -> bool) {
    let start = Instant::now();
    while !done(tester) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "{what}; the screen shows {:?}",
            tester.texts()
        );
        std::thread::sleep(Duration::from_millis(10));
        tester.wait(0.05);
    }
}

fn until_shown(tester: &mut Tester<FrusApp>, text: &str) {
    until(tester, text, |tester| tester.shows(text));
}

fn sign_in(server: &Server) -> Tester<FrusApp> {
    let mut tester = Tester::new(messenger::app(false));
    let address = server.address().to_string();
    tester
        .enter_text("Your name", "Ada")
        .enter_text("Server", &address)
        .tap("Sign in");
    until_shown(&mut tester, "Echo");
    tester
}

fn say(server: &Server, id: &str, body: Body) {
    let message = Outgoing {
        id: id.into(),
        to: "ada".into(),
        body,
    };
    server.hub().send("bob", message).unwrap();
}

fn text(text: &str) -> Body {
    Body::Text { text: text.into() }
}

/// What Bob was told, from the beginning.
fn told(server: &Server) -> Vec<Event> {
    let news = server.hub().news("bob", 0, 0, Duration::ZERO).unwrap();
    news.events
}

fn read(server: &Server, id: &str) -> bool {
    told(server).contains(&Event::Receipts(Receipts {
        ids: vec![id.into()],
        status: Status::Read,
    }))
}

#[test]
fn two_people_write_to_each_other() {
    let server = server();
    let mut ada = sign_in(&server);
    server.hub().join("Bob").unwrap();
    until_shown(&mut ada, "Bob");

    // It arrives in the list: received, not read.
    say(&server, "b1", text("Are you coming?"));
    until_shown(&mut ada, "Are you coming?");
    ada.wait(0.5);
    assert!(!read(&server, "b1"));

    ada.tap("Bob");
    until(&mut ada, "Bob is told", |_| read(&server, "b1"));

    ada.enter_text("Message", "On my way").tap("Send");
    until_shown(&mut ada, "On my way");
    until(&mut ada, "Bob has it", |_| {
        told(&server)
            .iter()
            .any(|e| matches!(e, Event::Message(m) if m.body == text("On my way")))
    });

    server.hub().typing("bob", "ada");
    say(&server, "b2", text("Hurry"));
    until_shown(&mut ada, "Hurry");
    until(&mut ada, "read on the screen", |_| read(&server, "b2"));
}

#[test]
fn echo_answers_someone_who_is_alone() {
    let server = server();
    let mut ada = sign_in(&server);
    ada.tap("Echo")
        .enter_text("Message", "Is it on?")
        .tap("Send");
    until(&mut ada, "said back", |ada| {
        ada.texts()
            .iter()
            .filter(|t| t.contains("Is it on?"))
            .count()
            == 2
    });
}

#[test]
fn what_is_written_without_the_server_goes_when_it_is_back() {
    let first = server();
    let address = first.address();
    let mut ada = sign_in(&first);
    first.hub().join("Bob").unwrap();
    until_shown(&mut ada, "Bob");
    drop(first);
    ada.tap("Bob");
    until_shown(&mut ada, "Connecting");
    ada.enter_text("Message", "Later, then").tap("Send");
    until_shown(&mut ada, "Later, then");

    // Another server at the same address: it knows neither Ada's session nor her messages.
    let second = Server::start(address).unwrap();
    second.hub().join("Bob").unwrap();
    until(&mut ada, "Bob has it", |_| {
        told(&second)
            .iter()
            .any(|e| matches!(e, Event::Message(m) if m.body == text("Later, then")))
    });
}

#[test]
fn a_voice_message_and_a_photo_are_shown() {
    let server = server();
    let mut ada = sign_in(&server);
    server.hub().join("Bob").unwrap();
    let file = |mime: &str| {
        server.hub().keep(File {
            mime: mime.into(),
            bytes: vec![1; 64],
        })
    };
    let voice = Body::Voice {
        media: file("audio/mp4"),
        mime: "audio/mp4".into(),
        seconds: 75,
    };
    say(&server, "v", voice);
    until_shown(&mut ada, "Voice message, 1:15");
    let photo = Body::Photo {
        media: file("image/jpeg"),
        width: 1280,
        height: 720,
    };
    say(&server, "p", photo);
    until_shown(&mut ada, "Photo");
    ada.tap("Bob");
    until_shown(&mut ada, "1:15");
}

#[test]
fn an_address_that_answers_nothing_is_said_to() {
    // A port nobody listens on.
    let address = server().address().to_string();
    let mut ada = Tester::new(messenger::app(false));
    ada.enter_text("Your name", "Ada")
        .enter_text("Server", "not an address")
        .tap("Sign in");
    until_shown(&mut ada, "This is not an address");
    ada.enter_text("Server", &address).tap("Sign in");
    until_shown(&mut ada, "The server does not answer");
}

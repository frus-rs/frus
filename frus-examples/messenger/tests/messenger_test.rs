//! What the application knows, through the orders things may happen in.

use messenger::models::message::{Delivery, Local, Message};
use messenger::models::messenger::{Account, Messenger, Place};
use messenger_protocol::*;

fn person(id: &str) -> Person {
    Person {
        id: id.into(),
        name: id.to_uppercase(),
    }
}

fn ada() -> Messenger {
    let account = Account {
        server: "http://server".into(),
        me: person("ada"),
        token: String::new(),
    };
    let people = vec![person("bob"), person("carol"), person("ada")];
    let place = Place {
        epoch: "one".into(),
        next: 3,
        writing: 0,
    };
    Messenger::restored(account, place, people, Vec::new())
}

fn text(text: &str) -> Body {
    Body::Text { text: text.into() }
}

fn from(sender: &str, id: &str, at: i64) -> Event {
    let to = if sender == "ada" { "bob" } else { "ada" };
    Event::Message(messenger_protocol::Message {
        id: id.into(),
        from: sender.into(),
        to: to.into(),
        body: text(id),
        at,
        status: Status::Sent,
    })
}

fn news(events: Vec<Event>) -> News {
    News {
        epoch: "one".into(),
        next: 3 + events.len() as u64,
        events,
        typing: Vec::new(),
        writing: 0,
    }
}

fn ids(messenger: &Messenger, peer: &str) -> Vec<String> {
    messenger.talk(peer).iter().map(|m| m.id.clone()).collect()
}

fn receipts(ids: &[&str], status: Status) -> Receipts {
    Receipts {
        ids: ids.iter().map(|id| id.to_string()).collect(),
        status,
    }
}

#[test]
fn a_message_written_offline_waits_last_and_takes_the_servers_time() {
    let mut ada = ada();
    // This device's clock is late: what waits is last all the same.
    ada.write("mine".into(), "bob", text("Hello"), None, 10);
    ada.take(news(vec![from("bob", "his", 500)]));
    assert_eq!(ids(&ada, "bob"), ["his", "mine"]);
    let waiting = ada.next_to_send().unwrap();
    assert_eq!(
        (waiting.id.as_str(), waiting.delivery),
        ("mine", Delivery::Waiting)
    );

    // The server had it before the other one it tells of next.
    ada.take(news(vec![
        from("ada", "mine", 600),
        from("bob", "later", 700),
    ]));
    assert_eq!(ids(&ada, "bob"), ["his", "mine", "later"]);
    assert_eq!(ada.message("bob", "mine").unwrap().delivery, Delivery::Sent);
    assert_eq!(ada.next_to_send(), None);
}

#[test]
fn messages_go_in_the_order_they_were_written() {
    let mut ada = ada();
    ada.write("second".into(), "bob", text("2"), None, 20);
    ada.write("first".into(), "carol", text("1"), None, 10);
    assert_eq!(ada.next_to_send().unwrap().id, "first");
    ada.failed("carol", "first");
    assert_eq!(ada.next_to_send().unwrap().id, "second");
    ada.retry("carol", "first");
    assert_eq!(ada.next_to_send().unwrap().id, "first");
}

#[test]
fn a_message_never_goes_back() {
    let mut ada = ada();
    ada.write("mine".into(), "bob", text("Hello"), None, 10);
    // The receipt overtakes the answer to the sending.
    let Event::Message(taken) = from("ada", "mine", 20) else {
        unreachable!()
    };
    ada.arrived(taken.clone());
    let changed = ada.receipts(&receipts(&["mine"], Status::Read));
    assert_eq!(changed.len(), 1);
    ada.arrived(taken);
    assert_eq!(ada.message("bob", "mine").unwrap().delivery, Delivery::Read);
    assert!(ada
        .receipts(&receipts(&["mine"], Status::Delivered))
        .is_empty());
    assert_eq!(ada.failed("bob", "mine"), None);
}

#[test]
fn what_is_read_is_said_to_the_server_until_it_knows() {
    let mut ada = ada();
    ada.take(news(vec![from("bob", "a", 1), from("bob", "b", 2)]));
    assert_eq!(ada.owed(), [receipts(&["a", "b"], Status::Delivered)]);
    ada.receipts(&receipts(&["a", "b"], Status::Delivered));
    assert!(ada.owed().is_empty());

    assert!(!ada.has_unseen());
    ada.reading = Some("bob".into());
    assert!(ada.has_unseen());
    assert_eq!(ada.see().len(), 2);
    assert!(ada.see().is_empty());
    // It could not be told: it is still owed.
    assert_eq!(ada.owed(), [receipts(&["a", "b"], Status::Read)]);
    ada.receipts(&receipts(&["a", "b"], Status::Read));
    assert!(ada.owed().is_empty());
}

#[test]
fn a_conversation_read_on_another_device_is_read_here() {
    let mut ada = ada();
    ada.take(news(vec![from("bob", "a", 1)]));
    assert_eq!(ada.conversations()[0].unread, 1);
    ada.take(news(vec![Event::Receipts(receipts(&["a"], Status::Read))]));
    assert_eq!(ada.conversations()[0].unread, 0);
}

#[test]
fn the_latest_conversation_is_first_and_nobody_writes_to_themselves() {
    let mut ada = ada();
    let names = |ada: &Messenger| -> Vec<String> {
        let all = ada.conversations().into_iter();
        all.map(|c| c.person.id).collect()
    };
    assert_eq!(names(&ada), ["bob", "carol"]);
    ada.take(news(vec![from("carol", "c", 5)]));
    assert_eq!(names(&ada), ["carol", "bob"]);
}

#[test]
fn a_server_that_forgot_everything_is_asked_again_from_the_beginning() {
    let mut ada = ada();
    ada.take(news(vec![from("bob", "old", 1)]));
    let afresh = |events| News {
        epoch: "two".into(),
        ..news(events)
    };
    // Its first answer starts in the middle: nothing is taken from it.
    assert!(ada.take(afresh(vec![from("bob", "late", 9)])).is_none());
    assert_eq!(ada.place.next, 0);
    assert!(ada.take(afresh(vec![from("bob", "late", 9)])).is_some());
    // What this device had is kept.
    assert_eq!(ids(&ada, "bob"), ["old", "late"]);
}

#[test]
fn a_round_with_nothing_new_changes_nothing_on_the_screen() {
    let mut ada = ada();
    assert!(ada.is_news(&news(vec![])), "it was not connected");
    ada.take(news(vec![]));
    assert!(!ada.is_news(&news(vec![])));
    let mut writing = news(vec![]);
    writing.typing = vec!["bob".into()];
    assert!(ada.is_news(&writing));
    ada.take(writing);
    assert!(ada.is_typing("bob"));
}

#[test]
fn what_changed_twice_in_a_round_is_kept_once() {
    let mut ada = ada();
    let changes = ada
        .take(news(vec![
            from("ada", "m", 1),
            Event::Receipts(receipts(&["m"], Status::Read)),
        ]))
        .unwrap();
    assert_eq!(changes.messages.len(), 1);
    assert_eq!(changes.messages[0].delivery, Delivery::Read);
}

#[test]
fn a_file_sent_is_not_sent_again() {
    let mut ada = ada();
    let photo = Body::Photo {
        media: String::new(),
        width: 4,
        height: 3,
    };
    let message = ada.write("p".into(), "bob", photo, Some(Local::default()), 1);
    ada.uploaded(&message, "file-7");
    assert_eq!(ada.next_to_send().unwrap().body.media(), Some("file-7"));
    // Refused, it may be that the server has lost the file: it goes again with the message.
    ada.failed("bob", "p");
    ada.retry("bob", "p");
    assert_eq!(ada.next_to_send().unwrap().body.media(), Some(""));
}

#[test]
fn a_message_is_kept_as_it_was() {
    let mut ada = ada();
    let message = ada.write("m".into(), "bob", text("Hello"), None, 1);
    let kept = serde_json::to_string(&message).unwrap();
    assert_eq!(serde_json::from_str::<Message>(&kept).unwrap(), message);
}

#[test]
fn a_video_carries_what_it_looks_like() {
    let video = |preview| Body::Video {
        media: "1".into(),
        mime: "video/mp4".into(),
        seconds: 4,
        preview,
    };
    let preview = Preview {
        jpeg: vec![0xff, 0xd8, 0xff, 0],
        width: 360,
        height: 202,
    };
    let seen = video(Some(preview));
    let written = serde_json::to_string(&seen).unwrap();
    assert!(written.contains("/9j/AA=="), "{written}");
    assert_eq!(serde_json::from_str::<Body>(&written).unwrap(), seen);

    // One written before there were previews, or by an application that could not take one.
    let without = serde_json::to_string(&video(None)).unwrap();
    assert!(!without.contains("preview"), "{without}");
    assert_eq!(serde_json::from_str::<Body>(&without).unwrap(), video(None));

    let broken = written.replace("/9j/AA==", "not base64");
    assert!(serde_json::from_str::<Body>(&broken).is_err());
}

//! Everything the application knows, and how it changes: no network, no storage and no widget
//! in it, so that `tests/messenger_test.rs` can try every order things may happen in.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::atomic::AtomicU32;
use std::sync::Arc;

use messenger_protocol::{Body, Event, Message as Taken, News, Person, Receipts, Status};
use serde::{Deserialize, Serialize};

use super::message::{Conversation, Delivery, Local, Message};

/// Who the person is, and where their server is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    /// `http://192.168.1.20:7878`.
    pub server: String,
    pub me: Person,
    pub token: String,
}

/// How far the server's news have been followed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub epoch: String,
    pub next: u64,
    #[serde(skip)]
    pub writing: u32,
}

/// What a round of news changed, to be written on the device.
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    pub people: Vec<Person>,
    pub messages: Vec<Message>,
}

#[derive(Default)]
pub struct Messenger {
    pub account: Option<Account>,
    /// Whether the server answered last time.
    pub connected: bool,
    pub place: Place,
    /// The conversation on the screen, while the person is looking at it.
    pub reading: Option<String>,
    people: BTreeMap<String, Person>,
    /// Oldest first, by the other person. In an `Rc` so that a screen holds the list it draws.
    talks: HashMap<String, Rc<Vec<Message>>>,
    typing: Vec<String>,
    /// How much of a message's file has gone, in thousandths.
    uploads: HashMap<String, Arc<AtomicU32>>,
}

impl Messenger {
    /// Nothing known yet of `account`, or nobody signed in.
    pub fn new(account: Option<Account>) -> Self {
        Self {
            account,
            ..Self::default()
        }
    }

    /// What the device had kept.
    pub fn restored(
        account: Account,
        place: Place,
        people: Vec<Person>,
        messages: Vec<Message>,
    ) -> Self {
        let mut this = Self {
            account: Some(account),
            place,
            ..Self::default()
        };
        for person in people {
            this.people.insert(person.id.clone(), person);
        }
        for message in messages {
            this.put(message);
        }
        this
    }

    pub fn signed_in(&self) -> bool {
        self.account.is_some()
    }

    fn me(&self) -> &str {
        self.account.as_ref().map_or("", |account| &account.me.id)
    }

    /// The name to show for `id`.
    pub fn name(&self, id: &str) -> String {
        self.people
            .get(id)
            .map_or_else(|| id.to_owned(), |person| person.name.clone())
    }

    pub fn is_typing(&self, id: &str) -> bool {
        self.typing.iter().any(|name| name == id)
    }

    /// The messages exchanged with `peer`, oldest first.
    pub fn talk(&self, peer: &str) -> Rc<Vec<Message>> {
        self.talks.get(peer).cloned().unwrap_or_default()
    }

    pub fn message(&self, peer: &str, id: &str) -> Option<Message> {
        self.talks.get(peer)?.iter().find(|m| m.id == id).cloned()
    }

    /// Everyone there is to write to: the latest conversations first, then the others by name.
    pub fn conversations(&self) -> Vec<Conversation> {
        let mut all: Vec<Conversation> = self
            .people
            .values()
            .filter(|person| person.id != self.me())
            .map(|person| {
                let talk = self.talks.get(&person.id);
                Conversation {
                    person: person.clone(),
                    last: talk.and_then(|talk| talk.last().cloned()),
                    unread: talk.map_or(0, |talk| talk.iter().filter(|m| !m.seen).count()),
                    typing: self.is_typing(&person.id),
                }
            })
            .collect();
        all.sort_by_key(|c| std::cmp::Reverse(c.last.as_ref().map(|m| m.at)));
        all
    }

    /// Puts a message at its place, or in the place of the one with its id.
    fn put(&mut self, message: Message) {
        let talk = Rc::make_mut(self.talks.entry(message.peer.clone()).or_default());
        match talk.iter().position(|m| m.id == message.id) {
            Some(at) => talk[at] = message,
            None => talk.push(message),
        }
        // What waits is after what the server has. Sorting keeps the order of equals.
        talk.sort_by_key(|m| (m.delivery <= Delivery::Waiting, m.at));
    }

    /// Whether these news are worth telling the screens about.
    pub fn is_news(&self, news: &News) -> bool {
        !self.connected
            || !news.events.is_empty()
            || news.typing != self.typing
            || news.epoch != self.place.epoch
    }

    /// Takes what the server said. `None` when it has forgotten everything since last time: the
    /// news have to be asked for again, from the beginning.
    pub fn take(&mut self, news: News) -> Option<Changes> {
        self.connected = true;
        if news.epoch != self.place.epoch {
            let from_the_start = self.place.next == 0;
            self.place = Place {
                epoch: news.epoch.clone(),
                ..Place::default()
            };
            if !from_the_start {
                return None;
            }
        }
        self.place.next = news.next;
        self.place.writing = news.writing;
        self.typing = news.typing;
        let mut changes = Changes::default();
        for event in news.events {
            match event {
                Event::Person(person) => {
                    self.people.insert(person.id.clone(), person.clone());
                    changes.people.push(person);
                }
                Event::Message(taken) => changes.messages.push(self.arrived(taken)),
                Event::Receipts(receipts) => changes.messages.extend(self.receipts(&receipts)),
            }
        }
        // Said several times in one round, it is written once, as it ended.
        let mut last = Vec::new();
        for message in changes.messages.into_iter().rev() {
            if !last.iter().any(|m: &Message| m.id == message.id) {
                last.push(message);
            }
        }
        changes.messages = last;
        Some(changes)
    }

    /// A message from the server: a new one, or one written here that it has now.
    pub fn arrived(&mut self, taken: Taken) -> Message {
        let mut message = Message::from_server(taken, self.me());
        if let Some(known) = self.message(&message.peer, &message.id) {
            message.local = known.local;
            message.seen |= known.seen;
            message.delivery = message.delivery.max(known.delivery);
        }
        self.uploads.remove(&message.id);
        self.put(message.clone());
        message
    }

    /// Messages got further, on one side or the other. Gives those that changed.
    pub fn receipts(&mut self, receipts: &Receipts) -> Vec<Message> {
        let reached = Delivery::from(receipts.status);
        let mut changed = Vec::new();
        for talk in self.talks.values_mut() {
            let concerned = |m: &Message| m.delivery < reached && receipts.ids.contains(&m.id);
            if !talk.iter().any(concerned) {
                continue;
            }
            for message in Rc::make_mut(talk).iter_mut().filter(|m| concerned(m)) {
                message.delivery = reached;
                message.seen |= reached == Delivery::Read;
                changed.push(message.clone());
            }
        }
        changed
    }

    /// A message written here. It is on the screen at once, and goes when it can.
    pub fn write(
        &mut self,
        id: String,
        peer: &str,
        body: Body,
        local: Option<Local>,
        now: i64,
    ) -> Message {
        let message = Message {
            id,
            peer: peer.to_owned(),
            outgoing: true,
            body,
            at: now,
            delivery: Delivery::Waiting,
            seen: true,
            local,
        };
        self.put(message.clone());
        message
    }

    /// The next message to send: the oldest of those that wait.
    pub fn next_to_send(&self) -> Option<Message> {
        self.talks
            .values()
            .flat_map(|talk| talk.iter())
            .filter(|m| m.delivery == Delivery::Waiting)
            .min_by_key(|m| m.at)
            .cloned()
    }

    /// Its file is on the server: if the message itself has to be sent again, the file has not.
    pub fn uploaded(&mut self, message: &Message, media: &str) -> Option<Message> {
        let mut message = self.message(&message.peer, &message.id)?;
        message.body = message.body.with_media(media);
        self.put(message.clone());
        Some(message)
    }

    pub fn failed(&mut self, peer: &str, id: &str) -> Option<Message> {
        self.uploads.remove(id);
        self.mark(peer, id, Delivery::Waiting, Delivery::Failed)
    }

    /// Tries a failed message again, with its file from here: the server may have lost it.
    pub fn retry(&mut self, peer: &str, id: &str) -> Option<Message> {
        let mut message = self.mark(peer, id, Delivery::Failed, Delivery::Waiting)?;
        if message.local.is_some() {
            message.body = message.body.with_media("");
            self.put(message.clone());
        }
        Some(message)
    }

    fn mark(&mut self, peer: &str, id: &str, from: Delivery, to: Delivery) -> Option<Message> {
        let mut message = self.message(peer, id).filter(|m| m.delivery == from)?;
        message.delivery = to;
        self.put(message.clone());
        Some(message)
    }

    /// Where the sending of a message's file writes how far it is.
    pub fn upload(&mut self, id: &str) -> Arc<AtomicU32> {
        self.uploads.entry(id.to_owned()).or_default().clone()
    }

    pub fn uploading(&self, id: &str) -> Option<Arc<AtomicU32>> {
        self.uploads.get(id).cloned()
    }

    /// Whether the conversation on the screen has something new to read.
    pub fn has_unseen(&self) -> bool {
        let talk = self.reading.as_ref().and_then(|peer| self.talks.get(peer));
        talk.is_some_and(|talk| talk.iter().any(|m| !m.seen))
    }

    /// The person has seen the conversation on the screen. Gives the messages that changed.
    pub fn see(&mut self) -> Vec<Message> {
        let talk = self.reading.as_ref().and_then(|p| self.talks.get_mut(p));
        let Some(talk) = talk else { return Vec::new() };
        let mut seen = Vec::new();
        for message in Rc::make_mut(talk).iter_mut().filter(|m| !m.seen) {
            message.seen = true;
            seen.push(message.clone());
        }
        seen
    }

    /// What the server has still to be told of the messages received here. It is worked out
    /// from the messages, so nothing is lost when it cannot be told now.
    pub fn owed(&self) -> Vec<Receipts> {
        let received = || {
            let all = self.talks.values().flat_map(|talk| talk.iter());
            all.filter(|m| !m.outgoing)
        };
        let ids = |wanted: &dyn Fn(&Message) -> bool| -> Vec<String> {
            let mut ids: Vec<String> = received()
                .filter(|m| wanted(m))
                .map(|m| m.id.clone())
                .collect();
            ids.sort();
            ids
        };
        [
            Receipts {
                ids: ids(&|m| m.seen && m.delivery < Delivery::Read),
                status: Status::Read,
            },
            Receipts {
                ids: ids(&|m| !m.seen && m.delivery < Delivery::Delivered),
                status: Status::Delivered,
            },
        ]
        .into_iter()
        .filter(|receipts| !receipts.ids.is_empty())
        .collect()
    }
}

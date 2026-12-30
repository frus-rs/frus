//! What the server knows, with no network in it: who there is, their messages, and what each
//! of them has not been told yet.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use messenger_protocol::{
    Body, Event, Message, News, Outgoing, Person, Receipts, Session, Status, CONVERSATION,
};
use serde_json::json;

/// Someone who answers whatever is sent to them, so that one person alone can try the
/// application.
pub const ECHO: &str = "echo";

/// How long "writing…" lasts after the last key.
const TYPING: Duration = Duration::from_secs(4);
/// The most a name, or a message, may weigh.
const LONGEST_NAME: usize = 40;
const LONGEST_TEXT: usize = 20_000;
/// How much of a message a notification shows, in characters.
const SHOWN: usize = 200;

/// Why something was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The request makes no sense.
    Invalid,
    /// Nobody by that token.
    Unknown,
    /// No such person, or no such file.
    NotFound,
}

/// A file sent with a message.
pub struct File {
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// A message to tell someone's devices about, their application open or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub addresses: Vec<String>,
    /// What they are sent, as `frus-push` reads it.
    pub text: String,
}

#[derive(Default)]
struct Account {
    name: String,
    /// All that happened, as this person was told of it: the event `n` is at `n - 1`.
    events: Vec<Event>,
    /// Who writes to them, and until when it is believed.
    typing: HashMap<String, Instant>,
}

struct State {
    epoch: String,
    accounts: HashMap<String, Account>,
    tokens: HashMap<String, String>,
    messages: HashMap<String, Message>,
    files: HashMap<String, Arc<File>>,
    /// Where each session's device is reached, by token.
    addresses: HashMap<String, String>,
}

pub struct Hub {
    state: Mutex<State>,
    changed: Condvar,
    notices: mpsc::Sender<Notice>,
}

/// Something nobody guesses.
pub(crate) fn secret() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system's random numbers");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl Hub {
    /// What there is to tell devices goes to `notices`.
    pub fn new(notices: mpsc::Sender<Notice>) -> Self {
        let echo = Account {
            name: "Echo".into(),
            ..Account::default()
        };
        Self {
            state: Mutex::new(State {
                epoch: secret(),
                accounts: HashMap::from([(ECHO.to_owned(), echo)]),
                tokens: HashMap::new(),
                messages: HashMap::new(),
                files: HashMap::new(),
                addresses: HashMap::new(),
            }),
            changed: Condvar::new(),
            notices,
        }
    }
}

impl State {
    fn tell(&mut self, person: &str, event: Event) {
        if let Some(account) = self.accounts.get_mut(person) {
            account.events.push(event);
        }
    }

    /// What tells the devices of the person `message` is for, if they gave an address.
    fn notice(&self, message: &Message) -> Option<Notice> {
        let mut addresses: Vec<String> = self
            .addresses
            .iter()
            .filter(|(token, _)| self.tokens.get(*token) == Some(&message.to))
            .map(|(_, address)| address.clone())
            .collect();
        addresses.sort();
        let name = &self.accounts.get(&message.from)?.name;
        let text = json!({
            "id": message.id,
            "sent_at": message.at,
            // One notification for each conversation: the last message replaces the one before.
            "collapse_key": message.from,
            "notification": { "title": name, "body": summary(&message.body) },
            "data": { CONVERSATION: message.from },
        });
        (!addresses.is_empty()).then(|| Notice {
            addresses,
            text: text.to_string(),
        })
    }
}

/// A message in a line.
fn summary(body: &Body) -> String {
    match body {
        Body::Text { text } => match text.char_indices().nth(SHOWN) {
            Some((end, _)) => format!("{}…", &text[..end]),
            None => text.clone(),
        },
        Body::Photo { .. } => "Photo".into(),
        Body::Video { .. } => "Video".into(),
        Body::Voice { .. } => "Voice message".into(),
    }
}

impl Hub {
    fn lock(&self) -> MutexGuard<'_, State> {
        // A request that panicked left the state as it was between two changes.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes `name` someone people can write to, or finds them again.
    pub fn join(&self, name: &str) -> Result<Session, Refusal> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > LONGEST_NAME {
            return Err(Refusal::Invalid);
        }
        let me = Person {
            id: name.to_lowercase(),
            name: name.to_owned(),
        };
        if me.id == ECHO {
            return Err(Refusal::Invalid);
        }
        let mut state = self.lock();
        if !state.accounts.contains_key(&me.id) {
            let others: Vec<Person> = state
                .accounts
                .iter()
                .map(|(id, account)| Person {
                    id: id.clone(),
                    name: account.name.clone(),
                })
                .collect();
            for other in &others {
                state.tell(&other.id, Event::Person(me.clone()));
            }
            let account = Account {
                name: me.name.clone(),
                events: others.into_iter().map(Event::Person).collect(),
                ..Account::default()
            };
            state.accounts.insert(me.id.clone(), account);
            self.changed.notify_all();
        }
        let me = Person {
            name: state.accounts[&me.id].name.clone(),
            id: me.id,
        };
        let token = secret();
        state.tokens.insert(token.clone(), me.id.clone());
        Ok(Session { me, token })
    }

    /// Whose token it is.
    pub fn person(&self, token: &str) -> Result<String, Refusal> {
        let state = self.lock();
        state.tokens.get(token).cloned().ok_or(Refusal::Unknown)
    }

    /// The device of the session `token` is reached at `address`, or nowhere any more.
    pub fn reach(&self, token: &str, address: Option<String>) {
        let mut state = self.lock();
        state.addresses.remove(token);
        if let Some(address) = address {
            // One device, one address: whoever was signed in there before is not any more.
            state.addresses.retain(|_, known| *known != address);
            state.addresses.insert(token.to_owned(), address);
        }
    }

    /// An address that leads nowhere any more.
    pub fn forget(&self, address: &str) {
        self.lock().addresses.retain(|_, known| known != address);
    }

    /// What `person` has not been told since the event `after`, waiting up to `wait` for
    /// something to happen. `shown` is the [`News::writing`] they show already.
    pub fn news(
        &self,
        person: &str,
        after: u64,
        shown: u32,
        wait: Duration,
    ) -> Result<News, Refusal> {
        let end = Instant::now() + wait;
        let mut state = self.lock();
        loop {
            let account = state.accounts.get(person).ok_or(Refusal::Unknown)?;
            // A number from before the server forgot everything: from the beginning.
            let from = usize::try_from(after).unwrap_or(usize::MAX);
            let from = if from > account.events.len() { 0 } else { from };
            let next = account.events.len() as u64;
            let events = account.events[from..].to_vec();
            let typing = writing(&mut state, person);
            let mark = mark(&typing);
            let now = Instant::now();
            if !events.is_empty() || mark != shown || now >= end {
                return Ok(News {
                    epoch: state.epoch.clone(),
                    events,
                    next,
                    typing,
                    writing: mark,
                });
            }
            // Someone who stops writing says nothing: look again when it would be over.
            let until = state.accounts[person]
                .typing
                .values()
                .copied()
                .fold(end, Instant::min);
            state = self
                .changed
                .wait_timeout(state, until.saturating_duration_since(now))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Takes a message, once: the same id again answers what was made of it the first time.
    pub fn send(&self, from: &str, sent: Outgoing) -> Result<Message, Refusal> {
        let mut state = self.lock();
        if let Some(known) = state.messages.get(&sent.id) {
            return match known.from == from {
                true => Ok(known.clone()),
                false => Err(Refusal::Invalid),
            };
        }
        let empty = matches!(&sent.body, Body::Text { text }
            if text.trim().is_empty() || text.len() > LONGEST_TEXT);
        if empty || sent.id.is_empty() || sent.id.len() > 64 || sent.to == from {
            return Err(Refusal::Invalid);
        }
        let there = |media: &str| state.files.contains_key(media);
        if !state.accounts.contains_key(&sent.to) || !sent.body.media().is_none_or(there) {
            return Err(Refusal::NotFound);
        }
        let message = Message {
            id: sent.id,
            from: from.to_owned(),
            to: sent.to,
            body: sent.body,
            at: now(),
            status: Status::Sent,
        };
        if let Some(to) = state.accounts.get_mut(&message.to) {
            to.typing.remove(from);
        }
        state.messages.insert(message.id.clone(), message.clone());
        state.tell(from, Event::Message(message.clone()));
        state.tell(&message.to, Event::Message(message.clone()));
        // To someone in front of the application too: the server cannot tell at once that it
        // was closed. The application, when it is there, shows nothing for it.
        if let Some(notice) = state.notice(&message) {
            // Nobody listens in a server that stops.
            let _ = self.notices.send(notice);
        }
        self.changed.notify_all();
        Ok(message)
    }

    /// `reader` has received, or read, messages. What was already known is said to nobody.
    pub fn receipts(&self, reader: &str, receipts: Receipts) {
        let mut state = self.lock();
        let mut senders: HashMap<String, Vec<String>> = HashMap::new();
        for id in receipts.ids {
            let Some(message) = state.messages.get_mut(&id) else {
                continue;
            };
            if message.to == reader && message.status < receipts.status {
                message.status = receipts.status;
                senders.entry(message.from.clone()).or_default().push(id);
            }
        }
        for (sender, ids) in senders {
            let event = Event::Receipts(Receipts {
                ids,
                status: receipts.status,
            });
            // The reader too: a conversation read on one device is read on the others.
            state.tell(reader, event.clone());
            state.tell(&sender, event);
            self.changed.notify_all();
        }
    }

    /// `from` is writing to `to`.
    pub fn typing(&self, from: &str, to: &str) {
        if let Some(account) = self.lock().accounts.get_mut(to) {
            let until = Instant::now() + TYPING;
            account.typing.insert(from.to_owned(), until);
            self.changed.notify_all();
        }
    }

    pub fn keep(&self, file: File) -> String {
        let id = secret();
        self.lock().files.insert(id.clone(), Arc::new(file));
        id
    }

    pub fn file(&self, id: &str) -> Result<Arc<File>, Refusal> {
        self.lock().files.get(id).cloned().ok_or(Refusal::NotFound)
    }

    /// What Echo does of a message: it reads it, writes for a moment, and says it back.
    pub fn echo(&self, message: &Message, pace: Duration) {
        std::thread::sleep(pace);
        self.receipts(
            ECHO,
            Receipts {
                ids: vec![message.id.clone()],
                status: Status::Read,
            },
        );
        self.typing(ECHO, &message.from);
        std::thread::sleep(pace);
        let _ = self.send(
            ECHO,
            Outgoing {
                id: secret(),
                to: message.from.clone(),
                body: message.body.clone(),
            },
        );
    }
}

/// A number that stands for these names, 0 for none.
fn mark(names: &[String]) -> u32 {
    if names.is_empty() {
        return 0;
    }
    let mut hasher = DefaultHasher::new();
    names.hash(&mut hasher);
    (hasher.finish() as u32).max(1)
}

/// Who is writing to `person` now, in order.
fn writing(state: &mut State, person: &str) -> Vec<String> {
    let Some(account) = state.accounts.get_mut(person) else {
        return Vec::new();
    };
    let now = Instant::now();
    account.typing.retain(|_, until| *until > now);
    let mut names: Vec<String> = account.typing.keys().cloned().collect();
    names.sort();
    names
}

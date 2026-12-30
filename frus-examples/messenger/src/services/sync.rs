//! Keeps the application and the server in step: asks for news, sends what waits, says what
//! was read. One for the whole application, found by its screens with
//! `cx.service::<Sync>()`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use frus::dio::CancelToken;
use frus::{spawn_local, Lifecycle, Model};
use messenger_protocol::{Body, Outgoing};
use web_time::Instant;

use super::alerts::Alerts;
use super::api::{Api, ApiError};
use super::media;
use super::store::Store;
use crate::common::{clock, tasks};
use crate::models::message::{Local, Message};
use crate::models::messenger::{Account, Changes, Messenger};

/// "Writing…" is said at most this often while the person types; the server believes it for a
/// little longer.
const TYPING_AGAIN: Duration = Duration::from_secs(3);

struct Inner {
    model: Model<Messenger>,
    store: RefCell<Store>,
    alerts: Alerts,
    /// Ends the request for news under way.
    news: RefCell<CancelToken>,
    /// Goes up at each start: the task of an earlier one sees that it is not wanted any more.
    round: Cell<u64>,
    sending: Cell<bool>,
    /// Whether the person is in front of the application.
    in_front: Cell<bool>,
    /// The conversation whose page is open.
    open: RefCell<Option<String>>,
    typed: Cell<Option<Instant>>,
}

#[derive(Clone)]
pub struct Sync {
    inner: Rc<Inner>,
}

/// A name nobody else gives: a message's.
pub fn new_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system's random numbers");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Sync {
    pub fn new(model: Model<Messenger>, alerts: Alerts) -> Self {
        Self {
            inner: Rc::new(Inner {
                model,
                store: RefCell::default(),
                alerts,
                news: RefCell::new(CancelToken::new()),
                round: Cell::new(0),
                sending: Cell::new(false),
                in_front: Cell::new(true),
                open: RefCell::default(),
                typed: Cell::new(None),
            }),
        }
    }

    /// Opens what the device had kept, and begins. A test keeps nothing.
    pub fn start(&self, keep: bool) {
        let this = self.clone();
        spawn_local(async move {
            let store = match keep {
                true => Store::open().await,
                false => Store::default(),
            };
            *this.inner.store.borrow_mut() = store.clone();
            let account = this.inner.model.with(|m| m.account.clone());
            // Nobody signed in meanwhile.
            if let Some(account) = account {
                let known = store.load(account).await;
                this.inner.model.update(|m| {
                    let reading = m.reading.take();
                    *m = known;
                    m.reading = reading;
                });
                this.see();
                this.follow();
                this.tell_alerts();
            }
        });
    }

    /// Whoever is signed in is the one notifications are for.
    fn tell_alerts(&self) {
        if let Some(api) = self.api() {
            self.inner.alerts.signed_in(api);
        }
    }

    fn api(&self) -> Option<Api> {
        self.inner.model.with(|m| m.account.as_ref().map(Api::new))
    }

    /// Signs in on `server` as `name`.
    pub async fn sign_in(&self, server: String, name: String) -> Result<(), ApiError> {
        let session = Api::join(&server, &name).await?;
        let account = Account {
            server,
            me: session.me,
            token: session.token,
        };
        Store::keep_account(Some(&account));
        let store = self.inner.store.borrow().clone();
        store.clear().await;
        self.inner
            .model
            .update(|m| *m = Messenger::new(Some(account)));
        self.follow();
        self.tell_alerts();
        Ok(())
    }

    pub fn sign_out(&self) {
        self.stop();
        self.inner.alerts.signed_out();
        Store::keep_account(None);
        self.inner.model.update(|m| *m = Messenger::default());
        let store = self.inner.store.borrow().clone();
        spawn_local(async move { store.clear().await });
    }

    /// The application comes to the front, or leaves it.
    pub fn lifecycle(&self, state: Lifecycle) {
        self.inner.in_front.set(state == Lifecycle::Resumed);
        self.look();
        match state {
            Lifecycle::Resumed if !self.following() => self.follow(),
            Lifecycle::Paused | Lifecycle::Detached => self.stop(),
            _ => {}
        }
    }

    /// The page of the conversation with `peer` opens.
    pub fn open(&self, peer: &str) {
        *self.inner.open.borrow_mut() = Some(peer.to_owned());
        self.look();
    }

    /// It closes, perhaps after another one has opened.
    pub fn close(&self, peer: &str) {
        if self.inner.open.borrow().as_deref() == Some(peer) {
            *self.inner.open.borrow_mut() = None;
            self.look();
        }
    }

    /// Works out which conversation the person is looking at.
    fn look(&self) {
        let open = self.inner.open.borrow().clone();
        let reading = open.filter(|_| self.inner.in_front.get());
        if self.inner.model.with(|m| m.reading != reading) {
            self.inner.model.update(|m| m.reading = reading);
            self.see();
        }
    }

    /// What arrived in the conversation on the screen has been read.
    fn see(&self) {
        if !self.inner.model.with(Messenger::has_unseen) {
            return;
        }
        let mut messages = Vec::new();
        self.inner.model.update(|m| messages = m.see());
        if let Some(peer) = self.inner.model.with(|m| m.reading.clone()) {
            self.inner.alerts.read(peer);
        }
        self.keep(messages);
        self.send_all();
    }

    fn keep(&self, messages: Vec<Message>) {
        if messages.is_empty() {
            return;
        }
        let store = self.inner.store.borrow().clone();
        let changes = Changes {
            messages,
            ..Changes::default()
        };
        spawn_local(async move { store.keep(changes, None).await });
    }

    fn following(&self) -> bool {
        !self.inner.news.borrow().is_cancelled()
    }

    fn stop(&self) {
        self.inner.round.set(self.inner.round.get() + 1);
        self.inner.news.borrow().cancel("nobody is looking");
    }

    /// Follows the server's news, until stopped.
    fn follow(&self) {
        self.stop();
        let token = CancelToken::new();
        *self.inner.news.borrow_mut() = token.clone();
        let round = self.inner.round.get();
        let this = self.clone();
        spawn_local(async move {
            let mut wait = Duration::from_secs(1);
            while this.inner.round.get() == round {
                let asked = this
                    .inner
                    .model
                    .with(|m| m.account.as_ref().map(|a| (Api::new(a), m.place.clone())));
                let Some((api, place)) = asked else { break };
                let answer = api.news(&place, &token).await;
                if this.inner.round.get() != round {
                    break;
                }
                match answer {
                    Ok(news) => {
                        wait = Duration::from_secs(1);
                        if this.inner.model.with(|m| m.is_news(&news)) {
                            let mut changes = None;
                            let mut place = None;
                            this.inner.model.update(|m| {
                                changes = m.take(news);
                                place = Some(m.place.clone());
                            });
                            if let Some(changes) = changes {
                                let store = this.inner.store.borrow().clone();
                                store.keep(changes, place).await;
                            }
                            this.see();
                        }
                        this.send_all();
                    }
                    Err(ApiError::SignedOut) if this.join_again().await => {}
                    Err(_) => {
                        if this.inner.model.with(|m| m.connected) {
                            this.inner.model.update(|m| m.connected = false);
                        }
                        tasks::sleep(wait).await;
                        wait = (wait * 2).min(Duration::from_secs(15));
                    }
                }
            }
        });
    }

    /// The server started afresh and has forgotten this session: the name is asked for again.
    async fn join_again(&self) -> bool {
        let Some(account) = self.inner.model.with(|m| m.account.clone()) else {
            return false;
        };
        let Ok(session) = Api::join(&account.server, &account.me.name).await else {
            return false;
        };
        let account = Account {
            token: session.token,
            ..account
        };
        Store::keep_account(Some(&account));
        self.inner.model.update(|m| m.account = Some(account));
        self.tell_alerts();
        true
    }

    /// Writes a message to `peer`.
    pub fn write(&self, id: String, peer: &str, body: Body, local: Option<Local>) {
        let mut messages = Vec::new();
        self.inner
            .model
            .update(|m| messages.push(m.write(id, peer, body, local, clock::now())));
        self.inner.typed.set(None);
        self.keep(messages);
        self.send_all();
    }

    pub fn retry(&self, peer: &str, id: &str) {
        let mut message = None;
        self.inner.model.update(|m| message = m.retry(peer, id));
        self.keep(message.into_iter().collect());
        self.send_all();
    }

    /// The person types a message to `peer`.
    pub fn typing(&self, peer: &str) {
        let typed = self.inner.typed.get();
        if typed.is_some_and(|at| at.elapsed() < TYPING_AGAIN) {
            return;
        }
        self.inner.typed.set(Some(Instant::now()));
        let (Some(api), peer) = (self.api(), peer.to_owned()) else {
            return;
        };
        // Not worth trying again if it does not go.
        spawn_local(async move {
            let _ = api.typing(&peer).await;
        });
    }

    /// Says what was received and read, then sends what waits, one at a time and in order.
    /// Without the server it gives up; the next news try again.
    fn send_all(&self) {
        let nothing = self
            .inner
            .model
            .with(|m| m.owed().is_empty() && m.next_to_send().is_none());
        if nothing || self.inner.sending.replace(true) {
            return;
        }
        let this = self.clone();
        spawn_local(async move {
            // What came meanwhile is seen at the next turn.
            while let Ok(true) = this.send_one().await {}
            this.inner.sending.set(false);
        });
    }

    /// `false` when there is nothing left to send.
    async fn send_one(&self) -> Result<bool, ApiError> {
        let Some(api) = self.api() else {
            return Ok(false);
        };
        if let Some(receipts) = self.inner.model.with(|m| m.owed().into_iter().next()) {
            api.receipts(&receipts).await?;
            let mut messages = Vec::new();
            self.inner
                .model
                .update(|m| messages = m.receipts(&receipts));
            self.keep(messages);
            return Ok(true);
        }
        let Some(message) = self.inner.model.with(Messenger::next_to_send) else {
            return Ok(false);
        };
        let (peer, id) = (message.peer.clone(), message.id.clone());
        match self.deliver(&api, message).await {
            Ok(message) => {
                self.keep(vec![message]);
                Ok(true)
            }
            Err(ApiError::Refused) => {
                let mut failed = None;
                self.inner.model.update(|m| failed = m.failed(&peer, &id));
                self.keep(failed.into_iter().collect());
                Ok(true)
            }
            Err(why) => Err(why),
        }
    }

    async fn deliver(&self, api: &Api, message: Message) -> Result<Message, ApiError> {
        let mut message = message;
        // Its file first. An empty name: it is still only here.
        if let (Some(""), Some(local)) = (message.body.media(), message.local.clone()) {
            let bytes = media::read(&local).await.ok_or(ApiError::Refused)?;
            let mut progress = None;
            self.inner
                .model
                .update(|m| progress = Some(m.upload(&message.id)));
            let progress = progress.unwrap_or_default();
            let file = api.upload(bytes, &local.mime, progress).await?;
            let mut known = None;
            self.inner
                .model
                .update(|m| known = m.uploaded(&message, &file));
            message = known.ok_or(ApiError::Refused)?;
            self.keep(vec![message.clone()]);
        }
        let outgoing = Outgoing {
            id: message.id,
            to: message.peer,
            body: message.body,
        };
        let taken = api.send(&outgoing).await?;
        let mut sent = None;
        self.inner.model.update(|m| sent = Some(m.arrived(taken)));
        sent.ok_or(ApiError::Refused)
    }
}

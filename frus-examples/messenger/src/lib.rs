//! `messenger` — conversations with text, photos, videos and voice messages.
//!
//! - The server first: `cargo run -p messenger-server`
//! - Desktop: `frus run`
//! - Android: `frus run -d android`
//! - Web: `frus run -d web`
//!
//! Three parts that know little of each other:
//!
//! 1. **what is known**, `models/messenger.rs`: people, messages, where each has got to. No
//!    network and no widget in it;
//! 2. **what keeps it in step with the server**, `services/sync.rs`, with the device's
//!    database (`services/store.rs`) and the server's functions (`services/api.rs`);
//! 3. **the screens**, `features/`, which read the first and call the second.

use frus::{FrusApp, GoRouter, Model, Routes as _, Scoped};
use messenger_protocol::CONVERSATION;

use crate::common::routers::{router, Route};
use crate::models::messenger::Messenger;
use crate::services::{alerts::Alerts, store::Store, sync::Sync};

pub mod common;
pub mod features;
pub mod models;
pub mod services;

/// The application. `keep` is whether it writes the conversations on the device.
pub fn app(keep: bool) -> FrusApp {
    let model = Model::new(Messenger::new(Store::account()));
    let alerts = Alerts::default();
    let sync = Sync::new(model.clone(), alerts.clone());
    let (starting, living) = (sync.clone(), sync.clone());
    let telling = alerts.clone();
    let router = router(model.clone());
    let pages = router.clone();
    FrusApp::router(router)
        .title("Messenger")
        // Above the router, so that every page finds them.
        .builder(move |_, pages| {
            let pages = Scoped::new(sync.clone(), pages);
            let pages = Scoped::new(alerts.state(), pages);
            let pages = Scoped::new(alerts.clone(), pages);
            Box::new(Scoped::new(model.clone(), pages))
        })
        .on_start(move || {
            starting.start(keep);
            telling.start();
            open_tapped(pages.clone());
        })
        .on_lifecycle(move |state| living.lifecycle(state))
}

/// A notification the person taps opens its conversation, the one that started the application
/// too.
fn open_tapped(router: GoRouter) {
    frus::spawn_local(async move {
        let mut opened = frus_push::opened();
        while let Some(Ok(message)) = opened.next().await {
            if let Some(peer) = message.data.get(CONVERSATION).cloned() {
                router.go(Route::Conversation { peer }.location());
            }
        }
    });
}

frus::main!(app(true));

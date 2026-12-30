//! Being told of a message while the application is closed. The device has an address
//! (`frus-push`), the server sends to it: here the two are kept in step.
//!
//! Where: in browsers, and on Android with UnifiedPush, which goes through an application such
//! as ntfy. Elsewhere there is nothing to turn on, and the state stays
//! [`Unavailable`](AlertState::Unavailable).

use std::cell::RefCell;
use std::rc::Rc;

use frus::{host, prefs, spawn_local, Model, Permission, SnackBar};
use frus_push::{PluginError, Service};

use super::api::{Api, ApiError};

/// Whether the person wants them, kept on the device.
const WANTED: &str = "alerts";

#[derive(Clone, Debug, Default, PartialEq)]
pub enum AlertState {
    /// Nothing on this device brings them.
    #[default]
    Unavailable,
    Off,
    /// The person was asked, or the service was.
    Asking,
    /// Several applications could bring them: the person says which.
    Choose(Vec<Service>),
    On,
}

#[derive(Clone, Default)]
pub struct Alerts {
    inner: Rc<Inner>,
}

#[derive(Default)]
struct Inner {
    state: Model<AlertState>,
    /// The server, while someone is signed in.
    api: RefCell<Option<Api>>,
}

impl Alerts {
    /// What the pages show of it.
    pub fn state(&self) -> Model<AlertState> {
        self.inner.state.clone()
    }

    fn set(&self, state: AlertState) {
        self.inner.state.update(|s| *s = state);
    }

    /// Tells the server each time the device's address changes by itself.
    pub fn start(&self) {
        let this = self.clone();
        spawn_local(async move {
            let mut changes = frus_push::token_changes();
            while let Some(Ok(address)) = changes.next().await {
                let api = this.inner.api.borrow().clone();
                if let Some(api) = api.filter(|_| wanted()) {
                    // The next start tells it again.
                    let _ = api.reach(Some(address)).await;
                }
            }
        });
    }

    /// Someone is signed in: this server is the one that sends.
    pub fn signed_in(&self, api: Api) {
        *self.inner.api.borrow_mut() = Some(api.clone());
        let this = self.clone();
        spawn_local(async move {
            let there = match frus_push::services().await {
                // On Android the application that brings them can still be installed.
                Ok(services) => !services.is_empty() || cfg!(target_os = "android"),
                Err(_) => false,
            };
            if !there {
                return;
            }
            // Now rather than at the click: a browser wants the click to be recent when it
            // asks the person.
            let known = prepare(&api).await;
            if !wanted() {
                this.set(AlertState::Off);
                return;
            }
            // The server may have started afresh, with another key and no address.
            this.set(AlertState::On);
            if known.is_ok() {
                if let Err(why) = register(&api).await {
                    frus::log::warn!("no notifications: {why:?}");
                    this.set(AlertState::Off);
                }
            }
        });
    }

    /// The person signs out: nothing more comes to this device.
    pub fn signed_out(&self) {
        let api = self.inner.api.borrow_mut().take();
        self.give_up(api);
        self.set(AlertState::Unavailable);
    }

    pub fn turn_off(&self) {
        let api = self.inner.api.borrow().clone();
        self.give_up(api);
        self.set(AlertState::Off);
    }

    fn give_up(&self, api: Option<Api>) {
        if !wanted() {
            return;
        }
        want(false);
        spawn_local(async move {
            if let Some(api) = api {
                let _ = api.reach(None).await;
            }
            let _ = frus_push::delete_token().await;
        });
    }

    /// Through `service` when the person chose one.
    pub fn turn_on(&self, service: Option<String>) {
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        self.set(AlertState::Asking);
        let this = self.clone();
        spawn_local(async move {
            let done = this.ask(&api, service).await;
            // Signed out while the person was asked.
            if this.inner.api.borrow().is_none() {
                return;
            }
            let (state, said) = match done {
                Ok(()) => {
                    want(true);
                    (AlertState::On, None)
                }
                Err(Problem::Push(why)) if why.code == "choose_service" => {
                    match frus_push::services().await {
                        Ok(services) => (AlertState::Choose(services), None),
                        Err(why) => (AlertState::Off, Some(Problem::Push(why).to_string())),
                    }
                }
                Err(why) => (AlertState::Off, Some(why.to_string())),
            };
            this.set(state);
            if let Some(said) = said {
                host::show_snack_bar(SnackBar::new(said));
            }
        });
    }

    async fn ask(&self, api: &Api, service: Option<String>) -> Result<(), Problem> {
        // A browser asks by itself, when it is asked for the address.
        if cfg!(target_os = "android") && !Permission::Notifications.request().await.is_granted() {
            return Err(Problem::Refused);
        }
        if service.is_some() {
            frus_push::use_service(service).await?;
        }
        match register(api).await {
            // The server was not there when the page opened.
            Err(Problem::Push(why)) if why.code == "not_configured" => {
                prepare(api).await?;
                register(api).await
            }
            done => done,
        }
    }

    /// The person decides nothing.
    pub fn cancel(&self) {
        self.set(AlertState::Off);
    }

    /// The conversation with `peer` has been read: its notification has nothing more to say.
    pub fn read(&self, peer: String) {
        if wanted() {
            spawn_local(async move {
                let _ = frus_push::dismiss(peer).await;
            });
        }
    }
}

fn wanted() -> bool {
    prefs().get(WANTED).unwrap_or(false)
}

fn want(wanted: bool) {
    if let Err(why) = prefs().set(WANTED, wanted) {
        frus::log::warn!("the choice will not be kept: {why}");
    }
}

/// Gives the plugin the server's key, which an address is made for.
async fn prepare(api: &Api) -> Result<(), Problem> {
    let key = api.push_key().await?;
    Ok(frus_push::set_web_key(key).await?)
}

async fn register(api: &Api) -> Result<(), Problem> {
    let address = frus_push::token().await?;
    Ok(api.reach(Some(address)).await?)
}

#[derive(Debug)]
enum Problem {
    Refused,
    Server,
    Push(PluginError),
}

impl From<ApiError> for Problem {
    fn from(_: ApiError) -> Self {
        Self::Server
    }
}

impl From<PluginError> for Problem {
    fn from(error: PluginError) -> Self {
        Self::Push(error)
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let code = match self {
            Self::Refused => "denied",
            Self::Server => return f.write_str("The server does not answer."),
            Self::Push(why) => why.code.as_str(),
        };
        f.write_str(match code {
            "denied" => "Notifications are not allowed: the settings can change that.",
            "not_configured" => "Notifications need an application that brings them, such as ntfy.",
            "action_required" => "Open the application that brings notifications, then try again.",
            "service_unavailable" => "The notification service does not answer.",
            _ => "Notifications could not be turned on.",
        })
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Passkeys on Linux** (milestone 1029), two ways:
//!
//! - **the system's service**, the desktop portal's `Credential`: its own window, for a security
//!   key or a phone. It is new and still experimental, so few desktops have it;
//! - **a security key directly**, through `libfido2` (`fido2.rs`), where the system has no such
//!   service. There is no window of the system's then: a notification says what the key waits
//!   for, and a program of the desktop's asks for its PIN (`prompt_linux.rs`).
//!
//! As on Windows, frus makes the client data, with the relying party's site as the origin, and
//! each call has a thread of its own.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use futures_lite::future::or;
use zbus5::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus5::Connection;

use crate::desktop_bus::{hear, owner, reply_error, session, signal, Notice, Stop};
use crate::fido2::{self, error, Key, Made, New, Pin, Proof, Signed};
use crate::passkeys::{
    self, client_data, origin, Assertion, CreationOptions, CredentialDescriptor, PasskeyError,
    Registration, RequestOptions,
};
use crate::prompt_linux::{self, NoAnswer};

type Answer = Result<String, PasskeyError>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    Create,
    Get,
}

pub(crate) fn is_supported() -> bool {
    static PORTAL: OnceLock<bool> = OnceLock::new();
    fido2::api().is_some()
        || *PORTAL.get_or_init(|| {
            async_io::block_on(async {
                match session().await {
                    Ok(session) => credential_portal(&session).await.is_some(),
                    Err(_) => false,
                }
            })
        })
}

pub(crate) async fn create(options: &str) -> Answer {
    start(Ask::Create, options).await
}

pub(crate) async fn get(options: &str) -> Answer {
    start(Ask::Get, options).await
}

async fn start(ask: Ask, options: &str) -> Answer {
    let options = options.to_owned();
    passkeys::waiting(move || {
        std::thread::Builder::new()
            .name("frus-passkey".into())
            .spawn(move || {
                // The slot is given back even if something panics.
                let answer = std::panic::catch_unwind(|| run(ask, &options));
                passkeys::answered(
                    answer.unwrap_or_else(|_| Err(PasskeyError::Failed("it panicked".into()))),
                );
            })
            .is_ok()
    })
    .await
}

fn run(ask: Ask, json: &str) -> Answer {
    let rp_id = match ask {
        Ask::Create => CreationOptions::parse(json)?.rp.id,
        Ask::Get => RequestOptions::parse(json)?.rp_id,
    };
    let rp_id = rp_id.filter(|id| !id.is_empty()).ok_or_else(|| {
        PasskeyError::InvalidOptions(
            "the relying party's id is needed outside a browser (rp.id or rpId)".into(),
        )
    })?;
    if let Some(answer) = async_io::block_on(ask_portal(ask, json, &origin(&rp_id))) {
        return answer;
    }
    match ask {
        Ask::Create => make(CreationOptions::parse(json)?, &rp_id),
        Ask::Get => sign(RequestOptions::parse(json)?, &rp_id),
    }
}

// --- the system's service ---

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
/// The portal's name once it is no longer experimental, as the portal's own rules have it, and
/// the one it has until then.
const CREDENTIAL: [&str; 2] = [
    "org.freedesktop.portal.Credential",
    "org.freedesktop.portal.experimental.Credential",
];
/// A refusal that comes sooner than this is not a person's: no window could be read by then.
const AT_ONCE: Duration = Duration::from_secs(1);

/// The credential portal's interface, where the desktop has one.
async fn credential_portal(session: &Connection) -> Option<&'static str> {
    for interface in CREDENTIAL {
        let version = session
            .call_method(
                Some(PORTAL),
                PORTAL_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(interface, "version"),
            )
            .await;
        if version.is_ok() {
            return Some(interface);
        }
    }
    None
}

/// The answer of the system's service; `None` where there is none, or it takes no request of
/// this application's.
async fn ask_portal(ask: Ask, json: &str, origin: &str) -> Option<Answer> {
    let session = session().await.ok()?;
    let interface = credential_portal(&session).await?;
    // The service takes requests only from an application it can name: a sandboxed one, or one
    // that says which installed `.desktop` file is its own.
    let program = std::env::current_exe().ok()?;
    let _ = session
        .call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some("org.freedesktop.host.portal.Registry"),
            "Register",
            &(
                program.file_name()?.to_string_lossy().as_ref(),
                HashMap::<&str, Value>::new(),
            ),
        )
        .await;
    match request(&session, interface, ask, json, origin).await {
        Ok(answer) => answer,
        Err(e) => {
            log::warn!(
                "passkeys: the system's service refused: {}",
                reply_error(&e).1
            );
            None
        }
    }
}

async fn request(
    session: &Connection,
    interface: &str,
    ask: Ask,
    json: &str,
    origin: &str,
) -> Result<Option<Answer>, zbus5::Error> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let token = format!(
        "frus_passkey_{}_{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    );
    let own = session
        .unique_name()
        .map(|n| n.as_str())
        .unwrap_or_default();
    let own = own.trim_start_matches(':').replace('.', "_");
    let path = format!("{PORTAL_PATH}/request/{own}/{token}");
    // Listened to before the call: the answer may come first.
    let portal = owner(session, PORTAL).await?;
    let mut answers = hear(session, PORTAL, &path, REQUEST).await?;
    let options = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        ("public_key", Value::from(json)),
    ]);
    let asked = Instant::now();
    // No parent window: winit does not export one the portal could name.
    let reply = match ask {
        Ask::Create => {
            let body = ("", origin, "publicKey", options);
            session
                .call_method(
                    Some(PORTAL),
                    PORTAL_PATH,
                    Some(interface),
                    "CreateCredential",
                    &body,
                )
                .await?
        }
        Ask::Get => {
            let body = ("", origin, options);
            session
                .call_method(
                    Some(PORTAL),
                    PORTAL_PATH,
                    Some(interface),
                    "GetCredential",
                    &body,
                )
                .await?
        }
    };
    let handle: OwnedObjectPath = reply.body().deserialize()?;
    let gone = |what: &str| Ok(Some(Err(PasskeyError::Failed(what.into()))));
    if handle.as_str() != path {
        return gone("the system's service answers elsewhere than asked");
    }
    let answer = async {
        loop {
            let message = signal(&mut answers, &portal, &["Response"]).await?;
            if message.header().path().is_some_and(|p| p.as_str() == path) {
                return Some(message);
            }
        }
    };
    // A service that stops answers nothing more.
    let stopped = async {
        loop {
            async_io::Timer::after(Duration::from_secs(2)).await;
            if owner(session, PORTAL).await.ok().as_ref() != Some(&portal) {
                return None;
            }
        }
    };
    let Some(message) = or(answer, stopped).await else {
        return gone("the system's service stopped");
    };
    let (response, mut results): (u32, HashMap<String, OwnedValue>) =
        message.body().deserialize()?;
    let name = match ask {
        Ask::Create => "registration_response_json",
        Ask::Get => "authentication_response_json",
    };
    Ok(match response {
        0 => {
            let json = results.remove(name).and_then(|v| String::try_from(v).ok());
            Some(json.ok_or_else(|| {
                PasskeyError::Failed("the system's service answered nothing".into())
            }))
        }
        1 => Some(Err(PasskeyError::Cancelled)),
        _ if asked.elapsed() < AT_ONCE && fido2::api().is_some() => {
            log::info!(
                "passkeys: the system's service does not know this application; is its .desktop \
                 file installed? A security key is asked directly"
            );
            None
        }
        _ => Some(Err(PasskeyError::Failed(
            "the system's service refused".into(),
        ))),
    })
}

// --- a security key ---

/// How often the keys plugged in are listed, while there is none.
const LOOK: Duration = Duration::from_millis(400);
/// How long a key of before passkeys is waited for at a time: it cannot be told to stop.
const SLICE: Duration = Duration::from_secs(2);

const TOUCH: &str = "Touch your security key.";

/// What the server wants to know of who holds the key.
#[derive(Clone, Copy, PartialEq)]
enum Verify {
    Required,
    Preferred,
    Discouraged,
}

fn verify(value: Option<&str>) -> Verify {
    match value {
        Some("required") => Verify::Required,
        Some("discouraged") => Verify::Discouraged,
        // WebAuthn's default.
        _ => Verify::Preferred,
    }
}

/// How the person is asked to prove to be the key's owner.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Nothing,
    Reader,
    Pin,
}

/// A conversation with the person about a security key.
struct Talk {
    title: String,
    /// `None` without a notification server: the key's own light has to do.
    notice: Option<Notice>,
    deadline: Instant,
}

/// Ends what waits for it when it goes, whatever happens.
struct EndOf<'a>(&'a Stop);

impl Drop for EndOf<'_> {
    fn drop(&mut self) {
        self.0.stop();
    }
}

fn why_not(code: i32) -> PasskeyError {
    match code {
        error::CREDENTIAL_EXCLUDED => PasskeyError::AlreadyRegistered,
        error::NO_CREDENTIALS => PasskeyError::NoCredential,
        error::UNSUPPORTED_ALGORITHM => PasskeyError::Unsupported,
        error::KEEPALIVE_CANCEL | error::OPERATION_DENIED => PasskeyError::Cancelled,
        error::KEY_STORE_FULL => {
            PasskeyError::Failed("the security key has no room for another passkey".into())
        }
        error::PIN_AUTH_BLOCKED => PasskeyError::Failed(
            "too many wrong PINs: take the security key out and put it back".into(),
        ),
        error::PIN_BLOCKED | error::UV_BLOCKED => {
            PasskeyError::Failed("the security key is locked".into())
        }
        error::TX | error::RX => {
            PasskeyError::Failed("the security key was removed, or stopped answering".into())
        }
        code => PasskeyError::Failed(format!("the security key: {}", fido2::text(code))),
    }
}

impl Talk {
    fn new(title: String, timeout: Option<u64>) -> Talk {
        let notice = async_io::block_on(Notice::new(
            title.clone(),
            String::new(),
            "Cancel".into(),
            "dialog-password-symbolic",
        ));
        if let Err(e) = &notice {
            log::warn!("passkeys: no notification to say what the security key waits for ({e})");
        }
        // As on Windows: five minutes is what browsers use.
        let wait = Duration::from_millis(timeout.unwrap_or(300_000).clamp(1, 600_000));
        Talk {
            title,
            notice: notice.ok(),
            deadline: Instant::now() + wait,
        }
    }

    fn say(&mut self, hint: &str) {
        if let Some(notice) = &mut self.notice {
            if let Err(e) = async_io::block_on(notice.say(hint)) {
                log::warn!("passkeys: the notification does not show ({e})");
            }
        }
    }

    fn close(self) {
        if let Some(notice) = self.notice {
            async_io::block_on(notice.close());
        }
    }

    fn left(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    /// Runs `work`, which waits for the person. Once they call it off, from the notification,
    /// `off` tells `work`, and the `keys` are told to stop waiting, until it ends.
    fn meanwhile<T>(&mut self, keys: &[&Key], work: impl FnOnce(&AtomicBool) -> T) -> T {
        let off = AtomicBool::new(false);
        let over = Stop::default();
        std::thread::scope(|scope| {
            if let Some(notice) = &mut self.notice {
                let (off, over) = (&off, &over);
                scope.spawn(move || {
                    async_io::block_on(async {
                        let called_off = async {
                            notice.called_off().await;
                            true
                        };
                        let ended = async {
                            over.stopped().await;
                            false
                        };
                        if !or(ended, called_off).await {
                            return;
                        }
                        off.store(true, Ordering::Release);
                        loop {
                            // Told again: a key that did not wait yet has not heard it.
                            keys.iter().for_each(|key| key.cancel());
                            let ended = async {
                                over.stopped().await;
                                true
                            };
                            let again = async {
                                async_io::Timer::after(Duration::from_millis(200)).await;
                                false
                            };
                            if or(ended, again).await {
                                return;
                            }
                        }
                    })
                });
            }
            let _end = EndOf(&over);
            work(&off)
        })
    }

    /// A security key to use: the one plugged in, or the one touched when there are more.
    fn key(&mut self, api: &'static fido2::Api) -> Result<Key, PasskeyError> {
        let mut paths = fido2::plugged_in(api);
        if paths.is_empty() {
            self.say("Insert your security key.");
            let deadline = self.deadline;
            paths = self.meanwhile(&[], |off| loop {
                let paths = fido2::plugged_in(api);
                if !paths.is_empty() || off.load(Ordering::Acquire) || Instant::now() >= deadline {
                    return paths;
                }
                std::thread::sleep(LOOK);
            });
            if paths.is_empty() {
                return Err(PasskeyError::Cancelled);
            }
        }
        let mut keys = Vec::new();
        let mut why = 0;
        for path in paths {
            match Key::open(api, &path) {
                Ok(key) => keys.push(key),
                Err(code) => {
                    log::warn!(
                        "passkeys: the security key {path} does not open: {}",
                        fido2::text(code)
                    );
                    why = code;
                }
            }
        }
        match keys.len() {
            0 => Err(PasskeyError::Failed(format!(
                "the security key does not open: {}; the system must give the person access to it \
                 (a udev rule, which systemd 244 and later bring)",
                fido2::text(why)
            ))),
            1 => Ok(keys.remove(0)),
            _ => self.touched(keys),
        }
    }

    /// The key the person touches, among several.
    fn touched(&mut self, mut keys: Vec<Key>) -> Result<Key, PasskeyError> {
        self.say("Touch the security key you want to use.");
        let deadline = self.deadline;
        let all: Vec<&Key> = keys.iter().collect();
        let touched = self.meanwhile(&all, |off| {
            // Whether each one waits for a touch, or is gone.
            let mut waits: Vec<Option<bool>> = vec![Some(false); all.len()];
            loop {
                for (i, key) in all.iter().enumerate() {
                    if off.load(Ordering::Acquire) || Instant::now() >= deadline {
                        return Err(PasskeyError::Cancelled);
                    }
                    let asked = match waits[i] {
                        None => continue,
                        Some(true) => Ok(()),
                        Some(false) => key.ask_touch(),
                    };
                    match asked.and_then(|()| key.touched(100)) {
                        Ok(true) => return Ok(i),
                        Ok(false) => waits[i] = Some(true),
                        // It waited as long as it does: asked again.
                        Err(error::USER_ACTION_TIMEOUT | error::ACTION_TIMEOUT) => {
                            waits[i] = Some(false);
                        }
                        Err(_) => waits[i] = None,
                    }
                }
                if waits.iter().all(Option::is_none) {
                    return Err(why_not(error::RX));
                }
            }
        });
        let chosen = touched?;
        for (i, key) in all.iter().enumerate() {
            if i != chosen {
                key.cancel();
            }
        }
        Ok(keys.swap_remove(chosen))
    }

    /// The key's PIN, typed by the person; `wrong` says what was wrong with the last one.
    fn pin(&mut self, wrong: Option<String>) -> Result<Pin, PasskeyError> {
        self.say("Type your security key's PIN.");
        let title = self.title.clone();
        let mut text = wrong.unwrap_or_else(|| "Type your security key's PIN.".into());
        let deadline = self.deadline;
        loop {
            let answer = self.meanwhile(&[], |off| {
                let over = || off.load(Ordering::Acquire) || Instant::now() >= deadline;
                prompt_linux::ask_pin(&title, &text, &over)
            });
            return match answer {
                Ok(pin) => Ok(pin),
                Err(NoAnswer::Unfit) => {
                    text = "A PIN has 4 to 63 characters. Type your security key's PIN.".into();
                    continue;
                }
                Err(NoAnswer::Closed) => Err(PasskeyError::Cancelled),
                Err(NoAnswer::NoProgram) => Err(PasskeyError::Failed(
                    "nothing can ask for the security key's PIN: install pinentry, zenity or \
                     kdialog"
                        .into(),
                )),
            };
        }
    }

    /// Runs `op` on `key` until it is touched, or there is no more time.
    fn press<T>(&mut self, key: &Key, op: &dyn Fn() -> Result<T, i32>) -> Result<T, Refused> {
        let deadline = self.deadline;
        self.meanwhile(&[key], |off| loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || off.load(Ordering::Acquire) {
                return Err(Refused::Person);
            }
            let slice = match key.speaks_fido2() {
                true => left,
                false => left.min(SLICE),
            };
            key.wait_for(slice);
            let asked = Instant::now();
            match op() {
                Ok(done) => return Ok(done),
                Err(_) if off.load(Ordering::Acquire) => return Err(Refused::Person),
                // The key waits for less long than the server.
                Err(error::USER_ACTION_TIMEOUT | error::ACTION_TIMEOUT) => {}
                // It was not touched in that time, unless the answer came sooner.
                Err(error::RX) if asked.elapsed() >= slice => key.cancel(),
                Err(code) => return Err(Refused::Key(code)),
            }
        })
    }

    /// Runs `op` on `key`, with the proof the server wants of who holds it.
    fn prove<T>(
        &mut self,
        key: &Key,
        wanted: Verify,
        op: &dyn Fn(Proof) -> Result<T, i32>,
    ) -> Result<T, PasskeyError> {
        let mut by = proof(wanted, key.has_reader(), key.has_pin()).ok_or_else(|| {
            PasskeyError::Failed(
                "the server asks for a check of the person, and the security key has no PIN: set \
                 one first"
                    .into(),
            )
        })?;
        let mut wrong = None;
        let mut fingers = 0;
        loop {
            let pin = match by {
                By::Pin => Some(self.pin(wrong.take())?),
                _ => None,
            };
            self.say(match (by, fingers) {
                (By::Reader, 0) => "Touch your security key's fingerprint reader.",
                (By::Reader, _) => "Not recognised. Touch the fingerprint reader again.",
                _ => TOUCH,
            });
            let given = match (&pin, by) {
                (Some(pin), _) => Proof::Pin(pin),
                (None, By::Reader) => Proof::Reader,
                _ => Proof::None,
            };
            let code = match self.press(key, &|| op(given)) {
                Ok(done) => return Ok(done),
                Err(Refused::Person) => return Err(PasskeyError::Cancelled),
                Err(Refused::Key(code)) => code,
            };
            match (code, by) {
                (error::PIN_INVALID | error::PIN_POLICY_VIOLATION, By::Pin) => {
                    wrong = Some(match key.tries_left() {
                        Some(0) => return Err(why_not(error::PIN_BLOCKED)),
                        Some(1) => "Wrong PIN. One more and the security key locks itself.".into(),
                        Some(n) => format!("Wrong PIN. {n} tries left."),
                        None => "Wrong PIN.".into(),
                    });
                }
                // Some keys want it whatever the server says.
                (error::PIN_REQUIRED, By::Nothing) if key.has_pin() => by = By::Pin,
                (error::UV_INVALID, By::Reader) if fingers < 2 => fingers += 1,
                (error::UV_INVALID | error::UV_BLOCKED | error::PIN_REQUIRED, By::Reader)
                    if key.has_pin() =>
                {
                    by = By::Pin;
                }
                (code, _) => return Err(why_not(code)),
            }
        }
    }

    /// Which of the accounts of a site to sign in with.
    fn account(&mut self, signed: Vec<Signed>) -> Result<Signed, PasskeyError> {
        let names: Vec<String> = signed
            .iter()
            .enumerate()
            .map(|(i, account)| match account.user_name.is_empty() {
                true => format!("Account {}", i + 1),
                false => account.user_name.clone(),
            })
            .collect();
        const TEXT: &str = "Choose an account.";
        self.say(TEXT);
        let title = self.title.clone();
        let deadline = self.deadline;
        let chosen = self.meanwhile(&[], |off| {
            let over = || off.load(Ordering::Acquire) || Instant::now() >= deadline;
            prompt_linux::choose(&title, TEXT, &names, &over)
        });
        let chosen = match chosen {
            Ok(chosen) => chosen,
            Err(NoAnswer::NoProgram) => self.account_on_a_button(&names)?,
            Err(_) => return Err(PasskeyError::Cancelled),
        };
        signed
            .into_iter()
            .nth(chosen)
            .ok_or(PasskeyError::Cancelled)
    }

    /// The account, from the notification's buttons, where no program can ask.
    fn account_on_a_button(&mut self, names: &[String]) -> Result<usize, PasskeyError> {
        let left = self.left();
        let Some(notice) = &mut self.notice else {
            log::warn!("passkeys: nothing can ask which account; the latest one is used");
            return Ok(0);
        };
        async_io::block_on(async {
            if notice.offer("Choose an account.", names).await.is_err() {
                return Ok(0);
            }
            let too_long = async {
                async_io::Timer::after(left).await;
                None
            };
            or(notice.answered(), too_long)
                .await
                .ok_or(PasskeyError::Cancelled)
        })
    }
}

/// Why a key did not do what it was asked.
#[derive(Debug)]
enum Refused {
    /// The person called it off, or never came.
    Person,
    Key(i32),
}

/// How the person proves to be the key's owner, or `None` when the server insists and the key
/// has no way.
fn proof(wanted: Verify, reader: bool, pin: bool) -> Option<By> {
    match wanted {
        Verify::Discouraged => Some(By::Nothing),
        _ if reader => Some(By::Reader),
        _ if pin => Some(By::Pin),
        Verify::Preferred => Some(By::Nothing),
        Verify::Required => None,
    }
}

fn ids(list: &[CredentialDescriptor]) -> Vec<&[u8]> {
    list.iter()
        .filter(|c| c.kind == "public-key")
        .map(|c| c.id.0.as_slice())
        .collect()
}

/// The part of `ids` to give `key`, which takes only so many at once: the one with a passkey it
/// has, if any.
fn known<'a>(
    key: &Key,
    rp_id: &str,
    ids: &'a [&'a [u8]],
    proof: Proof,
) -> Result<Option<&'a [&'a [u8]]>, i32> {
    let most = key.info().list;
    if most == 0 || ids.len() <= most {
        return Ok(Some(ids));
    }
    for part in ids.chunks(most) {
        match key.sign("{}", rp_id, part, false, proof) {
            Ok(_) => return Ok(Some(part)),
            Err(error::NO_CREDENTIALS) => {}
            Err(code) => return Err(code),
        }
    }
    Ok(None)
}

fn make(options: CreationOptions, rp_id: &str) -> Answer {
    let api = fido2::api().ok_or(PasskeyError::Unsupported)?;
    let selection = options.authenticator_selection.unwrap_or_default();
    if selection.authenticator_attachment.as_deref() == Some("platform") {
        // The computer itself keeps none.
        return Err(PasskeyError::Unsupported);
    }
    let client = client_data("webauthn.create", &options.challenge.0, &origin(rp_id));
    let wanted: Vec<i32> = options
        .pub_key_cred_params
        .iter()
        .filter(|p| p.kind == "public-key")
        .map(|p| p.alg)
        .collect();
    let excluded = ids(&options.exclude_credentials);
    let resident = selection.resident_key.as_deref();
    let must_keep =
        resident == Some("required") || (resident.is_none() && selection.require_resident_key);
    let verify = verify(selection.user_verification.as_deref());

    let mut talk = Talk::new(format!("Create a passkey for {rp_id}"), options.timeout);
    let made = talk.key(api).and_then(|key| {
        let algorithm = key
            .info()
            .algorithm(&wanted)
            .ok_or(PasskeyError::Unsupported)?;
        if must_keep && !key.info().resident {
            return Err(PasskeyError::Failed(
                "this security key cannot keep a passkey".into(),
            ));
        }
        let keep = must_keep || (resident == Some("preferred") && key.info().resident);
        let make = |proof: Proof, resident: bool| {
            let excluded = known(&key, rp_id, &excluded, proof)?.unwrap_or_default();
            let new = New {
                client_data: &client,
                rp_id,
                rp_name: &options.rp.name,
                user_id: &options.user.id.0,
                user_name: &options.user.name,
                user_display_name: &options.user.display_name,
                algorithm,
                resident,
                excluded,
            };
            key.make(&new, proof)
        };
        let made = talk.prove(&key, verify, &|proof| match make(proof, keep) {
            // Only preferred: one the server names does as well.
            Err(error::KEY_STORE_FULL) if keep && !must_keep => make(proof, false),
            made => made,
        })?;
        Ok((made, key.info().transports()))
    });
    talk.close();
    let (made, transports): (Made, _) = made?;
    let attested = matches!(
        options.attestation.as_deref(),
        Some("indirect" | "direct" | "enterprise")
    );
    Ok(Registration {
        credential_id: &made.id,
        client_data: &client,
        attestation_object: &fido2::attestation_object(&made, attested),
        authenticator_data: &made.authenticator_data,
        transports,
        attachment: Some("cross-platform"),
    }
    .to_json())
}

fn sign(options: RequestOptions, rp_id: &str) -> Answer {
    let api = fido2::api().ok_or(PasskeyError::Unsupported)?;
    let client = client_data("webauthn.get", &options.challenge.0, &origin(rp_id));
    let allowed = ids(&options.allow_credentials);
    let verify = verify(options.user_verification.as_deref());

    let mut talk = Talk::new(format!("Sign in to {rp_id}"), options.timeout);
    let signed = talk.key(api).and_then(|key| {
        if allowed.is_empty() && !key.info().resident {
            return Err(PasskeyError::NoCredential);
        }
        let mut signed = talk.prove(&key, verify, &|proof| {
            let Some(allowed) = known(&key, rp_id, &allowed, proof)? else {
                return Err(error::NO_CREDENTIALS);
            };
            key.sign(&client, rp_id, allowed, true, proof)
        })?;
        match signed.len() {
            0 => Err(PasskeyError::NoCredential),
            1 => Ok(signed.remove(0)),
            _ => talk.account(signed),
        }
    });
    talk.close();
    let signed = signed?;
    Ok(Assertion {
        credential_id: &signed.id,
        client_data: &client,
        authenticator_data: &signed.authenticator_data,
        signature: &signed.signature,
        user_handle: Some(&signed.user_id),
        attachment: Some("cross-platform"),
    }
    .to_json())
}

#[cfg(test)]
#[path = "passkeys_linux_tests.rs"]
pub(crate) mod tests;

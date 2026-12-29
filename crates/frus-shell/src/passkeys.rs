// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Passkeys** (feature `passkeys`, milestone 938): creating a passkey for an account and
//! signing in with one, through the system's own sheet (Windows Hello, Android's credential
//! manager, the browser's), which asks for the face, the fingerprint, the PIN or a security
//! key.
//!
//! Both calls take the JSON the server's WebAuthn library makes and answer the JSON it checks,
//! the standard forms every such library speaks:
//!
//! - [`create`] takes `PublicKeyCredentialCreationOptionsJSON` and answers
//!   `RegistrationResponseJSON`;
//! - [`get`] takes `PublicKeyCredentialRequestOptionsJSON` and answers
//!   `AuthenticationResponseJSON`.
//!
//! The binary fields (the challenge, the user's id, the credential ids) are base64url, as in
//! those forms.
//!
//! ```no_run
//! use frus_shell::passkeys::{self, PasskeyError};
//!
//! # async fn f(options_from_server: String) -> Result<(), PasskeyError> {
//! match passkeys::get(&options_from_server).await {
//!     Ok(response) => { /* send `response` to the server, which checks it */ }
//!     Err(PasskeyError::Cancelled) => { /* the person closed the sheet */ }
//!     Err(error) => log::warn!("{error}"),
//! }
//! # Ok(()) }
//! ```
//!
//! | Platform | Through | The origin the server sees |
//! | --- | --- | --- |
//! | Windows | `webauthn.dll`: Windows Hello, security keys, a phone | `https://` and the relying party's id |
//! | Android 14 and later | `CredentialManager` and the person's password manager | `android:apk-key-hash:` and the app's signing key |
//! | Web | `navigator.credentials` | the page's own |
//! | Linux | The desktop portal's credential service where there is one; elsewhere a security key, through `libfido2` | `https://` and the relying party's id |
//! | Older Android, iOS, macOS | [`PasskeyError::Unsupported`] for now | |
//!
//! On Android the relying party's site must name the app in its
//! `/.well-known/assetlinks.json`, or the credential manager refuses.
//!
//! On Windows 11 the sheet stays up until the person closes it: it ignores the options'
//! `timeout`, and the app cannot close it.
//!
//! On Linux the credential service is new and experimental, and few desktops have it. Without
//! it, a notification says what the security key waits for, with a button to cancel, and the
//! key's PIN is asked for with `pinentry`, `zenity` or `kdialog`: it goes through the
//! application's memory for the time of the call, and nowhere else.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

use serde::Deserialize;

/// Why a passkey could not be created or used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasskeyError {
    /// The options are not the JSON WebAuthn expects; the text says what is wrong.
    InvalidOptions(String),
    /// The person closed the sheet, or it timed out. WebAuthn tells the two apart for no one,
    /// so that a page cannot learn whether a passkey exists.
    Cancelled,
    /// A passkey from the options' excluded list is already on this authenticator.
    AlreadyRegistered,
    /// No passkey for this site is available. Only Android, and a security key on Linux, say so;
    /// elsewhere the sheet itself tells the person, and closing it answers
    /// [`PasskeyError::Cancelled`].
    NoCredential,
    /// A passkey sheet of this application is already open.
    Busy,
    /// This platform, or this version of it, has no passkeys.
    Unsupported,
    /// The platform failed; the text says why.
    Failed(String),
}

impl fmt::Display for PasskeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PasskeyError::InvalidOptions(why) => write!(f, "invalid passkey options: {why}"),
            PasskeyError::Cancelled => f.write_str("the passkey sheet was closed"),
            PasskeyError::AlreadyRegistered => {
                f.write_str("a passkey for this account is already on this authenticator")
            }
            PasskeyError::NoCredential => f.write_str("no passkey for this site is available"),
            PasskeyError::Busy => f.write_str("a passkey sheet is already open"),
            PasskeyError::Unsupported => f.write_str("this platform has no passkeys"),
            PasskeyError::Failed(why) => write!(f, "passkey failed: {why}"),
        }
    }
}

impl std::error::Error for PasskeyError {}

/// Whether this platform can create and use passkeys.
pub fn is_supported() -> bool {
    platform::is_supported()
}

/// Creates a passkey from `options` (`PublicKeyCredentialCreationOptionsJSON`) and answers the
/// `RegistrationResponseJSON` for the server to check and keep.
pub async fn create(options: &str) -> Result<String, PasskeyError> {
    CreationOptions::parse(options)?;
    platform::create(options).await
}

/// Signs in with a passkey from `options` (`PublicKeyCredentialRequestOptionsJSON`) and answers
/// the `AuthenticationResponseJSON` for the server to check.
pub async fn get(options: &str) -> Result<String, PasskeyError> {
    RequestOptions::parse(options)?;
    platform::get(options).await
}

/// Base64url bytes in the options' JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bytes(pub Vec<u8>);

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        crate::base64url::decode(&text)
            .map(Bytes)
            .ok_or_else(|| serde::de::Error::custom(format!("{text:?} is not base64url")))
    }
}

/// `PublicKeyCredentialCreationOptionsJSON`, the parts frus reads.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) struct CreationOptions {
    pub rp: RelyingParty,
    pub user: User,
    pub challenge: Bytes,
    pub pub_key_cred_params: Vec<CredentialParameter>,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub exclude_credentials: Vec<CredentialDescriptor>,
    #[serde(default)]
    pub authenticator_selection: Option<AuthenticatorSelection>,
    #[serde(default)]
    pub attestation: Option<String>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) struct RelyingParty {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) struct User {
    pub id: Bytes,
    pub name: String,
    pub display_name: String,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) struct CredentialParameter {
    #[serde(rename = "type")]
    pub kind: String,
    pub alg: i32,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) struct CredentialDescriptor {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: Bytes,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) struct AuthenticatorSelection {
    #[serde(default)]
    pub authenticator_attachment: Option<String>,
    #[serde(default)]
    pub resident_key: Option<String>,
    #[serde(default)]
    pub require_resident_key: bool,
    #[serde(default)]
    pub user_verification: Option<String>,
}

/// `PublicKeyCredentialRequestOptionsJSON`, the parts frus reads.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) struct RequestOptions {
    pub challenge: Bytes,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub rp_id: Option<String>,
    #[serde(default)]
    pub allow_credentials: Vec<CredentialDescriptor>,
    #[serde(default)]
    pub user_verification: Option<String>,
}

fn invalid(error: serde_json::Error) -> PasskeyError {
    PasskeyError::InvalidOptions(error.to_string())
}

impl CreationOptions {
    pub(crate) fn parse(json: &str) -> Result<CreationOptions, PasskeyError> {
        let options: CreationOptions = serde_json::from_str(json).map_err(invalid)?;
        if options.challenge.0.is_empty() {
            return Err(PasskeyError::InvalidOptions(
                "the challenge is empty".into(),
            ));
        }
        if options.user.id.0.is_empty() || options.user.id.0.len() > 64 {
            return Err(PasskeyError::InvalidOptions(
                "the user's id must be 1 to 64 bytes".into(),
            ));
        }
        if !options
            .pub_key_cred_params
            .iter()
            .any(|p| p.kind == "public-key")
        {
            return Err(PasskeyError::InvalidOptions(
                "no public-key algorithm in pubKeyCredParams".into(),
            ));
        }
        Ok(options)
    }
}

impl RequestOptions {
    pub(crate) fn parse(json: &str) -> Result<RequestOptions, PasskeyError> {
        let options: RequestOptions = serde_json::from_str(json).map_err(invalid)?;
        if options.challenge.0.is_empty() {
            return Err(PasskeyError::InvalidOptions(
                "the challenge is empty".into(),
            ));
        }
        Ok(options)
    }
}

/// The client data a native application signs over, as a browser would make it: `kind` is
/// `webauthn.create` or `webauthn.get`, `origin` the relying party's site.
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) fn client_data(kind: &str, challenge: &[u8], origin: &str) -> String {
    serde_json::json!({
        "type": kind,
        "challenge": crate::base64url::encode(challenge),
        "origin": origin,
        "crossOrigin": false,
    })
    .to_string()
}

/// The origin a native application speaks for: the relying party's site.
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) fn origin(rp_id: &str) -> String {
    format!("https://{rp_id}")
}

/// What a native authenticator made for [`create`].
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) struct Registration<'a> {
    pub credential_id: &'a [u8],
    pub client_data: &'a str,
    pub attestation_object: &'a [u8],
    pub authenticator_data: &'a [u8],
    pub transports: Vec<&'static str>,
    pub attachment: Option<&'static str>,
}

impl Registration<'_> {
    /// `RegistrationResponseJSON`.
    #[cfg_attr(
        not(any(windows, all(unix, desktop, not(target_os = "macos")))),
        allow(dead_code)
    )]
    pub(crate) fn to_json(&self) -> String {
        let id = crate::base64url::encode(self.credential_id);
        let mut json = serde_json::json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "response": {
                "clientDataJSON": crate::base64url::encode(self.client_data.as_bytes()),
                "attestationObject": crate::base64url::encode(self.attestation_object),
                "authenticatorData": crate::base64url::encode(self.authenticator_data),
                "transports": self.transports,
            },
            "clientExtensionResults": {},
        });
        if let Some(attachment) = self.attachment {
            json["authenticatorAttachment"] = attachment.into();
        }
        json.to_string()
    }
}

/// What a native authenticator made for [`get`].
#[cfg_attr(
    not(any(windows, all(unix, desktop, not(target_os = "macos")))),
    allow(dead_code)
)]
pub(crate) struct Assertion<'a> {
    pub credential_id: &'a [u8],
    pub client_data: &'a str,
    pub authenticator_data: &'a [u8],
    pub signature: &'a [u8],
    pub user_handle: Option<&'a [u8]>,
    pub attachment: Option<&'static str>,
}

impl Assertion<'_> {
    /// `AuthenticationResponseJSON`.
    #[cfg_attr(
        not(any(windows, all(unix, desktop, not(target_os = "macos")))),
        allow(dead_code)
    )]
    pub(crate) fn to_json(&self) -> String {
        let id = crate::base64url::encode(self.credential_id);
        let mut json = serde_json::json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "response": {
                "clientDataJSON": crate::base64url::encode(self.client_data.as_bytes()),
                "authenticatorData": crate::base64url::encode(self.authenticator_data),
                "signature": crate::base64url::encode(self.signature),
            },
            "clientExtensionResults": {},
        });
        if let Some(handle) = self.user_handle.filter(|h| !h.is_empty()) {
            json["response"]["userHandle"] = crate::base64url::encode(handle).into();
        }
        if let Some(attachment) = self.attachment {
            json["authenticatorAttachment"] = attachment.into();
        }
        json.to_string()
    }
}

/// Where a passkey sheet's outcome waits.
type Answer = Result<String, PasskeyError>;

#[derive(Default)]
#[cfg_attr(not(any(android, desktop, test)), allow(dead_code))]
struct Slot {
    state: Mutex<(Option<Answer>, Option<Waker>)>,
}

#[cfg_attr(not(any(android, desktop, test)), allow(dead_code))]
impl Slot {
    fn answer(&self, answer: Answer) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.0 = Some(answer);
        if let Some(waker) = state.1.take() {
            waker.wake();
        }
    }

    fn poll(&self, waker: &Waker) -> Poll<Answer> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(answer) = state.0.take() {
            return Poll::Ready(answer);
        }
        state.1 = Some(waker.clone());
        Poll::Pending
    }
}

/// The passkey sheet open now, if any.
static OPEN: Mutex<Option<Arc<Slot>>> = Mutex::new(None);

fn open() -> MutexGuard<'static, Option<Arc<Slot>>> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens a sheet with `start`, which hands it to the platform, and waits for its outcome. The
/// sheet holds the slot until the platform answers, even when the wait is dropped: it is still
/// on screen, and its outcome must not reach a later sheet's waiter.
#[cfg_attr(not(any(android, desktop, test)), allow(dead_code))]
pub(crate) async fn waiting(start: impl FnOnce() -> bool) -> Answer {
    let slot = Arc::new(Slot::default());
    {
        let mut open = open();
        if open.is_some() {
            return Err(PasskeyError::Busy);
        }
        *open = Some(slot.clone());
    }
    if !start() {
        let mut open = open();
        if open.as_ref().is_some_and(|open| Arc::ptr_eq(open, &slot)) {
            *open = None;
        }
        return Err(PasskeyError::Failed(
            "the passkey sheet could not be opened".into(),
        ));
    }
    std::future::poll_fn(move |cx| slot.poll(cx.waker())).await
}

/// The platform's outcome for the open sheet. With none open, it is dropped.
#[cfg_attr(not(any(android, desktop, test)), allow(dead_code))]
pub(crate) fn answered(answer: Answer) {
    let slot = open().take();
    match slot {
        Some(slot) => slot.answer(answer),
        None => log::debug!("passkeys: an outcome came with no sheet waiting"),
    }
}

#[cfg(android)]
use crate::android_passkeys as platform;

#[cfg(windows)]
use crate::passkeys_windows as platform;

#[cfg(web)]
use crate::passkeys_web as platform;

#[cfg(all(unix, desktop, not(target_os = "macos")))]
use crate::passkeys_linux as platform;

#[cfg(any(ios, target_os = "macos"))]
mod platform {
    use super::PasskeyError;

    pub(super) fn is_supported() -> bool {
        false
    }

    pub(super) async fn create(_options: &str) -> Result<String, PasskeyError> {
        Err(PasskeyError::Unsupported)
    }

    pub(super) async fn get(_options: &str) -> Result<String, PasskeyError> {
        Err(PasskeyError::Unsupported)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Creation options as a server's library makes them.
    pub(crate) const CREATION: &str = r#"{
        "rp": {"id": "example.com", "name": "Example"},
        "user": {"id": "dXNlci0xMjM", "name": "ada@example.com", "displayName": "Ada"},
        "challenge": "Y2hhbGxlbmdlLWJ5dGVz",
        "pubKeyCredParams": [{"type": "public-key", "alg": -7}, {"type": "public-key", "alg": -257}],
        "timeout": 60000,
        "excludeCredentials": [{"type": "public-key", "id": "AQID", "transports": ["internal"]}],
        "authenticatorSelection": {"residentKey": "required", "userVerification": "preferred"},
        "attestation": "none",
        "extensions": {"credProps": true},
        "hints": ["client-device"]
    }"#;

    pub(crate) const REQUEST: &str = r#"{
        "challenge": "c2lnbi1pbg",
        "timeout": 60000,
        "rpId": "example.com",
        "allowCredentials": [],
        "userVerification": "required"
    }"#;

    #[test]
    fn creation_options_are_read_with_their_bytes() {
        let options = CreationOptions::parse(CREATION).unwrap();
        assert_eq!(options.rp.id.as_deref(), Some("example.com"));
        assert_eq!(options.user.id.0, b"user-123");
        assert_eq!(options.challenge.0, b"challenge-bytes");
        assert_eq!(options.pub_key_cred_params[1].alg, -257);
        assert_eq!(options.exclude_credentials[0].id.0, [1, 2, 3]);
        let selection = options.authenticator_selection.unwrap();
        assert_eq!(selection.resident_key.as_deref(), Some("required"));
    }

    #[test]
    fn request_options_are_read() {
        let options = RequestOptions::parse(REQUEST).unwrap();
        assert_eq!(options.challenge.0, b"sign-in");
        assert_eq!(options.rp_id.as_deref(), Some("example.com"));
        assert!(options.allow_credentials.is_empty());
    }

    #[test]
    fn bad_options_are_refused_before_any_sheet() {
        let refused = |json: &str| {
            matches!(
                CreationOptions::parse(json),
                Err(PasskeyError::InvalidOptions(_))
            )
        };
        assert!(refused("not json"));
        assert!(refused(&CREATION.replace("Y2hhbGxlbmdlLWJ5dGVz", "")));
        assert!(refused(
            &CREATION.replace("Y2hhbGxlbmdlLWJ5dGVz", "not base64!")
        ));
        assert!(refused(&CREATION.replace("dXNlci0xMjM", "")));
        assert!(refused(&CREATION.replace(
            r#"[{"type": "public-key", "alg": -7}, {"type": "public-key", "alg": -257}]"#,
            "[]"
        )));
        assert!(matches!(
            RequestOptions::parse(r#"{"challenge": ""}"#),
            Err(PasskeyError::InvalidOptions(_))
        ));
        let blocked = futures_lite_block_on(create("{}"));
        assert!(matches!(blocked, Err(PasskeyError::InvalidOptions(_))));
    }

    #[test]
    fn client_data_is_what_a_browser_makes() {
        let json: serde_json::Value = serde_json::from_str(&client_data(
            "webauthn.get",
            b"sign-in",
            &origin("example.com"),
        ))
        .unwrap();
        assert_eq!(json["type"], "webauthn.get");
        assert_eq!(json["challenge"], "c2lnbi1pbg");
        assert_eq!(json["origin"], "https://example.com");
        assert_eq!(json["crossOrigin"], false);
    }

    #[test]
    fn a_registration_answers_in_the_standard_json() {
        let json: serde_json::Value = serde_json::from_str(
            &Registration {
                credential_id: &[0xfb, 0xff],
                client_data: "{}",
                attestation_object: &[1],
                authenticator_data: &[2],
                transports: vec!["internal"],
                attachment: Some("platform"),
            }
            .to_json(),
        )
        .unwrap();
        assert_eq!(json["id"], "-_8");
        assert_eq!(json["rawId"], "-_8");
        assert_eq!(json["type"], "public-key");
        assert_eq!(json["authenticatorAttachment"], "platform");
        assert_eq!(json["response"]["clientDataJSON"], "e30");
        assert_eq!(json["response"]["attestationObject"], "AQ");
        assert_eq!(json["response"]["transports"][0], "internal");
        assert!(json["clientExtensionResults"].is_object());
    }

    #[test]
    fn an_assertion_answers_in_the_standard_json() {
        let json: serde_json::Value = serde_json::from_str(
            &Assertion {
                credential_id: &[1],
                client_data: "{}",
                authenticator_data: &[2],
                signature: &[3],
                user_handle: Some(b"user-123"),
                attachment: None,
            }
            .to_json(),
        )
        .unwrap();
        assert_eq!(json["response"]["signature"], "Aw");
        assert_eq!(json["response"]["userHandle"], "dXNlci0xMjM");
        assert!(json.get("authenticatorAttachment").is_none());
        let without: serde_json::Value = serde_json::from_str(
            &Assertion {
                credential_id: &[1],
                client_data: "{}",
                authenticator_data: &[2],
                signature: &[3],
                user_handle: Some(&[]),
                attachment: None,
            }
            .to_json(),
        )
        .unwrap();
        assert!(without["response"].get("userHandle").is_none());
    }

    /// The sheet's slot, as printing's: one at a time, held until the platform answers.
    #[test]
    fn one_sheet_at_a_time_held_until_it_answers() {
        let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let first = std::thread::spawn(|| futures_lite_block_on(waiting(|| true)));
        while open().is_none() {
            std::thread::yield_now();
        }
        assert_eq!(
            futures_lite_block_on(waiting(|| true)),
            Err(PasskeyError::Busy)
        );
        answered(Ok("done".into()));
        assert_eq!(first.join().unwrap(), Ok("done".into()));
        assert_eq!(
            futures_lite_block_on(waiting(|| false)),
            Err(PasskeyError::Failed(
                "the passkey sheet could not be opened".into()
            ))
        );
        assert!(open().is_none(), "a sheet that cannot open lets go");
    }

    static SERIAL: Mutex<()> = Mutex::new(());

    /// A minimal executor: polls `future` on this thread until it is ready.
    pub(crate) fn futures_lite_block_on<F: std::future::Future>(future: F) -> F::Output {
        struct Wake(std::thread::Thread);
        impl std::task::Wake for Wake {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(Wake(std::thread::current())));
        let mut cx = std::task::Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
                return output;
            }
            std::thread::park();
        }
    }
}

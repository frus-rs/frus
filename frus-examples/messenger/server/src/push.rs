//! Reaching a device whose application is closed: Web Push, as browsers and UnifiedPush speak it.
//!
//! A device gives an address, its *subscription*: a URL of a push service (the browser maker's,
//! or the one behind ntfy) and two keys. What is posted there is encrypted for that device alone
//! (RFC 8291), so the push service carries it without reading it, and signed with this server's
//! own key (RFC 8292), the only one the subscription accepts messages from.
//!
//! A real server would keep its key: here it is made at each start, and forgotten like the rest.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{prelude::BASE64_URL_SAFE_NO_PAD as BASE64, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM};
use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use ring::{error::Unspecified, hmac};
use serde::Deserialize;
use serde_json::json;

/// How long the push service keeps a message for a device that is off, in seconds.
const KEPT: u32 = 24 * 60 * 60;
/// The most a push service has to take, with what the encryption adds.
const LARGEST: usize = 4096;

/// What a device gives, as the browser's `PushSubscription` writes itself.
#[derive(Deserialize)]
struct Subscription {
    endpoint: String,
    keys: Keys,
}

#[derive(Deserialize)]
struct Keys {
    p256dh: String,
    auth: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// The device has given this address up: it is to be forgotten.
    Gone,
    /// It is not an address, or the message is too long.
    Invalid,
    /// The push service said no, or did not answer.
    Service(String),
}

impl From<Unspecified> for Failure {
    fn from(_: Unspecified) -> Self {
        Self::Invalid
    }
}

/// Sends to push services, under one key.
pub struct Pusher {
    key: EcdsaKeyPair,
    agent: ureq::Agent,
    random: SystemRandom,
}

impl Default for Pusher {
    fn default() -> Self {
        let random = SystemRandom::new();
        let method = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let key = EcdsaKeyPair::generate_pkcs8(method, &random)
            .ok()
            .and_then(|made| EcdsaKeyPair::from_pkcs8(method, made.as_ref(), &random).ok())
            .expect("a key pair");
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .new_agent();
        Self { key, agent, random }
    }
}

impl Pusher {
    /// The key a device asks its subscription for.
    pub fn public_key(&self) -> String {
        BASE64.encode(self.key.public_key())
    }

    /// Whether `address` is one this server can send to.
    pub fn accepts(address: &str) -> bool {
        serde_json::from_str::<Subscription>(address)
            .is_ok_and(|to| origin(&to.endpoint).is_some() && to.secrets().is_ok())
    }

    /// Sends `text` to the device at `address`.
    ///
    /// The address is a URL a client chose. That is fine among the devices of one network; a
    /// server on the Internet would refuse the ones that lead inside its own.
    pub fn send(&self, address: &str, text: &str) -> Result<(), Failure> {
        let to: Subscription = serde_json::from_str(address).map_err(|_| Failure::Invalid)?;
        let origin = origin(&to.endpoint).ok_or(Failure::Invalid)?;
        let body = self.encrypt(&to, text.as_bytes())?;
        let answer = self
            .agent
            .post(&to.endpoint)
            .header("Authorization", self.authorization(origin)?)
            .header("Content-Encoding", "aes128gcm")
            .header("Content-Type", "application/octet-stream")
            .header("TTL", KEPT.to_string())
            // Worth waking a sleeping phone for.
            .header("Urgency", "high")
            .send(&body[..])
            .map_err(|why| Failure::Service(why.to_string()))?;
        match answer.status().as_u16() {
            200..300 => Ok(()),
            404 | 410 => Err(Failure::Gone),
            code => Err(Failure::Service(format!("it answered {code}"))),
        }
    }

    /// Who sends, signed: good for twelve hours, for this push service only.
    fn authorization(&self, origin: &str) -> Result<String, Failure> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let until = now.map_or(0, |now| now.as_secs()) + 12 * 60 * 60;
        let part = |value: serde_json::Value| BASE64.encode(value.to_string());
        let head = part(json!({ "typ": "JWT", "alg": "ES256" }));
        // `sub` is whom the push service writes to when something is wrong.
        let claims = json!({
            "aud": origin,
            "exp": until,
            "sub": "https://github.com/frus-rs/frus",
        });
        let signed = format!("{head}.{}", part(claims));
        let signature = self.key.sign(&self.random, signed.as_bytes())?;
        let signature = BASE64.encode(signature);
        Ok(format!(
            "vapid t={signed}.{signature}, k={}",
            self.public_key()
        ))
    }

    /// `text` as only `to` can read it: a key agreed on for this message, from which come the one
    /// it is encrypted with and the nonce.
    fn encrypt(&self, to: &Subscription, text: &[u8]) -> Result<Vec<u8>, Failure> {
        let (theirs, auth) = to.secrets()?;
        let mine = EphemeralPrivateKey::generate(&ECDH_P256, &self.random)?;
        let public = mine.compute_public_key()?;
        let mut salt = [0; 16];
        self.random.fill(&mut salt)?;

        let peer = UnparsedPublicKey::new(&ECDH_P256, &theirs);
        let first = agree_ephemeral(mine, &peer, |shared| mac(&auth, &[shared]))?;
        let input = mac(
            &first,
            &[b"WebPush: info\0", &theirs, public.as_ref(), &[1]],
        );
        let secret = mac(&salt, &[&input]);
        let key = mac(&secret, &[b"Content-Encoding: aes128gcm\0", &[1]]);
        let nonce = mac(&secret, &[b"Content-Encoding: nonce\0", &[1]]);

        // The salt, the size of the one record there is, and the public key made for it.
        let mut body = salt.to_vec();
        body.extend((LARGEST as u32).to_be_bytes());
        body.push(public.as_ref().len() as u8);
        body.extend(public.as_ref());

        let mut record = text.to_vec();
        record.push(2); // the last record
        let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key[..16])?);
        let nonce = Nonce::try_assume_unique_for_key(&nonce[..12])?;
        key.seal_in_place_append_tag(nonce, Aad::empty(), &mut record)?;
        body.extend(record);
        match body.len() <= LARGEST {
            true => Ok(body),
            false => Err(Failure::Invalid),
        }
    }
}

impl Subscription {
    /// The device's public key and its secret.
    fn secrets(&self) -> Result<(Vec<u8>, Vec<u8>), Failure> {
        let read = |text: &str| BASE64.decode(text.trim_end_matches('='));
        match (read(&self.keys.p256dh), read(&self.keys.auth)) {
            (Ok(key), Ok(auth)) if key.len() == 65 && auth.len() == 16 => Ok((key, auth)),
            _ => Err(Failure::Invalid),
        }
    }
}

fn mac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    let mut context = hmac::Context::with_key(&key);
    for part in parts {
        context.update(part);
    }
    let mut made = [0; 32];
    made.copy_from_slice(context.sign().as_ref());
    made
}

/// `https://push.example.com` of `https://push.example.com/abc`. Plain HTTP too: a push service
/// of one's own may be on the same network.
fn origin(url: &str) -> Option<&str> {
    let start = ["https://", "http://"]
        .iter()
        .find(|scheme| url.starts_with(**scheme))?
        .len();
    let host = url[start..].split(['/', '?', '#']).next()?;
    let plain = !host.is_empty() && !host.contains('@');
    plain.then(|| &url[..start + host.len()])
}

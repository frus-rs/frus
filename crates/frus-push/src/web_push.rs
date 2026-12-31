// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Web Push's encryption (RFC 8291, over RFC 8188's `aes128gcm`), the receiver's side: only the
//! device can read what the push server carries.

use aes_gcm::aead::Aead;
use aes_gcm::{Aes128Gcm, KeyInit, Nonce};
use hkdf::Hkdf;
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use sha2::Sha256;

const POINT: usize = 65;
const TAG: usize = 16;
/// The salt, the size of a record, and how long the sender's key is.
const HEAD: usize = 21;

/// Whether `body` has the shape of an encrypted message.
#[cfg(windows)]
pub(crate) fn looks_sealed(body: &[u8]) -> bool {
    body.len() > HEAD + POINT + TAG && usize::from(body[HEAD - 1]) == POINT
}

/// What the device keeps: its key, and the secret it shares with those who write to it.
#[derive(Clone)]
pub(crate) struct Keys {
    pub own: [u8; 32],
    pub auth: [u8; 16],
}

impl Keys {
    pub fn new() -> Option<Self> {
        let mut auth = [0; 16];
        getrandom::fill(&mut auth).ok()?;
        loop {
            let mut own = [0; 32];
            getrandom::fill(&mut own).ok()?;
            // Nearly every number is a key.
            if SecretKey::from_slice(&own).is_ok() {
                return Some(Self { own, auth });
            }
        }
    }

    fn secret(&self) -> Option<SecretKey> {
        SecretKey::from_slice(&self.own).ok()
    }

    /// The public key as the sender takes it: an uncompressed point.
    pub fn point(&self) -> Option<Vec<u8>> {
        let point = self.secret()?.public_key().to_sec1_point(false);
        Some(point.as_bytes().to_vec())
    }

    /// The text of `body`; `None` when it was not written for this device, or was changed.
    pub fn open(&self, body: &[u8]) -> Option<Vec<u8>> {
        let sender = body.get(HEAD..HEAD + POINT)?;
        if usize::from(body[HEAD - 1]) != POINT {
            return None;
        }
        let size = u32::from_be_bytes(body[16..20].try_into().ok()?) as usize;
        let record = &body[HEAD + POINT..];
        // Web Push has one record.
        if record.len() <= TAG || record.len() > size {
            return None;
        }
        let theirs = PublicKey::from_sec1_bytes(sender).ok()?;
        let secret = self.secret()?;
        let shared = p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), theirs.as_affine());

        let info = [b"WebPush: info\0", &self.point()?[..], sender].concat();
        let mut mixed = [0; 32];
        Hkdf::<Sha256>::new(Some(&self.auth), shared.raw_secret_bytes())
            .expand(&info, &mut mixed)
            .ok()?;
        let from = Hkdf::<Sha256>::new(Some(&body[..16]), &mixed);
        let (mut key, mut nonce) = ([0; 16], [0; 12]);
        from.expand(b"Content-Encoding: aes128gcm\0", &mut key)
            .ok()?;
        from.expand(b"Content-Encoding: nonce\0", &mut nonce).ok()?;
        let mut text = Aes128Gcm::new(&key.into())
            .decrypt(&Nonce::from(nonce), record)
            .ok()?;
        // The text ends with a 2, then any number of zeros.
        while text.last() == Some(&0) {
            text.pop();
        }
        (text.pop()? == 2).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{prelude::BASE64_URL_SAFE_NO_PAD as BASE64, Engine};

    fn b(text: &str) -> Vec<u8> {
        BASE64.decode(text).unwrap()
    }

    /// The example of RFC 8291, appendix A.
    #[test]
    fn a_message_is_read_by_its_device_alone() {
        let keys = Keys {
            own: b("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94")
                .try_into()
                .unwrap(),
            auth: b("BTBZMqHH6r4Tts7J_aSIgg").try_into().unwrap(),
        };
        assert_eq!(
            keys.point().unwrap(),
            b("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4")
        );
        let body = b("DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN");
        assert_eq!(
            keys.open(&body).unwrap(),
            b"When I grow up, I want to be a watermelon"
        );

        let mut changed = body.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(keys.open(&changed).is_none());
        let mut off_the_curve = body.clone();
        off_the_curve[85] ^= 1;
        assert!(keys.open(&off_the_curve).is_none());
        assert!(keys.open(&body[..60]).is_none());
        assert!(keys.open(&body[..100]).is_none());
        assert!(keys.open(b"hello").is_none());
        assert!(Keys::new().unwrap().open(&body).is_none());
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Key attestation** (feature `attestation`, milestone 943): a signing key made in the
//! device's secure hardware, and the certificate chain in which the hardware vouches for it, so
//! that a server can trust that requests signed with it come from this installation on a real
//! device.
//!
//! The server sends a fresh random challenge; [`DeviceKey::attest`] makes the key with that
//! challenge sealed into its certificate and answers the chain. The server checks the chain up
//! to the platform's attestation root, finds its challenge in the leaf's attestation extension,
//! reads there what the hardware says about the key, the application and the device (the
//! security level, the package and its signing certificate, the verified boot state), and keeps
//! the leaf's public key. From then on [`DeviceKey::sign`] signs what the application sends, and
//! the server checks each signature with that key.
//!
//! ```no_run
//! use frus_shell::attestation::{AttestationError, DeviceKey};
//!
//! # async fn f(challenge_from_server: Vec<u8>) -> Result<(), AttestationError> {
//! let key = DeviceKey::new("session");
//! let attested = key.attest(&challenge_from_server).await?;
//! // Send `attested.certificates` (DER, the key's own first) to the server, which checks them.
//! let signature = key.sign(b"a request body").await?;
//! # Ok(()) }
//! ```
//!
//! | Platform | Through | The key |
//! | --- | --- | --- |
//! | Android 7 and later | the Android Keystore's key attestation | ECDSA P-256 with SHA-256, in the TEE or StrongBox |
//! | Windows, macOS, Linux, iOS, the Web | [`AttestationError::Unsupported`] for now | |
//!
//! **Everything about trust is decided on the server.** What [`Attestation::security_level`]
//! says comes from the device and is there for the application's own use (to show a warning,
//! to log); a modified device can say anything to its own application. Only the certificate
//! chain, checked against the platform's root, is evidence.

use std::fmt;

/// Why a key could not be made, attested or used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttestationError {
    /// The challenge is empty. Attestation without the server's fresh challenge proves nothing:
    /// an old chain could be replayed.
    EmptyChallenge,
    /// No key of this name: it was never attested, or was deleted.
    NoKey,
    /// A StrongBox key was asked for and this device has no StrongBox.
    StrongBoxUnavailable,
    /// This platform, or this version of it, cannot attest keys.
    Unsupported,
    /// The platform failed; the text says why.
    Failed(String),
}

impl fmt::Display for AttestationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AttestationError::EmptyChallenge => f.write_str("the attestation challenge is empty"),
            AttestationError::NoKey => f.write_str("no device key of this name"),
            AttestationError::StrongBoxUnavailable => f.write_str("this device has no StrongBox"),
            AttestationError::Unsupported => f.write_str("this platform cannot attest keys"),
            AttestationError::Failed(why) => write!(f, "key attestation failed: {why}"),
        }
    }
}

impl std::error::Error for AttestationError {}

/// Where the device says the key lives. The server reads the same from the attestation
/// extension, which is the part to trust.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SecurityLevel {
    /// A separate secure chip, StrongBox on Android.
    StrongBox,
    /// The processor's trusted execution environment.
    TrustedEnvironment,
    /// Secure hardware the platform does not say more about.
    SecureHardware,
    /// Software only: the key can be read by whoever controls the operating system.
    Software,
    /// The platform did not say.
    Unknown,
}

/// A made and attested key: its certificate chain and where it lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attestation {
    /// The chain, each certificate DER-encoded: the key's own first, the root last. The first
    /// holds the public key and the attestation extension with the challenge.
    pub certificates: Vec<Vec<u8>>,
    /// Where the device says the key lives.
    pub security_level: SecurityLevel,
}

/// A signing key kept by the device under a name of the application's choice. Making it again
/// with [`DeviceKey::attest`] replaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceKey {
    name: String,
    strongbox: bool,
}

/// The prefix of the platform's name for a key, so that the application's own keys and the
/// secure store's never collide with these.
const PREFIX: &str = "frus.device-key.";

impl DeviceKey {
    /// The key named `name`. Nothing is made until [`DeviceKey::attest`].
    pub fn new(name: impl Into<String>) -> DeviceKey {
        DeviceKey {
            name: name.into(),
            strongbox: false,
        }
    }

    /// Asks for the key to be made in a separate secure chip (StrongBox on Android 9 and
    /// later). Where there is none, [`DeviceKey::attest`] answers
    /// [`AttestationError::StrongBoxUnavailable`] and the application can ask again without.
    pub fn strongbox(mut self, strongbox: bool) -> DeviceKey {
        self.strongbox = strongbox;
        self
    }

    /// The key's name, as given.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The platform's name for the key.
    pub(crate) fn alias(&self) -> String {
        format!("{PREFIX}{}", self.name)
    }

    /// Makes the key, replacing any of the same name, with `challenge` sealed into its
    /// certificate, and answers the chain for the server to check.
    pub async fn attest(&self, challenge: &[u8]) -> Result<Attestation, AttestationError> {
        if challenge.is_empty() {
            return Err(AttestationError::EmptyChallenge);
        }
        platform::attest(self.alias(), challenge.to_vec(), self.strongbox).await
    }

    /// Signs `data` with the key: ECDSA over SHA-256, the signature DER-encoded as X9.62 says,
    /// which is what a server's crypto library checks.
    pub async fn sign(&self, data: &[u8]) -> Result<Vec<u8>, AttestationError> {
        platform::sign(self.alias(), data.to_vec()).await
    }

    /// Whether the key exists.
    pub async fn exists(&self) -> Result<bool, AttestationError> {
        platform::exists(self.alias()).await
    }

    /// Deletes the key. Deleting one that does not exist is not an error.
    pub async fn delete(&self) -> Result<(), AttestationError> {
        platform::delete(self.alias()).await
    }
}

/// Whether this platform can attest keys.
pub fn is_supported() -> bool {
    platform::is_supported()
}

/// What Android's `KeyInfo.getSecurityLevel()` (Android 12 and later) or, before it,
/// `isInsideSecureHardware()` answer.
#[cfg_attr(not(any(android, test)), allow(dead_code))]
pub(crate) fn android_security_level(
    level: Option<i32>,
    inside_secure_hardware: bool,
) -> SecurityLevel {
    match level {
        // KeyProperties.SECURITY_LEVEL_STRONGBOX, _TRUSTED_ENVIRONMENT, _SOFTWARE,
        // _UNKNOWN_SECURE, _UNKNOWN.
        Some(2) => SecurityLevel::StrongBox,
        Some(1) => SecurityLevel::TrustedEnvironment,
        Some(0) => SecurityLevel::Software,
        Some(-1) => SecurityLevel::SecureHardware,
        Some(_) => SecurityLevel::Unknown,
        None if inside_secure_hardware => SecurityLevel::SecureHardware,
        None => SecurityLevel::Software,
    }
}

#[cfg(android)]
use crate::android_attestation as platform;

#[cfg(not(android))]
mod platform {
    use super::{Attestation, AttestationError};

    pub(super) fn is_supported() -> bool {
        false
    }

    pub(super) async fn attest(
        _alias: String,
        _challenge: Vec<u8>,
        _strongbox: bool,
    ) -> Result<Attestation, AttestationError> {
        Err(AttestationError::Unsupported)
    }

    pub(super) async fn sign(_alias: String, _data: Vec<u8>) -> Result<Vec<u8>, AttestationError> {
        Err(AttestationError::Unsupported)
    }

    pub(super) async fn exists(_alias: String) -> Result<bool, AttestationError> {
        Err(AttestationError::Unsupported)
    }

    pub(super) async fn delete(_alias: String) -> Result<(), AttestationError> {
        Err(AttestationError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block<T>(future: impl std::future::Future<Output = T>) -> T {
        futures_lite::future::block_on(future)
    }

    #[test]
    fn an_empty_challenge_is_refused_before_the_platform() {
        let key = DeviceKey::new("session");
        assert_eq!(
            block(key.attest(&[])),
            Err(AttestationError::EmptyChallenge)
        );
    }

    #[test]
    fn keys_live_under_frus_own_prefix() {
        let key = DeviceKey::new("session").strongbox(true);
        assert_eq!(key.name(), "session");
        assert_eq!(key.alias(), "frus.device-key.session");
        assert_ne!(key.alias(), "frus.secure-store");
    }

    #[test]
    fn android_levels_map_to_where_the_key_lives() {
        assert_eq!(
            android_security_level(Some(2), true),
            SecurityLevel::StrongBox
        );
        assert_eq!(
            android_security_level(Some(1), true),
            SecurityLevel::TrustedEnvironment
        );
        assert_eq!(
            android_security_level(Some(0), false),
            SecurityLevel::Software
        );
        assert_eq!(
            android_security_level(Some(-1), true),
            SecurityLevel::SecureHardware
        );
        assert_eq!(
            android_security_level(Some(-2), false),
            SecurityLevel::Unknown
        );
        // Before Android 12 only "inside secure hardware or not" is known.
        assert_eq!(
            android_security_level(None, true),
            SecurityLevel::SecureHardware
        );
        assert_eq!(android_security_level(None, false), SecurityLevel::Software);
    }

    #[cfg(not(android))]
    #[test]
    fn elsewhere_every_call_answers_unsupported() {
        let key = DeviceKey::new("session");
        assert!(!is_supported());
        assert_eq!(
            block(key.attest(b"nonce")),
            Err(AttestationError::Unsupported)
        );
        assert_eq!(block(key.sign(b"data")), Err(AttestationError::Unsupported));
        assert_eq!(block(key.exists()), Err(AttestationError::Unsupported));
        assert_eq!(block(key.delete()), Err(AttestationError::Unsupported));
    }
}

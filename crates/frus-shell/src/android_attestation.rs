// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Key attestation on Android** (feature `attestation`, milestone 943): an ECDSA P-256 key made
//! in the Android Keystore with `KeyGenParameterSpec.Builder.setAttestationChallenge` (Android
//! 7), in StrongBox when asked (Android 9), and the certificate chain the Keystore gives for it.
//!
//! Every call is public platform API reached over JNI from a blocking pool's thread: no dex, no
//! bridge class. Making a key in StrongBox takes seconds on some phones, which is why every
//! call is a future. **Every failed JNI call clears its exception**: one left pending takes the
//! process down on the next, unrelated call.

use jni::objects::{JByteArray, JObject, JObjectArray, JValue};
use jni::JNIEnv;

use crate::attestation::{android_security_level, Attestation, AttestationError};

/// `KeyProperties.PURPOSE_SIGN | PURPOSE_VERIFY`.
const PURPOSES: i32 = 4 | 8;
/// The Android versions that brought key attestation, StrongBox, and `KeyInfo.getSecurityLevel`.
const ATTESTATION_SDK: i32 = 24;
const STRONGBOX_SDK: i32 = 28;
const SECURITY_LEVEL_SDK: i32 = 31;

const BUILDER: &str = "android/security/keystore/KeyGenParameterSpec$Builder";
const RETURNS: &str = "Landroid/security/keystore/KeyGenParameterSpec$Builder;";

pub(crate) fn is_supported() -> bool {
    crate::storage::android::vm().is_some() && sdk_or_zero() >= ATTESTATION_SDK
}

fn sdk_or_zero() -> i32 {
    with_env(sdk).unwrap_or(0)
}

fn sdk(env: &mut JNIEnv) -> Result<i32, jni::errors::Error> {
    env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
        .i()
}

pub(crate) async fn attest(
    alias: String,
    challenge: Vec<u8>,
    strongbox: bool,
) -> Result<Attestation, AttestationError> {
    blocking::unblock(move || {
        let sdk = with_env(sdk)?;
        if sdk < ATTESTATION_SDK {
            return Err(AttestationError::Unsupported);
        }
        if strongbox && sdk < STRONGBOX_SDK {
            return Err(AttestationError::StrongBoxUnavailable);
        }
        let made = with_env(|env| make(env, &alias, &challenge, strongbox, sdk));
        if made.is_ok() {
            log::info!(
                "attestation: made a device key{}",
                if strongbox { " in StrongBox" } else { "" }
            );
        }
        made
    })
    .await
}

pub(crate) async fn sign(alias: String, data: Vec<u8>) -> Result<Vec<u8>, AttestationError> {
    blocking::unblock(move || {
        with_env(|env| -> Result<Option<Vec<u8>>, jni::errors::Error> {
            let store = store(env)?;
            let Some(key) = private_key(env, &store, &alias)? else {
                return Ok(None);
            };
            let algorithm = env.new_string("SHA256withECDSA")?;
            let signature = env
                .call_static_method(
                    "java/security/Signature",
                    "getInstance",
                    "(Ljava/lang/String;)Ljava/security/Signature;",
                    &[JValue::Object(&algorithm)],
                )?
                .l()?;
            env.call_method(
                &signature,
                "initSign",
                "(Ljava/security/PrivateKey;)V",
                &[JValue::Object(&key)],
            )?;
            let data = env.byte_array_from_slice(&data)?;
            env.call_method(&signature, "update", "([B)V", &[JValue::Object(&data)])?;
            let signed: JByteArray = env
                .call_method(&signature, "sign", "()[B", &[])?
                .l()?
                .into();
            env.convert_byte_array(signed).map(Some)
        })?
        .ok_or(AttestationError::NoKey)
    })
    .await
}

pub(crate) async fn exists(alias: String) -> Result<bool, AttestationError> {
    blocking::unblock(move || {
        with_env(|env| {
            let store = store(env)?;
            contains(env, &store, &alias)
        })
    })
    .await
}

pub(crate) async fn delete(alias: String) -> Result<(), AttestationError> {
    blocking::unblock(move || {
        with_env(|env| {
            let store = store(env)?;
            if contains(env, &store, &alias)? {
                let alias = env.new_string(&alias)?;
                env.call_method(
                    &store,
                    "deleteEntry",
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&alias)],
                )?;
            }
            Ok(())
        })
    })
    .await
}

/// Runs `work` with this thread's JNI environment in a local frame of its own, clearing any
/// exception it leaves behind and turning it into the error.
fn with_env<T>(
    work: impl FnOnce(&mut JNIEnv) -> Result<T, jni::errors::Error>,
) -> Result<T, AttestationError> {
    let vm = crate::storage::android::vm()
        .ok_or_else(|| AttestationError::Failed("no Java VM yet".into()))?;
    let mut env = vm
        .attach_current_thread_permanently()
        .map_err(|err| AttestationError::Failed(err.to_string()))?;
    match env.with_local_frame(64, |env| work(env)) {
        Ok(value) => Ok(value),
        Err(err) => Err(thrown(&mut env, err)),
    }
}

/// The pending exception, cleared, as an error: StrongBox's absence by its class, anything else
/// by its text.
fn thrown(env: &mut JNIEnv, err: jni::errors::Error) -> AttestationError {
    let mut why = err.to_string();
    if env.exception_check().unwrap_or(false) {
        if let Ok(exception) = env.exception_occurred() {
            let _ = env.exception_clear();
            // Thrown as is, or as the cause of the generator's own exception.
            let cause = env
                .call_method(&exception, "getCause", "()Ljava/lang/Throwable;", &[])
                .and_then(|v| v.l())
                .unwrap_or_else(|_| JObject::null());
            let _ = env.exception_clear();
            let strongbox = [&exception as &JObject, &cause].iter().any(|thrown| {
                !thrown.is_null()
                    && env
                        .is_instance_of(
                            *thrown,
                            "android/security/keystore/StrongBoxUnavailableException",
                        )
                        .unwrap_or(false)
            });
            let _ = env.exception_clear();
            if strongbox {
                return AttestationError::StrongBoxUnavailable;
            }
            if let Ok(text) = env
                .call_method(&exception, "toString", "()Ljava/lang/String;", &[])
                .and_then(|v| v.l())
            {
                if let Ok(text) = env.get_string(&text.into()) {
                    why = text.into();
                }
            }
        }
        let _ = env.exception_clear();
    }
    AttestationError::Failed(format!("the Android Keystore: {why}"))
}

fn store<'a>(env: &mut JNIEnv<'a>) -> Result<JObject<'a>, jni::errors::Error> {
    let kind = env.new_string("AndroidKeyStore")?;
    let store = env
        .call_static_method(
            "java/security/KeyStore",
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/KeyStore;",
            &[JValue::Object(&kind)],
        )?
        .l()?;
    env.call_method(
        &store,
        "load",
        "(Ljava/security/KeyStore$LoadStoreParameter;)V",
        &[JValue::Object(&JObject::null())],
    )?;
    Ok(store)
}

fn contains(env: &mut JNIEnv, store: &JObject, alias: &str) -> Result<bool, jni::errors::Error> {
    let alias = env.new_string(alias)?;
    env.call_method(
        store,
        "containsAlias",
        "(Ljava/lang/String;)Z",
        &[JValue::Object(&alias)],
    )?
    .z()
}

/// The key's private half (a handle; the key itself never leaves the Keystore), or `None`.
fn private_key<'a>(
    env: &mut JNIEnv<'a>,
    store: &JObject,
    alias: &str,
) -> Result<Option<JObject<'a>>, jni::errors::Error> {
    let alias = env.new_string(alias)?;
    let key = env
        .call_method(
            store,
            "getKey",
            "(Ljava/lang/String;[C)Ljava/security/Key;",
            &[JValue::Object(&alias), JValue::Object(&JObject::null())],
        )?
        .l()?;
    Ok((!key.is_null()).then_some(key))
}

/// Makes the key under `alias`, replacing any, and reads back its chain and where it lives.
fn make(
    env: &mut JNIEnv,
    alias: &str,
    challenge: &[u8],
    strongbox: bool,
    sdk: i32,
) -> Result<Attestation, jni::errors::Error> {
    let store = store(env)?;
    let name = env.new_string(alias)?;
    if contains(env, &store, alias)? {
        env.call_method(
            &store,
            "deleteEntry",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&name)],
        )?;
    }

    let builder = env.new_object(
        BUILDER,
        "(Ljava/lang/String;I)V",
        &[JValue::Object(&name), JValue::Int(PURPOSES)],
    )?;
    let curve = env.new_string("secp256r1")?;
    let curve = env.new_object(
        "java/security/spec/ECGenParameterSpec",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&curve)],
    )?;
    env.call_method(
        &builder,
        "setAlgorithmParameterSpec",
        format!("(Ljava/security/spec/AlgorithmParameterSpec;){RETURNS}"),
        &[JValue::Object(&curve)],
    )?;
    let digests = env.new_object_array(1, "java/lang/String", JObject::null())?;
    let sha256 = env.new_string("SHA-256")?;
    env.set_object_array_element(&digests, 0, sha256)?;
    env.call_method(
        &builder,
        "setDigests",
        format!("([Ljava/lang/String;){RETURNS}"),
        &[JValue::Object(&digests)],
    )?;
    let challenge = env.byte_array_from_slice(challenge)?;
    env.call_method(
        &builder,
        "setAttestationChallenge",
        format!("([B){RETURNS}"),
        &[JValue::Object(&challenge)],
    )?;
    if strongbox {
        env.call_method(
            &builder,
            "setIsStrongBoxBacked",
            format!("(Z){RETURNS}"),
            &[JValue::Bool(1)],
        )?;
    }
    let spec = env
        .call_method(
            &builder,
            "build",
            "()Landroid/security/keystore/KeyGenParameterSpec;",
            &[],
        )?
        .l()?;

    let ec = env.new_string("EC")?;
    let provider = env.new_string("AndroidKeyStore")?;
    let generator = env
        .call_static_method(
            "java/security/KeyPairGenerator",
            "getInstance",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/security/KeyPairGenerator;",
            &[JValue::Object(&ec), JValue::Object(&provider)],
        )?
        .l()?;
    env.call_method(
        &generator,
        "initialize",
        "(Ljava/security/spec/AlgorithmParameterSpec;)V",
        &[JValue::Object(&spec)],
    )?;
    let pair = env
        .call_method(
            &generator,
            "generateKeyPair",
            "()Ljava/security/KeyPair;",
            &[],
        )?
        .l()?;

    let chain: JObjectArray = env
        .call_method(
            &store,
            "getCertificateChain",
            "(Ljava/lang/String;)[Ljava/security/cert/Certificate;",
            &[JValue::Object(&name)],
        )?
        .l()?
        .into();
    let mut certificates = Vec::new();
    if !chain.is_null() {
        for at in 0..env.get_array_length(&chain)? {
            let certificate = env.get_object_array_element(&chain, at)?;
            let encoded: JByteArray = env
                .call_method(&certificate, "getEncoded", "()[B", &[])?
                .l()?
                .into();
            certificates.push(env.convert_byte_array(&encoded)?);
            env.delete_local_ref(encoded)?;
            env.delete_local_ref(certificate)?;
        }
    }

    let private = env
        .call_method(&pair, "getPrivate", "()Ljava/security/PrivateKey;", &[])?
        .l()?;
    // Where the key lives is a convenience; failing to read it must not lose the chain.
    let security_level = match key_info(env, &private, &provider, sdk) {
        Ok((level, inside)) => android_security_level(level, inside),
        Err(err) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            log::debug!("attestation: no KeyInfo ({err})");
            crate::attestation::SecurityLevel::Unknown
        }
    };
    Ok(Attestation {
        certificates,
        security_level,
    })
}

/// `KeyInfo`'s security level (Android 12) and whether the key is in secure hardware.
fn key_info(
    env: &mut JNIEnv,
    private: &JObject,
    provider: &JObject,
    sdk: i32,
) -> Result<(Option<i32>, bool), jni::errors::Error> {
    let algorithm = env
        .call_method(private, "getAlgorithm", "()Ljava/lang/String;", &[])?
        .l()?;
    let factory = env
        .call_static_method(
            "java/security/KeyFactory",
            "getInstance",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/security/KeyFactory;",
            &[JValue::Object(&algorithm), JValue::Object(provider)],
        )?
        .l()?;
    let class = env.find_class("android/security/keystore/KeyInfo")?;
    let info = env
        .call_method(
            &factory,
            "getKeySpec",
            "(Ljava/security/Key;Ljava/lang/Class;)Ljava/security/spec/KeySpec;",
            &[JValue::Object(private), JValue::Object(&class)],
        )?
        .l()?;
    let level = if sdk >= SECURITY_LEVEL_SDK {
        Some(
            env.call_method(&info, "getSecurityLevel", "()I", &[])?
                .i()?,
        )
    } else {
        None
    };
    let inside = env
        .call_method(&info, "isInsideSecureHardware", "()Z", &[])?
        .z()?;
    Ok((level, inside))
}

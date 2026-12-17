// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The system's trust store on Android** (milestone 899): asks the platform whether a
//! server's certificate chain leads to a certificate it trusts.
//!
//! `FrusTrust.check` in the bundled dex hands the chain to the platform's default trust
//! manager (`X509TrustManagerExtensions.checkServerTrusted`), which applies what a native
//! client applies: the system's certificates, the ones the person installed when the
//! application's network security configuration accepts them, and that configuration's
//! per-domain rules. Only the chain is judged there; the host name and the handshake's
//! signatures stay with rustls (see `dio::tls`).
//!
//! Called from the network threads, each attached to the JVM once. Best-effort like the
//! other bridges: a failed call is [`Verdict::Unavailable`], and the caller falls back to
//! the bundled roots rather than refusing every connection.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JValue};
use jni::{JNIEnv, JavaVM};

struct Handle {
    vm: JavaVM,
    class: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRef are shareable across threads, per the JNI contract.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

static HANDLE: OnceLock<Handle> = OnceLock::new();

/// The platform's verdict on a chain: `FrusTrust`'s constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The chain leads to a certificate the system trusts.
    Trusted,
    /// It leads nowhere the system trusts.
    UnknownIssuer,
    /// A certificate in it has expired.
    Expired,
    /// A certificate in it is not valid yet.
    NotValidYet,
    /// A certificate could not be read.
    BadEncoding,
    /// The platform could not be asked: no bridge (a run without an activity), or the call
    /// failed.
    Unavailable,
}

impl Verdict {
    fn from_code(code: i32) -> Self {
        match code {
            0 => Verdict::Trusted,
            1 => Verdict::UnknownIssuer,
            2 => Verdict::Expired,
            3 => Verdict::NotValidYet,
            4 => Verdict::BadEncoding,
            _ => Verdict::Unavailable,
        }
    }
}

/// Loads `FrusTrust` from the bundled dex, through the loader the input bridge made. A
/// failure costs only the system store: the bundled roots are used instead.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject) {
    let loaded = (|| -> Result<Handle, jni::errors::Error> {
        let name = env.new_string("dev.frus.input.FrusTrust")?;
        let class = env
            .call_method(
                loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        Ok(Handle {
            vm: env.get_java_vm()?,
            class: env.new_global_ref(&class)?,
        })
    })();
    match loaded {
        Ok(handle) => {
            let _ = HANDLE.set(handle);
        }
        Err(err) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            log::warn!("system trust store unavailable ({err}) — the bundled roots are used");
        }
    }
}

/// Asks the platform about `chain` (DER, the server's own certificate first) for `host`.
pub(crate) fn check(chain: &[&[u8]], host: &str) -> Verdict {
    let Some(handle) = HANDLE.get() else {
        return Verdict::Unavailable;
    };
    let Ok(mut env) = handle.vm.attach_current_thread_permanently() else {
        return Verdict::Unavailable;
    };
    // A frame of its own: the thread stays attached, and its local references would
    // otherwise pile up for as long as it lives.
    let asked = env.with_local_frame(chain.len() as i32 + 8, |env| {
        let array = env.new_object_array(chain.len() as i32, "[B", JObject::null())?;
        for (i, der) in chain.iter().enumerate() {
            let bytes = env.byte_array_from_slice(der)?;
            env.set_object_array_element(&array, i as i32, bytes)?;
        }
        let host = env.new_string(host)?;
        let class: &JClass = handle.class.as_obj().into();
        env.call_static_method(
            class,
            "check",
            "([[BLjava/lang/String;)I",
            &[JValue::Object(&array), JValue::Object(&host)],
        )?
        .i()
    });
    match asked {
        Ok(code) => Verdict::from_code(code),
        Err(err) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            log::warn!("system trust store: check failed ({err})");
            Verdict::Unavailable
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_code_is_its_verdict() {
        assert_eq!(Verdict::from_code(0), Verdict::Trusted);
        assert_eq!(Verdict::from_code(1), Verdict::UnknownIssuer);
        assert_eq!(Verdict::from_code(2), Verdict::Expired);
        assert_eq!(Verdict::from_code(3), Verdict::NotValidYet);
        assert_eq!(Verdict::from_code(4), Verdict::BadEncoding);
        assert_eq!(Verdict::from_code(5), Verdict::Unavailable);
        assert_eq!(Verdict::from_code(-1), Verdict::Unavailable);
    }
}

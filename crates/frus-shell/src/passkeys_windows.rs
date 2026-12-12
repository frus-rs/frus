// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Passkeys on Windows** (milestone 938): `webauthn.dll`, the API browsers on Windows use. Its
//! sheet offers Windows Hello (face, fingerprint, PIN), a security key, or a phone.
//!
//! A browser makes the client data; outside one, frus makes it, with the relying party's site
//! as the origin. Each call blocks until the sheet closes, so it runs on a thread of its own.

use windows_sys::core::{HRESULT, PCWSTR};
use windows_sys::Win32::Foundation::{HWND, NTE_USER_CANCELLED};
use windows_sys::Win32::Networking::WindowsWebServices::*;
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::passkeys::{
    self, client_data, origin, Assertion, CreationOptions, CredentialDescriptor, PasskeyError,
    Registration, RequestOptions,
};

pub(crate) fn is_supported() -> bool {
    // SAFETY: a plain query.
    unsafe { WebAuthNGetApiVersionNumber() >= WEBAUTHN_API_VERSION_1 }
}

pub(crate) async fn create(options: &str) -> Result<String, PasskeyError> {
    let options = options.to_owned();
    passkeys::waiting(move || {
        std::thread::Builder::new()
            .name("frus-passkey".into())
            .spawn(move || passkeys::answered(make_credential(&options)))
            .is_ok()
    })
    .await
}

pub(crate) async fn get(options: &str) -> Result<String, PasskeyError> {
    let options = options.to_owned();
    passkeys::waiting(move || {
        std::thread::Builder::new()
            .name("frus-passkey".into())
            .spawn(move || passkeys::answered(get_assertion(&options)))
            .is_ok()
    })
    .await
}

// No cancellation from the app: on Windows 11 (API 9), `WebAuthNCancelCurrentOperation`
// answers S_OK yet leaves the sheet up, before it shows or after, and the sheet ignores the
// options' timeout too. Only the person closes it, which answers `Cancelled`.

/// The structures' versions this Windows takes, for `webauthn.dll`'s API version:
/// (make-credential options, get-assertion options).
pub(crate) fn option_versions(api: u32) -> (u32, u32) {
    match api {
        7.. => (7, 7),
        6 => (6, 6),
        4 | 5 => (5, 6),
        3 => (4, 5),
        _ => (3, 4),
    }
}

pub(crate) fn attachment(value: Option<&str>) -> u32 {
    match value {
        Some("platform") => WEBAUTHN_AUTHENTICATOR_ATTACHMENT_PLATFORM,
        Some("cross-platform") => WEBAUTHN_AUTHENTICATOR_ATTACHMENT_CROSS_PLATFORM,
        _ => WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY,
    }
}

pub(crate) fn user_verification(value: Option<&str>) -> u32 {
    match value {
        Some("required") => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED,
        Some("discouraged") => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_DISCOURAGED,
        // WebAuthn's default.
        _ => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_PREFERRED,
    }
}

pub(crate) fn attestation(value: Option<&str>) -> u32 {
    match value {
        Some("indirect") => WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_INDIRECT,
        Some("direct" | "enterprise") => WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_DIRECT,
        // WebAuthn's default.
        _ => WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_NONE,
    }
}

/// The transports a used-transport mask names, in WebAuthn's words.
pub(crate) fn transports(mask: u32) -> Vec<&'static str> {
    [
        (WEBAUTHN_CTAP_TRANSPORT_USB, "usb"),
        (WEBAUTHN_CTAP_TRANSPORT_NFC, "nfc"),
        (WEBAUTHN_CTAP_TRANSPORT_BLE, "ble"),
        (WEBAUTHN_CTAP_TRANSPORT_INTERNAL, "internal"),
        (WEBAUTHN_CTAP_TRANSPORT_HYBRID, "hybrid"),
    ]
    .into_iter()
    .filter(|(bit, _)| mask & bit != 0)
    .map(|(_, name)| name)
    .collect()
}

/// `platform` for Windows Hello itself, `cross-platform` for a key or a phone.
pub(crate) fn used_attachment(mask: u32) -> Option<&'static str> {
    if mask & WEBAUTHN_CTAP_TRANSPORT_INTERNAL != 0 {
        Some("platform")
    } else if mask
        & (WEBAUTHN_CTAP_TRANSPORT_USB
            | WEBAUTHN_CTAP_TRANSPORT_NFC
            | WEBAUTHN_CTAP_TRANSPORT_BLE
            | WEBAUTHN_CTAP_TRANSPORT_HYBRID)
        != 0
    {
        Some("cross-platform")
    } else {
        None
    }
}

/// A failed call, by WebAuthn's error name.
fn failed(hr: HRESULT) -> PasskeyError {
    if hr == NTE_USER_CANCELLED {
        return PasskeyError::Cancelled;
    }
    // SAFETY: the name is a static string of `webauthn.dll`'s.
    let name = unsafe { from_wide(WebAuthNGetErrorName(hr)) };
    from_error_name(&name, hr)
}

pub(crate) fn from_error_name(name: &str, hr: HRESULT) -> PasskeyError {
    match name {
        "NotAllowedError" | "AbortError" => PasskeyError::Cancelled,
        "InvalidStateError" => PasskeyError::AlreadyRegistered,
        "NotSupportedError" => PasskeyError::Unsupported,
        _ => PasskeyError::Failed(format!("{name} ({hr:#010x})")),
    }
}

/// The window the sheet belongs to: the application's, or whatever is in front.
fn owner() -> HWND {
    crate::share::own_window().unwrap_or_else(|| {
        // SAFETY: a plain query.
        unsafe { GetForegroundWindow() }
    })
}

/// The descriptors as `webauthn.dll` takes them; they point into `list`, which must outlive
/// them.
fn credentials(list: &[CredentialDescriptor]) -> Vec<WEBAUTHN_CREDENTIAL> {
    list.iter()
        .filter(|c| c.kind == "public-key")
        .map(|c| WEBAUTHN_CREDENTIAL {
            dwVersion: WEBAUTHN_CREDENTIAL_CURRENT_VERSION,
            cbId: c.id.0.len() as u32,
            pbId: c.id.0.as_ptr().cast_mut(),
            pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
        })
        .collect()
}

fn timeout(value: Option<u64>) -> u32 {
    // WebAuthn's own default and ceiling are the client's; five minutes is what browsers use.
    value.unwrap_or(300_000).clamp(1, 600_000) as u32
}

fn needs_rp_id(id: Option<&String>) -> Result<String, PasskeyError> {
    id.filter(|id| !id.is_empty()).cloned().ok_or_else(|| {
        PasskeyError::InvalidOptions(
            "the relying party's id is needed outside a browser (rp.id or rpId)".into(),
        )
    })
}

fn make_credential(json: &str) -> Result<String, PasskeyError> {
    let options = CreationOptions::parse(json)?;
    let rp_id = needs_rp_id(options.rp.id.as_ref())?;
    let client = client_data("webauthn.create", &options.challenge.0, &origin(&rp_id));

    let rp_id_w = wide(&rp_id);
    let rp_name = wide(&options.rp.name);
    let user_name = wide(&options.user.name);
    let display_name = wide(&options.user.display_name);
    let rp = WEBAUTHN_RP_ENTITY_INFORMATION {
        dwVersion: WEBAUTHN_RP_ENTITY_INFORMATION_CURRENT_VERSION,
        pwszId: rp_id_w.as_ptr(),
        pwszName: rp_name.as_ptr(),
        pwszIcon: std::ptr::null(),
    };
    let user = WEBAUTHN_USER_ENTITY_INFORMATION {
        dwVersion: WEBAUTHN_USER_ENTITY_INFORMATION_CURRENT_VERSION,
        cbId: options.user.id.0.len() as u32,
        pbId: options.user.id.0.as_ptr().cast_mut(),
        pwszName: user_name.as_ptr(),
        pwszIcon: std::ptr::null(),
        pwszDisplayName: display_name.as_ptr(),
    };
    let mut params: Vec<WEBAUTHN_COSE_CREDENTIAL_PARAMETER> = options
        .pub_key_cred_params
        .iter()
        .filter(|p| p.kind == "public-key")
        .map(|p| WEBAUTHN_COSE_CREDENTIAL_PARAMETER {
            dwVersion: WEBAUTHN_COSE_CREDENTIAL_PARAMETER_CURRENT_VERSION,
            pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
            lAlg: p.alg,
        })
        .collect();
    let cose = WEBAUTHN_COSE_CREDENTIAL_PARAMETERS {
        cCredentialParameters: params.len() as u32,
        pCredentialParameters: params.as_mut_ptr(),
    };
    let client_data = WEBAUTHN_CLIENT_DATA {
        dwVersion: WEBAUTHN_CLIENT_DATA_CURRENT_VERSION,
        cbClientDataJSON: client.len() as u32,
        pbClientDataJSON: client.as_ptr().cast_mut(),
        pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
    };
    let mut excluded = credentials(&options.exclude_credentials);
    let selection = options.authenticator_selection.unwrap_or_default();
    let resident = selection.resident_key.as_deref();
    // SAFETY: plain data; every field not set below means "none" or "the default" at zero.
    let mut make: WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS = unsafe { std::mem::zeroed() };
    // SAFETY: a plain query.
    make.dwVersion = option_versions(unsafe { WebAuthNGetApiVersionNumber() }).0;
    make.dwTimeoutMilliseconds = timeout(options.timeout);
    make.CredentialList = WEBAUTHN_CREDENTIALS {
        cCredentials: excluded.len() as u32,
        pCredentials: excluded.as_mut_ptr(),
    };
    make.dwAuthenticatorAttachment = attachment(selection.authenticator_attachment.as_deref());
    make.bRequireResidentKey = (resident == Some("required")
        || (resident.is_none() && selection.require_resident_key))
        .into();
    make.bPreferResidentKey = (resident == Some("preferred")).into();
    make.dwUserVerificationRequirement = user_verification(selection.user_verification.as_deref());
    make.dwAttestationConveyancePreference = attestation(options.attestation.as_deref());

    let mut made: *mut WEBAUTHN_CREDENTIAL_ATTESTATION = std::ptr::null_mut();
    // SAFETY: every structure and the buffers they point at live to the end of this function;
    // `made` is freed below, once.
    let hr = unsafe {
        WebAuthNAuthenticatorMakeCredential(
            owner(),
            &rp,
            &user,
            &cose,
            &client_data,
            &make,
            &mut made,
        )
    };
    if hr < 0 || made.is_null() {
        return Err(failed(hr));
    }
    // SAFETY: `made` is the attestation the call gave; its buffers are read before it is freed.
    unsafe {
        let made_ref = &*made;
        let used = if made_ref.dwVersion >= 3 {
            made_ref.dwUsedTransport
        } else {
            0
        };
        let json = Registration {
            credential_id: bytes(made_ref.pbCredentialId, made_ref.cbCredentialId),
            client_data: &client,
            attestation_object: bytes(made_ref.pbAttestationObject, made_ref.cbAttestationObject),
            authenticator_data: bytes(made_ref.pbAuthenticatorData, made_ref.cbAuthenticatorData),
            transports: transports(used),
            attachment: used_attachment(used),
        }
        .to_json();
        WebAuthNFreeCredentialAttestation(made);
        Ok(json)
    }
}

fn get_assertion(json: &str) -> Result<String, PasskeyError> {
    let options = RequestOptions::parse(json)?;
    let rp_id = needs_rp_id(options.rp_id.as_ref())?;
    let client = client_data("webauthn.get", &options.challenge.0, &origin(&rp_id));
    let rp_id_w = wide(&rp_id);
    let client_data = WEBAUTHN_CLIENT_DATA {
        dwVersion: WEBAUTHN_CLIENT_DATA_CURRENT_VERSION,
        cbClientDataJSON: client.len() as u32,
        pbClientDataJSON: client.as_ptr().cast_mut(),
        pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
    };
    let mut allowed = credentials(&options.allow_credentials);
    // SAFETY: plain data; every field not set below means "none" or "the default" at zero.
    let mut get: WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS = unsafe { std::mem::zeroed() };
    // SAFETY: a plain query.
    get.dwVersion = option_versions(unsafe { WebAuthNGetApiVersionNumber() }).1;
    get.dwTimeoutMilliseconds = timeout(options.timeout);
    get.CredentialList = WEBAUTHN_CREDENTIALS {
        cCredentials: allowed.len() as u32,
        pCredentials: allowed.as_mut_ptr(),
    };
    get.dwUserVerificationRequirement = user_verification(options.user_verification.as_deref());

    let mut got: *mut WEBAUTHN_ASSERTION = std::ptr::null_mut();
    // SAFETY: as in `make_credential`; `got` is freed below, once.
    let hr = unsafe {
        WebAuthNAuthenticatorGetAssertion(owner(), rp_id_w.as_ptr(), &client_data, &get, &mut got)
    };
    if hr < 0 || got.is_null() {
        return Err(failed(hr));
    }
    // SAFETY: `got` is the assertion the call gave; its buffers are read before it is freed.
    unsafe {
        let got_ref = &*got;
        let used = if got_ref.dwVersion >= 4 {
            got_ref.dwUsedTransport
        } else {
            0
        };
        let json = Assertion {
            credential_id: bytes(got_ref.Credential.pbId, got_ref.Credential.cbId),
            client_data: &client,
            authenticator_data: bytes(got_ref.pbAuthenticatorData, got_ref.cbAuthenticatorData),
            signature: bytes(got_ref.pbSignature, got_ref.cbSignature),
            user_handle: Some(bytes(got_ref.pbUserId, got_ref.cbUserId)),
            attachment: used_attachment(used),
        }
        .to_json();
        WebAuthNFreeAssertion(got);
        Ok(json)
    }
}

/// `len` bytes at `data`, or none when it is null.
///
/// # Safety
/// `data` is null or points at `len` readable bytes that outlive the slice.
unsafe fn bytes<'a>(data: *const u8, len: u32) -> &'a [u8] {
    if data.is_null() || len == 0 {
        &[]
    } else {
        // SAFETY: the caller's promise.
        unsafe { std::slice::from_raw_parts(data, len as usize) }
    }
}

/// A nul-ended UTF-16 string read back.
///
/// # Safety
/// `text` is null or a nul-ended UTF-16 string.
unsafe fn from_wide(text: PCWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    let mut len = 0;
    // SAFETY: the caller's promise: the string ends with a nul.
    unsafe {
        while *text.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passkeys::tests::{futures_lite_block_on, CREATION, REQUEST};

    #[test]
    fn the_options_versions_follow_the_api() {
        assert_eq!(option_versions(1), (3, 4));
        assert_eq!(option_versions(3), (4, 5));
        assert_eq!(option_versions(4), (5, 6));
        assert_eq!(option_versions(7), (7, 7));
        assert_eq!(option_versions(9), (7, 7));
    }

    #[test]
    fn webauthn_words_become_windows_values() {
        assert_eq!(
            attachment(Some("platform")),
            WEBAUTHN_AUTHENTICATOR_ATTACHMENT_PLATFORM
        );
        assert_eq!(attachment(None), WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY);
        assert_eq!(
            user_verification(None),
            WEBAUTHN_USER_VERIFICATION_REQUIREMENT_PREFERRED
        );
        assert_eq!(
            user_verification(Some("required")),
            WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED
        );
        assert_eq!(
            attestation(None),
            WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_NONE
        );
        assert_eq!(
            attestation(Some("enterprise")),
            WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_DIRECT
        );
    }

    #[test]
    fn the_used_transport_names_the_attachment() {
        assert_eq!(transports(WEBAUTHN_CTAP_TRANSPORT_INTERNAL), ["internal"]);
        assert_eq!(
            used_attachment(WEBAUTHN_CTAP_TRANSPORT_INTERNAL),
            Some("platform")
        );
        assert_eq!(
            used_attachment(WEBAUTHN_CTAP_TRANSPORT_HYBRID),
            Some("cross-platform")
        );
        assert_eq!(used_attachment(0), None);
        assert_eq!(
            transports(WEBAUTHN_CTAP_TRANSPORT_USB | WEBAUTHN_CTAP_TRANSPORT_NFC),
            ["usb", "nfc"]
        );
    }

    #[test]
    fn errors_are_read_by_name() {
        assert_eq!(
            from_error_name("NotAllowedError", 0),
            PasskeyError::Cancelled
        );
        assert_eq!(
            from_error_name("InvalidStateError", 0),
            PasskeyError::AlreadyRegistered
        );
        assert!(matches!(
            from_error_name("UnknownError", -1),
            PasskeyError::Failed(_)
        ));
        assert_eq!(failed(NTE_USER_CANCELLED), PasskeyError::Cancelled);
    }

    #[test]
    fn this_windows_has_webauthn() {
        assert!(is_supported());
    }

    #[test]
    fn a_native_call_needs_the_relying_party() {
        let without = CREATION.replace(r#""id": "example.com", "#, "");
        assert!(matches!(
            make_credential(&without),
            Err(PasskeyError::InvalidOptions(_))
        ));
        assert!(matches!(
            get_assertion(&REQUEST.replace(r#""rpId": "example.com","#, "")),
            Err(PasskeyError::InvalidOptions(_))
        ));
    }

    /// Opens the real sheet for each call; click Cancel on each. The whole path to
    /// `webauthn.dll` and back, without a PIN. Run by hand.
    #[test]
    #[ignore = "opens the Windows Hello sheet, closed by hand"]
    fn the_sheet_opens_and_cancels() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SetForegroundWindow, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        };
        // The sheet needs a window of this process to belong to, in front, as an
        // application's would be; another process's window leaves it hidden.
        let class = wide("STATIC");
        let title = wide("frus passkey check");
        // SAFETY: a plain window of a system class, destroyed below.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                100,
                100,
                400,
                200,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!window.is_null());
        unsafe { SetForegroundWindow(window) };
        for create_one in [true, false] {
            let outcome = if create_one {
                futures_lite_block_on(create(CREATION))
            } else {
                futures_lite_block_on(get(REQUEST))
            };
            eprintln!("create {create_one}: {outcome:?}");
            assert_eq!(outcome, Err(PasskeyError::Cancelled));
        }
        unsafe { DestroyWindow(window) };
    }
}

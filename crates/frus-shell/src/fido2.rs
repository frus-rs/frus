// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Security keys on Linux (milestone 1029), through `libfido2`, opened at run time: OpenSSH
//! brings it to nearly every desktop, and where it is missing there are no passkeys this way.
//! Version 1.10 or later, of 2022.
//!
//! This file only talks to the keys; what is asked of the person is `passkeys_linux`'s.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

use std::sync::OnceLock;

type Ptr = *mut c_void;

/// `libfido2`'s errors (`fido/err.h`) that mean something to the person.
pub(crate) mod error {
    pub(crate) const CREDENTIAL_EXCLUDED: i32 = 0x19;
    pub(crate) const UNSUPPORTED_ALGORITHM: i32 = 0x26;
    pub(crate) const OPERATION_DENIED: i32 = 0x27;
    pub(crate) const KEY_STORE_FULL: i32 = 0x28;
    pub(crate) const KEEPALIVE_CANCEL: i32 = 0x2d;
    pub(crate) const NO_CREDENTIALS: i32 = 0x2e;
    pub(crate) const USER_ACTION_TIMEOUT: i32 = 0x2f;
    pub(crate) const PIN_INVALID: i32 = 0x31;
    pub(crate) const PIN_BLOCKED: i32 = 0x32;
    pub(crate) const PIN_AUTH_BLOCKED: i32 = 0x34;
    pub(crate) const PIN_REQUIRED: i32 = 0x36;
    pub(crate) const PIN_POLICY_VIOLATION: i32 = 0x37;
    pub(crate) const ACTION_TIMEOUT: i32 = 0x3a;
    pub(crate) const UV_BLOCKED: i32 = 0x3c;
    pub(crate) const UV_INVALID: i32 = 0x3f;
    /// The key could not be written to, or read from: it was removed, or the wait is over.
    pub(crate) const TX: i32 = -1;
    pub(crate) const RX: i32 = -2;
    pub(crate) const INTERNAL: i32 = -9;
}

/// COSE's names of the algorithms `libfido2` knows: ES256, EdDSA, ES384 and RS256.
const ALGORITHMS: [i32; 4] = [-7, -8, -35, -257];

/// `fido_opt_t`: left to the key, or asked for.
const OMIT: c_int = 0;
const FALSE: c_int = 1;
const TRUE: c_int = 2;

macro_rules! api {
    ($($name:ident($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        // One of them is only for the tests.
        #[allow(dead_code)]
        pub(crate) struct Api { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }

        impl Api {
            /// # Safety
            /// `lib` is `libfido2`, and stays open.
            unsafe fn look_up(lib: Ptr) -> Option<Api> {
                Some(Api {
                    $($name: {
                        let name = concat!(stringify!($name), "\0");
                        let found = libc::dlsym(lib, name.as_ptr().cast());
                        if found.is_null() {
                            log::warn!("passkeys: libfido2 is too old, it has no `{}`", stringify!($name));
                            return None;
                        }
                        std::mem::transmute::<
                            *mut c_void,
                            unsafe extern "C" fn($($arg),*) $(-> $ret)?,
                        >(found)
                    },)*
                })
            }
        }
    };
}

api! {
    fido_init(c_int);
    fido_strerr(c_int) -> *const c_char;
    fido_dev_info_new(usize) -> Ptr;
    fido_dev_info_manifest(Ptr, usize, *mut usize) -> c_int;
    fido_dev_info_ptr(Ptr, usize) -> Ptr;
    fido_dev_info_path(Ptr) -> *const c_char;
    fido_dev_info_free(*mut Ptr, usize);
    fido_dev_new() -> Ptr;
    fido_dev_free(*mut Ptr);
    fido_dev_set_io_functions(Ptr, *const Io) -> c_int;
    fido_dev_set_timeout(Ptr, c_int) -> c_int;
    fido_dev_open(Ptr, *const c_char) -> c_int;
    fido_dev_close(Ptr) -> c_int;
    fido_dev_cancel(Ptr) -> c_int;
    fido_dev_is_fido2(Ptr) -> bool;
    fido_dev_has_pin(Ptr) -> bool;
    fido_dev_has_uv(Ptr) -> bool;
    fido_dev_get_retry_count(Ptr, *mut c_int) -> c_int;
    fido_dev_get_touch_begin(Ptr) -> c_int;
    fido_dev_get_touch_status(Ptr, *mut c_int, c_int) -> c_int;
    fido_dev_get_cbor_info(Ptr, Ptr) -> c_int;
    fido_dev_make_cred(Ptr, Ptr, *const c_char) -> c_int;
    fido_dev_get_assert(Ptr, Ptr, *const c_char) -> c_int;
    fido_cbor_info_new() -> Ptr;
    fido_cbor_info_free(*mut Ptr);
    fido_cbor_info_algorithm_count(Ptr) -> usize;
    fido_cbor_info_algorithm_cose(Ptr, usize) -> c_int;
    fido_cbor_info_transports_ptr(Ptr) -> *mut *mut c_char;
    fido_cbor_info_transports_len(Ptr) -> usize;
    fido_cbor_info_options_name_ptr(Ptr) -> *mut *mut c_char;
    fido_cbor_info_options_value_ptr(Ptr) -> *const bool;
    fido_cbor_info_options_len(Ptr) -> usize;
    fido_cbor_info_maxcredcntlst(Ptr) -> u64;
    fido_cred_new() -> Ptr;
    fido_cred_free(*mut Ptr);
    fido_cred_set_type(Ptr, c_int) -> c_int;
    fido_cred_set_clientdata(Ptr, *const u8, usize) -> c_int;
    fido_cred_set_rp(Ptr, *const c_char, *const c_char) -> c_int;
    fido_cred_set_user(Ptr, *const u8, usize, *const c_char, *const c_char, *const c_char) -> c_int;
    fido_cred_set_rk(Ptr, c_int) -> c_int;
    fido_cred_set_uv(Ptr, c_int) -> c_int;
    fido_cred_exclude(Ptr, *const u8, usize) -> c_int;
    fido_cred_id_ptr(Ptr) -> *const u8;
    fido_cred_id_len(Ptr) -> usize;
    fido_cred_fmt(Ptr) -> *const c_char;
    fido_cred_attstmt_ptr(Ptr) -> *const u8;
    fido_cred_attstmt_len(Ptr) -> usize;
    fido_cred_authdata_ptr(Ptr) -> *const u8;
    fido_cred_authdata_len(Ptr) -> usize;
    fido_assert_new() -> Ptr;
    fido_assert_free(*mut Ptr);
    fido_assert_set_clientdata(Ptr, *const u8, usize) -> c_int;
    fido_assert_set_rp(Ptr, *const c_char) -> c_int;
    fido_assert_allow_cred(Ptr, *const u8, usize) -> c_int;
    fido_assert_set_up(Ptr, c_int) -> c_int;
    fido_assert_set_uv(Ptr, c_int) -> c_int;
    fido_assert_count(Ptr) -> usize;
    fido_assert_id_ptr(Ptr, usize) -> *const u8;
    fido_assert_id_len(Ptr, usize) -> usize;
    fido_assert_authdata_ptr(Ptr, usize) -> *const u8;
    fido_assert_authdata_len(Ptr, usize) -> usize;
    fido_assert_sig_ptr(Ptr, usize) -> *const u8;
    fido_assert_sig_len(Ptr, usize) -> usize;
    fido_assert_user_id_ptr(Ptr, usize) -> *const u8;
    fido_assert_user_id_len(Ptr, usize) -> usize;
    fido_assert_user_name(Ptr, usize) -> *const c_char;
    fido_assert_user_display_name(Ptr, usize) -> *const c_char;
}

/// `fido_dev_io_t`: how the bytes reach a key. Only the tests give their own.
#[repr(C)]
#[allow(dead_code)]
pub(crate) struct Io {
    pub open: extern "C" fn(*const c_char) -> *mut c_void,
    pub close: extern "C" fn(*mut c_void),
    pub read: extern "C" fn(*mut c_void, *mut u8, usize, c_int) -> c_int,
    pub write: extern "C" fn(*mut c_void, *const u8, usize) -> c_int,
}

/// `libfido2`, opened; `None` where it is not installed.
pub(crate) fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: the library stays open for the life of the process; each function is declared
        // as its headers declare it.
        unsafe {
            let name = c"libfido2.so.1";
            let lib = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if lib.is_null() {
                log::info!("passkeys: {} is not installed", name.to_string_lossy());
                return None;
            }
            Api::look_up(lib)
        }
    })
    .as_ref()
}

/// The text for `code`.
pub(crate) fn text(code: i32) -> String {
    let Some(api) = api() else {
        return format!("error {code}");
    };
    // SAFETY: a static string for every code.
    let name = unsafe { string((api.fido_strerr)(code)) };
    format!("{} ({code})", name.unwrap_or_default())
}

/// An application's text; a NUL in it cuts it there.
fn c_string(text: &str) -> CString {
    let end = text.find('\0').unwrap_or(text.len());
    CString::new(&text[..end]).unwrap_or_default()
}

unsafe fn string(text: *const c_char) -> Option<String> {
    (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned())
}

unsafe fn bytes(data: *const u8, len: usize) -> Vec<u8> {
    if data.is_null() {
        return Vec::new();
    }
    std::slice::from_raw_parts(data, len).to_vec()
}

fn check(code: c_int) -> Result<(), i32> {
    if code == 0 {
        Ok(())
    } else {
        Err(code)
    }
}

/// The bytes in a CBOR byte string, which is how `libfido2` gives authenticator data.
fn unwrapped(cbor: &[u8]) -> Option<Vec<u8>> {
    let (len, rest) = match *cbor {
        [head @ 0x40..=0x57, ref rest @ ..] => (usize::from(head - 0x40), rest),
        [0x58, len, ref rest @ ..] => (usize::from(len), rest),
        [0x59, high, low, ref rest @ ..] => (usize::from(u16::from_be_bytes([high, low])), rest),
        _ => return None,
    };
    (rest.len() == len).then(|| rest.to_vec())
}

/// The key's PIN, wiped from memory when it is no longer needed.
pub(crate) struct Pin(Vec<u8>);

impl Pin {
    /// `None` for what no key takes: nothing, more than 63 bytes, or a NUL.
    pub(crate) fn new(mut pin: Vec<u8>) -> Option<Pin> {
        let fits = (1..=63).contains(&pin.len()) && !pin.contains(&0);
        // Enough room for the last NUL, or a copy would stay behind.
        let mut kept = Vec::with_capacity(pin.len() + 1);
        kept.extend_from_slice(&pin);
        kept.push(0);
        wipe(&mut pin);
        // Dropped, and so wiped, when it does not fit.
        let kept = Pin(kept);
        fits.then_some(kept)
    }
}

impl Drop for Pin {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// Zeroes `secret`, which the compiler may not leave out.
pub(crate) fn wipe(secret: &mut [u8]) {
    for byte in secret {
        // SAFETY: a byte of ours.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// What a key says of itself.
#[derive(Clone, Debug, Default)]
pub(crate) struct Info {
    /// COSE's names of the algorithms it signs with; empty when it does not say.
    algorithms: Vec<i32>,
    transports: Vec<String>,
    /// It keeps passkeys, and not only answers for those the server names.
    pub resident: bool,
    /// How many credentials it takes at once; 0 when it does not say.
    pub list: usize,
}

impl Info {
    /// The first of the server's `wanted` algorithms this key signs with.
    pub(crate) fn algorithm(&self, wanted: &[i32]) -> Option<i32> {
        // ES256 is the one every key has.
        let own: &[i32] = match self.algorithms.is_empty() {
            true => &[-7],
            false => &self.algorithms,
        };
        let usable = |alg: &&i32| own.contains(alg) && ALGORITHMS.contains(alg);
        wanted.iter().find(usable).copied()
    }

    /// The transports, in WebAuthn's words.
    pub(crate) fn transports(&self) -> Vec<&'static str> {
        let known = ["usb", "nfc", "ble", "hybrid", "internal"];
        let mut said: Vec<&'static str> = known
            .into_iter()
            .filter(|name| self.transports.iter().any(|t| t == name))
            .collect();
        // The one it was reached by.
        if !said.contains(&"usb") {
            said.insert(0, "usb");
        }
        said
    }
}

/// How the person proves to be the key's owner.
#[derive(Clone, Copy)]
pub(crate) enum Proof<'a> {
    None,
    /// The key's own reader, for a finger.
    Reader,
    Pin(&'a Pin),
}

impl Proof<'_> {
    fn option(self) -> c_int {
        match self {
            Proof::Reader => TRUE,
            // With a PIN the key needs nothing more, and some refuse to be told both.
            _ => OMIT,
        }
    }

    fn pin(self) -> *const c_char {
        match self {
            Proof::Pin(pin) => pin.0.as_ptr().cast(),
            _ => std::ptr::null(),
        }
    }
}

/// What [`Key::make`] makes a passkey for.
pub(crate) struct New<'a> {
    pub client_data: &'a str,
    pub rp_id: &'a str,
    pub rp_name: &'a str,
    pub user_id: &'a [u8],
    pub user_name: &'a str,
    pub user_display_name: &'a str,
    pub algorithm: i32,
    pub resident: bool,
    pub excluded: &'a [&'a [u8]],
}

/// The passkey a key made.
#[derive(Clone, Debug)]
pub(crate) struct Made {
    pub id: Vec<u8>,
    /// The attestation's format, and its statement in CBOR.
    pub format: String,
    pub statement: Vec<u8>,
    pub authenticator_data: Vec<u8>,
}

/// A signature of one of the key's passkeys.
#[derive(Clone, Debug)]
pub(crate) struct Signed {
    pub id: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub signature: Vec<u8>,
    pub user_id: Vec<u8>,
    pub user_name: String,
}

/// An object of `libfido2`'s, freed with it.
struct Owned {
    ptr: Ptr,
    free: unsafe extern "C" fn(*mut Ptr),
}

impl Owned {
    fn new(ptr: Ptr, free: unsafe extern "C" fn(*mut Ptr)) -> Result<Owned, i32> {
        if ptr.is_null() {
            return Err(error::INTERNAL);
        }
        Ok(Owned { ptr, free })
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: made by the library, freed once.
        unsafe { (self.free)(&mut self.ptr) }
    }
}

/// The paths of the security keys plugged in.
pub(crate) fn plugged_in(api: &Api) -> Vec<String> {
    #[cfg(test)]
    if let Some(paths) = crate::passkeys_linux::tests::keys() {
        return paths;
    }
    const MOST: usize = 16;
    // SAFETY: the list has room for `MOST` keys, and is freed with that size.
    unsafe {
        let mut list = (api.fido_dev_info_new)(MOST);
        if list.is_null() {
            return Vec::new();
        }
        let mut found = 0;
        let code = (api.fido_dev_info_manifest)(list, MOST, &mut found);
        if code != 0 {
            log::warn!(
                "passkeys: the security keys cannot be listed: {}",
                text(code)
            );
            found = 0;
        }
        let paths = (0..found.min(MOST))
            .filter_map(|i| string((api.fido_dev_info_path)((api.fido_dev_info_ptr)(list, i))))
            .collect();
        (api.fido_dev_info_free)(&mut list, MOST);
        paths
    }
}

/// An open security key.
pub(crate) struct Key {
    api: &'static Api,
    dev: Owned,
    info: Info,
}

// SAFETY: one thread at a time talks to the key, but for `cancel`, which only writes one packet
// to it, and is made to be called meanwhile.
unsafe impl Send for Key {}
unsafe impl Sync for Key {}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: open since `Key::open`.
        unsafe { (self.api.fido_dev_close)(self.dev.ptr) };
    }
}

impl Key {
    pub(crate) fn open(api: &'static Api, path: &str) -> Result<Key, i32> {
        let name = c_string(path);
        // SAFETY: `dev` is a new device, closed and freed with the key.
        unsafe {
            (api.fido_init)(0);
            let dev = Owned::new((api.fido_dev_new)(), api.fido_dev_free)?;
            #[cfg(test)]
            if let Some(io) = crate::passkeys_linux::tests::io() {
                check((api.fido_dev_set_io_functions)(dev.ptr, io))?;
            }
            // A key that says nothing for so long is not one.
            check((api.fido_dev_set_timeout)(dev.ptr, 5_000))?;
            check((api.fido_dev_open)(dev.ptr, name.as_ptr()))?;
            let mut key = Key {
                api,
                dev,
                info: Info::default(),
            };
            if key.speaks_fido2() {
                key.info = key.read_info()?;
            }
            Ok(key)
        }
    }

    unsafe fn read_info(&self) -> Result<Info, i32> {
        let api = self.api;
        let info = Owned::new((api.fido_cbor_info_new)(), api.fido_cbor_info_free)?;
        check((api.fido_dev_get_cbor_info)(self.dev.ptr, info.ptr))?;
        let strings = |list: *mut *mut c_char, len: usize| -> Vec<String> {
            if list.is_null() {
                return Vec::new();
            }
            (0..len)
                .map(|i| string(*list.add(i)).unwrap_or_default())
                .collect()
        };
        let options = strings(
            (api.fido_cbor_info_options_name_ptr)(info.ptr),
            (api.fido_cbor_info_options_len)(info.ptr),
        );
        let values = (api.fido_cbor_info_options_value_ptr)(info.ptr);
        Ok(Info {
            algorithms: (0..(api.fido_cbor_info_algorithm_count)(info.ptr))
                .map(|i| (api.fido_cbor_info_algorithm_cose)(info.ptr, i))
                .collect(),
            transports: strings(
                (api.fido_cbor_info_transports_ptr)(info.ptr),
                (api.fido_cbor_info_transports_len)(info.ptr),
            ),
            resident: options
                .iter()
                .position(|name| name == "rk")
                .is_some_and(|i| !values.is_null() && *values.add(i)),
            list: usize::try_from((api.fido_cbor_info_maxcredcntlst)(info.ptr)).unwrap_or(0),
        })
    }

    pub(crate) fn info(&self) -> &Info {
        &self.info
    }

    /// Not a key of before passkeys (U2F), which keeps none and has no PIN.
    pub(crate) fn speaks_fido2(&self) -> bool {
        // SAFETY: the key is open, here and below.
        unsafe { (self.api.fido_dev_is_fido2)(self.dev.ptr) }
    }

    pub(crate) fn has_pin(&self) -> bool {
        unsafe { (self.api.fido_dev_has_pin)(self.dev.ptr) }
    }

    /// It has a reader of its own, with a finger enrolled.
    pub(crate) fn has_reader(&self) -> bool {
        unsafe { (self.api.fido_dev_has_uv)(self.dev.ptr) }
    }

    /// How many wrong PINs are left before the key locks itself.
    pub(crate) fn tries_left(&self) -> Option<i32> {
        let mut tries = 0;
        let code = unsafe { (self.api.fido_dev_get_retry_count)(self.dev.ptr, &mut tries) };
        (code == 0).then_some(tries)
    }

    /// How long the next calls wait for the key.
    pub(crate) fn wait_for(&self, wait: std::time::Duration) {
        let ms = c_int::try_from(wait.as_millis()).unwrap_or(c_int::MAX);
        unsafe { (self.api.fido_dev_set_timeout)(self.dev.ptr, ms) };
    }

    /// Ends what the key waits for. Nothing when it does not wait, or cannot be told.
    pub(crate) fn cancel(&self) {
        unsafe { (self.api.fido_dev_cancel)(self.dev.ptr) };
    }

    /// Asks the key for a touch that signs nothing.
    pub(crate) fn ask_touch(&self) -> Result<(), i32> {
        check(unsafe { (self.api.fido_dev_get_touch_begin)(self.dev.ptr) })
    }

    /// Whether the touch asked for came, within `ms`.
    pub(crate) fn touched(&self, ms: i32) -> Result<bool, i32> {
        let mut touched = 0;
        check(unsafe { (self.api.fido_dev_get_touch_status)(self.dev.ptr, &mut touched, ms) })?;
        Ok(touched != 0)
    }

    /// Makes a passkey, once the key is touched.
    pub(crate) fn make(&self, new: &New, proof: Proof) -> Result<Made, i32> {
        let api = self.api;
        let rp = (c_string(new.rp_id), c_string(new.rp_name));
        let user = (c_string(new.user_name), c_string(new.user_display_name));
        // SAFETY: the library copies what it is given; what it answers is read while `cred`
        // lives.
        unsafe {
            (api.fido_init)(0);
            let owned = Owned::new((api.fido_cred_new)(), api.fido_cred_free)?;
            let cred = owned.ptr;
            check((api.fido_cred_set_type)(cred, new.algorithm))?;
            check((api.fido_cred_set_clientdata)(
                cred,
                new.client_data.as_ptr(),
                new.client_data.len(),
            ))?;
            check((api.fido_cred_set_rp)(cred, rp.0.as_ptr(), rp.1.as_ptr()))?;
            check((api.fido_cred_set_user)(
                cred,
                new.user_id.as_ptr(),
                new.user_id.len(),
                user.0.as_ptr(),
                user.1.as_ptr(),
                std::ptr::null(),
            ))?;
            check((api.fido_cred_set_rk)(
                cred,
                if new.resident { TRUE } else { OMIT },
            ))?;
            check((api.fido_cred_set_uv)(cred, proof.option()))?;
            for id in new.excluded {
                check((api.fido_cred_exclude)(cred, id.as_ptr(), id.len()))?;
            }
            check((api.fido_dev_make_cred)(self.dev.ptr, cred, proof.pin()))?;
            let authenticator_data = bytes(
                (api.fido_cred_authdata_ptr)(cred),
                (api.fido_cred_authdata_len)(cred),
            );
            Ok(Made {
                id: bytes((api.fido_cred_id_ptr)(cred), (api.fido_cred_id_len)(cred)),
                format: string((api.fido_cred_fmt)(cred)).unwrap_or_default(),
                statement: bytes(
                    (api.fido_cred_attstmt_ptr)(cred),
                    (api.fido_cred_attstmt_len)(cred),
                ),
                authenticator_data: unwrapped(&authenticator_data).ok_or(error::INTERNAL)?,
            })
        }
    }

    /// Signs with the key's passkeys for `rp_id`, among `allowed` unless it is empty: once it is
    /// touched, or with `touch` false at once, which only tells whether it has one.
    pub(crate) fn sign(
        &self,
        client_data: &str,
        rp_id: &str,
        allowed: &[&[u8]],
        touch: bool,
        proof: Proof,
    ) -> Result<Vec<Signed>, i32> {
        let api = self.api;
        let rp_id = c_string(rp_id);
        // SAFETY: as in `make`.
        unsafe {
            (api.fido_init)(0);
            let owned = Owned::new((api.fido_assert_new)(), api.fido_assert_free)?;
            let assert = owned.ptr;
            check((api.fido_assert_set_clientdata)(
                assert,
                client_data.as_ptr(),
                client_data.len(),
            ))?;
            check((api.fido_assert_set_rp)(assert, rp_id.as_ptr()))?;
            for id in allowed {
                check((api.fido_assert_allow_cred)(assert, id.as_ptr(), id.len()))?;
            }
            check((api.fido_assert_set_up)(
                assert,
                if touch { OMIT } else { FALSE },
            ))?;
            check((api.fido_assert_set_uv)(assert, proof.option()))?;
            match check((api.fido_dev_get_assert)(self.dev.ptr, assert, proof.pin())) {
                // What it says for a key of before passkeys that has none of them.
                Err(error::CREDENTIAL_EXCLUDED) => return Err(error::NO_CREDENTIALS),
                asked => asked?,
            }
            (0..(api.fido_assert_count)(assert))
                .map(|i| {
                    let id = bytes(
                        (api.fido_assert_id_ptr)(assert, i),
                        (api.fido_assert_id_len)(assert, i),
                    );
                    let authenticator_data = bytes(
                        (api.fido_assert_authdata_ptr)(assert, i),
                        (api.fido_assert_authdata_len)(assert, i),
                    );
                    Ok(Signed {
                        // A key may leave it out when only one was allowed.
                        id: match (id.is_empty(), allowed) {
                            (true, [only]) => only.to_vec(),
                            _ => id,
                        },
                        authenticator_data: unwrapped(&authenticator_data)
                            .ok_or(error::INTERNAL)?,
                        signature: bytes(
                            (api.fido_assert_sig_ptr)(assert, i),
                            (api.fido_assert_sig_len)(assert, i),
                        ),
                        user_id: bytes(
                            (api.fido_assert_user_id_ptr)(assert, i),
                            (api.fido_assert_user_id_len)(assert, i),
                        ),
                        user_name: string((api.fido_assert_user_name)(assert, i))
                            .filter(|name| !name.is_empty())
                            .or_else(|| string((api.fido_assert_user_display_name)(assert, i)))
                            .unwrap_or_default(),
                    })
                })
                .collect()
        }
    }
}

/// The attestation object of a new passkey, in CBOR: its keys in the order CTAP2 wants.
pub(crate) fn attestation_object(made: &Made, attested: bool) -> Vec<u8> {
    fn head(out: &mut Vec<u8>, major: u8, len: usize) {
        match len {
            0..=23 => out.push(major | len as u8),
            24..=0xff => out.extend([major | 24, len as u8]),
            _ => {
                out.push(major | 25);
                // A key's message is smaller than that.
                out.extend((len as u16).to_be_bytes());
            }
        }
    }
    fn text(out: &mut Vec<u8>, text: &str) {
        head(out, 0x60, text.len());
        out.extend(text.as_bytes());
    }
    // Which make of key it is, is told only to a server that asks.
    let attested = attested && !made.statement.is_empty();
    let mut out = vec![0xa3];
    text(&mut out, "fmt");
    text(&mut out, if attested { &made.format } else { "none" });
    text(&mut out, "attStmt");
    match attested {
        true => out.extend(&made.statement),
        false => out.push(0xa0),
    }
    text(&mut out, "authData");
    head(&mut out, 0x40, made.authenticator_data.len());
    out.extend(&made.authenticator_data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_byte_string_is_unwrapped() {
        assert_eq!(unwrapped(&[0x42, 1, 2]), Some(vec![1, 2]));
        let long = vec![7u8; 300];
        let mut cbor = vec![0x59, 0x01, 0x2c];
        cbor.extend(&long);
        assert_eq!(unwrapped(&cbor), Some(long));
        assert_eq!(unwrapped(&[0x58, 3, 1, 2]), None);
        assert_eq!(unwrapped(&[0x62, 1, 2]), None);
        assert_eq!(unwrapped(&[]), None);
    }

    #[test]
    fn the_make_of_the_key_is_told_only_when_asked() {
        let made = Made {
            id: vec![1],
            format: "packed".into(),
            statement: vec![0xa1, 0x61, b'x', 1],
            authenticator_data: vec![9; 200],
        };
        let private = attestation_object(&made, false);
        assert!(private.starts_with(b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58\xc8\x09"));
        let told = attestation_object(&made, true);
        assert!(told.starts_with(b"\xa3\x63fmt\x66packed\x67attStmt\xa1\x61x\x01\x68authData"));
    }

    #[test]
    fn a_pin_no_key_takes_is_refused() {
        assert!(Pin::new(b"1234".to_vec()).is_some());
        assert!(Pin::new(Vec::new()).is_none());
        assert!(Pin::new(vec![b'1'; 64]).is_none());
        assert!(Pin::new(b"12\x0034".to_vec()).is_none());
    }

    #[test]
    fn the_algorithm_is_one_both_sides_know() {
        let mut info = Info::default();
        assert_eq!(info.algorithm(&[-257, -7]), Some(-7));
        info.algorithms = vec![-7, -8, -99];
        assert_eq!(info.algorithm(&[-99, -8, -7]), Some(-8));
        assert_eq!(info.algorithm(&[-257]), None);
        assert_eq!(info.transports(), ["usb"]);
    }
}

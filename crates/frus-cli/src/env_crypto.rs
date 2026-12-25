// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Encrypted `.env` files (milestone 1011): what `frus env encrypt` writes, what `frus env
//! decrypt` and the builds read.
//!
//! A `.env` file holds values a project keeps out of its repository. Encrypted, it can be
//! committed: `.env.prod.encrypted` beside the code, its password in the team's vault and in the
//! CI's secrets. A build that finds `.env.prod.encrypted` and no `.env.prod` decrypts it in
//! memory; the plain text is never written to disk.
//!
//! The format (version 2) is a JSON object:
//!
//! ```json
//! {"version":"2","kdf":"pbkdf2-hmac-sha256","iterations":600000,"cipher":"aes-256-gcm",
//!  "salt":"<16 bytes>","iv":"<12 bytes>","data":"<ciphertext, then the 16-byte tag>"}
//! ```
//!
//! The key is derived from the password with PBKDF2-HMAC-SHA256 over the salt, `iterations`
//! rounds; the file's bytes are encrypted with AES-256-GCM under the nonce `iv`, with no
//! associated data; every byte string is in standard base64. One command's files share a salt
//! (one key derivation) and each has a nonce of its own. Files of the older version 1.0 (the key
//! a SHA-256 of the password and the salt, AES-CTR with PKCS#7 padding, no authentication) are
//! still read, never written.

use std::io::{BufRead, IsTerminal, Write};
use std::sync::Mutex;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::Aes256Gcm;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use sha2::{Digest, Sha256};

/// What an encrypted file's name ends with: `.env.prod` → `.env.prod.encrypted`.
pub(crate) const SUFFIX: &str = ".encrypted";

/// The shortest password taken.
pub(crate) const MIN_PASSWORD: usize = 8;

/// The rounds of PBKDF2 a file is written with: OWASP's figure for PBKDF2-HMAC-SHA256.
pub(crate) const ITERATIONS: u32 = 600_000;

/// The most rounds a file may ask for: more is a file made to keep the reader busy.
const MAX_ITERATIONS: u32 = 10_000_000;

/// The variable a password can be given in, for CI and for an editor's runs.
pub(crate) const PASSWORD_VARIABLE: &str = "FRUS_ENV_PASSWORD";

const VERSION: &str = "2";
const LEGACY_VERSION: &str = "1.0";
const KDF: &str = "pbkdf2-hmac-sha256";
const CIPHER: &str = "aes-256-gcm";

/// Refuses a password too short to hold up against guessing.
pub(crate) fn check_password(password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(format!(
            "the password is at least {MIN_PASSWORD} characters long"
        ));
    }
    Ok(())
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random bytes from the system: {e}"))?;
    Ok(bytes)
}

fn derive_key(password: &str, salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, iterations, &mut key);
    key
}

/// Encrypts each of `plain` with `password`: the text of each encrypted file, in order. One key
/// is derived for all of them (one salt), and each gets a nonce of its own.
pub(crate) fn encrypt_all(
    plain: &[Vec<u8>],
    password: &str,
    iterations: u32,
) -> Result<Vec<String>, String> {
    check_password(password)?;
    let salt: [u8; 16] = random()?;
    let key = derive_key(password, &salt, iterations);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
    let mut files = Vec::with_capacity(plain.len());
    for bytes in plain {
        let nonce: [u8; 12] = random()?;
        let data = cipher
            .encrypt(&nonce.into(), bytes.as_slice())
            .map_err(|_| "the file could not be encrypted".to_string())?;
        files.push(format!(
            "{{\"version\":\"{VERSION}\",\"kdf\":\"{KDF}\",\"iterations\":{iterations},\
             \"cipher\":\"{CIPHER}\",\"salt\":\"{}\",\"iv\":\"{}\",\"data\":\"{}\"}}",
            BASE64.encode(salt),
            BASE64.encode(nonce),
            BASE64.encode(data)
        ));
    }
    Ok(files)
}

/// The bytes an encrypted file holds. Errors say what is wrong: not such a file, the wrong
/// password (or a changed file), a file that asks for too much work.
pub(crate) fn decrypt(text: &str, password: &str) -> Result<Vec<u8>, String> {
    use crate::json::Value;
    let not_one = || "not an encrypted .env file".to_string();
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err("the file is empty".to_string());
    }
    let object = crate::json::parse(text).map_err(|_| not_one())?;
    if !matches!(object, Value::Object(_)) {
        return Err(not_one());
    }
    let field = |name: &str| object.get(name).and_then(Value::as_str);
    let bytes = |name: &str| -> Result<Vec<u8>, String> {
        let value = field(name).ok_or_else(not_one)?;
        BASE64.decode(value).map_err(|_| not_one())
    };
    match field("version") {
        Some(VERSION) => {
            if field("kdf") != Some(KDF) || field("cipher") != Some(CIPHER) {
                return Err(format!(
                    "the file is encrypted with {} and {}, which frus does not read",
                    field("kdf").unwrap_or("an unnamed key derivation"),
                    field("cipher").unwrap_or("an unnamed cipher")
                ));
            }
            let rounds = object
                .get("iterations")
                .and_then(Value::as_f64)
                .ok_or_else(not_one)?;
            if rounds.fract() != 0.0 || !(1.0..=f64::from(MAX_ITERATIONS)).contains(&rounds) {
                return Err(format!(
                    "the file asks for {rounds} rounds of PBKDF2; frus takes 1 to {MAX_ITERATIONS}"
                ));
            }
            let (salt, nonce, data) = (bytes("salt")?, bytes("iv")?, bytes("data")?);
            let nonce: [u8; 12] = nonce.try_into().map_err(|_| not_one())?;
            let key = derive_key(password, &salt, rounds as u32);
            let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
            cipher
                .decrypt(&nonce.into(), data.as_slice())
                .map_err(|_| WRONG.to_string())
        }
        None | Some(LEGACY_VERSION) => decrypt_legacy(&object, password),
        Some(other) => Err(format!(
            "the file is of format {other}, which this frus does not read"
        )),
    }
}

/// A file of format 1.0: the key is SHA-256 of the password followed by the salt as written
/// (its base64 text), the data AES-256 in counter mode from `iv`, padded with PKCS#7.
fn decrypt_legacy(object: &crate::json::Value, password: &str) -> Result<Vec<u8>, String> {
    use crate::json::Value;
    use ctr::cipher::{KeyIvInit, StreamCipher};
    let not_one = || "not an encrypted .env file".to_string();
    let field = |name: &str| object.get(name).and_then(Value::as_str);
    let salt = field("salt").ok_or_else(not_one)?;
    let iv = BASE64
        .decode(field("iv").ok_or_else(not_one)?)
        .map_err(|_| not_one())?;
    let mut data = BASE64
        .decode(field("data").ok_or_else(not_one)?)
        .map_err(|_| not_one())?;
    let iv: [u8; 16] = iv.try_into().map_err(|_| not_one())?;
    if data.is_empty() || data.len() % 16 != 0 {
        return Err(not_one());
    }
    let mut hasher = Sha256::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());
    let key: [u8; 32] = hasher.finalize().into();
    let mut cipher = ctr::Ctr128BE::<aes::Aes256>::new(&key.into(), &iv.into());
    cipher.apply_keystream(&mut data);
    // No authentication in this format: the padding and the text are what tells a wrong
    // password.
    let wrong = || WRONG.to_string();
    let pad = usize::from(*data.last().ok_or_else(wrong)?);
    if pad == 0
        || pad > 16
        || data[data.len() - pad..]
            .iter()
            .any(|b| usize::from(*b) != pad)
    {
        return Err(wrong());
    }
    data.truncate(data.len() - pad);
    String::from_utf8(data)
        .map(String::into_bytes)
        .map_err(|_| wrong())
}

/// The password a build decrypts with, once found: one per run of `frus`.
static BUILD_PASSWORD: Mutex<Option<String>> = Mutex::new(None);

/// What a wrong password, or a file changed since it was encrypted, is told as.
pub(crate) const WRONG: &str = "the password is wrong, or the file was changed";

/// How many times a password typed at the terminal is asked before a command gives up
/// (milestone 1014): a typing mistake does not end the run.
pub(crate) const ATTEMPTS: u32 = 3;

/// Asks a password at the terminal (`prompt`) until `try_it` takes it, at most [`ATTEMPTS`]
/// times. `try_it` answers `Ok(Ok(value))` when the password does, `Ok(Err(why))` when it is the
/// password's fault (wrong, too short, not typed the same twice), which is said before it is
/// asked again, and `Err(why)` for anything else, which ends at once. After the last attempt,
/// the last `why` is the error.
pub(crate) fn ask_until<T>(
    prompt: &str,
    try_it: impl FnMut(&str) -> Result<Result<T, String>, String>,
) -> Result<T, String> {
    ask_until_with(ask, prompt, try_it)
}

/// [`ask_until`], each password read by `read` (the terminal, or the tests' answers).
fn ask_until_with<T>(
    mut read: impl FnMut(&str) -> Result<String, String>,
    prompt: &str,
    mut try_it: impl FnMut(&str) -> Result<Result<T, String>, String>,
) -> Result<T, String> {
    let mut attempt = 1;
    loop {
        let password = read(prompt)?;
        match try_it(&password)? {
            Ok(value) => return Ok(value),
            Err(why) if attempt < ATTEMPTS => {
                let left = ATTEMPTS - attempt;
                eprintln!(
                    "{why}: try again ({left} {} left).",
                    if left == 1 { "try" } else { "tries" }
                );
                attempt += 1;
            }
            Err(why) => return Err(why),
        }
    }
}

/// Whether the file at `path` is an encrypted one, by its name.
pub(crate) fn is_encrypted(path: &std::path::Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().ends_with(SUFFIX))
}

/// The text of the encrypted file at `path`, decrypted for a build: with the password that
/// opened an earlier file of the run, else that of `FRUS_ENV_PASSWORD`, else (or when that one
/// does not open this file) the one typed at the terminal, asked up to [`ATTEMPTS`] times; else
/// an error that says how to give it. The errors do not name the file: the caller does.
pub(crate) fn decrypt_for_build(path: &std::path::Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut saved = BUILD_PASSWORD.lock().unwrap_or_else(|e| e.into_inner());
    let terminal = std::io::stdin().is_terminal();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let known = saved.clone().or_else(|| {
        std::env::var(PASSWORD_VARIABLE)
            .ok()
            .filter(|p| !p.is_empty())
    });
    if let Some(password) = known {
        match decrypt(&text, &password) {
            Ok(bytes) => {
                // Kept once it opened a file, so the next is not asked for again.
                *saved = Some(password);
                return utf8(bytes);
            }
            // Another file's password, or the variable's, may not be this one's: a person at
            // the terminal is asked for it.
            Err(why) if why == WRONG && terminal => {
                eprintln!("The password known so far does not open {name}.");
            }
            Err(why) => return Err(why),
        }
    }
    if !terminal {
        return Err(format!(
            "the file is encrypted: give its password in {PASSWORD_VARIABLE} (the input is not \
             a terminal to ask it on)"
        ));
    }
    let (password, bytes) =
        ask_until(&format!("Password of {name}: "), |password| {
            match decrypt(&text, password) {
                Ok(bytes) => Ok(Ok((password.to_string(), bytes))),
                Err(why) if why == WRONG => Ok(Err(why)),
                Err(why) => Err(why),
            }
        })?;
    *saved = Some(password);
    utf8(bytes)
}

/// A decrypted file's text.
fn utf8(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| "the decrypted file is not UTF-8 text".to_string())
}

/// Sets the password builds decrypt with, as if typed: for the tests, which have no terminal.
#[cfg(test)]
pub(crate) fn set_build_password(password: &str) {
    *BUILD_PASSWORD.lock().unwrap_or_else(|e| e.into_inner()) = Some(password.to_string());
}

/// Asks for a password on the terminal, without showing what is typed.
pub(crate) fn ask(prompt: &str) -> Result<String, String> {
    let mut err = std::io::stderr();
    let _ = write!(err, "{prompt}");
    let _ = err.flush();
    let hidden = echo::off();
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    if hidden {
        echo::on();
        // The Enter typed was not shown either.
        let _ = writeln!(err);
    }
    read.map_err(|e| e.to_string())?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

#[cfg(windows)]
mod echo {
    //! The Windows console's echo, through kernel32.

    use std::sync::atomic::{AtomicU32, Ordering};

    type Handle = *mut core::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> Handle;
        fn GetConsoleMode(console: Handle, mode: *mut u32) -> i32;
        fn SetConsoleMode(console: Handle, mode: u32) -> i32;
    }

    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const ENABLE_ECHO_INPUT: u32 = 0x4;
    const NONE: u32 = u32::MAX;

    static ORIGINAL: AtomicU32 = AtomicU32::new(NONE);

    /// Stops showing what is typed, the line still read whole: whether it did.
    pub(super) fn off() -> bool {
        // SAFETY: plain console calls on this process's own input handle.
        unsafe {
            let input = GetStdHandle(STD_INPUT_HANDLE);
            let mut mode = 0;
            if GetConsoleMode(input, &mut mode) == 0 {
                return false;
            }
            ORIGINAL.store(mode, Ordering::SeqCst);
            SetConsoleMode(input, mode & !ENABLE_ECHO_INPUT) != 0
        }
    }

    pub(super) fn on() {
        let mode = ORIGINAL.swap(NONE, Ordering::SeqCst);
        if mode != NONE {
            // SAFETY: as above.
            unsafe {
                SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), mode);
            }
        }
    }
}

#[cfg(not(windows))]
mod echo {
    //! A Unix terminal's echo, through `stty` on `/dev/tty`.

    use std::process::{Command, Stdio};

    fn stty(args: &[&str]) -> bool {
        let Ok(tty) = std::fs::File::open("/dev/tty") else {
            return false;
        };
        Command::new("stty")
            .args(args)
            .stdin(Stdio::from(tty))
            .status()
            .is_ok_and(|s| s.success())
    }

    /// Stops showing what is typed: whether it did.
    pub(super) fn off() -> bool {
        stty(&["-echo"])
    }

    pub(super) fn on() {
        stty(&["echo"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the answers given, one per question, and counts the questions.
    fn answers<'a>(
        given: &'a [&'a str],
        asked: &'a std::cell::Cell<usize>,
    ) -> impl FnMut(&str) -> Result<String, String> + 'a {
        move |_| {
            let at = asked.get();
            asked.set(at + 1);
            Ok(given[at].to_string())
        }
    }

    #[test]
    fn a_wrong_password_is_asked_again_three_times_at_most() {
        let check = |password: &str| -> Result<Result<String, String>, String> {
            match password {
                "right" => Ok(Ok(password.to_string())),
                "broken" => Err("the file is not encrypted".to_string()),
                _ => Ok(Err(WRONG.to_string())),
            }
        };
        let asked = std::cell::Cell::new(0);
        let found = ask_until_with(answers(&["typo", "tpyo", "right"], &asked), "P: ", check);
        assert_eq!(found.as_deref(), Ok("right"));
        assert_eq!(asked.get(), 3);

        let asked = std::cell::Cell::new(0);
        let error = ask_until_with(answers(&["a", "b", "c", "right"], &asked), "P: ", check);
        assert_eq!(error, Err(WRONG.to_string()));
        assert_eq!(asked.get(), ATTEMPTS as usize, "no fourth question");

        // What is not the password's fault ends at once.
        let asked = std::cell::Cell::new(0);
        let error = ask_until_with(answers(&["broken", "right"], &asked), "P: ", check);
        assert_eq!(error, Err("the file is not encrypted".to_string()));
        assert_eq!(asked.get(), 1);
    }

    /// Few rounds: the tests check the format, not the cost.
    const QUICK: u32 = 1_000;

    #[test]
    fn a_file_comes_back_as_it_was() {
        let plain = vec![
            b"API_URL=https://example.com\nKEY=\"\xc3\xa9t\xc3\xa9\"\n".to_vec(),
            Vec::new(),
        ];
        let files = encrypt_all(&plain, "correct horse", QUICK).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(decrypt(&files[0], "correct horse").unwrap(), plain[0]);
        assert_eq!(decrypt(&files[1], "correct horse").unwrap(), plain[1]);
        // One salt for the command's files, a nonce for each.
        let first = crate::json::parse(&files[0]).unwrap();
        let second = crate::json::parse(&files[1]).unwrap();
        assert_eq!(first.get("salt"), second.get("salt"));
        assert_ne!(first.get("iv"), second.get("iv"));
        assert_eq!(first.get("version").and_then(|v| v.as_str()), Some("2"));
        assert_eq!(
            first.get("iterations").and_then(|v| v.as_f64()),
            Some(1000.0)
        );
        // The field order the format's other writer uses.
        assert!(files[0].starts_with(
            "{\"version\":\"2\",\"kdf\":\"pbkdf2-hmac-sha256\",\"iterations\":1000,\
             \"cipher\":\"aes-256-gcm\",\"salt\":\""
        ));
    }

    #[test]
    fn the_wrong_password_or_a_changed_byte_is_refused() {
        let files = encrypt_all(&[b"A=1\n".to_vec()], "correct horse", QUICK).unwrap();
        let wrong = decrypt(&files[0], "wrong horse!").unwrap_err();
        assert!(wrong.contains("password is wrong"), "{wrong}");
        // One bit of the data flipped: the tag no longer matches.
        let object = crate::json::parse(&files[0]).unwrap();
        let data = object.get("data").and_then(|v| v.as_str()).unwrap();
        let mut bytes = BASE64.decode(data).unwrap();
        bytes[0] ^= 1;
        let changed = files[0].replace(data, &BASE64.encode(bytes));
        assert!(decrypt(&changed, "correct horse").is_err());
    }

    #[test]
    fn short_passwords_and_strange_files_are_refused() {
        assert!(check_password("1234567").is_err());
        assert!(check_password("12345678").is_ok());
        assert!(check_password("ééééééé").is_err(), "characters, not bytes");
        assert!(encrypt_all(&[Vec::new()], "short", QUICK).is_err());
        for text in ["", "A=1", "[1,2]", "{\"version\":\"3\"}"] {
            assert!(decrypt(text, "correct horse").is_err(), "{text}");
        }
        let greedy = "{\"version\":\"2\",\"kdf\":\"pbkdf2-hmac-sha256\",\"iterations\":99999999,\
                      \"cipher\":\"aes-256-gcm\",\"salt\":\"AAAA\",\"iv\":\"AAAA\",\"data\":\"AAAA\"}";
        assert!(decrypt(greedy, "correct horse")
            .unwrap_err()
            .contains("rounds"));
        let other = greedy
            .replace("aes-256-gcm", "chacha20")
            .replace("99999999", "1000");
        assert!(decrypt(&other, "correct horse")
            .unwrap_err()
            .contains("chacha20"));
    }

    /// PBKDF2-HMAC-SHA256's published test vector (RFC 7914, section 11), on the derivation
    /// the files use.
    #[test]
    fn the_key_derivation_is_pbkdf2_hmac_sha256() {
        let mut key = [0u8; 64];
        pbkdf2::pbkdf2_hmac::<Sha256>(b"passwd", b"salt", 1, &mut key);
        assert_eq!(
            key[..16],
            [
                0x55, 0xac, 0x04, 0x6e, 0x56, 0xe3, 0x08, 0x9f, 0xec, 0x16, 0x91, 0xc2, 0x25, 0x44,
                0xb6, 0x05
            ]
        );
        assert_eq!(derive_key("passwd", b"salt", 1)[..16], key[..16]);
    }
}

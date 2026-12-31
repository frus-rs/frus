// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What a push server asks for before it lets this device read its messages (milestone 1062).
//!
//! The process that listens while the application is closed needs it too. So the system's secure
//! store keeps it, and a file with a number in it says that there is one, and which: the other
//! process sees a new one without asking the store, which may show the person a prompt.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use base64::{prelude::BASE64_STANDARD, Engine};
use frus::log;
use serde::{Deserialize, Serialize};

use crate::ServerAccess;

/// Its name in the secure store.
const KEY: &str = "frus-push.server";
/// How often a store that does not answer is asked again by one process: each time may show the
/// person a prompt.
const TRIES: u32 = 3;

/// The headers `server` is shown, and no other server.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    server: String,
    headers: Vec<(String, String)>,
}

/// What this process knows, and the number it goes with: `None` for one no store could keep.
#[derive(Default)]
struct Known {
    kept: Option<(Option<String>, Kept)>,
    failed: (Option<String>, u32),
}

static KNOWN: Mutex<Known> = Mutex::new(Known {
    kept: None,
    failed: (None, 0),
});

fn known() -> MutexGuard<'static, Known> {
    KNOWN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The access of one application, `mark` being the file with the number.
pub(crate) struct Access {
    pub(crate) mark: PathBuf,
}

impl Access {
    /// The number of the access there is, when one is kept.
    pub(crate) fn number(&self) -> Option<String> {
        std::fs::read_to_string(&self.mark).ok()
    }

    /// The headers to show `server`: none when it was given none.
    pub(crate) fn headers(&self, server: &str) -> Result<Vec<(String, String)>, String> {
        let read = |key: &str| frus::secure_store().get(key).map_err(|why| why.to_string());
        self.headers_from(server, &mut known(), read)
    }

    fn headers_from(
        &self,
        server: &str,
        known: &mut Known,
        read: impl FnOnce(&str) -> Result<Option<String>, String>,
    ) -> Result<Vec<(String, String)>, String> {
        let number = self.number();
        let fresh = matches!(&known.kept, Some((of, _)) if *of == number);
        if !fresh && number.is_some() {
            if known.failed.0 != number {
                known.failed = (number.clone(), 0);
            }
            if known.failed.1 == TRIES {
                return Err("what the server asks for could not be read".into());
            }
            let kept = read(KEY).and_then(|text| {
                let text = text.ok_or("the secure store has lost what the server asks for")?;
                serde_json::from_str(&text).map_err(|why| why.to_string())
            });
            match kept {
                Ok(kept) => known.kept = Some((number, kept)),
                Err(why) => {
                    known.failed.1 += 1;
                    return Err(why);
                }
            }
        } else if !fresh {
            known.kept = None;
        }
        let kept = known.kept.as_ref().map(|(_, kept)| kept);
        let kept = kept.filter(|kept| kept.server == server);
        Ok(kept.map_or_else(Vec::new, |kept| kept.headers.clone()))
    }

    /// Shows `server` these from now on, or nothing more. Whether that is a change.
    pub(crate) fn set(&self, server: &str, access: Option<&ServerAccess>) -> Result<bool, String> {
        let headers = access.map(headers).transpose()?;
        // Held to the end: two calls at once would leave the number of one with the other.
        let mut known = known();
        let store = frus::secure_store();
        let Some(headers) = headers else {
            let had = known.kept.take().is_some() || self.number().is_some();
            if self.number().is_some() {
                // The mark goes even when the store does not answer: the server is shown nothing.
                let deleted = store.delete(KEY).map_err(|why| why.to_string());
                std::fs::remove_file(&self.mark).map_err(|why| why.to_string())?;
                deleted?;
            }
            return Ok(had);
        };
        let read = |key: &str| store.get(key).map_err(|why| why.to_string());
        if self.headers_from(server, &mut known, read).as_ref() == Ok(&headers) {
            return Ok(false);
        }
        let kept = Kept {
            server: server.to_owned(),
            headers,
        };
        let text = serde_json::to_string(&kept).map_err(|why| why.to_string())?;
        let number = store
            .set(KEY, &text)
            .map_err(|why| why.to_string())
            .and_then(|()| self.renumber());
        let number = match number {
            Ok(number) => Some(number),
            Err(why) => {
                log::warn!(
                    "push: what the server asks for is known until the application ends, and not \
                     while it is closed: {why}"
                );
                let _ = std::fs::remove_file(&self.mark);
                None
            }
        };
        known.kept = Some((number, kept));
        Ok(true)
    }

    fn renumber(&self) -> Result<String, String> {
        let mut number = [0; 8];
        getrandom::fill(&mut number).map_err(|why| why.to_string())?;
        let number = format!("{:016x}", u64::from_ne_bytes(number));
        crate::desktop::whole(&self.mark, number.as_bytes()).map_err(|why| why.to_string())?;
        Ok(number)
    }
}

/// The headers that say `access`. What cannot be one is refused, without a word of the secret.
fn headers(access: &ServerAccess) -> Result<Vec<(String, String)>, String> {
    let authorization = |value: String| vec![("Authorization".to_owned(), value)];
    let headers = match access {
        ServerAccess::Token(token) => {
            if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
                return Err("an access token has letters and signs only, and no space".into());
            }
            authorization(format!("Bearer {token}"))
        }
        ServerAccess::Password { user, password } => {
            if user.is_empty() || user.contains(':') {
                return Err("a name has at least one letter, and no colon".into());
            }
            let both = BASE64_STANDARD.encode(format!("{user}:{password}"));
            authorization(format!("Basic {both}"))
        }
        ServerAccess::Headers(headers) => headers.clone(),
    };
    let token = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte);
    for (name, value) in &headers {
        if name.is_empty() || !name.bytes().all(token) {
            return Err(format!("{name:?} is not the name of a header"));
        }
        if !value.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
            return Err(format!(
                "the value of the header {name} has a letter no header has"
            ));
        }
    }
    Ok(headers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    #[test]
    fn an_access_is_headers() {
        let token = ServerAccess::Token("tk_a1".into());
        let bearer = pair("Authorization", "Bearer tk_a1");
        assert_eq!(headers(&token).unwrap(), [bearer]);
        let password = |user: &str| ServerAccess::Password {
            user: user.into(),
            password: "é:b".into(),
        };
        let basic = pair("Authorization", "Basic YW5hOsOpOmI=");
        assert_eq!(headers(&password("ana")).unwrap(), [basic]);
        assert!(headers(&password("a:b")).is_err());
        assert!(headers(&password("")).is_err());
        for wrong in ["", "tk a", "tk\r\nHost: b"] {
            let why = headers(&ServerAccess::Token(wrong.into())).unwrap_err();
            assert!(wrong.is_empty() || !why.contains(wrong), "{why}");
        }
        let own = |name: &str, value: &str| ServerAccess::Headers(vec![pair(name, value)]);
        assert!(headers(&own("X-Key", "a b")).is_ok());
        assert!(headers(&own("X Key", "a")).is_err());
        assert!(headers(&own("X-Key", "a\r\nHost: b")).is_err());
    }

    #[test]
    fn a_secret_is_not_written_in_a_log() {
        let all = [
            ServerAccess::Token("secret".into()),
            ServerAccess::Password {
                user: "ana".into(),
                password: "secret".into(),
            },
            ServerAccess::Headers(vec![pair("X-Key", "secret")]),
        ];
        for access in all {
            let said = format!("{access:?}");
            assert!(!said.contains("secret"), "{said}");
        }
    }

    #[test]
    fn a_server_is_shown_what_is_its_own_and_a_new_one_is_read() {
        let mark = std::env::temp_dir().join(format!("frus-push-access-{}", std::process::id()));
        let access = Access { mark: mark.clone() };
        let kept = |token: &str| {
            serde_json::to_string(&Kept {
                server: "https://a".into(),
                headers: vec![pair("Authorization", token)],
            })
            .unwrap()
        };
        let mut known = Known::default();
        let none = |_: &str| panic!("the store is asked for nothing");
        // No file: the store, which may show a prompt, is left alone.
        assert_eq!(
            access.headers_from("https://a", &mut known, none),
            Ok(vec![])
        );

        std::fs::write(&mark, "1").unwrap();
        let read = |_: &str| Ok(Some(kept("one")));
        let one = vec![pair("Authorization", "one")];
        assert_eq!(
            access.headers_from("https://a", &mut known, read),
            Ok(one.clone())
        );
        assert_eq!(access.headers_from("https://a", &mut known, none), Ok(one));
        assert_eq!(
            access.headers_from("https://b", &mut known, none),
            Ok(vec![])
        );

        // The window gave another.
        std::fs::write(&mark, "2").unwrap();
        for _ in 0..TRIES {
            let locked = access.headers_from("https://a", &mut known, |_| Err("locked".into()));
            assert_eq!(locked, Err("locked".into()));
        }
        assert!(access.headers_from("https://a", &mut known, none).is_err());
        std::fs::write(&mark, "3").unwrap();
        let read = |_: &str| Ok(Some(kept("three")));
        let three = vec![pair("Authorization", "three")];
        assert_eq!(
            access.headers_from("https://a", &mut known, read),
            Ok(three)
        );

        std::fs::remove_file(&mark).unwrap();
        assert_eq!(
            access.headers_from("https://a", &mut known, none),
            Ok(vec![])
        );
    }
}

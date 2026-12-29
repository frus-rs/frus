//! What the application keeps on the device: SQLite, so that the conversations are there at
//! once, without the server. In a browser there is no database: the conversations come from
//! the server again each time the page opens.

use frus::{params, prefs, Database, DatabaseError};
use messenger_protocol::Person;
use serde::de::DeserializeOwned;

use crate::models::message::Message;
use crate::models::messenger::{Account, Changes, Messenger, Place};

const ACCOUNT: &str = "account";

const SCHEMA: &[&str] = &[
    // What a message holds may grow: it is kept whole, and only what is searched for has a
    // column of its own.
    "CREATE TABLE messages (id TEXT PRIMARY KEY, at INTEGER NOT NULL, message TEXT NOT NULL)",
    "CREATE TABLE people (id TEXT PRIMARY KEY, person TEXT NOT NULL)",
    "CREATE TABLE place (only_one INTEGER PRIMARY KEY CHECK (only_one = 1), place TEXT NOT NULL)",
];

#[derive(Clone, Default)]
pub struct Store {
    db: Option<Database>,
}

fn text(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).expect("plain data")
}

impl Store {
    pub async fn open() -> Self {
        match frus::database("messenger.db")
            .migrations(SCHEMA)
            .open()
            .await
        {
            Ok(db) => Self { db: Some(db) },
            Err(DatabaseError::Unsupported) => Self::default(),
            Err(why) => {
                frus::log::warn!("the messages will not be kept: {why}");
                Self::default()
            }
        }
    }

    /// Who was signed in: small, and read before the first frame.
    pub fn account() -> Option<Account> {
        prefs().get(ACCOUNT)
    }

    pub fn keep_account(account: Option<&Account>) {
        let kept = match account {
            Some(account) => prefs().set(ACCOUNT, account),
            None => prefs().remove(ACCOUNT),
        };
        if let Err(why) = kept {
            frus::log::warn!("the account will not be kept: {why}");
        }
    }

    /// Everything there is, for `account`.
    pub async fn load(&self, account: Account) -> Messenger {
        let messages = self
            .all::<Message>("SELECT message FROM messages ORDER BY at")
            .await;
        let people = self.all::<Person>("SELECT person FROM people").await;
        let place = self.all::<Place>("SELECT place FROM place").await.pop();
        Messenger::restored(account, place.unwrap_or_default(), people, messages)
    }

    async fn all<T: DeserializeOwned>(&self, sql: &'static str) -> Vec<T> {
        let Some(db) = &self.db else {
            return Vec::new();
        };
        match db.query(sql, ()).await {
            Ok(rows) => rows
                .iter()
                .filter_map(|row| serde_json::from_str(&row.get::<String>(0).ok()?).ok())
                .collect(),
            Err(why) => {
                frus::log::warn!("{why}");
                Vec::new()
            }
        }
    }

    /// Writes what changed, all of it or nothing: a place written without its messages would
    /// lose them.
    pub async fn keep(&self, changes: Changes, place: Option<Place>) {
        let Some(db) = &self.db else { return };
        let written = db
            .transaction(move |tx| {
                for person in &changes.people {
                    tx.execute(
                        "INSERT OR REPLACE INTO people (id, person) VALUES (?1, ?2)",
                        params![person.id.clone(), text(person)],
                    )?;
                }
                for message in &changes.messages {
                    tx.execute(
                        "INSERT OR REPLACE INTO messages (id, at, message) VALUES (?1, ?2, ?3)",
                        params![message.id.clone(), message.at, text(message)],
                    )?;
                }
                if let Some(place) = &place {
                    tx.execute(
                        "INSERT OR REPLACE INTO place (only_one, place) VALUES (1, ?1)",
                        params![text(place)],
                    )?;
                }
                Ok(())
            })
            .await;
        if let Err(why) = written {
            frus::log::warn!("not kept: {why}");
        }
    }

    /// Forgets it all: another person signs in.
    pub async fn clear(&self) {
        let Some(db) = &self.db else { return };
        let all = "DELETE FROM messages; DELETE FROM people; DELETE FROM place;";
        if let Err(why) = db.execute_batch(all).await {
            frus::log::warn!("{why}");
        }
    }
}

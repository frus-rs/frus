//! What the application and its server say to each other: the same types on both sides, so
//! that a change made on one side only does not compile.
//!
//! | Request | Body | Answer |
//! | --- | --- | --- |
//! | `POST /join` | [`Join`] | [`Session`] |
//! | `GET /events?after=N&writing=W` | | [`News`]; waits up to 25 s when there are none |
//! | `POST /messages` | [`Outgoing`] | [`Message`] |
//! | `POST /receipts` | [`Receipts`] | |
//! | `POST /typing` | [`Typing`] | |
//! | `POST /media` | the bytes, with their `Content-Type` | [`Media`] |
//! | `GET /push` | | [`PushKey`] |
//! | `POST /push` | [`PushAddress`] | |
//! | `GET /media/ID` | | the bytes, or the `Range` of them asked for |
//!
//! Every request but `join`, `GET /push` and the reading of a media carries the session's token:
//! `Authorization: Bearer TOKEN`.

use serde::{Deserialize, Serialize};

/// The name someone asks to be known by.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Join {
    pub name: String,
}

/// What the server gives in exchange for a name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub me: Person,
    /// Sent with every request.
    pub token: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// The name in small letters, so that "Ada" and "ada" are one person.
    pub id: String,
    pub name: String,
}

/// What a message holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Body {
    Text {
        text: String,
    },
    /// Its size is known before it is downloaded, so the bubble does not change height.
    Photo {
        media: String,
        width: u32,
        height: u32,
    },
    Video {
        media: String,
        mime: String,
        seconds: u32,
        /// What it looks like, in the message itself: seen before the video is fetched.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview: Option<Preview>,
    },
    Voice {
        media: String,
        mime: String,
        seconds: u32,
    },
}

/// A small picture out of a video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    /// A JPEG of some ten kilobytes.
    #[serde(with = "text")]
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Bytes as JSON holds them: in base64.
mod text {
    use base64::prelude::{Engine as _, BASE64_STANDARD};
    use serde::{de::Error as _, Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&BASE64_STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(from)?;
        BASE64_STANDARD.decode(text).map_err(D::Error::custom)
    }
}

impl Body {
    /// The file it needs, if it needs one.
    pub fn media(&self) -> Option<&str> {
        match self {
            Body::Text { .. } => None,
            Body::Photo { media, .. } | Body::Video { media, .. } | Body::Voice { media, .. } => {
                Some(media)
            }
        }
    }

    /// The same, with its file known by `id`.
    pub fn with_media(mut self, id: &str) -> Self {
        match &mut self {
            Body::Text { .. } => {}
            Body::Photo { media, .. } | Body::Video { media, .. } | Body::Voice { media, .. } => {
                *media = id.to_owned();
            }
        }
        self
    }
}

/// Where a message has got to. In the order it goes through them: a message never goes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Sent,
    Delivered,
    Read,
}

/// A message being sent. Its id is the sender's: sent twice because the first answer was
/// lost, it is still one message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outgoing {
    pub id: String,
    pub to: String,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub from: String,
    pub to: String,
    pub body: Body,
    /// When the server took it, in milliseconds since 1970, UTC.
    pub at: i64,
    pub status: Status,
}

/// Messages that have arrived, or been read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receipts {
    pub ids: Vec<String>,
    pub status: Status,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Typing {
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub id: String,
}

/// The key the server signs its push messages with: a device asks for an address under it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PushKey {
    pub key: String,
}

/// Where the device of this session is reached while the application is closed, or nowhere any
/// more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PushAddress {
    pub address: Option<String>,
}

/// The value of a push message that says whose conversation it is about.
pub const CONVERSATION: &str = "conversation";

/// Something that happened, as each person is told of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// Someone there is to write to.
    Person(Person),
    /// A message, sent or received: one's own come back too, for one's other devices.
    Message(Message),
    /// Messages got further.
    Receipts(Receipts),
}

/// The answer to `GET /events`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct News {
    /// Changes when the server starts afresh, having forgotten everything: the numbers begin
    /// again.
    pub epoch: String,
    pub events: Vec<Event>,
    /// What to ask `after` next time.
    pub next: u64,
    /// Who is writing to the reader now.
    pub typing: Vec<String>,
    /// Stands for `typing`: given back as `writing` next time, it says what the reader is
    /// already showing, so that a change made between two requests is not missed. 0 is nobody.
    pub writing: u32,
}

//! One message, as this device keeps it.

use std::path::PathBuf;

use frus::ImageBytes;
use messenger_protocol::{Body, Message as Taken, Person, Status};
use serde::{Deserialize, Serialize};

/// Where a message has got to, seen from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Delivery {
    /// The server refused it, or its file is gone.
    Failed,
    /// Written here, not taken by the server yet: kept, and sent when it can be.
    Waiting,
    Sent,
    Delivered,
    Read,
}

impl From<Status> for Delivery {
    fn from(status: Status) -> Self {
        match status {
            Status::Sent => Delivery::Sent,
            Status::Delivered => Delivery::Delivered,
            Status::Read => Delivery::Read,
        }
    }
}

/// The file of a message made on this device, before the server has it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Local {
    /// Where it is, on a platform with files.
    pub path: Option<PathBuf>,
    /// The file itself, in a browser: gone with the page.
    #[serde(skip)]
    pub bytes: Option<ImageBytes>,
    /// Its type, for the server.
    pub mime: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    /// The other person, whoever wrote it.
    pub peer: String,
    pub outgoing: bool,
    pub body: Body,
    /// In milliseconds since 1970, UTC: the server's time once it has it.
    pub at: i64,
    /// As the server knows it: a received message is `Read` here once the server has been told.
    pub delivery: Delivery,
    /// Whether it was read on this device, or needs no reading.
    pub seen: bool,
    pub local: Option<Local>,
}

impl Message {
    /// What the server says of a message, for `me`.
    pub fn from_server(taken: Taken, me: &str) -> Self {
        let outgoing = taken.from == me;
        Self {
            id: taken.id,
            peer: if outgoing { taken.to } else { taken.from },
            outgoing,
            body: taken.body,
            at: taken.at,
            delivery: taken.status.into(),
            seen: outgoing || taken.status == Status::Read,
            local: None,
        }
    }

    /// The line the list of conversations shows.
    pub fn summary(&self) -> String {
        match &self.body {
            Body::Text { text } => text.split_whitespace().collect::<Vec<_>>().join(" "),
            Body::Photo { .. } => "Photo".into(),
            // How long it is is not known of every file.
            Body::Video { seconds: 0, .. } => "Video".into(),
            Body::Video { seconds, .. } => format!("Video, {}", length(*seconds)),
            Body::Voice { seconds, .. } => format!("Voice message, {}", length(*seconds)),
        }
    }
}

/// `75` seconds as `1:15`.
pub fn length(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A line of the list of conversations.
#[derive(Clone, Debug, PartialEq)]
pub struct Conversation {
    pub person: Person,
    pub last: Option<Message>,
    pub unread: usize,
    pub typing: bool,
}

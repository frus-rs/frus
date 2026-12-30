// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The frames of RFC 6455: messages cut into them, and put back together.

use super::WebSocketMessage;

const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

/// What came from the server.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Incoming {
    Message(WebSocketMessage),
    Ping(Vec<u8>),
    Pong,
    Close(Option<u16>, String),
}

/// What breaks the protocol: the code to close with, and why.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Broken(pub u16, pub &'static str);

fn broken<T>(why: &'static str) -> Result<T, Broken> {
    Err(Broken(1002, why))
}

/// Puts the server's messages together from bytes that come in any pieces.
pub(super) struct Decoder {
    bytes: Vec<u8>,
    /// How much of `bytes` was read.
    read: usize,
    /// A message whose end has not come, and whether it is text.
    message: Option<(bool, Vec<u8>)>,
    largest: usize,
}

impl Decoder {
    pub fn new(largest: usize) -> Self {
        Self {
            bytes: Vec::new(),
            read: 0,
            message: None,
            largest,
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.bytes.drain(..self.read);
        self.read = 0;
        self.bytes.extend_from_slice(bytes);
    }

    /// What there is in the bytes given so far; `None` when more are needed.
    pub fn next(&mut self) -> Result<Option<Incoming>, Broken> {
        while let Some((last, kind, payload)) = self.frame()? {
            if kind >= CLOSE {
                return control(kind, payload).map(Some);
            }
            let mut message = match (kind, self.message.take()) {
                (CONTINUATION, Some(begun)) => begun,
                (CONTINUATION, None) => return broken("a continuation of nothing"),
                (_, Some(_)) => return broken("a message inside another"),
                (kind, None) => (kind == TEXT, Vec::new()),
            };
            message.1.extend(payload);
            if !last {
                self.message = Some(message);
                continue;
            }
            let (text, bytes) = message;
            if !text {
                return Ok(Some(Incoming::Message(WebSocketMessage::Binary(bytes))));
            }
            return match String::from_utf8(bytes) {
                Ok(text) => Ok(Some(Incoming::Message(WebSocketMessage::Text(text)))),
                Err(_) => Err(Broken(1007, "a text that is not UTF-8")),
            };
        }
        Ok(None)
    }

    /// The next whole frame: whether it ends its message, its kind and what it holds.
    fn frame(&mut self) -> Result<Option<(bool, u8, Vec<u8>)>, Broken> {
        let bytes = &self.bytes[self.read..];
        let &[first, second, ..] = bytes else {
            return Ok(None);
        };
        let (last, kind) = (first & 0x80 != 0, first & 0x0f);
        if first & 0x70 != 0 {
            return broken("an extension nobody asked for");
        }
        if !matches!(kind, CONTINUATION | TEXT | BINARY | CLOSE | PING | PONG) {
            return broken("an unknown kind of frame");
        }
        if second & 0x80 != 0 {
            return broken("a masked frame from a server");
        }
        let (start, length) = match second & 0x7f {
            126 => match bytes.get(2..4) {
                Some(long) => (4, u64::from(u16::from_be_bytes(long.try_into().unwrap()))),
                None => return Ok(None),
            },
            127 => match bytes.get(2..10) {
                Some(long) => (10, u64::from_be_bytes(long.try_into().unwrap())),
                None => return Ok(None),
            },
            short => (2, u64::from(short)),
        };
        if kind >= CLOSE && (!last || length > 125) {
            return broken("a control frame too long or in pieces");
        }
        let begun = self.message.as_ref().map_or(0, |(_, begun)| begun.len());
        // Before it is received: the room for it is never taken.
        if length > self.largest.saturating_sub(begun) as u64 {
            return Err(Broken(1009, "a message larger than the limit"));
        }
        let end = start + length as usize;
        let Some(payload) = bytes.get(start..end) else {
            return Ok(None);
        };
        let payload = payload.to_vec();
        self.read += end;
        Ok(Some((last, kind, payload)))
    }
}

fn control(kind: u8, payload: Vec<u8>) -> Result<Incoming, Broken> {
    match kind {
        PING => return Ok(Incoming::Ping(payload)),
        PONG => return Ok(Incoming::Pong),
        _ => {}
    }
    match payload.as_slice() {
        [] => Ok(Incoming::Close(None, String::new())),
        [_] => broken("half a close code"),
        [high, low, reason @ ..] => {
            let code = u16::from_be_bytes([*high, *low]);
            if !matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999) {
                return broken("a close code that is not one");
            }
            match std::str::from_utf8(reason) {
                Ok(reason) => Ok(Incoming::Close(Some(code), reason.to_owned())),
                Err(_) => Err(Broken(1007, "a reason to close that is not UTF-8")),
            }
        }
    }
}

/// What this side sends.
#[derive(Debug)]
pub(super) enum Outgoing {
    Message(WebSocketMessage),
    Ping,
    Pong(Vec<u8>),
    Close(Option<u16>, String),
}

impl Outgoing {
    /// The frame, under `mask` as everything a client sends must be.
    pub fn frame(self, mask: [u8; 4]) -> Vec<u8> {
        let (kind, payload) = match self {
            Self::Message(WebSocketMessage::Text(text)) => (TEXT, text.into_bytes()),
            Self::Message(WebSocketMessage::Binary(bytes)) => (BINARY, bytes),
            Self::Ping => (PING, Vec::new()),
            Self::Pong(payload) => (PONG, payload),
            Self::Close(None, _) => (CLOSE, Vec::new()),
            Self::Close(Some(code), reason) => {
                let mut payload = code.to_be_bytes().to_vec();
                payload.extend(reason.as_bytes());
                (CLOSE, payload)
            }
        };
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | kind);
        match payload.len() {
            short @ 0..=125 => frame.push(0x80 | short as u8),
            long @ 126..=0xffff => {
                frame.push(0x80 | 126);
                frame.extend((long as u16).to_be_bytes());
            }
            longer => {
                frame.push(0x80 | 127);
                frame.extend((longer as u64).to_be_bytes());
            }
        }
        frame.extend(mask);
        let masked = payload.iter().zip(mask.iter().cycle());
        frame.extend(masked.map(|(byte, mask)| byte ^ mask));
        frame
    }
}

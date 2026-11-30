// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The wire format between Rust and a plugin's native side (milestone 863): compact, binary,
//! versioned.
//!
//! ```text
//! message := version:u8 value            (version is 1)
//! value   := 0x00                        null
//!          | 0x01 | 0x02                 false | true
//!          | 0x03 varint(zigzag(i64))    integer
//!          | 0x04 f64 (8 bytes, little-endian)
//!          | 0x05 varint(len) utf-8      text
//!          | 0x06 varint(len) bytes
//!          | 0x07 varint(count) value*   list
//!          | 0x08 varint(count) (value value)*   map, key then value
//! varint  := unsigned LEB128 (7 bits a byte, the high bit says another follows)
//! ```
//!
//! An error's payload is a message holding the map `{code, message, details}`.
//!
//! The same format is written and read by the runtimes frus ships for the native sides
//! (`PluginCodec.java`, `FrusPluginCodec.swift`) and by a library behind the C interface
//! ([`CHandler`](super::CHandler)). A reader refuses a message of a newer version than its own
//! rather than misreading it, so a plugin built against a newer runtime fails with a
//! `codec` error naming both versions.

use super::{PluginError, Value};

/// The version this build writes, and the newest it reads.
pub const VERSION: u8 = 1;

const NULL: u8 = 0x00;
const FALSE: u8 = 0x01;
const TRUE: u8 = 0x02;
const INT: u8 = 0x03;
const FLOAT: u8 = 0x04;
const STRING: u8 = 0x05;
const BYTES: u8 = 0x06;
const LIST: u8 = 0x07;
const MAP: u8 = 0x08;

/// How deep lists and maps may nest: a message deeper than this is refused, not followed
/// until the stack runs out.
const MAX_DEPTH: usize = 128;

/// `value` as a message: the version, then the value.
pub fn encode(value: &Value) -> Vec<u8> {
    let mut out = Vec::with_capacity(16);
    out.push(VERSION);
    write(&mut out, value);
    out
}

/// The value a message holds. A message of a newer version, a tag this version does not know,
/// text that is not UTF-8, a length past the end or bytes left over are `codec` errors.
pub fn decode(bytes: &[u8]) -> Result<Value, PluginError> {
    let (&version, rest) = bytes
        .split_first()
        .ok_or_else(|| PluginError::codec("an empty message"))?;
    if version == 0 || version > VERSION {
        return Err(PluginError::codec(format!(
            "a message of version {version}; this side reads up to version {VERSION}"
        )));
    }
    let mut reader = Reader { bytes: rest, at: 0 };
    let value = reader.value(0)?;
    if reader.at != rest.len() {
        return Err(PluginError::codec(format!(
            "{} bytes after the value",
            rest.len() - reader.at
        )));
    }
    Ok(value)
}

/// An error as a message: the map `{code, message, details}`.
pub fn encode_error(error: &PluginError) -> Vec<u8> {
    encode(&error.to_value())
}

/// The error a message holds. A message that is not an error's map becomes a `codec` error
/// saying so, rather than a second failure.
pub fn decode_error(bytes: &[u8]) -> PluginError {
    match decode(bytes) {
        Ok(value) => PluginError::from_value(value),
        Err(error) => error,
    }
}

fn write(out: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Null => out.push(NULL),
        Value::Bool(false) => out.push(FALSE),
        Value::Bool(true) => out.push(TRUE),
        Value::Int(i) => {
            out.push(INT);
            varint(out, ((i << 1) ^ (i >> 63)) as u64);
        }
        Value::Float(f) => {
            out.push(FLOAT);
            out.extend_from_slice(&f.to_le_bytes());
        }
        Value::String(s) => {
            out.push(STRING);
            varint(out, s.len() as u64);
            out.extend_from_slice(s.as_bytes());
        }
        Value::Bytes(b) => {
            out.push(BYTES);
            varint(out, b.len() as u64);
            out.extend_from_slice(b);
        }
        Value::List(items) => {
            out.push(LIST);
            varint(out, items.len() as u64);
            for item in items {
                write(out, item);
            }
        }
        Value::Map(entries) => {
            out.push(MAP);
            varint(out, entries.len() as u64);
            for (key, value) in entries {
                write(out, key);
                write(out, value);
            }
        }
    }
}

fn varint(out: &mut Vec<u8>, mut n: u64) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, PluginError> {
        let byte = *self
            .bytes
            .get(self.at)
            .ok_or_else(|| PluginError::codec("the message ends inside a value"))?;
        self.at += 1;
        Ok(byte)
    }

    fn varint(&mut self) -> Result<u64, PluginError> {
        let mut n: u64 = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            n |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(n);
            }
        }
        Err(PluginError::codec(
            "a length or integer longer than 64 bits",
        ))
    }

    /// `n` bytes, which must be there: a length is never trusted past the message's end.
    fn take(&mut self, n: u64) -> Result<&[u8], PluginError> {
        let left = (self.bytes.len() - self.at) as u64;
        if n > left {
            return Err(PluginError::codec(format!(
                "a length of {n} with {left} bytes left"
            )));
        }
        let slice = &self.bytes[self.at..self.at + n as usize];
        self.at += n as usize;
        Ok(slice)
    }

    /// A count of items each at least `per` bytes long, checked against what is left.
    fn count(&mut self, per: u64) -> Result<usize, PluginError> {
        let n = self.varint()?;
        let left = (self.bytes.len() - self.at) as u64;
        if n.saturating_mul(per) > left {
            return Err(PluginError::codec(format!(
                "{n} items with {left} bytes left"
            )));
        }
        Ok(n as usize)
    }

    fn value(&mut self, depth: usize) -> Result<Value, PluginError> {
        if depth > MAX_DEPTH {
            return Err(PluginError::codec(format!(
                "lists or maps nested deeper than {MAX_DEPTH}"
            )));
        }
        Ok(match self.byte()? {
            NULL => Value::Null,
            FALSE => Value::Bool(false),
            TRUE => Value::Bool(true),
            INT => {
                let z = self.varint()?;
                Value::Int(((z >> 1) as i64) ^ -((z & 1) as i64))
            }
            FLOAT => {
                let bytes: [u8; 8] = self.take(8)?.try_into().expect("eight bytes");
                Value::Float(f64::from_le_bytes(bytes))
            }
            STRING => {
                let n = self.varint()?;
                let bytes = self.take(n)?;
                Value::String(
                    std::str::from_utf8(bytes)
                        .map_err(|_| PluginError::codec("text that is not UTF-8"))?
                        .to_owned(),
                )
            }
            BYTES => {
                let n = self.varint()?;
                Value::Bytes(self.take(n)?.to_vec())
            }
            LIST => {
                let n = self.count(1)?;
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    items.push(self.value(depth + 1)?);
                }
                Value::List(items)
            }
            MAP => {
                let n = self.count(2)?;
                let mut entries = Vec::with_capacity(n);
                for _ in 0..n {
                    let key = self.value(depth + 1)?;
                    let value = self.value(depth + 1)?;
                    entries.push((key, value));
                }
                Value::Map(entries)
            }
            tag => {
                return Err(PluginError::codec(format!(
                    "an unknown tag 0x{tag:02x} (a newer writer?)"
                )))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(value: Value) {
        assert_eq!(decode(&encode(&value)).unwrap(), value, "{value:?}");
    }

    #[test]
    fn every_kind_of_value_comes_back_as_it_went() {
        round_trip(Value::Null);
        round_trip(Value::Bool(true));
        round_trip(Value::Bool(false));
        for i in [0, 1, -1, 63, -64, 64, 300, -300, i64::MAX, i64::MIN] {
            round_trip(Value::Int(i));
        }
        for f in [0.0, -0.5, 1e300, f64::INFINITY, f64::MIN_POSITIVE] {
            round_trip(Value::Float(f));
        }
        round_trip(Value::String(String::new()));
        round_trip(Value::String("batterie à 42 % 🔋".into()));
        round_trip(Value::Bytes(vec![0, 255, 7]));
        round_trip(Value::List(vec![
            Value::Int(1),
            Value::Null,
            Value::from("x"),
        ]));
        round_trip(Value::map([
            ("level", Value::Float(0.42)),
            ("state", Value::from("charging")),
            (
                "nested",
                Value::Map(vec![(Value::Int(7), Value::List(vec![]))]),
            ),
        ]));
        // NaN is not equal to itself; its bits come back.
        let Value::Float(nan) = decode(&encode(&Value::Float(f64::NAN))).unwrap() else {
            panic!()
        };
        assert!(nan.is_nan());
    }

    #[test]
    fn the_format_is_compact_and_fixed() {
        // The bytes other languages' runtimes are written against: any change here is a new
        // version of the format.
        assert_eq!(encode(&Value::Null), [1, 0]);
        assert_eq!(encode(&Value::Bool(true)), [1, 2]);
        assert_eq!(encode(&Value::Int(-1)), [1, 3, 1]);
        assert_eq!(encode(&Value::Int(150)), [1, 3, 0xac, 0x02]);
        assert_eq!(encode(&Value::from("hi")), [1, 5, 2, b'h', b'i']);
        assert_eq!(
            encode(&Value::Float(1.0)),
            [1, 4, 0, 0, 0, 0, 0, 0, 0xf0, 0x3f]
        );
        assert_eq!(
            encode(&Value::map([("a", Value::Int(1))])),
            [1, 8, 1, 5, 1, b'a', 3, 2]
        );
        // A small integer is one byte, not eight.
        assert_eq!(encode(&Value::Int(42)).len(), 3);
    }

    #[test]
    fn a_newer_version_is_refused_by_name() {
        let error = decode(&[2, 0]).unwrap_err();
        assert_eq!(error.code, "codec");
        assert!(error.message.contains("version 2"), "{}", error.message);
        assert!(
            error.message.contains("up to version 1"),
            "{}",
            error.message
        );
        assert_eq!(decode(&[0, 0]).unwrap_err().code, "codec");
    }

    #[test]
    fn broken_messages_are_errors_not_panics() {
        for broken in [
            &[][..],
            &[1],
            &[1, 0x42],
            &[1, 5, 10, b'a'],
            &[1, 5, 1, 0xff],
            &[1, 4, 0, 0],
            &[1, 7, 0xff, 0xff, 0xff, 0xff, 0x0f],
            &[1, 8, 3, 0],
            &[
                1, 3, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01,
            ],
            &[1, 0, 0],
        ] {
            assert_eq!(decode(broken).unwrap_err().code, "codec", "{broken:?}");
        }
        // Nesting deeper than allowed stops, not overflows.
        let mut deep = vec![1];
        for _ in 0..1000 {
            deep.extend_from_slice(&[7, 1]);
        }
        deep.push(0);
        assert!(decode(&deep).unwrap_err().message.contains("nested"));
    }

    #[test]
    fn errors_cross_with_their_code_message_and_details() {
        let error = PluginError::new("no_battery", "this computer has no battery")
            .with_details(Value::map([("supply", Value::from("AC"))]));
        let back = decode_error(&encode_error(&error));
        assert_eq!(back, error);
        // A payload that is not an error says so.
        let odd = decode_error(&encode(&Value::Int(3)));
        assert_eq!(odd.code, "codec");
    }
}

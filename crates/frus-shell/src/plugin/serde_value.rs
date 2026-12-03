// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `serde` types to and from [`Value`] (milestone 863).
//!
//! A struct is a map keyed by its field names; a unit variant is its name; a variant with
//! content is a one-entry map `{name: content}`; `None` and `()` are null; a tuple is a list;
//! bytes (`serde_bytes`, or a `Vec<u8>` serialized as bytes) are bytes. Integers are 64-bit:
//! a `u64` past `i64::MAX` is refused rather than wrapped.

use serde::de::{self, DeserializeOwned, IntoDeserializer, Visitor};
use serde::ser::{self, Serialize};

use super::{PluginError, Value};

/// A `serde` value as a [`Value`].
pub fn to_value<T: Serialize + ?Sized>(value: &T) -> Result<Value, PluginError> {
    value.serialize(ValueSerializer).map_err(Error::into_plugin)
}

/// A [`Value`] as a `serde` type; a `codec` error naming what did not fit.
pub fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, PluginError> {
    T::deserialize(value).map_err(Error::into_plugin)
}

/// What `serde` reports while converting.
#[derive(Debug)]
pub struct Error(String);

impl Error {
    fn into_plugin(self) -> PluginError {
        PluginError::codec(self.0)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl ser::Error for Error {
    fn custom<T: std::fmt::Display>(msg: T) -> Self {
        Error(msg.to_string())
    }
}

impl de::Error for Error {
    fn custom<T: std::fmt::Display>(msg: T) -> Self {
        Error(msg.to_string())
    }
}

// --- Serializing -------------------------------------------------------------------------

struct ValueSerializer;

struct SeqSerializer {
    items: Vec<Value>,
    /// The variant's name, for a tuple variant: `{name: [items]}`.
    variant: Option<&'static str>,
}

struct MapSerializer {
    entries: Vec<(Value, Value)>,
    key: Option<Value>,
    variant: Option<&'static str>,
}

fn wrap(variant: Option<&'static str>, value: Value) -> Value {
    match variant {
        Some(name) => Value::Map(vec![(Value::String(name.into()), value)]),
        None => value,
    }
}

impl ser::Serializer for ValueSerializer {
    type Ok = Value;
    type Error = Error;
    type SerializeSeq = SeqSerializer;
    type SerializeTuple = SeqSerializer;
    type SerializeTupleStruct = SeqSerializer;
    type SerializeTupleVariant = SeqSerializer;
    type SerializeMap = MapSerializer;
    type SerializeStruct = MapSerializer;
    type SerializeStructVariant = MapSerializer;

    fn serialize_bool(self, v: bool) -> Result<Value, Error> {
        Ok(Value::Bool(v))
    }
    fn serialize_i8(self, v: i8) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_i16(self, v: i16) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_i32(self, v: i32) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_i64(self, v: i64) -> Result<Value, Error> {
        Ok(Value::Int(v))
    }
    fn serialize_u8(self, v: u8) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_u16(self, v: u16) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_u32(self, v: u32) -> Result<Value, Error> {
        Ok(Value::Int(v.into()))
    }
    fn serialize_u64(self, v: u64) -> Result<Value, Error> {
        i64::try_from(v)
            .map(Value::Int)
            .map_err(|_| Error(format!("{v} does not fit a 64-bit signed integer")))
    }
    fn serialize_f32(self, v: f32) -> Result<Value, Error> {
        Ok(Value::Float(v.into()))
    }
    fn serialize_f64(self, v: f64) -> Result<Value, Error> {
        Ok(Value::Float(v))
    }
    fn serialize_char(self, v: char) -> Result<Value, Error> {
        Ok(Value::String(v.to_string()))
    }
    fn serialize_str(self, v: &str) -> Result<Value, Error> {
        Ok(Value::String(v.to_owned()))
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<Value, Error> {
        Ok(Value::Bytes(v.to_vec()))
    }
    fn serialize_none(self) -> Result<Value, Error> {
        Ok(Value::Null)
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<Value, Error> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<Value, Error> {
        Ok(Value::Null)
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<Value, Error> {
        Ok(Value::Null)
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<Value, Error> {
        Ok(Value::String(variant.into()))
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<Value, Error> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Value, Error> {
        Ok(wrap(Some(variant), value.serialize(ValueSerializer)?))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<SeqSerializer, Error> {
        Ok(SeqSerializer {
            items: Vec::with_capacity(len.unwrap_or(0)),
            variant: None,
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<SeqSerializer, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<SeqSerializer, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<SeqSerializer, Error> {
        Ok(SeqSerializer {
            items: Vec::with_capacity(len),
            variant: Some(variant),
        })
    }
    fn serialize_map(self, len: Option<usize>) -> Result<MapSerializer, Error> {
        Ok(MapSerializer {
            entries: Vec::with_capacity(len.unwrap_or(0)),
            key: None,
            variant: None,
        })
    }
    fn serialize_struct(self, _name: &'static str, len: usize) -> Result<MapSerializer, Error> {
        self.serialize_map(Some(len))
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<MapSerializer, Error> {
        Ok(MapSerializer {
            entries: Vec::with_capacity(len),
            key: None,
            variant: Some(variant),
        })
    }
}

impl ser::SerializeSeq for SeqSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.items.push(value.serialize(ValueSerializer)?);
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        Ok(wrap(self.variant, Value::List(self.items)))
    }
}

impl ser::SerializeTuple for SeqSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, Error> {
        ser::SerializeSeq::end(self)
    }
}

impl ser::SerializeTupleStruct for SeqSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, Error> {
        ser::SerializeSeq::end(self)
    }
}

impl ser::SerializeTupleVariant for SeqSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, Error> {
        ser::SerializeSeq::end(self)
    }
}

impl ser::SerializeMap for MapSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Error> {
        self.key = Some(key.serialize(ValueSerializer)?);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        let key = self
            .key
            .take()
            .ok_or_else(|| Error("a map value without its key".into()))?;
        self.entries.push((key, value.serialize(ValueSerializer)?));
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        Ok(wrap(self.variant, Value::Map(self.entries)))
    }
}

impl ser::SerializeStruct for MapSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        self.entries
            .push((Value::String(key.into()), value.serialize(ValueSerializer)?));
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        ser::SerializeMap::end(self)
    }
}

impl ser::SerializeStructVariant for MapSerializer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        ser::SerializeStruct::serialize_field(self, key, value)
    }
    fn end(self) -> Result<Value, Error> {
        ser::SerializeMap::end(self)
    }
}

impl Serialize for Value {
    fn serialize<S: ser::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use ser::{SerializeMap, SerializeSeq};
        match self {
            Value::Null => serializer.serialize_unit(),
            Value::Bool(b) => serializer.serialize_bool(*b),
            Value::Int(i) => serializer.serialize_i64(*i),
            Value::Float(f) => serializer.serialize_f64(*f),
            Value::String(s) => serializer.serialize_str(s),
            Value::Bytes(b) => serializer.serialize_bytes(b),
            Value::List(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Value::Map(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (k, v) in entries {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

// --- Deserializing -----------------------------------------------------------------------

impl Value {
    fn kind(&self) -> de::Unexpected<'_> {
        match self {
            Value::Null => de::Unexpected::Unit,
            Value::Bool(b) => de::Unexpected::Bool(*b),
            Value::Int(i) => de::Unexpected::Signed(*i),
            Value::Float(f) => de::Unexpected::Float(*f),
            Value::String(s) => de::Unexpected::Str(s),
            Value::Bytes(b) => de::Unexpected::Bytes(b),
            Value::List(_) => de::Unexpected::Seq,
            Value::Map(_) => de::Unexpected::Map,
        }
    }
}

impl<'de> de::Deserialize<'de> for Value {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Value, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Value;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any value")
            }
            fn visit_unit<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_none<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_some<D: de::Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
                <Value as de::Deserialize>::deserialize(d)
            }
            fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
                Ok(Value::Bool(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
                Ok(Value::Int(v))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Value, E> {
                i64::try_from(v)
                    .map(Value::Int)
                    .map_err(|_| E::custom(format!("{v} does not fit a 64-bit signed integer")))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
                Ok(Value::Float(v))
            }
            fn visit_str<E>(self, v: &str) -> Result<Value, E> {
                Ok(Value::String(v.to_owned()))
            }
            fn visit_string<E>(self, v: String) -> Result<Value, E> {
                Ok(Value::String(v))
            }
            fn visit_bytes<E>(self, v: &[u8]) -> Result<Value, E> {
                Ok(Value::Bytes(v.to_vec()))
            }
            fn visit_byte_buf<E>(self, v: Vec<u8>) -> Result<Value, E> {
                Ok(Value::Bytes(v))
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Value::List(items))
            }
            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Value::Map(entries))
            }
        }
        deserializer.deserialize_any(V)
    }
}

impl<'de> IntoDeserializer<'de, Error> for Value {
    type Deserializer = Value;
    fn into_deserializer(self) -> Value {
        self
    }
}

/// Integers: an integral float is taken too (JavaScript's numbers are floats).
macro_rules! int_method {
    ($method:ident) => {
        fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
            match self {
                Value::Float(f) if f.fract() == 0.0 && f.abs() < 9.2e18 => {
                    visitor.visit_i64(f as i64)
                }
                other => other.deserialize_any(visitor),
            }
        }
    };
}

impl<'de> de::Deserializer<'de> for Value {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            Value::Null => visitor.visit_unit(),
            Value::Bool(b) => visitor.visit_bool(b),
            Value::Int(i) => visitor.visit_i64(i),
            Value::Float(f) => visitor.visit_f64(f),
            Value::String(s) => visitor.visit_string(s),
            Value::Bytes(b) => visitor.visit_byte_buf(b),
            Value::List(items) => {
                let mut seq = de::value::SeqDeserializer::new(items.into_iter());
                let value = visitor.visit_seq(&mut seq)?;
                seq.end()?;
                Ok(value)
            }
            Value::Map(entries) => {
                let mut map = de::value::MapDeserializer::new(entries.into_iter());
                let value = visitor.visit_map(&mut map)?;
                map.end()?;
                Ok(value)
            }
        }
    }

    int_method!(deserialize_i8);
    int_method!(deserialize_i16);
    int_method!(deserialize_i32);
    int_method!(deserialize_i64);
    int_method!(deserialize_u8);
    int_method!(deserialize_u16);
    int_method!(deserialize_u32);
    int_method!(deserialize_u64);

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            Value::Null => visitor.visit_none(),
            other => visitor.visit_some(other),
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        // A side with no "unit" sends anything for it: what matters is that it answered.
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            Value::Bytes(b) => visitor.visit_byte_buf(b),
            other => other.deserialize_any(visitor),
        }
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_bytes(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self {
            Value::String(variant) => visitor.visit_enum(variant.into_deserializer()),
            Value::Map(mut entries) if entries.len() == 1 => {
                let (key, content) = entries.pop().expect("one entry");
                let Value::String(variant) = key else {
                    return Err(de::Error::invalid_type(key.kind(), &"a variant's name"));
                };
                visitor.visit_enum(EnumAccess { variant, content })
            }
            other => Err(de::Error::invalid_type(
                other.kind(),
                &"a variant's name, or a map of one entry",
            )),
        }
    }

    serde::forward_to_deserialize_any! {
        bool f32 f64 char str string seq tuple tuple_struct map struct identifier ignored_any
        i128 u128
    }
}

struct EnumAccess {
    variant: String,
    content: Value,
}

impl<'de> de::EnumAccess<'de> for EnumAccess {
    type Error = Error;
    type Variant = VariantAccess;
    fn variant_seed<V: de::DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, VariantAccess), Error> {
        let variant =
            seed.deserialize(de::value::StringDeserializer::<Error>::new(self.variant))?;
        Ok((
            variant,
            VariantAccess {
                content: self.content,
            },
        ))
    }
}

struct VariantAccess {
    content: Value,
}

impl<'de> de::VariantAccess<'de> for VariantAccess {
    type Error = Error;
    fn unit_variant(self) -> Result<(), Error> {
        Ok(())
    }
    fn newtype_variant_seed<T: de::DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        seed.deserialize(self.content)
    }
    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, visitor: V) -> Result<V::Value, Error> {
        de::Deserializer::deserialize_seq(self.content, visitor)
    }
    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        de::Deserializer::deserialize_map(self.content, visitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    #[serde(rename_all = "snake_case")]
    enum State {
        Charging,
        Discharging,
        Full,
        Unknown,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    struct Battery {
        level: f64,
        state: State,
        minutes_left: Option<u32>,
        tags: Vec<String>,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    enum Shape {
        Point,
        Circle(f64),
        Pair(i32, i32),
        Rect { w: u16, h: u16 },
    }

    fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: T) {
        let as_value = to_value(&value).unwrap();
        // Through the wire too: what a native side would hand back.
        let wired = super::super::codec::decode(&super::super::codec::encode(&as_value)).unwrap();
        assert_eq!(from_value::<T>(wired).unwrap(), value);
    }

    #[test]
    fn structs_enums_and_options_round_trip() {
        round_trip(Battery {
            level: 0.42,
            state: State::Charging,
            minutes_left: Some(90),
            tags: vec!["main".into()],
        });
        round_trip(Battery {
            level: 1.0,
            state: State::Full,
            minutes_left: None,
            tags: vec![],
        });
        round_trip(vec![
            Shape::Point,
            Shape::Circle(2.5),
            Shape::Pair(-1, 7),
            Shape::Rect { w: 3, h: 4 },
        ]);
        round_trip((1u8, "two".to_string(), 3.5f32, 'x', true));
        round_trip(BTreeMap::from([("a".to_string(), 1i64), ("b".into(), -2)]));
        round_trip(());
        round_trip(Value::map([("raw", Value::Bytes(vec![1, 2]))]));
    }

    /// Milestone 881: what `serde` writes for each tagging of an enum carrying data, and for
    /// flattened fields — the forms the generated Java, Swift and TypeScript read and write
    /// (`frus-cli`'s `the_java_stub_reads_and_writes_what_serde_writes` sends these same maps).
    #[test]
    fn tagged_enums_and_flattened_fields_have_the_forms_the_other_sides_read() {
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Meta {
            author: String,
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Event {
            Start,
            Moved { x: f64 },
            Wrapped(Meta),
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        #[serde(tag = "t", content = "c")]
        enum Msg {
            Ping,
            Text(String),
            Two(u8, u8),
            Named { n: u8 },
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Page {
            title: String,
            #[serde(flatten)]
            meta: Meta,
            #[serde(flatten)]
            rest: BTreeMap<String, i64>,
        }
        let s = |text: &str| Value::from(text);
        let forms: Vec<(Value, Value)> = vec![
            (to_value(&Shape::Point).unwrap(), s("Point")),
            (
                to_value(&Shape::Circle(2.5)).unwrap(),
                Value::map([("Circle", Value::Float(2.5))]),
            ),
            (
                to_value(&Shape::Pair(-1, 7)).unwrap(),
                Value::map([("Pair", Value::List(vec![Value::Int(-1), Value::Int(7)]))]),
            ),
            (
                to_value(&Shape::Rect { w: 3, h: 4 }).unwrap(),
                Value::map([(
                    "Rect",
                    Value::map([("w", Value::Int(3)), ("h", Value::Int(4))]),
                )]),
            ),
            (
                to_value(&Event::Start).unwrap(),
                Value::map([("kind", s("start"))]),
            ),
            (
                to_value(&Event::Moved { x: 1.5 }).unwrap(),
                Value::map([("kind", s("moved")), ("x", Value::Float(1.5))]),
            ),
            (
                to_value(&Event::Wrapped(Meta {
                    author: "ann".into(),
                }))
                .unwrap(),
                Value::map([("kind", s("wrapped")), ("author", s("ann"))]),
            ),
            (
                to_value(&Msg::Ping).unwrap(),
                Value::map([("t", s("Ping"))]),
            ),
            (
                to_value(&Msg::Text("hi".into())).unwrap(),
                Value::map([("t", s("Text")), ("c", s("hi"))]),
            ),
            (
                to_value(&Msg::Two(1, 2)).unwrap(),
                Value::map([
                    ("t", s("Two")),
                    ("c", Value::List(vec![Value::Int(1), Value::Int(2)])),
                ]),
            ),
            (
                to_value(&Msg::Named { n: 7 }).unwrap(),
                Value::map([("t", s("Named")), ("c", Value::map([("n", Value::Int(7))]))]),
            ),
            (
                to_value(&Page {
                    title: "T".into(),
                    meta: Meta {
                        author: "ann".into(),
                    },
                    rest: BTreeMap::from([("views".to_string(), 3)]),
                })
                .unwrap(),
                Value::map([
                    ("title", s("T")),
                    ("author", s("ann")),
                    ("views", Value::Int(3)),
                ]),
            ),
        ];
        for (written, form) in forms {
            assert_eq!(written, form);
        }
        // And read back from what a native side sends, through the wire.
        round_trip(Event::Moved { x: 1.5 });
        round_trip(Event::Wrapped(Meta {
            author: "ann".into(),
        }));
        round_trip(Msg::Two(1, 2));
        round_trip(Msg::Ping);
        round_trip(Page {
            title: "T".into(),
            meta: Meta {
                author: "ann".into(),
            },
            rest: BTreeMap::from([("views".to_string(), 3)]),
        });
    }

    /// Milestone 885: what `serde` writes for an untagged enum and for enums flattened into a
    /// struct — the forms `frus-cli`'s
    /// `the_java_stub_reads_untagged_and_flattened_enums_as_serde_does` sends and expects back.
    #[test]
    fn untagged_and_flattened_enums_have_the_forms_the_other_sides_read() {
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        #[serde(untagged)]
        enum Reading {
            Nothing,
            Number(f64),
            Word(String),
            Pair(i32, i32),
            Point {
                x: f64,
                #[serde(default)]
                label: Option<String>,
            },
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        enum Mode {
            Off,
            Level(u8),
            Range(u8, u8),
            Named { n: String },
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        #[serde(tag = "kind")]
        enum Kind {
            A,
            B { b: u8 },
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Setting {
            name: String,
            #[serde(flatten)]
            mode: Mode,
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct Tagged {
            id: u8,
            #[serde(flatten)]
            kind: Kind,
        }
        let s = |text: &str| Value::from(text);
        let forms: Vec<(Value, Value)> = vec![
            (to_value(&Reading::Nothing).unwrap(), Value::Null),
            (to_value(&Reading::Number(2.5)).unwrap(), Value::Float(2.5)),
            (to_value(&Reading::Word("w".into())).unwrap(), s("w")),
            (
                to_value(&Reading::Pair(1, 2)).unwrap(),
                Value::List(vec![Value::Int(1), Value::Int(2)]),
            ),
            (
                to_value(&Reading::Point {
                    x: 1.5,
                    label: None,
                })
                .unwrap(),
                Value::map([("x", Value::Float(1.5)), ("label", Value::Null)]),
            ),
            (
                to_value(&Setting {
                    name: "a".into(),
                    mode: Mode::Off,
                })
                .unwrap(),
                Value::map([("name", s("a")), ("Off", Value::Null)]),
            ),
            (
                to_value(&Setting {
                    name: "a".into(),
                    mode: Mode::Range(1, 2),
                })
                .unwrap(),
                Value::map([
                    ("name", s("a")),
                    ("Range", Value::List(vec![Value::Int(1), Value::Int(2)])),
                ]),
            ),
            (
                to_value(&Tagged {
                    id: 1,
                    kind: Kind::B { b: 2 },
                })
                .unwrap(),
                Value::map([
                    ("id", Value::Int(1)),
                    ("kind", s("B")),
                    ("b", Value::Int(2)),
                ]),
            ),
        ];
        for (written, form) in forms {
            assert_eq!(written, form);
        }
        // Read back as `serde` reads them: the first untagged variant that takes the value.
        assert_eq!(
            from_value::<Reading>(Value::Int(3)).unwrap(),
            Reading::Number(3.0)
        );
        assert_eq!(
            from_value::<Reading>(Value::map([("x", Value::Float(1.5))])).unwrap(),
            Reading::Point {
                x: 1.5,
                label: None
            }
        );
        assert!(from_value::<Reading>(Value::Bool(true)).is_err());
        round_trip(Reading::Nothing);
        round_trip(Reading::Pair(1, 2));
        round_trip(Setting {
            name: "a".into(),
            mode: Mode::Off,
        });
        round_trip(Setting {
            name: "a".into(),
            mode: Mode::Named { n: "x".into() },
        });
        round_trip(Tagged {
            id: 1,
            kind: Kind::A,
        });
    }

    #[test]
    fn a_struct_is_a_map_keyed_by_field_names() {
        let value = to_value(&Battery {
            level: 0.5,
            state: State::Discharging,
            minutes_left: None,
            tags: vec![],
        })
        .unwrap();
        assert_eq!(value.get("level"), Some(&Value::Float(0.5)));
        assert_eq!(value.get("state"), Some(&Value::from("discharging")));
        assert_eq!(value.get("minutes_left"), Some(&Value::Null));
    }

    #[test]
    fn what_other_languages_send_is_taken() {
        // JavaScript's numbers are floats: a whole one is an integer.
        assert_eq!(from_value::<u8>(Value::Float(42.0)).unwrap(), 42);
        assert_eq!(from_value::<f64>(Value::Int(3)).unwrap(), 3.0);
        // A map written by hand on the native side.
        let battery: Battery = from_value(Value::map([
            ("level", Value::Int(1)),
            ("state", Value::from("unknown")),
            ("tags", Value::List(vec![])),
        ]))
        .unwrap();
        assert_eq!(battery.state, State::Unknown);
        assert_eq!(battery.minutes_left, None);
        assert_eq!(from_value::<()>(Value::Bool(true)).unwrap(), ());
    }

    #[test]
    fn what_does_not_fit_is_a_codec_error() {
        let error = from_value::<u8>(Value::Int(300)).unwrap_err();
        assert_eq!(error.code, "codec");
        let error = from_value::<Battery>(Value::from("nope")).unwrap_err();
        assert_eq!(error.code, "codec");
        assert!(to_value(&u64::MAX)
            .unwrap_err()
            .message
            .contains("does not fit"));
        assert!(from_value::<State>(Value::from("exploded")).is_err());
        assert!(from_value::<u8>(Value::Float(1.5)).is_err());
    }
}

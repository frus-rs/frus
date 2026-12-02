// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What a request sends ([`RequestData`]) and what a response's body becomes
//! ([`ResponseData`]).

use std::fmt;

use super::headers::Headers;
use super::options::{RequestOptions, ResponseType};
use super::params::Parameters;

/// The data a request sends as its body.
///
/// Its **`Content-Type`**, when the request names none, is implied by the kind of data:
///
/// | data | implied `Content-Type` | sent as |
/// |---|---|---|
/// | [`Text`](RequestData::Text) | `application/json` | the text, as it is |
/// | [`Json`](RequestData::Json) (`json` feature) | `application/json` | JSON; an object becomes `a=1&b=2` under `application/x-www-form-urlencoded` |
/// | [`Form`](RequestData::Form) | `application/x-www-form-urlencoded` | `a=1&b=2`; a JSON object under a JSON content type |
/// | [`Bytes`](RequestData::Bytes) | none | the bytes, as they are |
///
/// Text is taken for JSON because that is what text sent to an API usually is; give
/// another content type (`text/plain`, [`Headers::TEXT_PLAIN_CONTENT_TYPE`]) to say
/// otherwise.
///
/// ```
/// use frus_shell::dio::{Parameters, RequestData};
///
/// let text: RequestData = "hello".into();
/// let bytes: RequestData = vec![0u8, 1, 2].into();
/// let form: RequestData = Parameters::from([("name", "Ada"), ("lang", "rust")]).into();
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum RequestData {
    /// Text, sent as it is.
    Text(String),
    /// Bytes, sent as they are.
    Bytes(Vec<u8>),
    /// A JSON value (the `json` feature); [`RequestData::json`] makes one from any
    /// `Serialize` value.
    #[cfg(feature = "json")]
    Json(serde_json::Value),
    /// Form fields.
    Form(Parameters),
}

#[cfg(feature = "json")]
impl RequestData {
    /// Any `Serialize` value, as JSON data.
    ///
    /// ```
    /// # #[derive(serde::Serialize)] struct User { name: String }
    /// use frus_shell::dio::RequestData;
    /// let data = RequestData::json(&User { name: "Ada".into() })?;
    /// # Ok::<(), serde_json::Error>(())
    /// ```
    pub fn json<T: serde::Serialize + ?Sized>(value: &T) -> Result<Self, serde_json::Error> {
        serde_json::to_value(value).map(RequestData::Json)
    }
}

impl From<String> for RequestData {
    fn from(v: String) -> Self {
        RequestData::Text(v)
    }
}

impl From<&str> for RequestData {
    fn from(v: &str) -> Self {
        RequestData::Text(v.to_string())
    }
}

impl From<Vec<u8>> for RequestData {
    fn from(v: Vec<u8>) -> Self {
        RequestData::Bytes(v)
    }
}

impl From<&[u8]> for RequestData {
    fn from(v: &[u8]) -> Self {
        RequestData::Bytes(v.to_vec())
    }
}

impl From<Parameters> for RequestData {
    fn from(v: Parameters) -> Self {
        RequestData::Form(v)
    }
}

#[cfg(feature = "json")]
impl From<serde_json::Value> for RequestData {
    fn from(v: serde_json::Value) -> Self {
        RequestData::Json(v)
    }
}

/// What a response's body became, as the [`ResponseType`] and the response's
/// `Content-Type` decide: the `data` of a [`Response`](super::Response) that was not asked
/// for as a given type.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ResponseData {
    /// A parsed JSON body (the `json` feature).
    #[cfg(feature = "json")]
    Json(serde_json::Value),
    /// A text body.
    Text(String),
    /// A body as bytes.
    Bytes(Vec<u8>),
}

impl ResponseData {
    /// The text, when the body was read as text.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            ResponseData::Text(t) => Some(t),
            _ => None,
        }
    }

    /// The bytes, when the body was kept as bytes.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            ResponseData::Bytes(b) => Some(b),
            _ => None,
        }
    }

    /// The JSON value, when the body was parsed as JSON.
    #[cfg(feature = "json")]
    pub fn as_json(&self) -> Option<&serde_json::Value> {
        match self {
            ResponseData::Json(v) => Some(v),
            _ => None,
        }
    }
}

impl fmt::Display for ResponseData {
    /// JSON written compactly, text as it is, bytes as their count.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(feature = "json")]
            ResponseData::Json(v) => write!(f, "{v}"),
            ResponseData::Text(t) => f.write_str(t),
            ResponseData::Bytes(b) => write!(f, "[{} bytes]", b.len()),
        }
    }
}

/// Whether `content_type` names JSON: `application/json`, `text/json`, or a `+json`
/// subtype, parameters (`; charset=utf-8`) aside.
pub(crate) fn is_json_mime(content_type: Option<&str>) -> bool {
    let Some(ct) = content_type else {
        return false;
    };
    let mime = ct
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    mime == "application/json" || mime == "text/json" || mime.ends_with("+json")
}

/// The content type implied by the request's data when it names none.
pub(crate) fn imply_content_type(options: &mut RequestOptions) {
    if options.content_type().is_some() {
        return;
    }
    let implied = match &options.data {
        Some(RequestData::Text(_)) => Some(Headers::JSON_CONTENT_TYPE),
        #[cfg(feature = "json")]
        Some(RequestData::Json(_)) => Some(Headers::JSON_CONTENT_TYPE),
        Some(RequestData::Form(_)) => Some(Headers::FORM_URL_ENCODED_CONTENT_TYPE),
        Some(RequestData::Bytes(_)) | None => None,
    };
    if implied.is_some() {
        options.set_content_type(implied);
    }
}

/// The body's bytes, encoded as the data and the content type say.
pub(crate) fn transform_request(options: &RequestOptions) -> Result<Option<Vec<u8>>, String> {
    let json = is_json_mime(options.content_type());
    Ok(match &options.data {
        None => None,
        Some(RequestData::Bytes(b)) => Some(b.clone()),
        Some(RequestData::Text(t)) => Some(t.clone().into_bytes()),
        Some(RequestData::Form(p)) => Some(if json {
            p.to_json_string().into_bytes()
        } else {
            p.to_form_string(options.list_format).into_bytes()
        }),
        #[cfg(feature = "json")]
        Some(RequestData::Json(v)) => {
            use super::params::{encode, Node};
            use serde_json::Value;
            Some(if json {
                serde_json::to_vec(v).map_err(|e| e.to_string())?
            } else {
                match v {
                    Value::Object(_) => {
                        encode(&Node::from_json(v), options.list_format, false).into_bytes()
                    }
                    Value::String(s) => s.clone().into_bytes(),
                    other => other.to_string().into_bytes(),
                }
            })
        }
    })
}

/// A body read the way the [`ResponseType`] and the `Content-Type` say: `None` for an
/// empty JSON body.
pub(crate) fn decode_dynamic(
    body: Vec<u8>,
    response_type: ResponseType,
    headers: &Headers,
) -> Result<Option<ResponseData>, String> {
    match response_type {
        ResponseType::Bytes => Ok(Some(ResponseData::Bytes(body))),
        #[cfg(feature = "json")]
        ResponseType::Json if is_json_mime(headers.value(Headers::CONTENT_TYPE_HEADER)) => {
            if body.iter().all(u8::is_ascii_whitespace) {
                return Ok(None);
            }
            serde_json::from_slice(&body)
                .map(|v| Some(ResponseData::Json(v)))
                .map_err(|e| format!("the response is not valid JSON: {e}"))
        }
        _ => {
            let _ = headers;
            Ok(Some(ResponseData::Text(lossy(body))))
        }
    }
}

/// The body as text: UTF-8, an invalid sequence becoming `U+FFFD`.
pub(crate) fn lossy(body: Vec<u8>) -> String {
    match String::from_utf8(body) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dio::params::ListFormat;

    #[test]
    fn json_mime_types() {
        assert!(is_json_mime(Some("application/json")));
        assert!(is_json_mime(Some("Application/JSON; charset=utf-8")));
        assert!(is_json_mime(Some("text/json")));
        assert!(is_json_mime(Some("application/problem+json")));
        assert!(!is_json_mime(Some("text/plain")));
        assert!(!is_json_mime(None));
    }

    #[test]
    fn implied_content_types() {
        let mut o = RequestOptions::new("").data("x");
        imply_content_type(&mut o);
        assert_eq!(o.content_type(), Some("application/json"));

        let mut o = RequestOptions::new("").data(Parameters::from([("a", "1")]));
        imply_content_type(&mut o);
        assert_eq!(
            o.content_type(),
            Some(Headers::FORM_URL_ENCODED_CONTENT_TYPE)
        );

        let mut o = RequestOptions::new("").data(vec![1u8]);
        imply_content_type(&mut o);
        assert_eq!(o.content_type(), None);

        let mut o = RequestOptions::new("")
            .data("x")
            .header("content-type", "text/plain");
        imply_content_type(&mut o);
        assert_eq!(o.content_type(), Some("text/plain"));
    }

    #[test]
    fn a_form_is_written_as_the_content_type_says() {
        let form = Parameters::from([("a", "1 2"), ("b", "x")]);
        let o = RequestOptions::new("")
            .data(form.clone())
            .header("content-type", Headers::FORM_URL_ENCODED_CONTENT_TYPE);
        assert_eq!(transform_request(&o).unwrap().unwrap(), b"a=1+2&b=x");
        let o = RequestOptions::new("")
            .data(form)
            .header("content-type", "application/json")
            .list_format(ListFormat::Csv);
        assert_eq!(
            transform_request(&o).unwrap().unwrap(),
            br#"{"a":"1 2","b":"x"}"#
        );
    }

    #[cfg(feature = "json")]
    #[test]
    fn json_data_is_written_as_the_content_type_says() {
        let v = serde_json::json!({"a": 1, "b": [true, null], "c": {"d": "e f"}});
        let o = RequestOptions::new("")
            .data(v.clone())
            .header("content-type", "application/json");
        assert_eq!(
            transform_request(&o).unwrap().unwrap(),
            br#"{"a":1,"b":[true,null],"c":{"d":"e f"}}"#
        );
        let o = RequestOptions::new("")
            .data(v)
            .header("content-type", Headers::FORM_URL_ENCODED_CONTENT_TYPE);
        assert_eq!(
            String::from_utf8(transform_request(&o).unwrap().unwrap()).unwrap(),
            "a=1&b=true&b&c%5Bd%5D=e+f"
        );
    }

    #[test]
    fn decoding_follows_the_response_type() {
        let json: Headers = [("Content-Type", "application/json")].into();
        let text: Headers = [("Content-Type", "text/plain")].into();
        assert_eq!(
            decode_dynamic(b"hi".to_vec(), ResponseType::Plain, &json).unwrap(),
            Some(ResponseData::Text("hi".into()))
        );
        assert_eq!(
            decode_dynamic(b"{}".to_vec(), ResponseType::Bytes, &json).unwrap(),
            Some(ResponseData::Bytes(b"{}".to_vec()))
        );
        assert_eq!(
            decode_dynamic(b"[1]".to_vec(), ResponseType::Json, &text).unwrap(),
            Some(ResponseData::Text("[1]".into()))
        );
        #[cfg(feature = "json")]
        {
            assert_eq!(
                decode_dynamic(b"[1]".to_vec(), ResponseType::Json, &json).unwrap(),
                Some(ResponseData::Json(serde_json::json!([1])))
            );
            assert_eq!(
                decode_dynamic(Vec::new(), ResponseType::Json, &json).unwrap(),
                None
            );
            assert!(decode_dynamic(b"{".to_vec(), ResponseType::Json, &json).is_err());
        }
    }
}

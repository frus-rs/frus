// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`Transformer`]: how a request's body is encoded and a response's body decoded, with the
//! default moving the JSON work off the calling thread.

use super::adapter::{DioFuture, MaybeSendSync, RequestBody};
use super::data::{self, ResponseData};
use super::exception::DioException;
use super::headers::Headers;
use super::options::RequestOptions;
#[cfg(not(web))]
use super::options::ResponseType;

/// Encodes a request's body and decodes a response's body, so the heavy part (JSON) can be
/// moved off the thread that awaits the request.
///
/// The default is [`BackgroundTransformer`], which natively runs JSON encoding and decoding
/// on a worker thread. Swap it through [`Dio::transformer`](super::Dio::transformer); a
/// [`SyncTransformer`] does the same work in place, on the calling thread.
///
/// A transformer handles the bodies the client reads and writes; it does not see a
/// [`ResponseType::Stream`](super::ResponseType::Stream) body (that one is never read into
/// memory), a refused status's body (kept as text), or a request's
/// [`Multipart`](super::RequestData::Multipart) form built straight into a streamed body.
pub trait Transformer: MaybeSendSync {
    /// The request's body as the engine sends it, or `None` for no body.
    fn transform_request(
        &self,
        options: &RequestOptions,
    ) -> DioFuture<Result<Option<RequestBody>, DioException>>;

    /// The response's body made into [`ResponseData`] as the
    /// [`response_type`](RequestOptions::response_type) and `headers` say, or `None` for an
    /// empty JSON body.
    fn transform_response(
        &self,
        options: &RequestOptions,
        headers: &Headers,
        bytes: Vec<u8>,
    ) -> DioFuture<Result<Option<ResponseData>, DioException>>;
}

/// The default [`Transformer`]: JSON encoding and decoding run on a worker thread natively
/// (so the thread awaiting the request is free), and in place on the web, where there is no
/// worker thread. Everything else is done in place on every platform.
///
/// Only bodies worth the hop go to the worker: a response under
/// [`content_length_threshold`](BackgroundTransformer::content_length_threshold) bytes is
/// decoded in place, and so is any body that is not JSON.
#[derive(Debug, Clone)]
pub struct BackgroundTransformer {
    /// A JSON response shorter than this many bytes is decoded in place rather than on a
    /// worker thread. 50 by default.
    pub content_length_threshold: usize,
}

impl Default for BackgroundTransformer {
    fn default() -> Self {
        Self {
            content_length_threshold: 50,
        }
    }
}

impl BackgroundTransformer {
    /// The default transformer.
    pub fn new() -> Self {
        Self::default()
    }
}

impl Transformer for BackgroundTransformer {
    fn transform_request(
        &self,
        options: &RequestOptions,
    ) -> DioFuture<Result<Option<RequestBody>, DioException>> {
        #[cfg(all(not(web), feature = "json"))]
        if matches!(options.data, Some(super::data::RequestData::Json(_))) {
            let options = options.clone();
            return Box::pin(async move { blocking::unblock(move || encode(&options)).await });
        }
        let result = encode(options);
        Box::pin(async move { result })
    }

    fn transform_response(
        &self,
        options: &RequestOptions,
        headers: &Headers,
        bytes: Vec<u8>,
    ) -> DioFuture<Result<Option<ResponseData>, DioException>> {
        // Natively, a JSON response worth the hop is decoded on a worker thread.
        #[cfg(not(web))]
        if options.response_type == ResponseType::Json
            && bytes.len() > self.content_length_threshold
            && data::is_json_mime(headers.value(Headers::CONTENT_TYPE_HEADER))
        {
            let options = options.clone();
            let headers = headers.clone();
            return Box::pin(async move {
                blocking::unblock(move || decode(&options, &headers, bytes)).await
            });
        }
        let result = decode(options, headers, bytes);
        Box::pin(async move { result })
    }
}

/// A [`Transformer`] that encodes and decodes in place, on the thread awaiting the request.
#[derive(Debug, Clone, Default)]
pub struct SyncTransformer;

impl SyncTransformer {
    /// The synchronous transformer.
    pub fn new() -> Self {
        Self
    }
}

impl Transformer for SyncTransformer {
    fn transform_request(
        &self,
        options: &RequestOptions,
    ) -> DioFuture<Result<Option<RequestBody>, DioException>> {
        let result = encode(options);
        Box::pin(async move { result })
    }

    fn transform_response(
        &self,
        options: &RequestOptions,
        headers: &Headers,
        bytes: Vec<u8>,
    ) -> DioFuture<Result<Option<ResponseData>, DioException>> {
        let result = decode(options, headers, bytes);
        Box::pin(async move { result })
    }
}

fn encode(options: &RequestOptions) -> Result<Option<RequestBody>, DioException> {
    data::encode_body(options).map_err(|e| DioException::unknown(options.clone(), e))
}

fn decode(
    options: &RequestOptions,
    headers: &Headers,
    bytes: Vec<u8>,
) -> Result<Option<ResponseData>, DioException> {
    data::decode_dynamic(bytes, options.response_type, headers)
        .map_err(|e| DioException::unknown(options.clone(), e))
}

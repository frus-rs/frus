//! The same calls as [`api`](crate::common::api), written on **Dio** — the full HTTP
//! client — instead of the `Request` shortcut.
//!
//! One configured `Dio` carries the base address, the headers every call sends and the
//! timeouts, and an **interceptor** stamps a header on every request in one place. The
//! calls are the typed finishers (`.json::<T>()`), and the module also shows a
//! `FormData` upload, a download with progress, and a request a `CancelToken` can stop —
//! the pieces a real application uses.
//!
//! It runs on every platform (`frus::dio` is the browser's `XMLHttpRequest` on the Web
//! and a native client elsewhere). Cookies, certificate pinning and the bad-certificate
//! hook are native features; the Web defers to the browser for them.

use std::time::Duration;

use frus::dio::{
    BaseOptions, Dio, DioException, DioExceptionType, FormData, InterceptorsWrapper,
    LogInterceptor, MultipartFile, Response,
};

use crate::common::api::{ApiError, BASE_URL, TIMEOUT};
use crate::models::{post::NewPost, post::Post};

/// A client configured once: the base address, the `Accept` header, the timeouts, an
/// interceptor that stamps every request, and a log interceptor (debug builds).
///
/// A real application keeps one `Dio` for its lifetime; this builds a fresh one each call
/// to keep the example self-contained.
pub fn client() -> Dio {
    let mut dio = Dio::with_options(
        BaseOptions::new()
            .base_url(format!("{BASE_URL}/"))
            .connect_timeout(Duration::from_secs(5))
            .receive_timeout(TIMEOUT)
            .header("Accept", "application/json"),
    );
    // An interceptor: every request carries this header, set in one place rather than at
    // every call. A real one would add an `Authorization` from stored credentials.
    dio.interceptors
        .push(InterceptorsWrapper::new().on_request(|mut options, handler| {
            options.headers.set("X-Client", "frus-http-example");
            handler.next(options);
        }));
    dio.interceptors.push(LogInterceptor::new());
    dio
}

/// `GET /posts` — every post, decoded straight into `Vec<Post>`.
pub async fn posts() -> Result<Vec<Post>, ApiError> {
    let response = client().get("posts").json::<Vec<Post>>().await.map_err(error)?;
    Ok(response.data.unwrap_or_default())
}

/// `POST /posts` — creates a post from a JSON body and reads back what the server stored.
pub async fn create(draft: NewPost) -> Result<Post, ApiError> {
    let response = client()
        .post("posts")
        .data_json(&draft)
        .json::<Post>()
        .await
        .map_err(error)?;
    response
        .data
        .ok_or_else(|| ApiError::Decode("the server returned an empty body".to_string()))
}

/// A `CancelToken` version of [`posts`]: a UI that leaves the screen cancels the token and
/// the request stops at once, wherever it is.
pub async fn posts_cancellable(
    token: &frus::dio::CancelToken,
) -> Result<Vec<Post>, ApiError> {
    let response = client()
        .get("posts")
        .cancel_token(token)
        .json::<Vec<Post>>()
        .await
        .map_err(error)?;
    Ok(response.data.unwrap_or_default())
}

/// A `multipart/form-data` upload: a field and a file built from bytes (works on every
/// platform; a disk file would be `MultipartFile::from_file(path).await`). Returns the raw
/// response, since the demo server echoes whatever it is sent.
pub async fn upload(file_name: &str, bytes: Vec<u8>) -> Result<Response, ApiError> {
    let form = FormData::new().field("kind", "demo").file(
        "attachment",
        MultipartFile::from_bytes(bytes)
            .filename(file_name.to_string())
            .content_type("application/octet-stream"),
    );
    client().post("posts").data(form).send().await.map_err(error)
}

/// Downloads a body to a file, reporting progress, without holding it in memory (native
/// only — the Web has no file path, and would read the body with `bytes()`/`stream()`).
#[cfg(not(target_arch = "wasm32"))]
pub async fn download(
    url: &str,
    to: &str,
    on_progress: frus::dio::ProgressCallback,
) -> Result<(), ApiError> {
    client()
        .get_uri(url.to_string())
        .on_receive_progress(on_progress)
        .download(to.to_string())
        .await
        .map(|_| ())
        .map_err(error)
}

/// Turns a `DioException` into the app's `ApiError`, the same vocabulary the `Request`
/// client's failures map to.
fn error(e: DioException) -> ApiError {
    match e.kind {
        DioExceptionType::BadResponse => match e.response.as_ref().and_then(|r| r.status_code) {
            Some(404) => ApiError::NotFound,
            Some(code) if (500..600).contains(&code) => ApiError::Server(code),
            Some(code) => ApiError::Status(code),
            None => ApiError::Status(0),
        },
        DioExceptionType::ConnectionTimeout
        | DioExceptionType::SendTimeout
        | DioExceptionType::ReceiveTimeout => ApiError::Timeout,
        DioExceptionType::Cancel => ApiError::Cancelled,
        // A JSON body that does not match the model fails as `Unknown` from the finisher.
        DioExceptionType::Unknown => ApiError::Decode(e.to_string()),
        // No connection, a refused certificate, a closed client: the server was not reached.
        _ => ApiError::Offline,
    }
}

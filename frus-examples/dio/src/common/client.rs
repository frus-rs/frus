//! The one `Dio` the whole app shares, and how it is configured.
//!
//! A `Dio` is meant to be long-lived: built once, with the address and headers every call
//! shares and the interceptor chain every request passes through, then cloned wherever a
//! call is made. A clone is cheap — clones share one connection pool and the same chain —
//! so `dio()` hands out a clone rather than a reference.
//!
//! Two interceptors are wired in here, which is the point of the whole example:
//!
//! - **`AuthInterceptor`** signs every request with a bearer token. The signing lives in
//!   one place instead of on each call, and a page never thinks about the token.
//! - **`LogInterceptor`** prints each request and response to the console. On every
//!   platform the lines show up where a developer sees them (logcat on Android, the
//!   browser console on the Web, the terminal on the desktop).

use std::time::Duration;

use frus::dio::{
    BaseOptions, Dio, Interceptor, InterceptorFuture, LogInterceptor, RequestInterceptorHandler,
    RequestOptions,
};

/// The bearer token every request is signed with. A real app reads this from a login, the
/// device's secure storage, or an environment it trusts — never a constant in the source.
const API_TOKEN: &str = "frus-demo-token";

/// The server. <https://httpbin.org> echoes back whatever it is sent, which is what makes
/// it a good lab: the response to a request shows the headers, query and body it arrived
/// with — the `Authorization` header the interceptor added included.
///
/// It ends with `/`, so a relative path is appended cleanly (`base_url` is *concatenated*
/// with the path).
pub const BASE_URL: &str = "https://httpbin.org/";

/// How long a call may take before it is given up. Without one, a request on a network
/// that swallows packets waits for as long as the OS lets it: minutes, with a spinner
/// that never ends.
pub const TIMEOUT: Duration = Duration::from_secs(15);

/// A clone of the shared client. Cheap: clones share one connection pool and the one
/// interceptor chain.
#[cfg(not(target_arch = "wasm32"))]
pub fn dio() -> Dio {
    use std::sync::OnceLock;
    // Native: the client is `Send + Sync`, so one static instance serves every thread the
    // executor runs a request on.
    static CLIENT: OnceLock<Dio> = OnceLock::new();
    CLIENT.get_or_init(build_client).clone()
}

/// A clone of the shared client.
#[cfg(target_arch = "wasm32")]
pub fn dio() -> Dio {
    // The Web is single-threaded and the browser engine is not `Sync`, so the client lives
    // in thread-local storage rather than a `static`.
    thread_local! {
        static CLIENT: Dio = build_client();
    }
    CLIENT.with(Dio::clone)
}

/// Builds the configured client: the base options, then the interceptor chain.
fn build_client() -> Dio {
    let mut dio = Dio::with_options(
        BaseOptions::new()
            .base_url(BASE_URL)
            .connect_timeout(TIMEOUT)
            .receive_timeout(TIMEOUT)
            .header("Accept", "application/json"),
    );

    // Order matters: the auth interceptor runs first, so the log interceptor below prints
    // the request with the `Authorization` header already on it.
    dio.interceptors.push(AuthInterceptor);

    // The default `LogInterceptor` prints the request and response lines (their address and
    // headers, not their bodies). `log_print` sends each line through `frus::log`, so they
    // appear in the console on every platform and in release builds too.
    dio.interceptors
        .push(LogInterceptor::new().log_print(|line| frus::log::info!(target: "dio", "{line}")));

    dio
}

/// Signs every request with `Authorization: Bearer …`.
///
/// An interceptor is a step every request (and response, and error) passes through. This
/// one overrides only `on_request`: it adds the header, then `handler.next(options)` lets
/// the request carry on to the next step. The returned future is the hook's work; here
/// there is nothing to await, so it is a future that is already done.
struct AuthInterceptor;

impl Interceptor for AuthInterceptor {
    fn on_request(
        &self,
        mut options: RequestOptions,
        handler: RequestInterceptorHandler,
    ) -> InterceptorFuture {
        options
            .headers
            .set("Authorization", format!("Bearer {API_TOKEN}"));
        handler.next(options);
        Box::pin(async { Ok(()) })
    }
}

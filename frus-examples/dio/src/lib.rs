//! `dio` — the **Dio** HTTP client in a frus app, the same code on the desktop, Android
//! and the Web.
//!
//! - Desktop: `frus run` (or `frus run -- /upload` to open a demo directly)
//! - Android: `frus run -d android`
//!
//! Where `frus::fetch` and `frus::Request` are the one-shot way to make a request, `Dio`
//! is the **configured client**: a base address and headers every call shares, a chain of
//! interceptors that every request and response passes through, multipart uploads with
//! progress, and a cancel token that calls off a request already on its way. This app is a
//! small lab for those: it talks to the public test server at <https://httpbin.org>, which
//! echoes back whatever it is sent.
//!
//! What to look at:
//!
//! - `common/client.rs` — the one `Dio` the whole app shares: `BaseOptions` (base address,
//!   timeouts, a default header), a **custom interceptor** that signs every request with a
//!   bearer token, and a **`LogInterceptor`** that prints each request and response to the
//!   console;
//! - `common/api.rs` — one typed `async fn` per call (`dio().get(..).json::<T>()`), and
//!   `ApiError`, a `DioException` turned into words a user can act on;
//! - `common/remote.rs` — `use_api`, the hook that runs a call from a `build` and hands the
//!   page a loading / data / error view;
//! - `features/echo/` — a GET with query parameters, decoded into a struct; the response
//!   shows the header the interceptor added, proving the chain ran;
//! - `features/upload/` — a multipart **`FormData`** POST whose **upload progress** is
//!   reported to the console as the body is sent (`on_send_progress`);
//! - `features/cancel/` — a slow request and a **Cancel** button that aborts it with a
//!   `CancelToken`.

use frus::FrusApp;

use crate::common::routers::router;

pub mod common;
pub mod features;
pub mod models;

// A router app: each demo is a route, and `cx.router()` reaches the router from any page.
frus::main!(FrusApp::router(router()).title("Dio Lab"));

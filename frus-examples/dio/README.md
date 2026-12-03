# dio

The **Dio** HTTP client in a frus app — the same code on the desktop, Android and the Web.

Where `frus::fetch` and `frus::Request` make one request at a time, `Dio` is the
*configured client*: a base address and headers every call shares, a chain of interceptors
every request and response passes through, multipart uploads with progress, and a token
that calls a request off while it is on its way. This app is a small lab for those, built
on the public test server at <https://httpbin.org>, which echoes back whatever it is sent.

- **Echo** (`/echo`) — `GET /get?q=…`: a request with a query parameter, decoded into a
  struct. The echoed headers show the `Authorization` an interceptor added, which proves
  the chain ran.
- **Upload** (`/upload`) — `POST /post`: a `multipart/form-data` body (a text field and a
  small text file) built with `FormData`, its send progress printed to the console.
- **Cancel** (`/cancel`) — `GET /delay/5`: a slow request a button calls off with a
  `CancelToken`; the call then fails with a cancel error.

Every call has a 15-second timeout, and every failure is told in words the user can act on:
offline, too slow, cancelled, a server error.

## What it teaches

- **One configured `Dio`** — built once in `common/client.rs` with `BaseOptions` (base
  address, timeouts, a default header), then cloned wherever a call is made. A clone is
  cheap: clones share one connection pool and the same interceptor chain.
- **Interceptors** — a step every request, response and error passes through. `AuthInterceptor`
  signs each request with a bearer token in one place; `LogInterceptor` prints each request
  and response to the console (logcat on Android, the browser console on the Web, the
  terminal on the desktop).
- **Typed JSON** — `dio().get(path).json::<T>()` sends the request and decodes the body into
  a `serde` struct. Needs the `net` and `json` features.
- **`FormData`** — `FormData::new().field(..).file(..)` builds a multipart body;
  `.data(form)` sets it as the request's body with the right `Content-Type`, boundary and
  length. `on_send_progress` is called as the body goes out.
- **`CancelToken`** — passed with `.cancel_token(&token)`; calling `token.cancel(reason)`
  from elsewhere aborts the request, which then fails with `DioExceptionType::Cancel`.
- **An `async` handler** — each demo's button is `cx.async_callback(|state| async move { … })`:
  it sets the page to a loading state, awaits the call, and shows the answer, in that order
  and in one place. The task runs on the interface's thread and ends with the page if it is
  left before the answer comes.
- **An API layer** — one typed `async fn` per call, and one mapping from `DioException` to a
  user-facing `ApiError`.

## Run it

```sh
frus run                     # the menu
frus run -- /upload          # opens the upload demo directly (the menu is beneath it)
frus run -- /cancel          # opens the cancel demo
frus run -d android          # Android
```

On Android the app must ask for the `INTERNET` permission — `Cargo.toml` does, under
`[[package.metadata.android.uses_permission]]`; without it every call fails as if the phone
were offline. On the Web the address bar plays the part of the command line.

```sh
frus test                    # state rules, error mapping, JSON decoding — no network
```

## Web

```sh
frus run -d web          # build, serve on http://localhost:8080 and open the browser
frus build web           # release: the application into web/pkg/, the site to deploy in target/frus-web/<package>/
```

By hand, once: `rustup target add wasm32-unknown-unknown` and
`cargo install wasm-bindgen-cli` (the version must match `wasm-bindgen` in `Cargo.lock`).
Then build, generate the JavaScript glue into `web/pkg/`, and serve `web/`:

```sh
cargo build --lib --target wasm32-unknown-unknown --profile web-release
wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/web-release/dio.wasm
python -m http.server 8080 --directory web     # http://localhost:8080
```

In the browser the requests are the browser's own (`XMLHttpRequest`). Cookies and
certificate pinning are the browser's to manage there, not the app's — so those parts of
Dio are no-ops on the Web, documented where they are set. httpbin allows cross-origin
requests (CORS), which is what lets the Web build call it.

## The files

```
src/
  lib.rs                         module list + frus::main!(FrusApp::router(..))
  common/
    client.rs                    the one shared Dio: BaseOptions + AuthInterceptor + LogInterceptor
    api.rs                       one async fn per call (echo / upload / delayed), and ApiError
    remote.rs                    use_api: a call from a build, as loading / data / error
    routes.rs, routers.rs        the addresses, and the GoRouter (demos as sub-routes under "/")
    shared.rs                    LoadingView, ErrorView, the back button
  models/
    echo.rs, upload.rs           the echoed request, as serde structs
  features/
    home/                        the menu
    echo/                        a GET with a query parameter
    upload/                      a multipart FormData POST
    cancel/                      a slow request and a Cancel button
```

Each feature has `pages/` (the `StatefulWidget` and its `build`) and `states/` (the state
as a plain struct, unit-tested).

## Things worth knowing

- **Name both features**: `frus = { version = "0.6", features = ["net", "json"] }`. `net`
  brings `frus::dio`; with `json` alone the typed request methods are not exported.
- **A `Dio` is long-lived.** Build it once and clone it; do not build a new client per
  request, which would throw away the connection pool. This example keeps one in a `static`
  (native) or thread-local (Web) behind `client::dio()`.
- **Interceptor order matters.** The auth interceptor is pushed before the log interceptor,
  so the logged request already carries the `Authorization` header.
- **`on_send_progress` runs on the engine's thread**, not the interface's, so it reports to
  the console here rather than touching the page's state. To drive a live bar, hand the
  progress across a channel the page polls.
- **The test server stores nothing.** It only describes the request it received, which is
  exactly what makes each call easy to see.

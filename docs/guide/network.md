# Talking to a server

frus has one HTTP client for every platform: the browser's `fetch` on the web, a native client
on the desktop and on phones, behind the same API. It is the `net` feature, and its typed JSON
half is `json`:

```toml
[dependencies]
frus = { version = "0.9", features = ["net", "json"] }
serde = { version = "1", features = ["derive"] }
```

On Android a socket needs the `android.permission.INTERNET` permission, which `frus build` and
`frus run` declare for every application (granted at install, with no question asked). An APK
built by hand with cargo-apk needs it in `Cargo.toml`; without it every request fails as if the
phone were offline:

```toml
[[package.metadata.android.uses_permission]]
name = "android.permission.INTERNET"
```

A request is awaited. The interface goes on drawing while it waits; see
[Work that waits](../getting-started.md#work-that-waits) for how `async` code runs in frus.

## One request

`fetch(url)` gets a page as text. `Request` is the full form: a method, headers, a timeout, a
body, and an answer decoded into your own types with `send_json`.

```rust
use std::time::Duration;

use frus::{FetchError, Request};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize)]
pub struct Post {
    pub id: u32,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct NewPost {
    pub title: String,
    pub body: String,
}

const BASE: &str = "https://jsonplaceholder.typicode.com";

pub async fn posts() -> Result<Vec<Post>, FetchError> {
    Request::get(format!("{BASE}/posts"))
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(10))
        .send_json()
        .await
}

pub async fn create(post: NewPost) -> Result<Post, FetchError> {
    Request::post(format!("{BASE}/posts"))
        .json_body(&post)
        .send_json()
        .await
}
```

A failure is a `FetchError`: `Network` (no connection, no answer in time), `Status(code)` (the
server said no), or `Decode` (the answer was not what the type expects). An application
usually turns it into its own error once, with a message for the person, rather than in every
screen — `frus-examples/http/src/common/api.rs` does exactly that.

## The full client: `Dio`

`Request` is the shortcut. When an application talks to an API it configures once — a base
address, an authorization header, timeouts, cookies, retries — it uses `Dio`, a client that
carries all of that and tells you precisely what went wrong. It is the same `net`/`json`
features, in `frus::dio`, on every platform.

```rust
use std::time::Duration;
use frus::dio::{BaseOptions, Dio, DioExceptionType, Options};

let dio = Dio::with_options(
    BaseOptions::new()
        .base_url("https://api.example.com/v1/")
        .connect_timeout(Duration::from_secs(5))
        .receive_timeout(Duration::from_secs(10))
        .header("Accept", "application/json"),
);

# async fn run(dio: Dio) -> Result<(), frus::dio::DioException> {
// A GET with query parameters; `response.data` is JSON, text or bytes.
let response = dio.get("users").query("page", 2).await?;

// A typed answer: parsed straight into your type.
#[derive(serde::Deserialize)]
struct User { name: String }
let user = dio.get("users/1").json::<User>().await?;
if let Some(user) = user.data { println!("{}", user.name); }

// Every failure says what kind it is.
match dio.get("slow").await {
    Err(e) if e.kind == DioExceptionType::ReceiveTimeout => println!("too slow"),
    Err(e) => println!("{e}"),
    Ok(_) => {}
}
# Ok(()) }
```

`dio.get/post/put/patch/delete/head/query(path)` return a request you add `.data(..)`,
`.query(..)`, `.query_parameters(..)` and `.options(Options::new()…)` to, then **await** (for a
`Response<ResponseData>`) or finish with `.text()`, `.bytes()`, `.json::<T>()`, `.stream()` or
`.download(path)`. `Options` overrides the client's `BaseOptions` for one request; `validate_status`
decides which status codes are a success (`200..300` by default — a `404` you handle yourself is
`.options(Options::new().validate_status(|s| s < 500))`). `dio.fetch(request_options)` sends a
request whose options are already merged, which is what an interceptor retrying a request calls.

### Interceptors

An interceptor sees every request before it is sent, every response, and every error, and may
change them, answer in the server's place, or retry. Add one to `dio.interceptors`.

```rust
use frus::dio::{Dio, InterceptorsWrapper, LogInterceptor};

let mut dio = Dio::new();
// Sign every request.
dio.interceptors.push(InterceptorsWrapper::new().on_request(|mut options, handler| {
    options.headers.set("Authorization", "Bearer secret");
    handler.next(options);
}));
// Log requests, responses and errors to the console (debug builds).
dio.interceptors.push(LogInterceptor::new());
```

Each hook (`on_request`, `on_response`, `on_error`) is given a handler and decides what happens
next by calling it once: `next` (carry on), `resolve` (end with this response) or `reject` (fail
with this exception). A hook may **wait** before calling its handler — refresh a token, read a
cache — because it returns a future (`on_request_async`, and `?` turns any error into a
`DioException`). **`QueuedInterceptor`** runs a hook's calls one at a time, so an expired token is
refreshed once for the many requests waiting on it:

```rust
use frus::dio::{Dio, QueuedInterceptorsWrapper};

# fn make(dio: &mut Dio) {
dio.interceptors.push(QueuedInterceptorsWrapper::new().on_error_async(|error, handler| {
    Box::pin(async move {
        if error.response.as_ref().and_then(|r| r.status_code) == Some(401) {
            // refresh_token().await; retry the request…
        }
        handler.next(error);
        Ok(())
    })
}));
# }
```

### Cancelling a request

A `CancelToken` given to any number of requests stops them wherever they are — not started,
waiting on an interceptor, or under way (natively the connection is shut and the blocking thread
freed; on the web the request is aborted).

```rust
use frus::dio::{CancelToken, Dio};

# async fn run(dio: Dio) -> Result<(), frus::dio::DioException> {
let token = CancelToken::new();
let request = dio.get("https://api.example.com/feed").cancel_token(&token);
// token.cancel("left the page") from anywhere stops it.
let _feed = request.await?;
# Ok(()) }
```

### Forms, files, progress, downloads and streams

`FormData` sends fields and files as `multipart/form-data`; a disk file is streamed as it is
sent, never held whole in memory. `on_send_progress`/`on_receive_progress` are told how many
bytes of how many have passed (`-1` total when unknown). `download(path)` streams the body to a
file; `stream()` hands the body back a chunk at a time.

```rust
use frus::dio::{Dio, FormData, MultipartFile, ProgressCallback};

# async fn run(dio: Dio) -> Result<(), Box<dyn std::error::Error>> {
let form = FormData::new()
    .field("caption", "a photo")
    .file("image", MultipartFile::from_file("photo.jpg").await?);
let _uploaded = dio
    .post("https://api.example.com/upload")
    .data(form)
    .on_send_progress(ProgressCallback::new(|sent, total| {
        if total > 0 { println!("{}%", sent * 100 / total as u64); }
    }))
    .await?;

// Download to a file, reporting progress; a failed or cancelled download leaves no file.
dio.get("https://example.com/big.zip")
    .on_receive_progress(ProgressCallback::new(|got, total| { let _ = (got, total); }))
    .download("big.zip")
    .await?;

// Or pull the body a chunk at a time.
let response = dio.get("https://example.com/big").stream().await?;
let mut stream = response.data.unwrap();
while let Some(chunk) = stream.next().await { let _ = chunk?; }
# Ok(()) }
```

A **transformer** encodes a request's body and decodes a response's; the default
`BackgroundTransformer` moves a large JSON parse off the calling thread so the interface never
stalls on it, and `dio.transformer` can be replaced with one of your own.

### Cookies

A `cookie_manager` interceptor sends a request's cookies and stores a response's, following the
domain, path, `Secure` and expiry rules a browser does. `DefaultCookieJar` keeps them in memory;
`PersistCookieJar` writes them to the application's data folder so they survive a restart.

```rust
use std::sync::Arc;
use frus::dio::{cookie_manager, Dio, PersistCookieJar};

let mut dio = Dio::new();
dio.interceptors.push(cookie_manager(Arc::new(PersistCookieJar::new())));
// A server's Set-Cookie is stored and sent back to the hosts it belongs to, on its own.
```

**On the web the browser keeps the cookies itself** (a request is made with credentials): a jar
there stays empty and is not needed. Cookie management is a native feature.

### Pinning a certificate, and the bad-certificate hook

A pinned client succeeds **only** against a certificate — or a public key — you named, so a
proxy that presents another certificate, even one a real authority signed, is refused. This is
the strong defence against a man-in-the-middle proxy, and it needs no system trust store.

```rust
use frus::dio::Dio;

// Only this server's public key is accepted (the SHA-256 of its SubjectPublicKeyInfo).
let dio = Dio::new().pin_public_keys([[
    0x1b, 0x3a, 0x7c, 0x9d, /* … the SHA-256 of the SubjectPublicKeyInfo, 32 bytes … */
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
]]);
# let _ = dio;
```

`pin_certificates([der])` pins exact certificate bytes, `pin_certificate_fingerprints([sha256])`
a certificate's SHA-256, `pin_public_keys([sha256])` a public key. `on_bad_certificate(|cert, host|
…)` is asked about a certificate the system trust store refused and may accept it (a self-signed
certificate on a development server) — when no pin is set.

**Which trust store.** With no pin, a certificate is checked against the system's own store on
every native platform, as the platform's own clients check it. On Android that is the platform's
trust manager: it follows your application's network security configuration, so certificates the
person installed count only where that configuration accepts them (for instance a debug override
for a proxy you inspect traffic through). Where the system's store cannot be asked — a Linux
without a CA bundle, an Android run without an activity — a bundled copy of the Mozilla root
certificates judges instead.

Pinning and the hook raise the cost of intercepting your traffic; they are not secrecy. A real
secret belongs on the server, not in the app. **On the web the browser owns certificates**, so
pinning and the hook are not available there and setting them is ignored.

### Honest web limits

The browser keeps some things to itself, and the native and web engines differ where it cannot
be helped — all documented on the types:

- **No connection-step timeout** on the web the way it is native; the browser cannot tell
  connecting from waiting, so a server slow to answer a request without a body is a connection
  timeout in the browser and a receive timeout natively.
- **Redirects are followed and hidden** by the browser (`redirects` stays empty, no per-hop
  record and so no redirect-cookie capture).
- **Cookies are the browser's** (a jar stays empty; the `Cookie` header is forbidden).
- **No certificate control**: pinning and the bad-certificate hook are ignored.
- **`download(path)` has no file** to write to; read the body with `bytes()` or `stream()` and
  save it from the page.

## Data a screen needs to show itself

`use_future(key, make)` starts the work the first time the screen is built, and again whenever
`key` changes. Until it ends, the snapshot it returns has no data; then it has the result.

```rust
use frus::{
    component, CircularProgressIndicator, FetchError, ListTile, ListView, Request, Text, Widget,
};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
struct Post {
    title: String,
}

async fn posts() -> Result<Vec<Post>, FetchError> {
    Request::get("https://jsonplaceholder.typicode.com/posts").send_json().await
}

fn post_list() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let snapshot = cx.use_future((), posts);
        match snapshot.data {
            None => Box::new(CircularProgressIndicator::new()),
            Some(Err(error)) => Box::new(Text::new(format!("Could not load the posts: {error}"))),
            Some(Ok(posts)) => Box::new(ListView::new(posts.len(), 56.0, move |i| {
                ListTile::new().title(posts[i].title.clone())
            })),
        }
    }))
}
```

To load again — a "Retry" button, a pull to refresh — make the key a counter and add one to it.
`FutureBuilder::new(key, make, build)` is the same thing as a widget, for a part of a screen
built from data of its own; `use_stream` and `StreamBuilder` follow a stream of values and show
the latest one.

## Sending: an `async` handler

When the person starts the request — a button that sends a form — the handler is `async`. It
says what happens in order, in one place: lock the form, send, show the answer.

```rust
use frus::{
    component, Button, Column, FetchError, Request, Text, TextField, Widget,
};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct NewPost {
    title: String,
}

#[derive(Clone, Deserialize)]
struct Post {
    id: u32,
}

async fn create(post: NewPost) -> Result<Post, FetchError> {
    Request::post("https://jsonplaceholder.typicode.com/posts")
        .json_body(&post)
        .send_json()
        .await
}

fn new_post() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let title = cx.use_state(String::new);
        let sending = cx.use_state(|| false);
        let answer = cx.use_state(|| None::<String>);

        let (typed, busy, said) = (title.clone(), sending.clone(), answer.clone());
        let send = cx.async_callback({
            let title = title.clone();
            move || {
                let (title, busy, said) = (title.clone(), busy.clone(), said.clone());
                async move {
                    busy.set(true);
                    let result = create(NewPost { title: title.get() }).await;
                    busy.set(false);
                    said.set(Some(match result {
                        Ok(post) => format!("Created post {}", post.id),
                        Err(error) => format!("Not sent: {error}"),
                    }));
                }
            }
        });

        let mut button = Button::new(if sending.get() { "Sending…" } else { "Send" });
        if !sending.get() {
            button = button.on_press(send);
        }
        Box::new(
            Column::new()
                .spacing(12.0)
                .child(
                    TextField::new(title.get())
                        .label("Title")
                        .on_input(move |text: String| typed.set(text)),
                )
                .child(button)
                .child(Text::new(answer.get().unwrap_or_default())),
        )
    }))
}
```

The task belongs to the component: if the person leaves the screen while the request is on
its way, the task ends with it and the answer changes nothing. A `StatefulWidget` writes the
same thing with `cx.async_callback(|state| async move { … })` and changes its state with
`state.set_state(..)`; the getting-started guide shows both, and how to cancel a task that a
newer one replaces.

## A connection that stays open: `WebSocket`

A chat, a live score, a document edited by several people: the server speaks when it has
something to say, and nobody asks it again and again. `WebSocket` is the same on the desktop,
on Android, on iOS and in a browser.

```rust
use frus::{WebSocket, WebSocketError, WebSocketMessage};

async fn talk() -> Result<(), WebSocketError> {
    let socket = WebSocket::connect("wss://example.com/chat").await?;
    socket.send("hello")?;
    while let Some(message) = socket.next().await {
        match message? {
            WebSocketMessage::Text(text) => println!("{text}"),
            WebSocketMessage::Binary(bytes) => println!("{} bytes", bytes.len()),
        }
    }
    // Closed by one side or the other; a connection that broke is an error above.
    println!("{:?}", socket.close_reason());
    Ok(())
}
```

- **Sending never waits.** The message is queued. `buffered_amount()` says how much has not
  gone, for a sender of large things.
- **A copy is the same connection**: one task reads while a button sends. It closes when the
  last copy is dropped, or with `close()`.
- **Nothing reconnects by itself**: only the application knows what it missed. Wait a moment
  after `WebSocketError::Connection`, longer each time, and connect again.
- **A quiet connection costs nothing**: no thread wakes until something comes.

In a page, a task owned by its state reads the messages, and ends with the page:

```rust
use frus::{
    column, Button, State, StateContext, StatefulWidget, Text, WebSocket, WebSocketMessage, Widget,
};

struct Chat;

#[derive(Default)]
struct ChatState {
    socket: Option<WebSocket>,
    lines: Vec<String>,
}

impl StatefulWidget for Chat {
    type State = ChatState;
    fn create_state(&self) -> ChatState {
        ChatState::default()
    }
}

impl State for ChatState {
    type Widget = Chat;

    fn init_state(&mut self, cx: &StateContext<Self>) {
        let page = cx.handle();
        page.clone().spawn(async move {
            let Ok(socket) = WebSocket::connect("wss://example.com/chat").await else {
                return page.set_state(|state| state.lines.push("Not connected".into()));
            };
            page.set_state(|state| state.socket = Some(socket.clone()));
            while let Some(Ok(WebSocketMessage::Text(text))) = socket.next().await {
                page.set_state(|state| state.lines.push(text));
            }
            page.set_state(|state| state.socket = None);
        });
    }

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let say = cx.callback(|state: &mut ChatState| {
            if let Some(socket) = &state.socket {
                let _ = socket.send("hello");
            }
        });
        Box::new(column![
            Text::new(self.lines.join("\n")),
            Button::new("Say hello").on_press(say),
        ])
    }
}
```

`WebSocketOptions` says more before connecting:

```rust,no_run
# async fn run() -> Result<(), frus::WebSocketError> {
use std::time::Duration;

let socket = frus::WebSocketOptions::new("wss://example.com/chat")
    .protocol("chat.v2")
    .header("Authorization", "Bearer …")
    .ping_interval(Duration::from_secs(30))
    .connect()
    .await?;
# Ok(()) }
```

- **`ping_interval`** notices a network that went away without a word, such as a phone that
  left the Wi-Fi. Without it, only sending something does. It is off unless asked, as each ping
  wakes a phone's radio.
- **A browser** adds no header: `connect` then answers `Invalid`. Put a short-lived token in
  the address, or in the first message. It pings by itself, limits the size of a message
  itself, and says neither why a connection failed nor the server's status.
- **Not there yet**: compression, and going through a proxy.

The [`websocket` example](https://github.com/frus-rs/frus/tree/master/frus-examples/websocket)
is a whole chat, with the waits between two tries.

## Work that is not waiting

Some work does not wait for anything: it computes — resizing a picture, parsing a large file.
That work goes to another thread with `host::spawn(work, then)`, so that the interface does not
stall while it runs; `then` is called on the interface's thread with the result.

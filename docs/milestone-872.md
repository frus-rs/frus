# Milestone 872 — Dio, the HTTP client: the core

## Objective

frus had `Request` and `fetch`: a method, headers, a text body, one timeout, and errors that
said little more than "network" or "status". Real applications talk to APIs through a client
they configure once (a base address, an authorization header, timeouts) and that tells them
precisely what went wrong. The client developers already know by name for this is **Dio**, and
the request was to give frus one, under that name, leaving nothing out.

The work is split into four stacked milestones. This one is the core:

- `Dio` with `BaseOptions`, per-request `Options`, and the merged `RequestOptions`;
- the methods (`get`, `post`, `put`, `patch`, `delete`, `head`, `query`, `request`, the `_uri`
  forms) and `fetch(RequestOptions)`;
- request data (text, bytes, form, JSON) with the implied content type;
- `ResponseType` (JSON, plain, bytes) and `Response<T>` with headers, status, redirects and the
  real address;
- `DioException` and `DioExceptionType`;
- `HttpClientAdapter`, with a native engine and a web engine.

Later: interceptors and `CancelToken` (873); `FormData`/`MultipartFile`, progress, download,
`ResponseType::Stream`, transformers (874); cookies, the bad-certificate hook, the guide and an
example, and `Request`/`fetch` rebuilt on Dio (875).

## Decisions

**A module, `frus::dio`, beside `net`.** Behind the same `net` feature (JSON behind `json`), in
`frus-shell`, re-exported by `frus`. The `dio` name on crates.io belongs to someone else; a
module avoids the question. `Request`/`fetch` are untouched.

**Named arguments become a request builder.** Dio's `dio.get(path, queryParameters: …,
options: …)` has no Rust spelling. `dio.get(path)` returns a `DioRequest` with `.data(…)`,
`.query(…)`, `.query_parameters(…)`, `.options(…)`; it implements `IntoFuture`, so it is simply
awaited. The typed answers are finishers: `.text()`, `.bytes()`, `.json::<T>()`. Each sets the
matching `ResponseType`, so `response.request_options` tells the truth. A plain await returns
`Response<ResponseData>`, Dio's dynamic `data`: JSON when the server says JSON, else text, or
bytes. Later milestones add `.cancel_token(…)`, `.on_send_progress(…)`, `.on_receive_progress(…)`
to the same builder.

**Options are `#[non_exhaustive]` structs with chained setters.** Fields are public (read and
change them in place, as with `dio.options.headers`), construction goes through `new()` and
setters named after the fields. That leaves room for `transform_timeout`, request encoders,
cancel tokens and progress callbacks without breaking anyone.

**The merging and the defaults are Dio's.** The base address and the path are concatenated
(an absolute path wins) and doubled slashes collapsed; query parameters, headers and extras
merge with the request's winning; `validate_status` accepts `200..300`; `max_redirects` is 5;
`receive_data_when_status_error` is on. The content type is implied as Dio's built-in step
does: text and JSON become `application/json`, a form `application/x-www-form-urlencoded`,
bytes nothing. Text taken for JSON is surprising, but it is the documented behaviour developers
coming from Dio expect; giving `text/plain` says otherwise. A JSON object sent under the form
content type is url-encoded, as Dio does with a map. Dio's quirk of leaving `&` and `=`
unescaped inside query values is not copied: values are percent-encoded.

**`DioException` is small.** `Result<_, DioException>` is everywhere, so the request options and
the response are boxed (the exception is under 96 bytes, tested). `kind` stands for Dio's
`type`, a keyword in Rust. `error` is an `Arc<dyn Error + Send + Sync>`, the `source()`.
`TransformTimeout` is not declared yet: transformers arrive in 874 and the enum is
`#[non_exhaustive]`.

**Header values are lists; `value()` returns the first.** Dio's `value()` throws when a header
has several values. Returning the first, with `get()` for all of them, is the useful answer and
does not panic.

**`Extra` holds values of any type.** Dio's `extra` is a `Map<String, dynamic>`; here it is a
map of `Arc<dyn Any + Send + Sync>` read back with `get::<T>()`, which is what interceptors
(873) need to pass state along.

### The native engine

`ureq` 3.5 (already the `net` dependency) behind `IoHttpClientAdapter`, run on the blocking
pool like `Request`. One agent per adapter, so connections are pooled.

- **Timeouts map one to one** onto ureq's phases: `connect_timeout` → resolve and connect
  (TLS included); `send_timeout` → sending the body; `receive_timeout` → waiting for the
  headers and each read after that, which is Dio's "the interval between two pieces". ureq
  reports which phase expired, so each failure gets the right `DioExceptionType` rather than a
  guess from a message.
- **Redirects are followed here, not by ureq.** ureq's redirect history keeps addresses only,
  and Dio's `RedirectRecord` has the status and method too. So ureq follows none
  (`max_redirects(0)`), and the adapter loops: the same rules as the client Dio runs on
  (`GET`/`HEAD` follow 301, 302, 303, 307, 308; `POST` follows 303 as a `GET`; other methods
  get the redirect itself), the limit, and loop detection. A redirect to another origin
  (scheme, host or port) drops `Authorization`, `WWW-Authenticate`, `Proxy-Authorization`,
  `Proxy-Authenticate`, `Cookie` and `Cookie2`, as the client Dio runs on does (a review
  found them sent on to another host). `Location` is resolved as RFC 3986
  says (a scheme is a scheme prefix, not any `://` in the string, so
  `/login?next=https://…` stays relative).
- **Addresses are made valid** the way a lenient parser does: a space, a quote or a
  non-ASCII letter in the path or the query is percent-encoded, the escapes already there
  are kept, and the dot segments are removed (`search/hello world` used to fail, `Zoë` went
  out as raw UTF-8).
- **`close(force)`** shuts the pool down with `Agent::shutdown` (a clone kept for that, so
  `close(false)` then `close(true)` still breaks off), which closes the sockets, and wakes every request under way, which then fails with a `ConnectionError` at
  once. The wake is needed: on Windows, shutting a socket down does not wake a read blocked on
  it, and the test of `close(true)` waited for the server until it was added. Without a
  `receive_timeout`, such a blocked read keeps its blocking-pool thread until the server answers
  or drops the connection; ureq gives no handle to the socket to do better. Documented.
- **A system timeout** (no timeout of ours set) is a `ReceiveTimeout` while the body is read,
  and a `ConnectionTimeout` before the answer's headers, whether it came from connecting,
  sending or waiting: ureq does not say which phase an error before the headers came from.
- **Status text**: ureq does not keep the server's reason phrase, so `status_message` is the
  standard text of the code. Documented.
- **Certificates**: the handshake's errors arrive inside an I/O error; the `rustls::Error`
  behind it is looked for, and a refused certificate is a `BadCertificate` (the first version
  read the message and missed them). The trust store is the system's on Windows, macOS,
  Linux and iOS (ureq's `platform-verifier`), as the platforms' own clients do. Android keeps
  the bundled Mozilla roots: its platform verifier needs a Java component in the APK and an
  initialisation over JNI, which is left for later. Where the system's certificates cannot be
  read (a Linux without a CA bundle, where the platform verifier fails to build), the bundled
  roots are used instead and a warning says so once, rather than every `https` request failing.
  The hook to accept or refuse a certificate is 875.

### The web engine

`BrowserHttpClientAdapter` over `XMLHttpRequest`, not `fetch`: 874 needs upload and download
progress, which only XHR reports. The timeouts are the engine's own timers, phase by phase,
not XHR's `timeout` (which caps the whole request, so a connect-only timeout used to end long
downloads as a "receive timeout of 0 ns"):

- the connect timer runs from the sending to the first sign of a connection: the first upload
  progress of a body, or the answer's headers (so a server slow to start answering a request
  without a body is a connection timeout in the browser, which cannot tell connecting from
  waiting, and a receive timeout natively: documented);
- the send timer is re-armed by each upload progress event, so a stalled upload rings it (the
  first version only checked it inside a later progress event, and a stall hung for ever);
- the receive timer starts once the body is sent (upload `loadend`), or at the headers, or at
  the sending when there is neither a body nor a connect timeout, and each piece of the answer
  restarts it, as natively the wait for the answer starts after the body. (The first version
  armed it at the sending, so a long upload under a receive timeout failed.)

With a body, any timeout makes the engine watch the upload, which makes a cross-origin request
preflighted; without timeouts nothing is watched.
What the browser keeps to itself is documented on the type: redirects are always followed
and hidden (`redirects` stays empty, `is_redirect` compares `responseURL` with the address
as the browser writes it, `new URL(uri, location).href`, its fragment dropped as
`responseURL`'s always is), there is no separate
connection step, no certificate hook, and forbidden headers are the browser's.

A request's future may be dropped while the request is under way: a guard then clears the
timers, detaches the handlers before their closures are freed, aborts the request and
forgets it (without it, a late event called a freed closure). This guard is verified only by
the headless Edge check (a request dropped mid-flight, then eight seconds of events with no
error in the console): the repository has no browser test harness, and the dropped-request
test in `tests/dio.rs` covers the native engine.

### Room for what comes next

- **Cancellation (873)** travels in `RequestOptions`, which is `#[non_exhaustive]`: a
  `cancel_token: Option<CancelToken>` field, which the engines watch. `HttpClientAdapter::fetch`
  keeps its signature.
- **Streamed bodies (874)**: `RequestBody` and `ResponseBody` give their bytes as `Option`
  (`as_bytes`, `bytes`, `into_bytes`), `None` being the answer a stream will give.

## Alternatives weighed

- **Positional `request(path, data, query, options)`** exactly as named in Dio. Four
  `Option`s at every call read badly; the builder carries the same arguments by name.
- **`dio.get::<T>(…)` generic over the answer type.** A function's type parameter cannot
  default, so every untyped call would need an annotation; and a blanket impl over
  `DeserializeOwned` collides with `String` and `Vec<u8>`. Finishers per kind avoid both.
- **Letting ureq follow redirects.** Simpler, but the records would lack status and method,
  and the method rewrite would be ureq's rather than the documented one.
- **`fetch` on the web.** No upload progress; a dead end for 874.
- **Public `struct` literals with `..Default::default()`.** The nicest syntax, but every new
  option would break a literal that lists all fields; `#[non_exhaustive]` plus setters does not.

## Tests

- Unit tests beside each part: header case and multi-values, parameter encoding with every
  `ListFormat`, address joining and dot segments, `Location` resolution, merging and content
  type precedence, implied content types, request encoding (form, JSON, JSON as a form),
  response decoding per type, the redirect rules, the mapping of each ureq timeout.
- `crates/frus-shell/tests/dio.rs`, over real loopback sockets: every method (and `QUERY`,
  `OPTIONS`), `HEAD`, base address and query merging, header merging, `BadResponse` with its
  response, `receive_data_when_status_error`, a custom `validate_status`, each timeout kind
  (connect via a TLS handshake that never answers, send via a 64 MB body to a server that
  never reads, receive via a late answer), a refused connection, redirects followed and
  recorded, limited, looping and left unfollowed, `303` after a `POST`, JSON/plain/bytes and
  typed decoding, a form body, JSON data, `Connection: close`, `close` and `close(true)`,
  `fetch`, an invalid method, a swapped engine, and that requests are `Send`; after the
  review: credentials dropped on a cross-origin redirect and kept on a same-origin one, a
  relative `Location` with an address in its query, percent-encoded paths, a self-signed
  certificate refused as `BadCertificate` (a TLS server on a loopback port, certificate made
  by `rcgen`), `fetch` after `close`, `close(false)` then `close(true)` (the server watches for
  the socket to close; with the pre-fix `close` it never does, and the test fails, checked by
  reverting the fix), and a dropped request (native).
- On the phone (Huawei STK-L21) through `adb reverse`, and in headless Edge through the XHR
  engine: a JSON GET, a JSON POST read back into a type, a redirect, and a receive timeout. In
  Edge also: a connect-only timeout, a request dropped mid-flight, a 24 MB upload slower than
  its 1 s connect timeout (succeeds), a stalled upload under a 1 s send timeout
  (`SendTimeout`), and an address with a fragment (`is_redirect` false).

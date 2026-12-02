# Milestone 873 — Dio: interceptors and cancellation

## Objective

The second of the four Dio milestones (872 built the core). A client for real applications
needs two things the core did not have:

- **Interceptors**: steps every request goes through before it is sent, and every response
  and every error after — to sign requests, log them, answer from a cache, refresh an expired
  token and retry. Dio's model is exact and widely known: `onRequest`, `onResponse` and
  `onError`, each given a handler with `next`, `resolve` and `reject`; `InterceptorsWrapper`
  for closures; `QueuedInterceptor` to run one call at a time; `LogInterceptor`; and the
  content type implied by a default interceptor.
- **Cancellation**: a `CancelToken` given to any number of requests, which stops them
  wherever they are — not yet started, waiting on an interceptor, or under way.

The rules are Dio 5.11's (`interceptor.dart`, `dio_mixin.dart`, `cancel_token.dart`,
`interceptors/log.dart`, `interceptors/imply_content_type.dart`), read from the package's
source and tested one by one.

## Decisions

**Hooks return a boxed future; handlers are taken by value.** A Dart hook is a `void`
method that may be `async`; the closest Rust is a method returning
`InterceptorFuture = DioFuture<Result<(), Box<dyn Error + Send + Sync>>>`: `Send` natively,
not on the web (like `DioFuture`), and the hook writes `Box::pin(async move { … })`. Each
default calls `next` and returns a zero-sized future, which boxes without allocating. The
handlers' methods take `self`, so "call the handler once" — a `StateError` at run time in Dio
— is checked by the compiler.

**What a thrown exception becomes.** The hook's future ending with an error stands for a
throw, so `?` works on any error inside a hook: a `DioException` is kept as it is
(`assureDioException`), any other error becomes an `Unknown` exception whose `error` it is.
As in Dio, from `on_request` and `on_response` that is `reject(error, true)`; from
`on_error`, `next(error)`. A hook that **panics** (natively; the web aborts on a panic) is
taken the same way, its message in the exception. An error after the handler was called is
logged (Dio hands it to the zone's uncaught-error handler).

**A handler dropped without being called fails the request.** In Dio the request would wait
for ever; here the dropped handler is noticed, and the request fails as if the hook had
thrown ("the interceptor dropped its handler without calling it"). A hook may still keep its
handler and call it later, from another task or thread: the step waits for it.

**Calling the handler ends the hook.** The step ends as soon as the handler is called; what
the hook's future still awaits after that is dropped. In Dio the rest of the callback runs on,
detached. Running it on would need a task spawner in a module that has none of its own (the
web has another one), and code that awaits after calling its handler is rare; dropping it is
the Rust way of saying "done". Documented on `Interceptor`.

**The flow is Dio's, rule by rule** (each one tested in `interceptor/tests.rs`):

- `on_request` from first to last, then the sending, then `on_response` from first to last;
  any failure goes through `on_error` from first to last.
- `resolve` from `on_request` skips the rest of the request hooks and the sending; with
  `call_following_response_interceptors` the response hooks run (from the first), otherwise
  none.
- `reject` from `on_request`/`on_response` skips the rest; with
  `call_following_error_interceptors` the error hooks run, otherwise none — **except a
  `Cancel` exception, which always goes through the error hooks** (Dio's error wrapper checks
  for a cancellation before it checks the state; kept, since an application's error hook
  relies on seeing every cancellation).
- `resolve` from `on_error` ends the request as a success; `reject` from `on_error` skips the
  rest unless `call_following_error_interceptors`.
- The engine's success is `resolve(response, true)` and its failure `reject(error, true)`, as
  Dio's dispatch step does.
- A cancellation while a hook runs (or waits in a queue) ends the step with the `Cancel`
  exception, which the error hooks then see; the error hooks handling a cancellation are not
  themselves cancellable.

**`Interceptors` is a list with the default first.** `push` (Dio's `add`), `insert`, `remove`,
`retain`, `extend`, `get`, `iter`; `clear` keeps the `ImplyContentTypeInterceptor`, and
`remove_imply_content_type_interceptor` removes it, as in Dio. The list is an `Arc<Vec>`
copied on write: a request takes the list its client had when it was made (Dio builds the
chain when `fetch` starts, the same snapshot), cloning a `Dio` is still cheap, and each clone
has its own list holding the same interceptors (Dio's `clone()`). An `Arc` of an interceptor is
an interceptor, so one may serve several clients.

**The implied content type is an interceptor** (872 left it inside the dispatch, as noted).
Interceptors after it see the content type the request will be sent with; one inserted before
it does not; removing it sends data with no implied type.

**No interceptor, no detour.** With nothing but the default interceptor (the usual client),
the request goes straight to the engine and the typed finishers decode the body's bytes into
their type directly, as in 872. With interceptors, the body becomes a `ResponseData` first
(the response hooks need a value they can read and change), and `.text()`, `.bytes()` and
`.json::<T>()` convert what the hooks handed on — Dio's `assureResponse`. A JSON answer is then
parsed once into a `Value` and converted into `T`.

**`QueuedInterceptor<I>` wraps any interceptor.** Dart makes it a subclass the flow tests for;
here it is a wrapper holding three first-come-first-served queues, one per hook, as in Dio
(the queues run side by side). A call waits for its turn, then runs the inner hook with a
handler whose completion releases the queue — when the handler is called or dropped, or when
the step gives up waiting (a cancellation): Dio's `_processNextInQueue` and its release on
`whenCancel`. A request cancelled while queued leaves its place without holding up the ones
behind it. The queue is a small lock written here (fair, cancellable waiters, wakers), not
`async-lock`'s, which is not FIFO and is not a web dependency. `QueuedInterceptorsWrapper` is
the closures' form.

**`InterceptorsWrapper` takes closures, synchronous or not.** Dart has one callback type
whose result may be a future. Rust cannot implement one trait for both `()` and every future
(coherence), so each hook has two builders: `on_request(|options, handler| …)` for a closure
that calls its handler at once, and `on_request_async(|options, handler| async move { …; Ok(()) })`
for one that waits.

**`LogInterceptor`** has Dio's switches (`request`, `request_url`, `request_header`,
`request_body`, `response_url`, `response_header`, `response_body`, `error`) and defaults,
and writes Dio's lines (`*** Request ***`, `uri: …`, `statusCode: …`, `*** DioException ***:`).
The default printer is the application's log at `info` (target `dio`), which reaches the
console on every platform; like Dio's, it prints in debug builds only, so a release build pays
nothing. `log_print` sends the lines anywhere, in every build.

**`CancelToken`** — `new`, `cancel(reason)`, `is_cancelled`, `reason`, `cancel_error`,
`when_cancel()` (a future), `CancelToken::is_cancel(&e)`. A second `cancel` with another reason
is ignored with a warning, as in Dio. It travels in `RequestOptions::cancel_token` (872's plan),
set by `DioRequest::cancel_token(&token)` or `Options::cancel_token(&token)`; the adapter's
signature is unchanged.

- **Before the start**: a request whose token is already cancelled fails at once, before any
  interceptor (Dio's `request()`). `Dio::fetch` goes through the interceptors, whose first step
  sees the cancellation: the error hooks run, as with Dio's `fetch`.
- **Each exception carries its own request.** Dio's token stores the last request's options
  and every request fails with the same exception. Here the token keeps only the reason, and
  each request's `Cancel` exception carries that request's options (`cancel_error()` has the
  default options). Storing the options in the token would also make a cycle (the options hold
  the token).
- **The client stops waiting at once** whatever the engine does: the dispatch races the
  engine's future against the token, so a custom `HttpClientAdapter` that ignores tokens still
  cancels. Registrations are removed when a request ends, so one token shared by thousands of
  requests holds nothing for the finished ones.
- **Natively the connection is shut.** The blocking client gives no handle to its socket, so
  the engine builds its agent with the default connector wrapped (`TrackingConnector`). Each
  connection it opens has an **owner**: the request using it now, set from a thread-local the
  blocking-pool thread holds while the exchange runs (read by non-generic, non-inlined
  functions, as milestone 669 requires). The owner is set when the socket opens (before
  TLS, so a handshake can be broken off), at each read and write, and when the pool probes
  the connection before handing it to a request (`is_open`, on the taking request's thread).
  Cancelling shuts only the connections whose owner is still the cancelled request, checking
  and shutting under the connection's lock: a connection the request handed back to the pool
  (after a redirect's answer while the next hop connects, or at the very end of the exchange)
  and that another request took is left alone. (The first version kept the last connection
  used until the exchange ended; a review reproduced a cancellation shutting another
  request's pooled connection, now a regression test.) Cancelling ends the blocked read and
  frees the thread; the test server sees the connection close within milliseconds. A request
  still in the TCP connect is stopped once the connection opens (or its connect timeout
  expires): the connector's `connect` is one blocking call.
- **The `unversioned` API of the client.** The tracking connector builds on ureq's
  `unversioned` transport API (`ConnectionDetails`, `Transport`, `register_shutdown`), which
  may change in a minor release: ureq is held to `~3.5` in `frus-shell`, and an upgrade has
  to re-check the connector.
- **On the web the request is aborted.** The browser engine races its exchange against the
  token; dropping the exchange runs 872's clean-up, which calls `abort()` on the
  `XMLHttpRequest`.

**A refused status is a bad response, whatever its body** (an improvement over Dio, made on
purpose). An error page sent as `application/json` that is not JSON made Dio's transformer
fail, and the request ended as an `Unknown` exception without its status; here it is a
`BadResponse` carrying the response, its body kept as text. Both paths do the same — with
interceptors or without, awaited or finished with `.json::<T>()` — so an `on_error` that
looks for a `401` sees it. A body that does not parse under an *accepted* status is still an
`Unknown` failure, as in Dio.

**Handlers outside a request, to test an interceptor.** `RequestInterceptorHandler::new()`
(and the two others) return the handler and a `HandlerOutcome`: a future, or `now()`, giving
what the hook did (`RequestOutcome::Next(options)`, `Resolve(response, call_following)`,
`Reject(error, call_following)`, …), or `None` for a dropped handler — so an application tests
its own interceptors without a client or a server, as Dio's public handlers allow.

**An error hook after a cancellation sees it.** When the token is cancelled between two
error hooks, the next one is still called, with the `Cancel` exception instead of the error it
would have been given (Dio's error step races the cancellation and hands it on).

## Alternatives weighed

- **Hooks returning what happens next** (`async fn on_request(..) -> RequestAction`) would be
  the most idiomatic Rust, but not Dio: handlers may be kept and called later (a request
  parked until a login completes), and developers coming from Dio expect `handler.next(…)`.
- **`async fn` in the trait** (Rust 1.75) cannot be called through `dyn Interceptor`, and the
  list holds trait objects; boxed futures are what `async_trait` would generate anyway.
- **Running the hook's future to its end before moving on.** Deterministic, but a hook that
  awaits something tied to its own request after calling the handler would deadlock.
- **Interceptors inside `HttpClientAdapter`**: no; they must see what the engine is given and
  what it answers, and survive swapping the engine.
- **Aborting a native request by dropping its future only.** The future fails at once, but the
  thread on the blocking pool stays blocked until the server answers; for a server that hangs,
  for ever. The tracking connector costs a thread-local read per socket operation.
- **A per-request agent for cancellable requests**: shutting the whole agent down is easy,
  but it loses connection pooling and rebuilds the TLS configuration for every request.
- **`async-lock`'s `Mutex` for the queues**: not first-come-first-served, and a native-only
  dependency here.

## Deviations from Dio, all documented

- Handlers are consumed (compile-time check instead of a `StateError`).
- A dropped handler fails the request instead of leaving it waiting for ever.
- Code a hook awaits after calling its handler is dropped instead of running detached.
- The cancellation exception carries each request's own options; the token does not keep a
  `requestOptions`.
- `InterceptorsWrapper` has `_async` builders (one callback type cannot be both).
- `LogInterceptor` prints `Debug` forms (`responseType: Json`, durations as `5s`).
- A body that `data_json` could not serialise still fails before the interceptors, as in 872
  (in Dio the transformer fails during the dispatch, and the error hooks see it).
- A refused status whose body does not parse is a `BadResponse` with the body as text, not
  an `Unknown` failure without a status.

## Room for what comes next

- **874** (FormData, progress, download, streams, transformers): `RequestOptions` must stay
  `Send + Sync` natively and cheap enough to clone — the flow clones it twice per request when
  there are interceptors (once at the start, once at the dispatch, for the exceptions that a
  failing hook or a cancellation makes). A streamed body cannot be cloned: hold it behind an
  `Arc`, or keep the clones free of the body. Progress callbacks belong on the request builder
  and in `RequestOptions` next to `cancel_token`. A streamed `ResponseBody` must be dropped
  (and its connection shut) when the token is cancelled: the native tracker covers the read of
  a stream as long as it runs on the thread that holds it, so a stream read elsewhere needs
  the tracker carried along. A download cancelled must delete its file when `delete_on_error`.
- **875** (cookies, bad-certificate hook, guide, example, `Request`/`fetch` on Dio): a cookie
  manager is an `Interceptor` (`on_request` adds `Cookie`, `on_response` and `on_error` store
  `Set-Cookie`), as Dio's `CookieManager`; note that redirects are followed inside the engine,
  so cookies set by a redirect are only seen if the engine reports them (the native engine
  records each redirect). The guide should cover the token-refresh recipe with a separate
  client for the refresh (a refresh through the same queued interceptor waits for itself).

## Tests

- `cancel.rs`: a token cancelled once with its first reason, `when_cancel` before and after,
  dropped waiters and listeners forgotten (a shared token does not grow), listeners run once,
  the race preferring a cancellation already made.
- `interceptor/tests.rs`, with a stand-in for the engine: the order of the hooks; each
  `resolve`/`reject`, with and without calling the following hooks, from each hook; the
  cancellation that always reaches the error hooks; a hook ending with an error (and with a
  `DioException`, kept), panicking, dropping its handler; an error hook failing; a handler
  called later from another thread; a hook awaiting before answering, and `?` in it; a
  cancellation stopping a waiting hook; an already cancelled token through `fetch`'s flow; the
  queued interceptor serialising four concurrent calls (and the plain one not), keeping their
  order, releasing the queue when a stuck request is cancelled, and a request cancelled while
  queued leaving its place; the list's operations; the implied content type seen by the
  hooks after the default one and not before.
- `tests/dio.rs`, over loopback sockets: a header added by an interceptor reaches the server;
  an interceptor answering without the network; **an expired token refreshed once for four
  requests refused together** (a `QueuedInterceptorsWrapper` in `on_error`, retries through
  `fetch`); the log interceptor's lines and its switches; **cancelling a request under way
  shuts its connection** (the server sees the socket close well before its five-second
  watch; without the tracking connector it does not); a cancelled token stops requests before
  any interceptor or byte; `fetch` takes them through the error hooks; one token cancels three
  requests; the client keeps working after a cancelled request on a pooled connection; typed
  finishers converting what the hooks changed; a refused status reaching the error hooks; the
  futures still `Send`.
- The tracking connector was checked by mutation: with the cancellation's socket shutdown
  disabled, the connection test fails (the server never sees the connection close).
- In headless Edge, through the XHR engine, against a test server on the PC: an interceptor's
  header reaching the server, the `LogInterceptor`'s lines in the browser's console, the token
  refresh (three requests refused together, one refresh, three retries), a request cancelled
  mid-flight (the server saw the client close the connection about 440 ms after it started:
  `abort()` was called), an already-cancelled token sending nothing, and a request cancelled
  while queued behind a `QueuedInterceptor` (it never reached the server).
- After the review: connection ownership (unit test with stand-in sockets: a connection
  handed to another request, or to one without a token, survives the first request's
  cancellation; a finished request's cancellation shuts nothing); a redirect whose next hop
  hangs while connecting, a second request reusing the pooled connection, the first
  cancelled: the second succeeds (it failed with "Peer disconnected" before the fix, run
  against the previous engine); a refused `401` with a broken JSON body, awaited and as
  `.json::<T>()`, with and without interceptors: a `BadResponse` with the status; an error hook
  after a cancellation; handlers made outside a request; the queue tests made deterministic
  (each request's place in the queue is observed instead of waited for with sleeps).
- On the phone (Huawei STK-L21, release APK, test server on the PC through `adb reverse`),
  after the review fixes: an interceptor's header reaching the server, the `LogInterceptor`'s
  lines in logcat (through `log_print`; the default printer is silent in a release build), the
  token refresh (three requests refused together, one refresh, three retries), a request
  cancelled mid-flight (the server saw the client close it 333 ms after it started), an
  already-cancelled token, and a request cancelled while queued. The headless Edge check was
  run again on the fixed code, with the same results.

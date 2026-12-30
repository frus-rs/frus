# websocket

A live, long-lived connection: an echo chat over a WebSocket. Values arrive over time and
land in the page, the page sends, the connection retries by itself after an error, and it
closes when the page goes away.

The client is frus's own `WebSocket` (feature `net`): the same code on the desktop, on Android and
in a browser.

## Run it

```sh
frus run                                   # desktop, against wss://echo.websocket.org
frus run -- wss://another.server/path      # start with another server
frus run -d android                        # Android
frus run -d web                            # in the browser: see below
frus test                                  # the state machine, the backoff, the model
```

The echo server greets each new connection ("Request served by …") and sends back every
message. The address can be changed from the gear icon; a new address reconnects at once.


## The Web

`frus run -d web` builds it, serves it and opens the browser; `frus build web` makes the site.
By hand:

```sh
cargo build --lib --target wasm32-unknown-unknown --profile web-release
wasm-bindgen --target web --no-typescript --out-dir web/pkg     target/wasm32-unknown-unknown/web-release/websocket.wasm
# then serve web/ with any static server, e.g.:
python -m http.server --directory web 8000
```

The `wasm-bindgen` CLI must be the exact version `Cargo.lock` names for the
`wasm-bindgen` crate (0.2.127 here): `cargo install wasm-bindgen-cli --version 0.2.127`.

## What to read

| File | What it shows |
|---|---|
| `src/features/chat/controllers/chat_controller.rs` | the task that connects, brings the messages into the state, and schedules a retry with `host::after` |
| `src/features/chat/controllers/reconnect.rs` | the backoff schedule: 1 s, 2 s, 4 s … up to 30 s |
| `src/features/chat/states/chatstate.rs` | every rule: status transitions, sending, ignoring a closed socket's late events, when to retry — unit-tested with made-up events |
| `src/features/chat/pages/chatpage.rs` | the page: opens the connection in `init_state`, closes it in `dispose`, builds the strip, the conversation and the composer |
| `src/features/chat/widgets/` | the status pill, a message bubble, the composer, the server settings |
| `src/models/message.rs` | a message: who said it, what, and when |

## The ideas

- **One task per connection.** `StateHandle::spawn` runs it on the interface's thread, between
  frames. It waits with `await`, so it stops nothing, and nothing polls: a message wakes it.
- **A copy of a `WebSocket` is the same connection.** The task reads it, the page keeps a copy to
  send with and to close.
- **State changes from outside `build` go through a `StateHandle`.** `cx.handle()` gives
  one; `set_state` changes the state and asks for a rebuild, and does nothing once the page
  has left the tree, so a late event is harmless.
- **The connection lives as long as the page.** `init_state` opens it, `dispose` closes
  it. The task ends with the page too.
- **Sessions guard against stale events.** Every connect and disconnect bumps a number;
  events and retries carry the number they started under, and an old number is ignored.
  A retry timer cannot be cancelled, so it checks when it fires.
- **Backoff after a failure, not after a clean close.** Failures in a row double the wait
  up to a ceiling; a successful connection resets it. Disconnect stops retrying.

## Building against the published crate

Outside the frus checkout, replace the path dependency with `frus = "0.3"`.

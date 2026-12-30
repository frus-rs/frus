# Milestone 1042: a WebSocket client

frus had an HTTP client and no WebSocket: the `websocket` example brought `tungstenite` with a
thread that looked twenty times a second whether there was something to send, and a second
implementation for the browser. An application that stays connected needs that once, in frus.

## What there is

With the `net` feature: `WebSocket` (`connect`, `next`, `send`, `close`, `close_with`,
`close_reason`, `buffered_amount`, `is_open`, `protocol`), `WebSocketOptions` (subprotocols,
headers, time to connect, pings, largest message), `WebSocketMessage`, `WebSocketError` and
`WebSocketClose`. The same code on the desktop, Android, iOS and in a browser.

## Decisions

- **The protocol is written here** (RFC 6455, about 200 lines for the frames) rather than taken
  from a crate. The synchronous one reads and writes through one borrowed socket, which leads back
  to waking up to look; the asynchronous ones bring a runtime. `tungstenite` is the server of the
  tests: the other side is written by others.
- **Two threads that sleep.** One waits in a read, the other for something to write, and only that
  one writes. TLS is shared under a lock never held while the network is waited for. A third
  thread counts time only when there is some to count: between pings, or after a goodbye.
- **The server is made to wait** when the application is 64 messages behind, on the desktop and
  phones. A browser offers no way to do it.
- **Leaving always ends.** Five seconds without the server taking anything or answering the
  goodbye, and the socket is shut.
- **A lost connection is an error, a closed one is not.** `next` gives the error once, then `None`.
  Leaving first and hearing nothing back is a normal end.
- **No reconnection**: only the application knows what it missed. The example shows one.
- **Certificates are judged as `Dio` judges them**: by the system, or
  by the bundled Mozilla roots on a Linux whose store cannot be read. `Dio` did so only without a
  certificate hook: with one, the hook was asked about every server. It does so in both cases now.
- **Pings are off** unless asked: each wakes a phone's radio.

## The example

`frus-examples/websocket` loses its socket thread, its browser twin and three dependencies
(about 550 lines): one task connects, reads, and asks for a retry.

## Not done

Compression (`permessage-deflate`), proxies, redirects.

## Checked

- 14 tests against a `tungstenite` server and servers that misbehave: every length of frame, a
  close from each side, a cut, a silent server, one that reads nothing, a certificate nobody
  knows, 6 MB both ways over TLS. One more, run by hand, against a public server.
- The example in Edge: a public server over `wss`, bytes, a cut and the reconnection, a close with
  its reason.
- Not tried on a phone; iOS is only compiled, by the CI.

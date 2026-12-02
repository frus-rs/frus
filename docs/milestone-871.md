# Milestone 871 — DevTools' server closes its connections gracefully

## Objective

CI's Windows job failed on master after #532 (`devtools::tests::the_server_wants_the_token`):
reading the server's answer returned `ConnectionReset` (os error 10054). The DevTools server
(`frus run`'s inspector page and its `/api`) wrote its answer and dropped the socket at once.
On Windows, a socket closed while the peer's last packets are still arriving, or with bytes
left unread, is closed with a reset, and the reset can discard the answer the client has not
read yet. A browser could get an empty page the same way.

## Change

`respond` ends with `close_gracefully`: shut the writing half down (a FIN after the answer),
then read and discard until the client closes its side, with a read timeout of one second so a
client that never closes does not keep the connection's thread. Each connection has its own
thread in the server, so the wait holds no one else up.

## Alternatives weighed

- **Retry in the test.** Hides a fault real clients can meet.
- **`SO_LINGER`.** Not in `std`; it also only bounds the close, it does not stop a reset when
  unread bytes remain.

## Tests

The existing `the_server_wants_the_token` and the other DevTools tests run every request
through `respond`.

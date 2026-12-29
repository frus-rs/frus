# Milestone 1037: a messenger

`frus-examples/messenger` is an application of the kind people compare a toolkit by: conversations
with text, photos, videos and voice messages, ticks that say what arrived and what was read,
"writing…", messages written without a network. It comes with its server, so it can be tried
between two devices of the same network without an account anywhere. Its README says how to run it
and where to read what.

## What was decided

- **Requests that wait, not a socket.** `GET /events?after=N` is answered when something happens,
  or after 25 seconds. A person's events are numbered, so the same request brings back what was
  missed while the application was closed. A socket would need this as well, and more code.
- **The model knows no network and no widget.** `Messenger` takes what happened and says what is
  owed: messages to send, receipts to give. Its tests try the orders in which answers may come.
- **The server is a library with a small program around it**, so the application's tests run
  against the real one, on a port the system picks.
- **What is kept, where.** Conversations in SQLite and files in the application's folder. In a
  browser, nothing: the server gives them again.

## What it showed

Its design showed three gaps, closed first (J1036). Using it showed more, in frus and closed as well
(J1036, J1038 and J1039): a conversation ended a web page, then a Windows program; a photo without a
size pushed the buttons below it off the page; the way back was grey on black; on Android, a video
filmed upright was played lying down.

Three things the example does itself:

- In a browser `connect_timeout` counts until the first byte of the answer, since nothing says when
  the connection is made. A request that waits on purpose needs a longer one there.
- A photo before it is sent, or on the whole screen, is laid in a stack that expands: that is the
  box of an exact size a tall photo needs to be shown whole.
- The camera's page puts a shade under its white glyphs: a scene may be as white as they are.

Still missing: a built-in WebSocket client, a still picture out of a video, and a way to make a
picture smaller before it is sent. A `Button` with a label does not widen in a column that stretches
its children.

## Where it was tried

In a browser, in a Windows window and on an Android 14 emulator: signing in, text both ways, a photo
and a video taken with a simulated camera, looked at again, sent and played; a voice message on
Android and in the browser; the conversation still there after the application is closed. Not on a
real phone, nor on Linux, macOS or iOS.

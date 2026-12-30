# messenger

Conversations with text, photos, videos and voice messages, between devices on the same
network. What is written without the server waits and goes when it is back; the ticks say what
has arrived and what has been read; "writing…" shows while the other person types.

It comes with its server, a small Rust program, so there is nothing to sign up for. The server
keeps everything in memory, has no password and speaks plain HTTP: it is there to try the
application on one's own network, not to be put on the Internet.

The bell above the conversations turns on **notifications**, for the messages that come while the
application is closed. They work in a browser, and on Android with an application that brings them,
such as [ntfy](https://ntfy.sh) ([UnifiedPush](https://unifiedpush.org)): no account and nothing of
Google's. The server reaches them through the Internet, what it sends encrypted for the device
alone. A tap opens the conversation, and reading it takes the notification away. On the desktop
there is no bell: `frus-push` has nothing there yet.

## Run it

```sh
cargo run -p messenger-server              # first: it prints the addresses to type
frus run                                   # desktop
frus run -d android                        # Android
frus run -d web                            # in the browser
frus test                                  # the application's tests
cargo test -p messenger-server             # the server's
```

Sign in with a name and the server's address: `127.0.0.1` on the same machine, `10.0.2.2` from an
Android emulator, the address of the network from a phone. Alone, write to **Echo**: it answers
whatever it is sent.

On the web, a browser gives the camera and the microphone only to a page served over `https://` or
from `localhost`.

## What to read

| File | What it shows |
|---|---|
| `protocol/src/lib.rs` | what the two sides say to each other: one set of types, used by both |
| `src/models/messenger.rs` | everything the application knows and how it changes, with no network and no widget: `tests/messenger_test.rs` tries the orders things may happen in |
| `src/services/sync.rs` | staying in step with the server: news, sending, receipts, coming back after a break |
| `src/services/store.rs` | the conversations in SQLite, written in one transaction with the place reached in the news |
| `src/services/api.rs` | the server's functions with `Dio`: a request that waits, an upload with its progress, a download to a file |
| `src/services/alerts.rs` | notifications with `frus-push`: asking the person at the right time, the device's address told to the server and taken back |
| `src/services/attach.rs` | a photo, a video, a recording or a picked file made into a message |
| `src/features/conversation/pages/conversationpage.rs` | `ChatList` and `ChatComposer`, attachments in the bubbles, recording a voice message |
| `src/features/camera/pages/camerapage.rs` | taking a photo, filming, the other camera, and looking before sending |
| `src/lib.rs` | the application's model and services put in scope above the router; `on_lifecycle` |
| `server/src/hub.rs` | the server, with no network in it |
| `server/src/push.rs` | Web Push from the server's side: a message encrypted for one device, and signed |
| `tests/app_test.rs` | the application driven as a person uses it, against the real server |

## The ideas

- **News by a request that waits.** `GET /events?after=N` is answered when something happens, or
  after 25 seconds. Each person's events are numbered, so a phone that was closed for a day asks for
  what came after the last one it has: catching up and staying up to date are the same thing.
- **A message has its id before it leaves.** Its sender makes it. Sent twice because an answer was
  lost, it is one message.
- **What is owed is worked out, not remembered.** The receipts still to send are the messages read
  here that the server does not know as read. Nothing is lost if the application closes in between.
- **A message never goes back.** `Sent`, `Delivered`, `Read` are ordered and only the highest is
  kept, so it does not matter which answer arrives first.
- **A file goes before its message**, and its name is kept: a message sent again does not send its
  file again.
- **In the background it stops asking.** The request for news ends at `Lifecycle::Paused` and starts
  again at `Lifecycle::Resumed`; a message is read only while the person is in front of it.
- **An address is told again at each start.** A device's changes at times, and this server forgets:
  telling it again costs one request and needs nothing remembered about who knows what.
- **The server pushes every message**, to someone who has the application open too: it cannot know at
  once that a page was closed. An application in front shows nothing for it.
- **A photo is made smaller before it is sent** (`ImageReduction`): 1600 pixels at most, a tenth of
  the bytes, and nothing of what the camera wrote beside it, such as the place it was taken at.
- **A video of the device is made smaller before it is sent** (`VideoReduction`): 720p at most, under
  a line that says how far it is, and without the place it was filmed at. A browser takes as long as
  the video lasts: there, only a heavy one (8 MB) is worth the wait, and a lighter one goes as it is, with whatever
  the phone wrote in it.
- **A video travels with a small picture of itself** (`VideoStill`), inside the message: the
  conversation shows it at once, and the video is fetched when it is opened.
- **The size of a photo travels with it**, so its place in the conversation is known before it
  arrives and nothing jumps.

## The Web

A browser has neither files nor SQLite here: the conversations come from the server each time the
page opens, and what waits to be sent is lost if the page is closed. `frus build web` makes the
site. By hand, without the bell (the scripts of `frus-push` are what `frus` adds):

```sh
cargo build --lib --target wasm32-unknown-unknown --profile web-release
wasm-bindgen --target web --no-typescript --out-dir web/pkg \
    target/wasm32-unknown-unknown/web-release/messenger.wasm
python -m http.server --directory web 8000
```

## What it leaves out

Groups, and encryption between the two devices.

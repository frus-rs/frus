# Milestone 1040: notifications in the messenger

The messenger example tells of a message while it is closed: in a browser through its own Web Push,
and on Android through UnifiedPush, by an application such as ntfy. Neither needs an account, a
project file or anything of Google's, which suits an example whose server is one's own computer.
Firebase would need the key of a project, which an example cannot carry.

## What was decided

- **The server speaks Web Push itself**, in one file (`server/src/push.rs`): the encryption of RFC
  8291 and the signature of RFC 8292, with `ring`, which was already in the build. The crate usually
  taken for this is under the MPL, and an example is read: here are the two hundred lines a server in
  another language would need too.
- **Its key is made at each start**, like everything else it holds in memory. So the application asks
  for the key and tells its address again at each start and each time the server has forgotten it. A
  real server keeps its key, and then the address seldom changes.
- **Every message is pushed**, whether its reader has the application open or not. The server cannot
  know at once that a page was closed, and `frus-push` shows nothing while the application is in front.
- **One notification for each conversation**, the last message in it.
- **An address belongs to one session.** Someone else who signs in on the device takes it, and
  signing out gives it up on both sides.
- **The person is asked when they press the bell**, not at the start. The server's key is fetched
  before that, since a browser wants a recent click when it asks.

## In `frus-push`

`dismiss(collapse_key)` takes a notification away. Without it, a message read in the application
stayed announced beside it until the person swept it away.

## What it leaves out

The server posts to the address a device gives, whatever it is: a server on the Internet would
refuse those that lead inside its own network. On the desktop the bell is not shown, since
`frus-push` has nothing there yet.

## Where it was tried

In Edge, through its real push service: a message sent with the page closed is shown, reading the
conversation takes it away, signing out ends the subscription. On an Android 14 emulator, through
ntfy: with the application behind and closed, a tap that opens the conversation, the list when ntfy
and Sunup are both there, the message when neither is, a server started afresh. A server test plays
the push service and reads what it was sent. Not tried in Firefox or Safari, nor on a real phone.

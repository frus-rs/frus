# Milestone 1034: push messages without Google

On Android, `frus-push` needed Google Play services. It now also receives through UnifiedPush, where
an application the person installed (ntfy, Sunup) hands the messages over. The guide is
[push.md](guide/push.md).

## Our own connector

UnifiedPush has a library for applications. The plugin speaks the protocol itself instead (its
Android specification, 3.1): eight broadcasts, and Web Push's encryption, which Java's own
cryptography does in some hundred lines. The library would have brought a second cryptography
library into every package.

- **The token** is a Web Push subscription as JSON, the same as in a browser: one server code sends
  to both.
- **Who may send:** any application can reach the receiver. It listens only to the one that knows the
  registration's random token, and a message that is not encrypted for the device is left out.
- **Where a message goes** is the same as with Firebase. Firebase shows notifications itself; here
  the plugin does, and hands the whole message back at a tap.

## Which service

`token()` uses the service chosen with `use_service`; else Firebase, when it can work on the device;
else the distributor in use, the only one, or the default one. Picking one of several at random was
refused: the person would not know which application to keep.

## A package with nothing of Google's

An application for F-Droid cannot ship Firebase, and a plugin's tables had no conditions. Platform
tables can now stand under a Cargo feature, `[package.metadata.frus.plugin.features.<name>]`, for
any plugin. Firebase is behind the default feature `firebase`; built without it, the test
application's code has no class of Google's.

## What was checked

On an Android 14 emulator without Play services, with messages encrypted and sent from a computer:

- **ntfy** (through ntfy.sh): in front, behind, closed, a tap with the application closed and
  running, one notification for each `collapse_key`, the same address at the next start.
- **Sunup** (through Mozilla's server, whose address is bound to the server's key): a message in front, and the
  choice between the two.
- A wrong token, a changed address, a late refusal and a move to another distributor, sent by hand.
- Firebase's path again, with messages sent by hand.

`tests/web_push.rs` reads the example of RFC 8291 on the computer's Java.

## Left out

- **Android 13 and older** prove who registers another way (a `PendingIntent`). It is written after
  the specification, and was not run.
- **A device with both Play services and a distributor** was not at hand: Firebase coming first is
  not checked.
- **A temporary distributor** (`TEMP_UNAVAILABLE`) is only logged: the messages wait for the usual one.

# Milestone 1029: passkeys on Linux

`frus::passkeys` answered `Unsupported` on Linux. It now has two ways there, tried in this order.

## The system's service

The desktop portal has a credential interface since November 2026,
`org.freedesktop.portal.experimental.Credential`, served by `credentialsd`. It is what Windows'
sheet is: the system's own window, for a security key or a phone, and the PIN never reaches the
application. It takes and answers the JSON the servers' libraries speak, so the options pass through
as they came.

It is experimental: it must be turned on with an environment variable, and no stable release of the
portal has it yet. frus uses it where it is, under that name or the one it will have once stable.

The service only answers an application it can name: a sandboxed one, or one whose `.desktop` file is
installed. Otherwise it refuses at once. A refusal that comes within a second cannot be a person's,
so a security key is then asked directly; a later one is final, and nobody is asked twice.

## A security key, directly

`libfido2` talks to the key. It is opened at run time, like GStreamer: nothing is linked, and where
it is missing the answer is `Unsupported`. OpenSSH depends on it, so nearly every desktop has it.
Version 1.10 (2022) or later is needed.

There is no window of the system's this way:

- a notification says what is waited for ("Insert your security key", "Touch your security key"),
  with a button to cancel;
- the PIN is asked for with a program the desktop has: `pinentry`, `zenity` or `kdialog`;
- several keys plugged in: the one touched is used;
- several accounts for a site: a list, or the notification's buttons.

A key with a fingerprint reader of its own is asked for a finger, then for the PIN after three that
do not match. A key that takes only a few credentials at a time is given the server's list in parts.
Keys of before passkeys (U2F) sign in for a credential the server names.

**The PIN goes through the application's memory.** Milestone 1028 refused that for the person's
password. A key's PIN is different: it is worth nothing without the key, which locks itself after a
few wrong ones, and it is what every browser does on Linux. It comes through a pipe, never on a
command line, is wiped after use, and is never logged. The programs are ended with their children
when the person cancels.

The make of the key is told to the server only when its options ask for attestation.

## The other ways considered

- `libwebauthn`, which `credentialsd` is built on, also speaks to phones. It is under the LGPL, and
  would be compiled into every application.
- Mozilla's `authenticator` is under the MPL.

## Tests

Twenty-one tests run by CI on Linux, against the real `libfido2`. The keys are made for the tests and
speak CTAP2 to it: PINs with their encryption, fingers, touches, lists, and real signatures, which
the tests check as a server does. The portal, the notifications and the programs that ask are made
for the tests too.

Nine faults put in the code on purpose were all found by them.

The real `zenity`, `kdialog` and `pinentry-gtk-2` were driven on a virtual screen: a PIN typed, the
window closed, nobody there, an account chosen. `zenity` 4 answers the wrong column once another is
hidden, which the program made for the tests did not show: the account is now found by its name.

Not checked: the real portal with `credentialsd`, a phone, and a real security key.

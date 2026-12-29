# Milestone 1032: push messages on Android

A server could not reach an application that was closed. The new `frus-push` crate, a plugin over
Firebase Cloud Messaging, gives the device's address, the messages, and the notification a person
tapped. The guide is [push.md](guide/push.md).

## Where a message goes

Firebase starts a service of the plugin's when a message arrives.

- **In front:** `messages()` gives it, with its notification if it has one. The system shows nothing
  then, and the application decides.
- **Behind or closed, with a notification:** Firebase shows it without waking any of our code. A tap
  opens the application with the message in the activity's intent; the plugin looks there when the
  activity comes to the front, and `opened()` gives each message once.
- **Behind or closed, with data only:** the headless entry point named `push` runs with it.

The last case needed a way from a plugin's Java into the application's Rust with no window. The job
service had one for jobs; `dev.frus.plugin.Headless` opens it to any plugin's service or receiver.
An entry point that runs in a process that opens a window afterwards does not disturb it.

Handing every message to the entry point, in front too, was considered: the application would have
had to find out by itself whether a window was there to tell.

## Notifications from an entry point

`cx.notify` had one notification per entry point, so a second conversation's message replaced the
first's, and a tap opened the first page. `cx.post(JobNotification)` takes a key, one notification
for each, and a link, which arrives as any link that opens the application.

When Android folds several notifications into one, a tap on the folded group opens the application
without a link: that is the system's own.

## With a real project

Run later on a Huawei phone (Android 10) with a Firebase project of its own: a token, a topic joined
and left, the token given up, and two messages from Firebase's console. The one sent with the
application in front reached `messages()`; the other was shown with the application closed, and its
tap reached `opened()`. A message with data only, which the console cannot send, was tried on the
emulator alone.

## Left out

- **A new address while the application is closed.** Android gives it to the plugin, and nothing runs:
  the application asks for the address at each start, and has it then.
- **Under hot reload**, entry points are not in the package: a message with data only that arrives
  while the application is closed is lost.
- **The other platforms.** The web is next; Apple's needs a Mac.

## Checked

On an Android 14 emulator, with messages sent to Firebase's receiver as Google Play services sends
them: in front, behind and closed, with and without a notification; taps that start the application,
that find it running, and that follow an entry point in the same process; two conversations and
their links.

Not checked: a real address and a message from Firebase's servers, which need a real project and a
device with Google Play services.

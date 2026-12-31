# Milestone 1061: a notification's image and its withdrawal

Two things `frus-push` did on the web and with Firebase only: showing the image a message names, and taking away the
notification of messages the person has read. Windows and Linux answered `unsupported` to the second, and the
application's own notifications could not be withdrawn anywhere.

## What changed

- `SystemNotification::key`: of the notifications with one key only the last stays, even when an earlier run showed
  the one before. `SystemNotification::dismiss(key)` takes it away, and whoever waits for it is answered `Closed`.
- `HeadlessContext::dismiss` does it from an entry point. `JobNotification::key`, which counted on Android only, counts
  on Windows, Linux and the web, and names the same notification as the window's key.
- `frus-push` fetches the image of a message on Windows, Linux and Android with UnifiedPush, and `dismiss` works on
  Windows and Linux.
- With UnifiedPush on Android, several messages are gathered under a heading of ours, as in J1060. A tap on it makes
  `opened()` give each message, oldest first.

## Decisions

- **Windows**: the toast has a tag and a group, which the notification centre replaces and removes by. The tag is a
  128-bit digest of the key, as Windows limits its length.
- **Linux**: the desktop's server only knows the number it gave. It is kept in a file of the cache folder, with the
  name of the server on the bus: after the server starts again the same number may be another application's.
- **Linux closes the old one and shows a new one** instead of giving `replaces_id`: desktops change a notification in
  place without a word, and the person would miss the second message.
- **macOS answers an error** to `dismiss`: the interface frus uses there cannot remove one.
- **The image never holds a message back for long**: 3 MB (Windows shows none above), five seconds on Android, where the
  process has little time, ten elsewhere. When it fails, the notification is shown without it.
- **Two messages of one key while an image is fetched**: the last to arrive is the one shown, whichever image comes
  first.
- **The heading's messages are read from the shade**, from the notifications themselves: a list kept beside them would
  go wrong when the person dismisses one.
- **A heading's tap counts once.** The intent stays the activity's, and one the system makes again would take the
  messages that came since. Each heading has its time, and the last one read is remembered.

## How it was checked

- **Windows 11**: an image, a replacement, a withdrawal, one by another run; the same with pushed messages, from a real
  ntfy server; an image that does not exist.
- **Linux**: the same keys against a server of notifications written for the trial, in another process and after the
  server started again, when nothing else was closed. No desktop session was at hand.
- **Android 14, emulator**: keys and withdrawals from the window, from a job and from another run. Pushed messages
  through ntfy, with the application closed: an image, one that does not exist, the heading's tap, messages that came
  after it, and the heading leaving with the last message.
- **The web**, in Edge: a replacement and a withdrawal, each answered `Closed`, and a key nothing was shown for.

## Not done

- Notifications Firebase shows by itself are gathered by Android's own heading, which opens the application without a
  message.
- A page withdraws only what it showed itself since it was opened.
- An ntfy server that asks for an access token.

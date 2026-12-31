# Milestone 1055: push messages on Windows and Linux

`frus-push` answered an error on the desktop. It now receives there, open or closed, from a server the
developer runs.

## What changed

- `frus_push::set_server(url)` names a UnifiedPush server that speaks as ntfy does. The token is the same
  subscription as a browser's, so a server that sends to browsers sends to computers unchanged.
- `receive_when_closed(true)` keeps a process of the application with no window, now and at each sign-in. It
  leaves the messages to the window while there is one, and ends within ten seconds once turned off.
- `frus::app_lifecycle()` gives the application's state from any thread.

## Decisions

- **A server of one's own, before Microsoft's service.** WNS wants an Azure registration, and a mail to
  Microsoft for a packaged application. Its way without an account, Web Push channels with a key of one's own,
  was tried: the address is given, and sending to it is refused (401, "AppId is not allowed to post Webpush
  notifications to WNS"). Microsoft's documentation calls these channels no longer supported. WNS with an
  account is the next step, beside this one.
- **Receiving while closed is asked for.** A process that stays is the person's to accept.
- **The listener looks every ten seconds** at what the window changed, on the disk: a quiet server wakes
  nobody, and the two processes share nothing else.

## Found on the way, in `frus-shell`

- A background job's notification with the application closed was sent as "Windows PowerShell": the name and
  the icon came from a window there was not. An application with entry points now keeps both for them.
- A click brought the window forward only with the application's next message. An application that sent none
  stayed minimised, and could take the focus much later.
- Windows can leave a minimised window the focus: the application still thought it was in use.

## How it was checked

The decryption against RFC 8291's example. On Windows, with a real ntfy server and messages encrypted by a
separate program: the window in front, minimised, closed and opened again, the server stopped and started,
the listener with the window open (nothing twice) and closed, a click on the notification in both cases, and
the listener and its registry value gone once turned off. On Linux, the same server in WSL, under a virtual
screen with a stand-in for the desktop's notification service: the first use, the listener, a click that opens
the application, and turning it off. That trial found that the listener, asked for before the device had its
first address, ended at once: it now starts with the address, and again when it is found not to run.

## Not done

- WNS, macOS and iOS.
- `dismiss`, and the notification's image.
- A click in Windows' notification centre, once the banner has gone.
- ntfy's access tokens: the server has to let anyone write to `up*` topics, as ntfy advises for UnifiedPush.
- A real desktop session on Linux: the start at sign-in is written as the desktops read it, and was not tried.

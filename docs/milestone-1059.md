# Milestone 1059: which notification was clicked, after the application was closed

J1058 opens the application again for a click in Windows' notification centre. It did not say which notification
it was, nor which of its buttons.

## What changed

- `SystemNotification::data` gives a notification a text of the application's: `task/42`.
- `FrusApp::on_notification` and `Application::on_notification` receive a `NotificationClick`, with that text and
  the button's id. They are called when nobody waits for the answer: the application was closed since, or was
  started again by hand before the click.
- The uninstaller deletes the key of the application's COM class.

## Decisions

- **As `on_share`**, and not a stream to listen to: what comes from outside while the application starts must
  wait for it, and the application already has a place for that.
- **Not at the start of a frame, as shares are.** A button leaves a minimised window where it is, and a minimised
  window draws nothing: the first trial lost the press. It is given when the event loop comes round.
- **The text is kept by Windows beside the notification**, in the arguments it gives back. Nothing is written to
  the disk, and the guide says that no secret belongs there.

## How it was checked

On Windows 11, by UI Automation: a button and a click in the notification centre with the application closed, and
a button with another run of it minimised, which stays minimised. Then a real setup program of the trial
application, installed, used, clicked late and uninstalled. That found the key left behind: the uninstaller is a
32-bit program, and Windows shows those another `CLSID`. With the 64-bit view asked for, the registry is as it was.

## Not done

- On Android a click opens a closed application without saying which notification it was, and a button does nothing
  once the process has ended. On macOS and Linux neither does anything then.

# Milestone 1058: clicks in Windows' notification centre

A notification leaves the screen after a few seconds and waits in the notification centre. A click on it there did
nothing: frus no longer listened, and Windows did not know what to start for an application that had ended.

## What changed

- **The application answers for its clicks through COM.** Its window registers a class of its own
  (`INotificationActivationCallback`), which Windows calls for each click, at once or hours later. When no window
  does, Windows starts the program with `--frus-notification` and calls the window it opens.
- **Windows is told of it** by the registry (`CustomActivator` beside the application's name, and
  `CLSID\{...}\LocalServer32`), or by the manifest in an MSIX package, which `frus build installer --format msix` writes.
  The uninstaller of a setup program takes the two keys away.
- **`SystemNotification::show` waits on Windows** until the person clicks the notification or takes it away.
- **`frus-push` no longer waits for a click.** It keeps the message in a file named in the notification, and shows
  it. The process Windows starts for a message ends a few seconds later, where it lasted as long as the notification.

## Decisions

- **COM only, when a window answers.** Windows also raises an event in the process that showed the notification,
  for the same click: listening to both would count it twice.
- **Twenty at most are waited for**, as many as Windows keeps of one application. It drops the oldest without a
  word, and the oldest then answers `Closed`.
- **The class comes from the application's name**, so the program and `frus build`, which writes the manifest, find
  the same one with nothing to configure. A test on each side holds the same value.
- **Toasts of our own.** The library that made them, `notify-rust`, has no way to say which was clicked later. It
  stays for macOS and Linux, and Windows' builds no longer compile it.

## How it was checked

On Windows 11, with real messages through WNS and with ordinary notifications, clicked by UI Automation: on the
screen and in the centre, with the window open, minimised and closed. The window comes to the front, one opens and
not two, and `opened()` gives the message each time. The same with an MSIX package registered in developer mode.

## Not done

- A button of a notification pressed once the application was closed opens it, but is not told which it was.
- The uninstaller was not run: a test reads the lines written for it.
- An MSIX package whose manifest was written by hand needs the same two extensions.
- On Linux and macOS, a click counts only while the application runs.

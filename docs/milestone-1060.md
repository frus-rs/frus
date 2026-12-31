# Milestone 1060: late clicks and buttons of notifications on Android

J1059 says which notification was clicked after the application was closed, on Windows. On Android the click
opened the application without a word, and a button did nothing once the process had ended.

## What changed

- A click gives the notification's `data` to `on_notification`, as on Windows.
- A button runs the headless entry point `notification`, which reads it with `HeadlessContext::notification`.
  Without one, or when it answers an error, the press is kept and given to `on_notification` at the next start.
- `SystemNotification::opening_button` adds a button that brings the application forward, or opens it, on Android
  and on the desktops.
- Several notifications are gathered under a heading of frus's own. The one Android makes by itself opens the
  application without a word and takes them all away. Now `NotificationClick::gathered` holds the `data` of each.
- An application without an icon could show no notification: the system refuses one without a small icon. It now
  gets one of the system's.
- Notification numbers started again at 1 in each process, so a new run's notification replaced one still in the
  shade. They now start from a random number.
- `show` could answer `Clicked` half a second after it posted: the system had not put the notification in the shade
  yet, and "not there" was read as "gone". It must now have been seen there first. One that does not appear in five
  seconds answers `Closed`.

## Decisions

- **A receiver in the manifest.** The one registered by the code goes with the process. `frus build` adds
  `dev.frus.FrusNotificationReceiver`, compiled with frus's activity, to an application whose library holds its
  name, which only the `notifications` feature puts there. It is not exported and has no intent filter.
- **No window for an ordinary button.** Since Android 12 a receiver may not open one for a notification. A button
  that must show the application says so when it is made, hence `opening_button`.
- **A dismissal does not go to that receiver**: the system would start the process to say that nothing is asked.
- **A click is told once.** The system gives an activity it makes again the intent it was first opened with. The
  last fifty notifications told are remembered, by the run that showed them and their number.
- **One click for the heading, and not one for each notification**: an application that opens a page for a click would
  go through all of them. With the application alive, whoever waits for one of them is answered `Clicked`.
- **With the application alive nothing changes**: whoever called `show` gets the answer. Each intent carries the run
  it comes from, which tells the two cases apart.

## How it was checked

On an emulator (Android 14), with a small application showing three notifications, by its system log:

- closed: a click, a button with the entry point, one whose entry point fails, one without any entry point, an
  opening button, and a dismissal, which starts no process;
- alive, in the background: the same buttons, a click and a dismissal, answered to `show`; the ordinary button
  leaves the application behind;
- ended by the system and opened again from its task: the click is not told twice;
- an earlier run's buttons pressed while a new run is in front.

## Not done

- `frus-push` and `HeadlessContext::post` show their notifications by themselves: Android's own heading may still
  gather those.
- A package made by `cargo apk` alone has no receiver: its buttons are heard while the process lives.
- On macOS and Linux nothing comes back once the application is closed.

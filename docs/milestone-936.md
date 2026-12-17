# Milestone 936: adding an event to the calendar

Audit item T-40 (calendar). A frus application could not put an appointment, a booking or a
reminder in the person's calendar. The only way was to build an `.ics` file by hand and find
how each platform opens one.

## API

`frus::calendar`, in frus-shell:

```rust
use frus::calendar::{add_event, CalendarDate, Event};

add_event(&Event::new("Dentist", start, end).location("12 High Street"))?;
add_event(&Event::all_day("Trip", CalendarDate::new(2027, 7, 1), CalendarDate::new(2027, 7, 3)))?;
```

- `Event` holds a `title`, a `when`, and optional `location`, `notes` and `url`, with builder
  methods for the optional ones.
- `When` is either `At { start, end }`, two `SystemTime`s, or `AllDay { first, last }`, two
  `CalendarDate`s (the date picker's type, re-exported) with both days included.
  - **Why dates, not instants, for whole days.** A whole day is a day wherever the person is:
    the 24th is the 24th in Lomé and in Tokyo. An instant would pin it to one time zone, and the
    event would slide a day for half the world.
- `add_event(&event)` opens the event for the person to save and returns once it is open.
  Whether they save it is theirs to decide and is not reported. Android's editor gives no
  reliable answer, and an `.ics` file gives none at all.
- `Event::to_ics()` gives the iCalendar text, for an application that sends the event by mail
  or from a server.
- `CalendarError` is one of:
  - `InvalidEvent(why)`: no title, or an end before the start. It is checked before anything
    opens.
  - `NoHandler`.
  - `Unsupported`.
  - `Failed(why)`.

**The editor, not the calendar database.** Writing to the calendar directly needs the calendar
permissions and a choice of calendar made for the person. The system's editor needs neither:
the person sees the event, picks their calendar and saves it.

**iCalendar in Rust.** One writer serves the desktop and the web (RFC 5545):
- one `VEVENT` in a `VCALENDAR`, with a unique `UID` and a `DTSTAMP`;
- instants in UTC (`…Z`), which every calendar converts to its own zone;
- whole days as `VALUE=DATE`, the end being the day after the last one (the format's exclusive
  end);
- text escaped (backslash, semicolon, comma, line breaks) and control characters dropped;
- lines ending in CRLF and folded at 75 bytes, never inside a character.

## Per platform

- **Android**: `FrusShare.insertEvent` in the bundled dex. It sends `ACTION_INSERT` on
  `CalendarContract.Events` with the title, location, description and begin/end extras. A
  whole-day event sets `EXTRA_EVENT_ALL_DAY`, and its days become midnights in the device's time
  zone, made on the Java side from the dates (the end being the midnight after the last day).
  The editor has no address field, so the address is added after the notes.
  - **Not in a task of its own.** The first version added `FLAG_ACTIVITY_NEW_TASK`, as opening
    an address does. On the phone, a second event then only brought back the calendar's task,
    with the first event's editor still in it. The editor now opens in the application's own
    task: each call opens a fresh editor on top, and backing out returns to the application.
- **Windows, macOS, Linux**: the event is written to `events/<title>.ics` in the application's
  cache folder and opened with the default application: `ShellExecute`, `open` or `xdg-open`,
  through a new `open_path` beside `open_url`. With no application for `.ics`, the answer is
  `NoHandler`.
- **The web**: the `.ics` file is downloaded from a blob through a link that is clicked. Phones
  and most desktop browsers then offer to open it in the calendar. The blob's address is let go
  a minute later.
- **iOS**: `Unsupported`. EventKit's editor needs a Mac.

## Checked

- **Unit tests:**
  - instants in UTC, a leap day and before 1970 included;
  - a timed event's whole file, byte for byte;
  - a whole-day event spanning the new year, ending the day after;
  - folding long lines of two-byte characters at 75 bytes and unfolding them back;
  - escaping;
  - bad events refused before anything opens;
  - the notes carrying the address;
  - safe file names;
  - distinct identifiers.
- **Lint:** clippy on Windows, Linux, wasm and Android; rustdoc; the guide's example.
- **Windows:** an ignored test, `opens_in_the_calendar_application`, run by hand, writes the
  file to the application's cache folder and hands it to `ShellExecute`. This PC sends
  `.ics` to the new Outlook, whose process (`olk.exe`) started at that moment. The screen was
  locked, so Outlook's window itself was not seen.
- **The phone (EMUI 10, API 29, Africa/Lome)**, through a temporary check in frus-hello:
  - **A timed event:** the calendar's editor opens with the title and location. The time is
    14:30 to 15:15 on 26 December, the instant sent, in the device's zone. The description
    reads the notes, a blank line, then the address.
  - **A whole-day event, 24 to 25 December:** the editor opens with "All day" on and 12/24 to
    12/25, so the exclusive end is read as meant.
  - **Two events in a row:** with `NEW_TASK`, the second showed the first event's editor again;
    without it, both editors stack in the application's task and backing out returns to frus.
  - **Nothing saved:** both editors were discarded, and the calendar provider holds no test
    event afterwards.

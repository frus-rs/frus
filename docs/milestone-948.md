# Milestone 948 — Background jobs on the web, while the page is open

## Objective

The stability audit (T-91) found the headless entry points of milestone 828 working on Android
and the desktop, with the web and iOS left open. On the web, `schedule_job`,
`is_job_scheduled` and `cancel_job` answered `JobError::Unsupported`. Code that scheduled a
job therefore had to be written twice, and the background example said so in a browser.

## What the web does now

The desktop runs a schedule on a thread while the application runs. The web does the same on a
timer of the page while it is open:

- the first run after the job's `delay`, then every `period` for a periodic job;
- a failure tried again after 30 s, then twice as long each time, five times, as on the desktop
  (the rule is now one function, `next_run`, shared by both);
- `cancel_job` clears the timer and marks the job stopped. Scheduling again replaces the job; a
  timer of the replaced scheduling that fires anyway finds it is no longer current and does
  nothing.

A job runs on the page's thread, between frames: an entry point is a plain synchronous
function, and a browser page has one thread. A long job holds the interface while it runs, as
it would hold nothing on the desktop's own thread. Jobs are expected to be short.

A browser slows the timers of a tab in the background (to once a minute, in some). A job there
runs late rather than not at all.

`HeadlessContext::notify` goes through the browser's notifications (milestone 704) without
waiting for the answer. Where the person has not allowed them, the job is not failed for it: a
warning says why in the console.

## What it does not do: a closed page

A page that is closed runs nothing. The tool for that is a service worker (Background Sync,
Periodic Background Sync). It is not used here because:

- **the preferences live in the page's `localStorage`**, which a service worker cannot read.
  The whole contract of an entry point is that it hands its result to the interface through
  the preferences. A job run from a service worker could not keep it. Making it possible means
  moving the web's preferences to IndexedDB, which is asynchronous where the preferences are
  not;
- Periodic Background Sync exists only in Chromium browsers, and only for an installed
  application. Firefox and Safari have neither kind of sync.

That remains the open half of T-91, with iOS.

## The example

`frus-background-example` already kept its result in a preference on the web, but its job
called `std::time::SystemTime::now`, which panics in a browser. It was never reached there
before. On wasm it now reads the time with `web-time`, and its message says "while the page is
open" there.

## Checked

In headless Edge, through the page's accessibility bridge (`bgweb_check.py`, kept outside the
repository):

- at load, the application schedules its periodic job, which runs at once (no delay): the
  count in `localStorage` is 1, and the console shows the job's `running` and `done` lines;
- *Run once*: the count goes to 2 a second later, and the result preference reads
  `run 2, at …`;
- *Run once* then *Cancel* straight away: the count stays at 2;
- no exception and no panic. The notification is refused by the headless browser and says so.

Unit test: `next_run`, the retry and period rule. Clippy on Windows, Linux, wasm (with and
without `notifications`) and Android, rustdoc strict and fmt pass.

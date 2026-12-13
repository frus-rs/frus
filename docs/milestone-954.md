# Milestone 954 — The December branches on the main line, and geolocation in the browser

## Objective

About thirty milestones made between 3 and 9 December (887 to 920, and 929) were each left on
a branch of their own that never joined the main line of work. Several of them close items of
the stability audit. They are brought onto the main line one at a time, oldest first, each on
a branch stacked on the one before. Where a milestone's own notes say a platform was only
compiled, that platform is run.

## Brought in so far

- **887**: touch tooltips wait for a hold. Checked on a phone in its own milestone.
- **CI**: building every example app, the Android APK build made blocking, and the weekly
  mutation-testing workflow (audit T-06). Nothing ran here: the workflows only run on GitHub.
  They add CI minutes, and the CI slimming brought in later is to be checked against them.
- **889** (audit T-71, T-72): Dio's cookie residuals. Covered by its unit tests.
- **890 to 895**: `ListView::separated`, the text forks' divergence guards,
  `PresenceList::separated`, `TweenAnimationBuilder`, `Form` autovalidation, and preferred
  orientations (audit T-21). All applied cleanly.
- **896** (audit T-30): geolocation.
  - **Conflicts.** The module list, the facade's re-exports and the dex script's comment met
    the work of 933 to 943 and 901. Every side was kept. `android_location` keeps its
    `#[cfg(android)]`.
  - **The dex.** It was rebuilt from every Java source, `FrusLocation` included, giving
    113 688 bytes.

## Geolocation checked in the phone's browser

896 checked Android on a phone, but only compiled the web half. A temporary probe in
`frus-hello` (not committed) was built for the web and opened in the phone's Chrome
(version 159) at `http://localhost`, through `adb reverse`. It started from a tap. It logged
no coordinates: only whether they were valid, the accuracy, and which optional fields came.

- `Permission::Location.request()` showed Chrome's question. "Allow this time" gave
  `Granted`.
- `current_position()` answered a valid position, accurate to 17 m, with an altitude, no speed
  and no heading (the phone lay still), and a timestamp of this year.
- `watch_position()` gave two more, accurate to 20 m and 16 m.
- Once the watch was dropped, the phone's location service listed no active request.

## Left open

- The rest of the December branches, continued in the next milestones.

# Milestone 1004: scroll phases

Issue #603 asks for the phases of a scroll: start, end and the user's direction, not only
the offset. `Widget::on_scroll` says where a region is, which is enough for a bar that
fades with the offset. It is not enough for what reacts to the gesture itself:

- a button that hides while the user pushes the page down and comes back when they pull
  it up;
- a save that waits for the list to come to rest;
- a header that settles once a fling ends.

## The API

- **`ScrollNotificationListener::new(child)`** hears every scroll region inside it. It has:
  - `on_notification(Fn(ScrollNotification))`, which sends a message for every
    notification;
  - `on_notification_where(Fn(ScrollNotification) -> Option<Msg>)`, which sends one only
    for the notifications it keeps;
  - `stops(bool)`, which keeps what it hears from the listeners above it.
- **`ScrollNotification`** carries four things:
  - `phase`;
  - `position`, the same `ScrollPosition` that `on_scroll` hands over;
  - `depth`, the number of scroll regions between the listener and this one;
  - `region`.
- **`ScrollPhase`** is one of four things:
  - `Start { by_user }`;
  - `Update { delta }`;
  - `End`;
  - `User(ScrollDirection)`, where `ScrollDirection` is `Idle`, `Forward` (towards the
    start) or `Reverse` (towards the end), as the reference names them.
- **Under them:**
  - `Widget::scroll_listener` and `Widget::on_scroll_notification`;
  - `Ui::scroll_listeners` and `Ui::scroll_listeners_of`;
  - `Runtime::scroll_phases`, `Runtime::scroll_phase` and `ScrollPhaseState::step`, the
    phase machine as a pure function.

## The phases

Each frame, the runtime steps each listened region from three facts:

- its offset now;
- whether a drag holds it (`scroll_held`);
- whether anything at all moves it (`scroll_at_rest`, which counts the drag, a fling and a
  glide).

The rules:

- **Start** comes when a still region starts to move, or when a finger takes hold of it.
  The finger can come first: the reference's drag start fires once the slop is passed,
  before the first movement. `by_user` says whether a drag started it.
- **User direction** changes only while a drag holds the region and it moves. Offset
  growing is `Reverse`, the reference's name for pushing towards the end. On an area that
  scrolls both ways, the axis that moved more decides.
- **Update** comes on every frame the offset changes, with the delta per axis.
- **End** comes on the first frame the region neither moved nor is moved by anything. It is
  followed by the user's direction going back to idle, when it was not idle already. A frame
  of a fling with no visible movement is not an end, because the fling still moves it.

Within one frame the order is the reference's: start, direction, update; then end and idle.

## Who hears what

- **Recorded at the frame.** The walk notes, for each listener, the scroll regions its
  subtree registered, and the scroll region in force where the listener sits.
- **Depth.** A region's depth is the number of steps up its `host` chain before reaching
  the listener's own region: `0` directly inside, `1` inside a region that is inside the
  listener.
- **Bubbling.** A region is heard by every listener around it, innermost first, until one
  that stops.
- **Cost.** The shell steps only the regions some listener hears. A frame with no listener
  pays one emptiness test, and forgets any state it kept.

**Not covered: `OverscrollNotification`.** A pull past an edge already drives the glow, the
stretch and a refresh indicator. Reporting it is left for when an application asks.

## Tests

- `scrollnotification.rs`:
  - a drag that starts, turns, flings and ends;
  - a glide with no user;
  - forgetting regions no longer listened to;
  - nested listeners with their depths, with and without `stops`.
- `app.rs` `scroll_notification_tests`: a real finger drag and its fling read as start by
  the user, the user pushing towards the end, updates, end, then idle.

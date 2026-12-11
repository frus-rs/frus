// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Game controllers** (milestone 933): the pads plugged into or paired with the device, read
//! as events or as the state they are in now.
//!
//! ```no_run
//! use frus_shell::gamepad::{self, Button, EventKind};
//!
//! # async fn f() {
//! let mut pads = gamepad::watch();
//! while let Ok(event) = pads.next().await {
//!     match event.kind {
//!         EventKind::Connected => println!("{} joined", event.gamepad),
//!         EventKind::Pressed(Button::South) => println!("jump"),
//!         _ => {}
//!     }
//! }
//! # }
//! ```
//!
//! A game that reads its input once a frame asks for the state instead:
//!
//! ```no_run
//! use frus_shell::gamepad::{self, Axis, Button};
//!
//! for pad in gamepad::gamepads() {
//!     if let Some(state) = gamepad::state(pad.id) {
//!         let (x, y) = (state.axis(Axis::LeftX), state.axis(Axis::LeftY));
//!         let fire = state.pressed(Button::RightTrigger);
//!         # let _ = (x, y, fire);
//!     }
//! }
//! ```
//!
//! **One layout for every pad**, the one most pads print on their face: four face buttons named
//! by where they sit ([`Button::South`] is the bottom one, A on one maker's pads and a cross on
//! another's), two bumpers, two analog triggers, the select and start buttons, the two stick
//! clicks, the four directions of the pad and the maker's button in the middle. A stick reads
//! from -1 to 1 on each axis, **right and up positive**, with a [`DEAD_ZONE`] around the middle
//! so a worn stick at rest reads 0. A button reads from 0 to 1 (only the triggers stop in
//! between) and is pressed from [`PRESSED`] on.
//!
//! Nothing runs until somebody asks. A [`watch`] reads the pads [`PACE`] apart while it lives,
//! on a thread of its own on the desktop and from a timer in the page on the web, and stops
//! when the last one is dropped. [`gamepads`] and [`state`] read the pads when they are called.
//!
//! What each platform does:
//!
//! - **Windows**: `Windows.Gaming.Input`, the pads the system knows as gamepads: Xbox pads and
//!   any pad speaking XInput, which most PC pads do. Windows lists the pads a moment after it is
//!   first asked: the very first [`gamepads`] can be empty, a watch sees them connect.
//! - **Linux**: the kernel's event devices (`/dev/input/event*`) that have the gamepad
//!   buttons, read directly, no library needed. The desktop gives the person at the seat access
//!   to them; a pad that does not show up is usually one the user cannot open. New pads are
//!   looked for every [`RESCAN`].
//! - **The web**: the browser's Gamepad API. A browser shows a pad to the page only after a
//!   button on it is pressed while the page is open, and only on a secure origin (https or
//!   localhost). A pad the browser does not know the layout of keeps its own button order.
//! - **Android, iOS, macOS**: [`GamepadError::Unsupported`] for now.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::task::{Poll, Waker};
use std::time::Duration;

/// A button of a pad, named by where it sits on the usual layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Button {
    /// The bottom face button (A, cross).
    South,
    /// The right face button (B, circle).
    East,
    /// The left face button (X, square).
    West,
    /// The top face button (Y, triangle).
    North,
    /// The left shoulder button above the trigger.
    LeftBumper,
    /// The right shoulder button above the trigger.
    RightBumper,
    /// The left trigger: analog, from 0 to 1.
    LeftTrigger,
    /// The right trigger: analog, from 0 to 1.
    RightTrigger,
    /// The left one of the two small middle buttons (back, view, share).
    Select,
    /// The right one of the two small middle buttons (start, menu, options).
    Start,
    /// Pressing the left stick in.
    LeftStick,
    /// Pressing the right stick in.
    RightStick,
    /// Up on the directional pad.
    DpadUp,
    /// Down on the directional pad.
    DpadDown,
    /// Left on the directional pad.
    DpadLeft,
    /// Right on the directional pad.
    DpadRight,
    /// The maker's button in the middle (home, guide).
    Mode,
}

impl Button {
    /// Every button, in the order of [`GamepadState`]'s values (and of the web's standard
    /// layout).
    pub const ALL: [Button; 17] = [
        Button::South,
        Button::East,
        Button::West,
        Button::North,
        Button::LeftBumper,
        Button::RightBumper,
        Button::LeftTrigger,
        Button::RightTrigger,
        Button::Select,
        Button::Start,
        Button::LeftStick,
        Button::RightStick,
        Button::DpadUp,
        Button::DpadDown,
        Button::DpadLeft,
        Button::DpadRight,
        Button::Mode,
    ];

    fn index(self) -> usize {
        self as usize
    }

    /// Whether the button reads in between 0 and 1: the triggers.
    pub fn is_analog(self) -> bool {
        matches!(self, Button::LeftTrigger | Button::RightTrigger)
    }
}

/// An axis of a stick, from -1 to 1, right and up positive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Axis {
    /// The left stick, left to right.
    LeftX,
    /// The left stick, down to up.
    LeftY,
    /// The right stick, left to right.
    RightX,
    /// The right stick, down to up.
    RightY,
}

impl Axis {
    /// Every axis, in the order of [`GamepadState`]'s values.
    pub const ALL: [Axis; 4] = [Axis::LeftX, Axis::LeftY, Axis::RightX, Axis::RightY];

    fn index(self) -> usize {
        self as usize
    }
}

/// From how far a button counts as pressed: half way down a trigger, any digital button.
pub const PRESSED: f32 = 0.5;

/// How far from the middle a stick must be pushed to read anything: 0.1 of its travel. The rest
/// of the travel is stretched to start at 0, so the stick still reaches 1.
pub const DEAD_ZONE: f32 = 0.1;

/// The smallest change of a stick or a trigger that makes an event: a 1/100 of its travel.
pub const STEP: f32 = 0.01;

/// How often a watch reads the pads: 125 times a second, the rate of a wired pad.
pub const PACE: Duration = Duration::from_millis(8);

/// How often a watch looks for pads newly plugged in, where the platform does not say (Linux).
pub const RESCAN: Duration = Duration::from_secs(1);

/// How many events wait for a reader before the oldest go.
pub const QUEUED: usize = 256;

/// A pad, for as long as it stays connected: one unplugged and plugged back gets a new id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GamepadId(u32);

impl fmt::Display for GamepadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "gamepad {}", self.0)
    }
}

/// A connected pad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gamepad {
    /// Which pad it is.
    pub id: GamepadId,
    /// What the system calls it: the product's name where it knows it.
    pub name: String,
}

/// Where every button and stick of a pad is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GamepadState {
    buttons: [f32; 17],
    axes: [f32; 4],
}

impl GamepadState {
    /// How far `button` is pushed, from 0 to 1.
    pub fn value(&self, button: Button) -> f32 {
        self.buttons[button.index()]
    }

    /// Whether `button` is down: pushed [`PRESSED`] or further.
    pub fn pressed(&self, button: Button) -> bool {
        self.value(button) >= PRESSED
    }

    /// Where the stick is on `axis`, from -1 to 1, right and up positive, 0 inside the
    /// [`DEAD_ZONE`].
    pub fn axis(&self, axis: Axis) -> f32 {
        self.axes[axis.index()]
    }

    /// The state with `button` at `value` (clamped to 0..=1): for tests, and for a game that
    /// plays input back.
    pub fn with_button(mut self, button: Button, value: f32) -> Self {
        self.buttons[button.index()] = value.clamp(0.0, 1.0);
        self
    }

    /// The state with `axis` at `value` (clamped to -1..=1), taken as already past the dead
    /// zone.
    pub fn with_axis(mut self, axis: Axis, value: f32) -> Self {
        self.axes[axis.index()] = value.clamp(-1.0, 1.0);
        self
    }

    /// The state as a platform read it, with each stick's dead zone taken out.
    fn settled(mut self) -> Self {
        for (x, y) in [(0, 1), (2, 3)] {
            let (sx, sy) = dead_zone(self.axes[x], self.axes[y]);
            self.axes[x] = sx;
            self.axes[y] = sy;
        }
        for value in &mut self.buttons {
            *value = value.clamp(0.0, 1.0);
        }
        self
    }
}

/// A stick's position with the dead zone taken out: nothing inside [`DEAD_ZONE`] from the
/// middle, the rest stretched so the edge still reads 1. Round, not per axis, so a stick pushed
/// along a diagonal does not snap to an axis.
fn dead_zone(x: f32, y: f32) -> (f32, f32) {
    let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
    let length = (x * x + y * y).sqrt();
    if length <= DEAD_ZONE {
        return (0.0, 0.0);
    }
    let scale = ((length - DEAD_ZONE) / (1.0 - DEAD_ZONE)).min(1.0) / length;
    (x * scale, y * scale)
}

/// Something that happened to a pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GamepadEvent {
    /// The pad it happened to.
    pub gamepad: GamepadId,
    /// What happened.
    pub kind: EventKind,
}

/// What happened to a pad.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum EventKind {
    /// The pad was plugged in or paired (or was there when the watch started).
    Connected,
    /// The pad went away. Its id is not used again.
    Disconnected,
    /// A button went down past [`PRESSED`].
    Pressed(Button),
    /// A button came back up under [`PRESSED`].
    Released(Button),
    /// A trigger moved, by [`STEP`] or more, to this value.
    Changed(Button, f32),
    /// A stick moved, by [`STEP`] or more, to this value on this axis.
    Moved(Axis, f32),
}

/// Why no event came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GamepadError {
    /// This platform gives no pad to frus applications (yet).
    Unsupported,
}

impl fmt::Display for GamepadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            GamepadError::Unsupported => "this platform gives no game controller",
        })
    }
}

impl std::error::Error for GamepadError {}

/// Whether this platform gives pads to frus applications at all: a yes says nothing about
/// whether one is connected ([`gamepads`] does).
pub fn is_supported() -> bool {
    platform::SUPPORTED
}

/// The pads connected now.
pub fn gamepads() -> Vec<Gamepad> {
    let mut hub = hub();
    hub.refresh();
    hub.pads
        .iter()
        .map(|pad| Gamepad {
            id: pad.id,
            name: pad.name.clone(),
        })
        .collect()
}

/// Where the buttons and sticks of `gamepad` are now, or `None` once it is gone.
pub fn state(gamepad: GamepadId) -> Option<GamepadState> {
    let mut hub = hub();
    hub.refresh();
    hub.pads
        .iter()
        .find(|pad| pad.id == gamepad)
        .map(|pad| pad.state)
}

/// Every pad's events as they come, from now on: first a [`EventKind::Connected`] for each pad
/// already there. The pads are read until the watch is dropped.
pub fn watch() -> GamepadWatch {
    GamepadWatch {
        queue: Arc::new(Queue::default()),
        started: false,
    }
}

/// The pads' events, from [`watch`]. Dropping it stops the reading once no other watch lives.
pub struct GamepadWatch {
    queue: Arc<Queue>,
    started: bool,
}

impl fmt::Debug for GamepadWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GamepadWatch")
            .field("started", &self.started)
            .finish_non_exhaustive()
    }
}

impl GamepadWatch {
    /// The next event: waits until a pad does something.
    pub async fn next(&mut self) -> Result<GamepadEvent, GamepadError> {
        if !self.started {
            self.started = true;
            if !platform::SUPPORTED {
                return Err(GamepadError::Unsupported);
            }
            let start = {
                let mut hub = hub();
                hub.refresh();
                for pad in &hub.pads {
                    self.queue.push(GamepadEvent {
                        gamepad: pad.id,
                        kind: EventKind::Connected,
                    });
                }
                hub.watchers.push(Arc::downgrade(&self.queue));
                !std::mem::replace(&mut hub.driven, true)
            };
            if start {
                platform::drive();
            }
        }
        if !platform::SUPPORTED {
            return Err(GamepadError::Unsupported);
        }
        let queue = self.queue.clone();
        std::future::poll_fn(move |cx| queue.poll(cx.waker())).await
    }
}

/// What a platform read of one pad.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sample {
    /// What tells this pad from the others while it stays connected.
    pub(crate) key: String,
    /// The pad's name.
    pub(crate) name: String,
    /// Where its buttons and sticks are, before the dead zone.
    pub(crate) state: GamepadState,
}

/// What a platform gives: every connected pad, read now.
pub(crate) trait Source: Send {
    fn sample(&mut self) -> Vec<Sample>;
}

/// The pads known so far and who is waiting for their events.
pub(crate) struct Hub {
    source: Option<Box<dyn Source>>,
    pads: Vec<Pad>,
    watchers: Vec<Weak<Queue>>,
    next_id: u32,
    /// Whether something reads the pads on its own (a thread, a timer).
    driven: bool,
}

struct Pad {
    id: GamepadId,
    key: String,
    name: String,
    state: GamepadState,
}

static HUB: Mutex<Option<Hub>> = Mutex::new(None);

/// The hub, made the first time it is asked for.
fn hub() -> HubGuard {
    let mut guard = HUB.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(Hub::new(None));
    }
    HubGuard(guard)
}

struct HubGuard(MutexGuard<'static, Option<Hub>>);

impl std::ops::Deref for HubGuard {
    type Target = Hub;
    fn deref(&self) -> &Hub {
        self.0.as_ref().expect("made in hub()")
    }
}

impl std::ops::DerefMut for HubGuard {
    fn deref_mut(&mut self) -> &mut Hub {
        self.0.as_mut().expect("made in hub()")
    }
}

impl Hub {
    fn new(source: Option<Box<dyn Source>>) -> Self {
        Hub {
            source,
            pads: Vec::new(),
            watchers: Vec::new(),
            next_id: 1,
            driven: false,
        }
    }

    /// Reads the pads and tells every watcher what changed since the last read.
    pub(crate) fn refresh(&mut self) {
        if !platform::SUPPORTED && self.source.is_none() {
            return;
        }
        let source = self
            .source
            .get_or_insert_with(|| Box::new(platform::Platform::new()));
        let samples = source.sample();
        let events = self.update(samples);
        self.watchers.retain(|watcher| watcher.strong_count() > 0);
        if events.is_empty() {
            return;
        }
        for watcher in &self.watchers {
            if let Some(queue) = watcher.upgrade() {
                for event in &events {
                    queue.push(*event);
                }
            }
        }
    }

    /// Whether a watch still lives: what keeps a thread or a timer reading.
    #[cfg(any(windows, target_os = "linux", web, test))]
    pub(crate) fn watched(&mut self) -> bool {
        self.watchers.retain(|watcher| watcher.strong_count() > 0);
        if self.watchers.is_empty() {
            self.driven = false;
        }
        self.driven
    }

    /// The pads as just read: what connected, what went, what moved.
    fn update(&mut self, samples: Vec<Sample>) -> Vec<GamepadEvent> {
        let mut events = Vec::new();
        self.pads.retain(|pad| {
            let present = samples.iter().any(|sample| sample.key == pad.key);
            if !present {
                events.push(GamepadEvent {
                    gamepad: pad.id,
                    kind: EventKind::Disconnected,
                });
            }
            present
        });
        for sample in samples {
            let state = sample.state.settled();
            match self.pads.iter_mut().find(|pad| pad.key == sample.key) {
                Some(pad) => {
                    changes(pad.id, &pad.state, &state, &mut events);
                    pad.state = state;
                }
                None => {
                    let id = GamepadId(self.next_id);
                    self.next_id += 1;
                    events.push(GamepadEvent {
                        gamepad: id,
                        kind: EventKind::Connected,
                    });
                    // What is already held when the pad arrives counts as pressed now.
                    changes(id, &GamepadState::default(), &state, &mut events);
                    self.pads.push(Pad {
                        id,
                        key: sample.key,
                        name: sample.name,
                        state,
                    });
                }
            }
        }
        events
    }
}

/// The events between two states of one pad.
fn changes(id: GamepadId, old: &GamepadState, new: &GamepadState, out: &mut Vec<GamepadEvent>) {
    let event = |kind| GamepadEvent { gamepad: id, kind };
    for button in Button::ALL {
        let (before, after) = (old.value(button), new.value(button));
        if button.is_analog() && moved(before, after) {
            out.push(event(EventKind::Changed(button, after)));
        }
        match (before >= PRESSED, after >= PRESSED) {
            (false, true) => out.push(event(EventKind::Pressed(button))),
            (true, false) => out.push(event(EventKind::Released(button))),
            _ => {}
        }
    }
    for axis in Axis::ALL {
        let (before, after) = (old.axis(axis), new.axis(axis));
        if moved(before, after) {
            out.push(event(EventKind::Moved(axis, after)));
        }
    }
}

/// Whether a value moved enough to tell: by [`STEP`], or back to rest or to the end, so a
/// stick let go always ends on 0.
fn moved(before: f32, after: f32) -> bool {
    if before == after {
        return false;
    }
    (after - before).abs() >= STEP || after == 0.0 || after.abs() == 1.0
}

/// Where the hub leaves events for one watch.
#[derive(Default)]
pub(crate) struct Queue {
    state: Mutex<QueueState>,
}

#[derive(Default)]
struct QueueState {
    events: VecDeque<GamepadEvent>,
    waker: Option<Waker>,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, event: GamepadEvent) {
        let mut state = self.lock();
        if state.events.len() == QUEUED {
            state.events.pop_front();
        }
        state.events.push_back(event);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }

    fn poll(&self, waker: &Waker) -> Poll<Result<GamepadEvent, GamepadError>> {
        let mut state = self.lock();
        if let Some(event) = state.events.pop_front() {
            return Poll::Ready(Ok(event));
        }
        state.waker = Some(waker.clone());
        Poll::Pending
    }
}

/// Reads the pads [`PACE`] apart on a thread of its own, until no watch lives.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn drive_on_a_thread() {
    let spawned = std::thread::Builder::new()
        .name("frus-gamepad".into())
        .spawn(|| {
            platform::join_thread();
            while tick() {
                std::thread::sleep(PACE);
            }
        });
    if let Err(error) = spawned {
        log::warn!("frus: the game controllers cannot be read: {error}");
        stopped();
    }
}

/// One read for whatever drives the watches (a thread, a timer): `false` once no watch lives,
/// and the driving stops.
#[cfg(any(windows, target_os = "linux", web))]
pub(crate) fn tick() -> bool {
    let mut hub = hub();
    if !hub.watched() {
        return false;
    }
    hub.refresh();
    true
}

/// The driving could not start: the next watch tries again.
#[cfg(any(windows, target_os = "linux", web))]
pub(crate) fn stopped() {
    hub().driven = false;
}

/// The platforms without pads in frus.
#[cfg(not(any(windows, target_os = "linux", web)))]
mod platform {
    use super::{Sample, Source};

    pub(super) const SUPPORTED: bool = false;

    pub(super) struct Platform;

    impl Platform {
        pub(super) fn new() -> Self {
            Platform
        }
    }

    impl Source for Platform {
        fn sample(&mut self) -> Vec<Sample> {
            Vec::new()
        }
    }

    pub(super) fn drive() {}
}

/// Windows: `Windows.Gaming.Input`.
#[cfg(windows)]
mod platform {
    use std::time::{Duration, Instant};

    use windows::core::Interface;
    use windows::Gaming::Input::{Gamepad, GamepadButtons, GamepadReading, RawGameController};

    use super::{Button, GamepadState, Sample, Source};

    pub(super) const SUPPORTED: bool = true;

    /// How often the list of pads is asked for again: reading a pad is cheap, listing them is
    /// not, and Windows adds a pad to the list on its own.
    const RELIST: Duration = Duration::from_millis(500);

    pub(super) struct Platform {
        pads: Vec<(Gamepad, String, String)>,
        listed: Option<Instant>,
    }

    // SAFETY: `Windows.Gaming.Input`'s objects are agile: any thread may call them.
    unsafe impl Send for Platform {}

    impl Platform {
        pub(super) fn new() -> Self {
            join_thread();
            Platform {
                pads: Vec::new(),
                listed: None,
            }
        }

        fn list(&mut self) {
            let Ok(list) = Gamepad::Gamepads() else {
                return;
            };
            let mut pads = Vec::new();
            for pad in list {
                let known = self.pads.iter().find(|(known, ..)| *known == pad);
                let (key, name) = match known {
                    Some((_, key, name)) => (key.clone(), name.clone()),
                    None => describe(&pad),
                };
                pads.push((pad, key, name));
            }
            self.pads = pads;
            self.listed = Some(Instant::now());
        }
    }

    /// The pad's id for as long as it stays connected, and its name.
    fn describe(pad: &Gamepad) -> (String, String) {
        let raw = RawGameController::FromGameController(pad).ok();
        let key = raw
            .as_ref()
            .and_then(|raw| raw.NonRoamableId().ok())
            .map(|id| id.to_string_lossy())
            .unwrap_or_else(|| format!("{:?}", pad.as_raw()));
        let name = raw
            .as_ref()
            .and_then(|raw| raw.DisplayName().ok())
            .map(|name| name.to_string_lossy())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Gamepad".to_owned());
        (key, name)
    }

    impl Source for Platform {
        fn sample(&mut self) -> Vec<Sample> {
            if self.listed.is_none_or(|at| at.elapsed() >= RELIST) {
                self.list();
            }
            self.pads
                .iter()
                .filter_map(|(pad, key, name)| {
                    let reading = pad.GetCurrentReading().ok()?;
                    Some(Sample {
                        key: key.clone(),
                        name: name.clone(),
                        state: state(&reading),
                    })
                })
                .collect()
        }
    }

    /// Windows's reading in frus's layout. Its sticks are already right and up positive.
    pub(super) fn state(reading: &GamepadReading) -> GamepadState {
        let held = |flag: GamepadButtons| {
            if reading.Buttons.0 & flag.0 != 0 {
                1.0
            } else {
                0.0
            }
        };
        let mut state = GamepadState::default();
        for (button, flag) in [
            (Button::South, GamepadButtons::A),
            (Button::East, GamepadButtons::B),
            (Button::West, GamepadButtons::X),
            (Button::North, GamepadButtons::Y),
            (Button::LeftBumper, GamepadButtons::LeftShoulder),
            (Button::RightBumper, GamepadButtons::RightShoulder),
            (Button::Select, GamepadButtons::View),
            (Button::Start, GamepadButtons::Menu),
            (Button::LeftStick, GamepadButtons::LeftThumbstick),
            (Button::RightStick, GamepadButtons::RightThumbstick),
            (Button::DpadUp, GamepadButtons::DPadUp),
            (Button::DpadDown, GamepadButtons::DPadDown),
            (Button::DpadLeft, GamepadButtons::DPadLeft),
            (Button::DpadRight, GamepadButtons::DPadRight),
        ] {
            state.buttons[button.index()] = held(flag);
        }
        state.buttons[Button::LeftTrigger.index()] = reading.LeftTrigger as f32;
        state.buttons[Button::RightTrigger.index()] = reading.RightTrigger as f32;
        state.axes = [
            reading.LeftThumbstickX as f32,
            reading.LeftThumbstickY as f32,
            reading.RightThumbstickX as f32,
            reading.RightThumbstickY as f32,
        ];
        state
    }

    /// WinRT needs an apartment on the calling thread. The interface's thread has one already
    /// (that answer is an error, and harmless); the reading thread joins the shared one.
    pub(super) fn join_thread() {
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        // SAFETY: initialising the thread's apartment has no precondition; a thread already in
        // one answers an error, which is ignored.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    }

    pub(super) fn drive() {
        super::drive_on_a_thread();
    }
}

#[cfg(target_os = "linux")]
mod platform {
    pub(super) use crate::gamepad_linux::{drive, join_thread, Platform, SUPPORTED};
}

#[cfg(web)]
mod platform {
    pub(super) use crate::gamepad_web::{drive, Platform, SUPPORTED};
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Arc<Mutex<Vec<Sample>>>);

    impl Source for Fake {
        fn sample(&mut self) -> Vec<Sample> {
            self.0.lock().unwrap().clone()
        }
    }

    fn pad(key: &str, state: GamepadState) -> Sample {
        Sample {
            key: key.into(),
            name: format!("pad {key}"),
            state,
        }
    }

    fn kinds(events: &[GamepadEvent]) -> Vec<EventKind> {
        events.iter().map(|event| event.kind).collect()
    }

    #[test]
    fn pads_connect_and_go_with_ids_never_reused() {
        let samples = Arc::new(Mutex::new(vec![pad("a", GamepadState::default())]));
        let mut hub = Hub::new(Some(Box::new(Fake(samples.clone()))));
        let first = hub.update(samples.lock().unwrap().clone());
        assert_eq!(kinds(&first), [EventKind::Connected]);
        let a = first[0].gamepad;

        let gone = hub.update(Vec::new());
        assert_eq!(
            gone,
            [GamepadEvent {
                gamepad: a,
                kind: EventKind::Disconnected
            }]
        );

        let back = hub.update(vec![pad("a", GamepadState::default())]);
        assert_eq!(kinds(&back), [EventKind::Connected]);
        assert_ne!(back[0].gamepad, a, "a pad plugged back in is a new pad");
    }

    #[test]
    fn a_button_is_pressed_then_released_once() {
        let mut hub = Hub::new(None);
        let rest = GamepadState::default();
        let down = rest.with_button(Button::South, 1.0);
        hub.update(vec![pad("a", rest)]);
        assert_eq!(
            kinds(&hub.update(vec![pad("a", down)])),
            [EventKind::Pressed(Button::South)]
        );
        assert!(
            hub.update(vec![pad("a", down)]).is_empty(),
            "held is not pressed again"
        );
        assert_eq!(
            kinds(&hub.update(vec![pad("a", rest)])),
            [EventKind::Released(Button::South)]
        );
    }

    #[test]
    fn a_trigger_changes_and_presses_at_half_way() {
        let mut hub = Hub::new(None);
        let at = |v| GamepadState::default().with_button(Button::RightTrigger, v);
        hub.update(vec![pad("a", at(0.0))]);
        assert_eq!(
            kinds(&hub.update(vec![pad("a", at(0.3))])),
            [EventKind::Changed(Button::RightTrigger, 0.3)]
        );
        assert!(
            hub.update(vec![pad("a", at(0.305))]).is_empty(),
            "under a step"
        );
        assert_eq!(
            kinds(&hub.update(vec![pad("a", at(0.6))])),
            [
                EventKind::Changed(Button::RightTrigger, 0.6),
                EventKind::Pressed(Button::RightTrigger)
            ]
        );
    }

    #[test]
    fn a_stick_at_rest_reads_zero_and_still_reaches_the_edge() {
        assert_eq!(dead_zone(0.05, -0.08), (0.0, 0.0));
        let (x, y) = dead_zone(1.0, 0.0);
        assert!((x - 1.0).abs() < 1e-6 && y == 0.0);
        let (x, _) = dead_zone(0.55, 0.0);
        assert!(
            (x - 0.5).abs() < 1e-6,
            "half way past the dead zone reads 0.5: {x}"
        );
        // Along a diagonal the direction is kept.
        let (x, y) = dead_zone(0.5, 0.5);
        assert!((x - y).abs() < 1e-6 && x > 0.0);
    }

    #[test]
    fn a_stick_let_go_ends_on_zero() {
        let mut hub = Hub::new(None);
        let at = |x| GamepadState::default().with_axis(Axis::LeftX, x);
        hub.update(vec![pad("a", at(0.0))]);
        let pushed = hub.update(vec![pad("a", at(0.8))]);
        assert!(matches!(pushed[0].kind, EventKind::Moved(Axis::LeftX, v) if v > 0.7));
        // Drifting inside the dead zone after a release reads 0, and says so.
        assert_eq!(
            kinds(&hub.update(vec![pad("a", at(0.04))])),
            [EventKind::Moved(Axis::LeftX, 0.0)]
        );
        assert!(hub.update(vec![pad("a", at(0.06))]).is_empty());
    }

    #[test]
    fn what_is_held_when_a_pad_arrives_counts_as_pressed() {
        let mut hub = Hub::new(None);
        let held = GamepadState::default().with_button(Button::Start, 1.0);
        assert_eq!(
            kinds(&hub.update(vec![pad("a", held)])),
            [EventKind::Connected, EventKind::Pressed(Button::Start)]
        );
    }

    #[test]
    fn two_pads_keep_their_own_ids() {
        let mut hub = Hub::new(None);
        let rest = GamepadState::default();
        let events = hub.update(vec![pad("a", rest), pad("b", rest)]);
        let (a, b) = (events[0].gamepad, events[1].gamepad);
        assert_ne!(a, b);
        let pressed = hub.update(vec![
            pad("a", rest),
            pad("b", rest.with_button(Button::North, 1.0)),
        ]);
        assert_eq!(
            pressed,
            [GamepadEvent {
                gamepad: b,
                kind: EventKind::Pressed(Button::North)
            }]
        );
    }

    #[test]
    fn a_reader_behind_loses_the_oldest_events() {
        let queue = Queue::default();
        for i in 0..(QUEUED as u32 + 3) {
            queue.push(GamepadEvent {
                gamepad: GamepadId(i),
                kind: EventKind::Connected,
            });
        }
        let waker = Waker::noop();
        let Poll::Ready(Ok(first)) = queue.poll(waker) else {
            panic!("an event waits");
        };
        assert_eq!(first.gamepad, GamepadId(3));
    }

    #[test]
    fn watchers_hear_what_the_source_says() {
        let samples = Arc::new(Mutex::new(Vec::new()));
        let mut hub = Hub::new(Some(Box::new(Fake(samples.clone()))));
        let queue = Arc::new(Queue::default());
        hub.watchers.push(Arc::downgrade(&queue));
        hub.driven = true;
        samples
            .lock()
            .unwrap()
            .push(pad("a", GamepadState::default()));
        hub.refresh();
        assert!(matches!(
            queue.poll(Waker::noop()),
            Poll::Ready(Ok(GamepadEvent {
                kind: EventKind::Connected,
                ..
            }))
        ));
        assert!(hub.watched());
        drop(queue);
        assert!(!hub.watched(), "the last watch dropped stops the reading");
    }

    /// The pads plugged into this machine, and what they do for a few seconds: run by hand,
    /// `cargo test -p frus-shell --lib real_pads -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the machine's real pads"]
    #[cfg(any(windows, target_os = "linux"))]
    fn real_pads() {
        // Windows lists its pads a moment after it is first asked.
        gamepads();
        std::thread::sleep(Duration::from_millis(500));
        println!("pads: {:?}", gamepads());
        let mut watch = watch();
        let until = std::time::Instant::now() + Duration::from_secs(8);
        async_io::block_on(async {
            loop {
                let next = async { Some(watch.next().await) };
                let end = async {
                    async_io::Timer::at(until).await;
                    None
                };
                match futures_lite::future::or(next, end).await {
                    Some(event) => println!("{event:?}"),
                    None => break,
                }
            }
        });
    }

    #[test]
    fn buttons_follow_the_standard_order() {
        for (index, button) in Button::ALL.into_iter().enumerate() {
            assert_eq!(button.index(), index);
        }
        for (index, axis) in Axis::ALL.into_iter().enumerate() {
            assert_eq!(axis.index(), index);
        }
    }
}

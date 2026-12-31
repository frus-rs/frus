// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The [`Application`] trait: the contract between an **application** and the
//! framework. The shell — window, renderer, input, runtime, animations — is generic
//! over this trait, and the application supplies only its logic.
//!
//! A minimal app implements `update` and `view` and nothing else. Every other method
//! has a default: one theme, no animation, no navigation.

use frus_widgets::localizations::Localizations;
use frus_widgets::{Brightness, Curve, Locale, Theme, ThemeMode, Widget, WindowInsets};

use crate::command::Command;
use crate::subscription::Subscription;

/// The application's **lifecycle** state. The framework hands it to
/// [`Application::on_lifecycle`] at every transition so the app can **react**: pause a
/// timer or a camera in the background, write a save before being destroyed, and so on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    /// In the **foreground**, visible and **interactive**.
    Resumed,
    /// Visible but **not focused** — a notification shade, a system dialog, a
    /// multi-window layout. The app should not react to input but stays on screen.
    Inactive,
    /// In the **background**, **not visible**; on Android the render surface is lost.
    /// A good moment to release resources and suspend non-essential work.
    Paused,
    /// Being **destroyed** — the last chance to persist state, since the process may
    /// be killed afterwards with no further notice.
    Detached,
}

/// Where the application is, as its window last said (milestone 1055): 0 before there is one.
static NOW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Where the application is, from any thread: what a message that arrives is shown by. `None`
/// while it has no window, as in a headless entry point. [`Application::on_lifecycle`] hears of
/// each change.
pub fn app_lifecycle() -> Option<Lifecycle> {
    match NOW.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Some(Lifecycle::Resumed),
        2 => Some(Lifecycle::Inactive),
        3 => Some(Lifecycle::Paused),
        4 => Some(Lifecycle::Detached),
        _ => None,
    }
}

/// Records it, for [`app_lifecycle`].
pub(crate) fn lifecycle_is(state: Lifecycle) {
    let number = match state {
        Lifecycle::Resumed => 1,
        Lifecycle::Inactive => 2,
        Lifecycle::Paused => 3,
        Lifecycle::Detached => 4,
    };
    NOW.store(number, std::sync::atomic::Ordering::Relaxed);
}

/// How a location is written in a browser's address bar — see [`Application::location`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum LocationStrategy {
    /// After a `#`: `https://host/app/#/users/42`. Any static host serves it, because the
    /// server only ever sees the page's own address; a reload comes back to the same screen
    /// with nothing configured. The default.
    #[default]
    Hash,
    /// As a path under the document's base: `https://host/app/users/42`. The addresses read
    /// as an ordinary site's would, and the server has to answer every one of them with the
    /// application's page, which a static host does not do without a rule for it. The base
    /// is the document's `<base href>`, or `/` without one.
    Path,
}

/// What an application supplies to the framework: an Elm-style message model.
pub trait Application {
    /// The message type the interface emits and [`Application::update`] consumes.
    ///
    /// `Send + 'static`, because effects ([`Command`]) cross threads.
    type Message: Clone + Send + 'static;

    /// Advances the state in response to a message, and returns the **effects** to
    /// run: I/O, background tasks and the like. Use [`Command::none`] for none.
    fn update(&mut self, message: Self::Message) -> Command<Self::Message>;

    /// Whether handling a message can change what [`view`](Application::view) builds, so that
    /// the whole tree is built again after each one. `true`, the default, is right for an
    /// application whose `view` reads the state `update` changes.
    ///
    /// An application made of components answers `false`: a handler changes a component's own
    /// state, which marks that component, and the frame that follows builds it again and
    /// nothing else (milestone 822). A message that marks nothing still builds the whole tree.
    fn messages_rebuild_view(&self) -> bool {
        true
    }

    /// The effect to run **at startup**, such as an initial load.
    fn init(&mut self) -> Command<Self::Message> {
        Command::none()
    }

    /// Effects the application asked for **outside** an [`update`](Application::update) — from
    /// a build, say, or from a component that has no message to return them with. The shell
    /// asks after every frame and after every message, and runs what comes back like any
    /// other command. An application that returns its effects from `update` never needs it.
    fn effects(&mut self) -> Command<Self::Message> {
        Command::none()
    }

    /// **Where the application is**, as an address: `/users/42?tab=posts`. `None` — the
    /// default — for an application with no addresses, which the shell then leaves alone.
    ///
    /// On the **web** the shell asks after every message and every frame, and shows the
    /// answer in the address bar: a new location becomes a new entry of the browser's history,
    /// going back to a location the history already holds goes back in it rather than adding
    /// one, and the very first answer replaces the address the page was opened at instead of
    /// adding to it — so a redirect on the way in leaves no entry to be trapped by. Other
    /// platforms have nowhere to show it yet.
    fn location(&self) -> Option<String> {
        None
    }

    /// Whether the move that led to [`location`](Self::location) **swapped** the page — a
    /// router's `replace` — rather than adding one. The browser's entry is then swapped too,
    /// instead of a new one being added behind it. `false` by default.
    fn location_replaces(&self) -> bool {
        false
    }

    /// The locations of the pages beneath the one shown, the lowest first, and
    /// [`location`](Self::location) last. Used once, when the page is opened at an address
    /// deep in the application: the browser's history is made to hold the pages beneath too,
    /// so that going back — the application's own or the browser's — has somewhere to land
    /// inside the application. The default is the location alone.
    fn location_stack(&self) -> Vec<String> {
        self.location().into_iter().collect()
    }

    /// **A location was asked for from outside**: the address the page was opened at, or the
    /// one the browser's back and forward buttons landed on. Move to it — or to wherever it
    /// redirects, and the shell corrects the address bar to match. Called with a location
    /// the application may already be at; that is a no-op to do, not to report.
    ///
    /// The launch address is delivered once, before the first frame, and only when the
    /// address carried one: a bare page keeps the application's own start.
    fn open_location(&mut self, location: &str) -> Command<Self::Message> {
        let _ = location;
        Command::none()
    }

    /// **Something another application shared into this one** (milestone 801): text, a
    /// subject, files, from the system's share sheet — on Android, once the application declares
    /// an `ACTION_SEND` intent filter. Delivered while the application runs, and once after a
    /// launch the share started. The default ignores it. See [`SharedContent`](crate::SharedContent).
    fn on_share(&mut self, shared: crate::SharedContent) -> Command<Self::Message> {
        let _ = shared;
        Command::none()
    }

    /// **The person clicked a notification an earlier run showed** (milestone 1059), or pressed one
    /// of its buttons: the application had been closed since. On Windows and Android, which open it
    /// again for a click, and Windows for a button too. Android opens it for a button only if it is
    /// an [`opening_button`](crate::SystemNotification::opening_button); the others come at the
    /// next start, unless a headless entry point took them
    /// ([`HeadlessContext::notification`](crate::HeadlessContext::notification)). The default
    /// ignores it. See [`NotificationClick`](crate::NotificationClick).
    ///
    /// On Android another application can open this one with a `data` of its choice, as it can with
    /// a link: check it as you would check a link.
    fn on_notification(&mut self, click: crate::NotificationClick) -> Command<Self::Message> {
        let _ = click;
        Command::none()
    }

    /// **State restoration** (milestone 753): the id the application's restorable values are
    /// kept under, in the parcel the system keeps when it ends a process in the background —
    /// Android's saved instance state, a browser tab's session storage. `None`, the default,
    /// keeps nothing, and an application the system ended starts afresh.
    ///
    /// With an id, what the application registers — a component's
    /// [`use_restorable_state`](frus_widgets::BuildContext::use_restorable_state), a field's
    /// or a list's `restoration_id`, the router's stack — is written after every frame that
    /// changed it, and handed back to the next process. Changing the id discards what was
    /// kept under the old one. See [`Restoration`](frus_widgets::Restoration).
    fn restoration_scope_id(&self) -> Option<String> {
        None
    }

    /// Whether the application is **one window**, and its name: on a desktop, a second process
    /// started with a link — the operating system's way of opening `myapp://orders/42` — hands
    /// the link to the first and ends, instead of opening a second window. `None`, the default,
    /// lets every process be its own.
    ///
    /// The name tells this application from the others on the machine; a reverse domain
    /// (`com.example.myapp`) is what one is. Links reach [`open_location`](Self::open_location)
    /// as locations — see [`location_of_link`](crate::location_of_link).
    fn instance_id(&self) -> Option<String> {
        None
    }

    /// How [`location`](Self::location) is written in the address bar. See
    /// [`LocationStrategy`].
    fn location_strategy(&self) -> LocationStrategy {
        LocationStrategy::Hash
    }

    /// **The locations a built site writes a page for** (milestone 833): `frus build web`
    /// opens the application at each, takes what it shows there, and writes it into a page of
    /// its own (`settings/index.html` for `/settings`), so a search engine reading the site
    /// without running it finds every page's words at its address. Only for an application
    /// whose addresses are paths ([`LocationStrategy::Path`]): behind a `#`, every address is
    /// the one page to a server. Empty, the default, writes the first screen only.
    ///
    /// A router answers its routes without a parameter and the ones it was given
    /// ([`GoRouter::prerendered_paths`](frus_widgets::GoRouter::prerendered_paths)). Asked
    /// only by the build: a running application never calls it.
    fn prerendered_paths(&self) -> Vec<String> {
        Vec::new()
    }

    /// **Continuous** sources of messages — timers and so on — declared from the
    /// state. The framework starts and stops them by diffing every cycle.
    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::none()
    }

    /// The application's **tray icon**, declared from the state like its subscriptions: built
    /// when one is declared, changed when the description changes, taken away when there is
    /// none. See [`Tray`](crate::Tray). Acted on on the desktop with the `tray` feature;
    /// ignored elsewhere.
    fn tray(&self) -> Option<crate::Tray<Self::Message>> {
        None
    }

    /// What the application's **taskbar button** shows — a count, a progress — declared from
    /// the state and followed by the shell. See [`Taskbar`](crate::Taskbar). Acted on on the
    /// desktop with the `taskbar` feature; ignored elsewhere.
    fn taskbar(&self) -> crate::Taskbar {
        crate::Taskbar::new()
    }

    /// The application's **global shortcuts** — combinations that reach it from any window —
    /// declared from the state: registered when declared, given back when withdrawn. See
    /// [`GlobalShortcut`](crate::GlobalShortcut). Acted on on the desktop with the
    /// `global-shortcuts` feature; ignored elsewhere.
    fn global_shortcuts(&self) -> Vec<crate::GlobalShortcut<Self::Message>> {
        Vec::new()
    }

    /// Builds the widget tree for the current theme.
    ///
    /// **It is not told the size.** The framework installs a description of the surface
    /// — its size, its pixel ratio, the intrusions the platform last reported — around
    /// every call to this, and any widget built here reads it with `MediaQuery::of()`.
    /// A `Scaffold` takes no size because of that, and neither does an `AppBar` or a
    /// `Navigator`.
    ///
    /// That is the reference's arrangement, and it is not a convenience: a size passed
    /// as an argument gets carried down by hand, arithmetic gets done on it, and one of
    /// those subtractions is eventually wrong. Milestone 392 is what that looks like
    /// when it happens — a whole screen laid out to the width of its widest line.
    fn view(&self, theme: &Theme) -> Box<dyn Widget<Self::Message>>;

    /// **The windows the application wants open besides its main one** (milestone 827),
    /// read from the state after every turn of the event loop. None by default.
    ///
    /// A window listed for the first time opens; one no longer listed closes; one whose title
    /// changed is retitled. Each is built by [`window_view`](Self::window_view), with its own
    /// focus, scroll positions, overlays and accessibility tree; all of them share the
    /// application's state, its theme and one GPU device. A message from any window goes to
    /// [`update`](Self::update), and every window is built again after it.
    ///
    /// The main window stays the application's: closing it ends the application, and the
    /// other windows with it.
    ///
    /// Only the desktops (Windows, macOS, Linux) have more than one window. On Android and on
    /// the Web this is not read: an application there has its one surface, and a window it
    /// lists is never opened (a browser tab is a page of its own, with its own copy of the
    /// application).
    ///
    /// ```
    /// use frus_shell::{Application, Command, Window};
    /// use frus_widgets::{button, Theme, Widget};
    ///
    /// #[derive(Default)]
    /// struct Editor {
    ///     inspector: bool,
    /// }
    ///
    /// #[derive(Clone)]
    /// enum Msg {
    ///     OpenInspector,
    ///     CloseInspector,
    /// }
    ///
    /// impl Application for Editor {
    ///     type Message = Msg;
    ///
    ///     fn update(&mut self, message: Msg) -> Command<Msg> {
    ///         self.inspector = matches!(message, Msg::OpenInspector);
    ///         Command::none()
    ///     }
    ///
    ///     fn view(&self, _: &Theme) -> Box<dyn Widget<Msg>> {
    ///         Box::new(button("Inspector", Msg::OpenInspector))
    ///     }
    ///
    ///     fn windows(&self) -> Vec<Window<Msg>> {
    ///         if self.inspector {
    ///             vec![Window::new("inspector", Msg::CloseInspector).title("Inspector")]
    ///         } else {
    ///             Vec::new()
    ///         }
    ///     }
    ///
    ///     fn window_view(&self, _id: &str, _: &Theme) -> Box<dyn Widget<Msg>> {
    ///         Box::new(button("Close", Msg::CloseInspector))
    ///     }
    /// }
    /// ```
    fn windows(&self) -> Vec<crate::Window<Self::Message>> {
        Vec::new()
    }

    /// **Builds the interface of the window listed as `id`** by [`windows`](Self::windows)
    /// (milestone 827), as [`view`](Self::view) builds the main window's: under that window's
    /// own surface, so `MediaQuery::of()` reads its size. An empty box by default.
    fn window_view(&self, id: &str, theme: &Theme) -> Box<dyn Widget<Self::Message>> {
        let _ = (id, theme);
        Box::new(frus_widgets::SizedBox::empty())
    }

    /// **The application's theme** — its light one, where it has two (`app.dart:425`).
    ///
    /// This is the whole answer for an application with a single theme. One that follows
    /// the system supplies a [`dark_theme`](Application::dark_theme) beside it and lets
    /// [`theme_mode`](Application::theme_mode) choose; the framework resolves the pair
    /// every frame and **fades** between them, so nothing here has to be an animated
    /// blend and no application needs to hold a fade's progress in its own state.
    ///
    /// **The default is the light theme**, which is the reference's (`app.dart:415`). It
    /// was dark here until milestone 452 named this slot the light one: a `theme()` that
    /// answers dark and a `dark_theme()` beside it is a contradiction an application
    /// would have had to work around.
    fn theme(&self) -> Theme {
        Theme::light()
    }

    /// **The theme to use when a dark interface is asked for** (`app.dart:447`).
    ///
    /// `None` — the default — means the application has only the one theme, and
    /// [`Application::theme`] is used whatever the platform reports. Answer with a dark
    /// theme and the framework switches to it by itself, following
    /// [`Application::theme_mode`].
    ///
    /// **This is the hook that makes the platform's brightness usable.** The shell has
    /// reported it since milestone 380 — `MediaQuery::platform_brightness`, read from the
    /// window manager on desktop and from the system settings on Android — but until an
    /// application could name a second theme there was nothing to switch *to*, and every
    /// application that wanted to follow the system had to read the brightness and write
    /// the crossfade itself.
    fn dark_theme(&self) -> Option<Theme> {
        None
    }

    /// **Which of the two themes is on display** (`app.dart:502`): the platform's choice
    /// by default, or one of them pinned.
    ///
    /// [`ThemeMode::System`] follows [`MediaQuery::platform_brightness`], which is what
    /// an application with a *System / Light / Dark* setting leaves it on until the
    /// reader picks one of the other two.
    ///
    /// [`MediaQuery::platform_brightness`]: frus_widgets::MediaQuery::platform_brightness
    fn theme_mode(&self) -> ThemeMode {
        ThemeMode::System
    }

    /// **The theme to use when the platform asks for higher contrast** (`app.dart:460`);
    /// `None` falls back to [`Application::theme`].
    ///
    /// The setting is the reader's, reported by the platform and readable at
    /// [`Accessibility::high_contrast`](frus_widgets::Accessibility::high_contrast). A
    /// design that already meets the contrast ratios has nothing to add here, which is
    /// why the default is to add nothing.
    fn high_contrast_theme(&self) -> Option<Theme> {
        None
    }

    /// **The theme for a dark, high-contrast interface** (`app.dart:476`); `None` falls
    /// back to [`Application::dark_theme`], then to [`Application::high_contrast_theme`],
    /// then to [`Application::theme`] — the reference's own order, rung for rung.
    fn high_contrast_dark_theme(&self) -> Option<Theme> {
        None
    }

    /// **Which of this application's themes is on display**, given what the platform
    /// reports — the reference's `_themeBuilder` (`app.dart:995`), rung for rung.
    ///
    /// A dark, high-contrast interface takes
    /// [`high_contrast_dark_theme`](Application::high_contrast_dark_theme), then
    /// [`dark_theme`](Application::dark_theme), then
    /// [`high_contrast_theme`](Application::high_contrast_theme); a dark one takes
    /// `dark_theme`; a high-contrast one takes `high_contrast_theme`; and anything still
    /// unanswered takes [`theme`](Application::theme), which every application has.
    ///
    /// The fallbacks are the point. An application supplying only a `dark_theme` is right
    /// about dark mode and silent about contrast, and gets its dark theme on a
    /// high-contrast device rather than being sent back to its light one.
    ///
    /// **The framework calls this every frame**; an application rarely does. It is public
    /// because there is no `BuildContext` here to ask, so anything outside the frame loop
    /// that needs the theme an application would be showing — an off-screen renderer, a
    /// golden harness, a test — has to be able to ask `self` for it. Overriding it
    /// replaces the rungs above wholesale.
    fn resolved_theme(&self, brightness: Brightness, high_contrast: bool) -> Theme {
        let dark = self.theme_mode().wants_dark(brightness);
        let picked = if dark && high_contrast {
            self.high_contrast_dark_theme()
                .or_else(|| self.dark_theme())
                .or_else(|| self.high_contrast_theme())
        } else if dark {
            self.dark_theme()
        } else if high_contrast {
            self.high_contrast_theme()
        } else {
            None
        };
        picked.unwrap_or_else(|| self.theme())
    }

    /// **How long the framework takes to cross from one theme to the next**, in seconds
    /// (`app.dart:516`); `0` switches at once. The default is the reference's 200 ms.
    ///
    /// Every change of theme is animated, not only a light/dark switch: a new seed
    /// colour, a different density of tokens, anything at all that makes the resolved
    /// theme a different value. The application does not run the fade and does not hold
    /// its progress — it names the two themes and the mode, and the framework blends.
    ///
    /// A reader who has asked for **reduced motion** gets the change at once whatever
    /// this says, as with every implicit animation the framework runs.
    fn theme_animation_duration(&self) -> f32 {
        0.2
    }

    /// **The shape of that crossing** (`app.dart:526`); linear by default, as in the
    /// reference. Ignored when [`Application::theme_animation_duration`] is `0`.
    fn theme_animation_curve(&self) -> Curve {
        Curve::Linear
    }

    /// Advances the app's **own** animations — a screen transition, a gesture settling —
    /// by `dt` seconds. Returns `true` while something is still moving, in which case the
    /// framework asks for another frame.
    ///
    /// The theme fade is **not** one of them: since milestone 452 the framework runs it.
    fn tick(&mut self, _dt: f32) -> bool {
        false
    }

    /// The window's title.
    fn title(&self) -> String {
        "frus".to_string()
    }

    /// The application's icon: the frus logo unless it says otherwise. On the desktop it is the
    /// window's, on the Web the tab's; see [`AppIcon`](crate::AppIcon) for what it does on each platform, and
    /// for how to change or remove it.
    fn icon(&self) -> crate::AppIcon {
        crate::AppIcon::Frus
    }

    /// The window's desired initial **logical** size; `None` for the system default. Ignored on
    /// the Web, where the page decides how big the canvas is.
    ///
    /// On a desktop that remembers the window ([`remember_window`](Self::remember_window)),
    /// this is the size of the first run only: after it, the window opens as it was closed.
    fn window_size(&self) -> Option<(f32, f32)> {
        None
    }

    /// Whether the desktop window **comes back as it was left** (milestone 783): its size, its
    /// place, and whether it was maximized. On by default; `false` opens it at
    /// [`window_size`](Self::window_size) every time.
    ///
    /// It is kept in `window.json` in the application's data folder
    /// ([`app_data_dir`](crate::app_data_dir)), read before the window is shown, and fitted to
    /// the screens there are at the next start: a window whose screen was unplugged opens on
    /// the main one, and one bigger than its screen shrinks to it. A window closed maximized
    /// opens maximized, and goes back to its earlier bounds when restored; a minimized one
    /// never opens minimized. Windows, macOS and Linux (where Wayland keeps the size and the
    /// maximized state, and the system chooses the place); nothing elsewhere.
    ///
    /// ```
    /// use frus_shell::{Application, Command};
    /// # use frus_widgets::{text, Theme, Widget};
    ///
    /// struct Kiosk;
    /// impl Application for Kiosk {
    ///     type Message = ();
    ///     fn update(&mut self, _: ()) -> Command<()> {
    ///         Command::none()
    ///     }
    ///     fn view(&self, _: &Theme) -> Box<dyn Widget<()>> {
    ///         Box::new(text("Same size every time"))
    ///     }
    ///     fn window_size(&self) -> Option<(f32, f32)> {
    ///         Some((1024.0, 768.0))
    ///     }
    ///     fn remember_window(&self) -> bool {
    ///         false
    ///     }
    /// }
    /// ```
    fn remember_window(&self) -> bool {
        true
    }

    /// How many frames a second **decoration** is drawn at when nothing else moves
    /// (milestone 783): [`DECORATIVE_FRAME_RATE`](crate::DECORATIVE_FRAME_RATE), 30, by
    /// default; `None` for the display's own rate.
    ///
    /// Decoration is a continuous animation that only says that something is going on: the
    /// indeterminate progress indicators, [`Skeleton`](frus_widgets::Skeleton)'s pulse, a
    /// widget whose [`decorative`](frus_widgets::Widget::decorative) says so, a controller
    /// marked with [`AnimationHandle::decorative`](frus_widgets::AnimationHandle::decorative).
    /// With a spinner alone on screen, a 120 Hz display would otherwise draw 120 frames a
    /// second for it. Whatever else moves — a scroll, a gesture, a transition — is never held
    /// back, and the decoration moves in its frames too.
    ///
    /// ```
    /// use frus_shell::{Application, Command};
    /// # use frus_widgets::{text, Theme, Widget};
    ///
    /// struct Dashboard;
    /// impl Application for Dashboard {
    ///     type Message = ();
    ///     fn update(&mut self, _: ()) -> Command<()> {
    ///         Command::none()
    ///     }
    ///     fn view(&self, _: &Theme) -> Box<dyn Widget<()>> {
    ///         Box::new(text("Loading…"))
    ///     }
    ///     fn decorative_frame_rate(&self) -> Option<f32> {
    ///         Some(20.0)
    ///     }
    /// }
    /// ```
    fn decorative_frame_rate(&self) -> Option<f32> {
        Some(crate::DECORATIVE_FRAME_RATE)
    }

    /// Whether the **performance panel** is shown over the interface (milestone 1007):
    /// what the last frame cost, building, laying out and painting, then drawing, with a
    /// graph of the latest frames of each against a 60 Hz frame's budget. `false` by default.
    ///
    /// It is the panel `P` turns on in `frus run`, asked by the application itself: a build
    /// on a device with no terminal beside it shows it too. It follows this answer when the
    /// answer changes; `P` still turns it off and on in between.
    ///
    /// ```
    /// use frus_shell::{Application, Command};
    /// # use frus_widgets::{text, Theme, Widget};
    ///
    /// struct Feed {
    ///     profiling: bool,
    /// }
    /// impl Application for Feed {
    ///     type Message = ();
    ///     fn update(&mut self, _: ()) -> Command<()> {
    ///         Command::none()
    ///     }
    ///     fn view(&self, _: &Theme) -> Box<dyn Widget<()>> {
    ///         Box::new(text("Posts"))
    ///     }
    ///     fn show_performance_overlay(&self) -> bool {
    ///         self.profiling
    ///     }
    /// }
    /// ```
    fn show_performance_overlay(&self) -> bool {
        false
    }

    /// Whether the **semantics view** is shown instead of the interface (milestone 1007):
    /// each node a screen reader is told of as a white box outlined in a colour of its own,
    /// with what it says written inside, its label then what it is (`button`, `checked`,
    /// `textfield`, `scrollable`, `adjustable`…). `false` by default.
    ///
    /// A control a screen reader cannot reach shows as no box at all, a button with no
    /// label as a box that says only `button`. `A` in `frus run` turns the view on and off
    /// too; it follows this answer when the answer changes. Presses still reach the
    /// interface under the view.
    fn show_semantics_debugger(&self) -> bool {
        false
    }

    /// What this application wants to say about the **accessibility settings** *instead
    /// of the platform*.
    ///
    /// The platform is asked first, because the settings belong to the person using the
    /// device and not to the program. This hook lays an application's own answers over
    /// that, one setting at a time — a settings screen with a *reduce motion* switch of
    /// its own speaks for that and stays quiet about the rest.
    ///
    /// The default is [`AccessibilityOverrides::NONE`]: nothing said, every answer the
    /// user's. `None` per field is what makes that expressible; a plain
    /// [`Accessibility`](frus_widgets::Accessibility) could not, a `false` in it being
    /// indistinguishable from silence.
    ///
    /// The framework honours [`disable_animations`] itself, by completing implicit
    /// animations at once rather than over time. The rest reach the widgets through
    /// [`MediaQuery::of`](frus_widgets::MediaQuery::of).
    ///
    /// [`AccessibilityOverrides::NONE`]: frus_widgets::AccessibilityOverrides::NONE
    /// [`disable_animations`]: frus_widgets::Accessibility::disable_animations
    fn accessibility(&self) -> frus_widgets::AccessibilityOverrides {
        frus_widgets::AccessibilityOverrides::NONE
    }

    /// The interface's **density**: an **application-level** zoom factor, `1.0` by
    /// default, applied on top of the system DPI scale. `1.2` grows the whole UI by
    /// 20%, `0.9` tightens it. It can change at runtime through the state.
    fn density(&self) -> f32 {
        1.0
    }

    /// **How the application's scrollables behave**: their physics, their scrollbars,
    /// what they show past an edge and how they read a fling, all from one
    /// [`frus_widgets::ScrollBehavior`] put in force at the root of the tree.
    ///
    /// The default, [`frus_widgets::ScrollBehavior::material`], follows the **theme's**
    /// platform, so an application whose theme says iOS bounces and hides its scrollbars on
    /// any device. Change what it changes and keep the rest:
    ///
    /// ```ignore
    /// fn scroll_behavior(&self) -> ScrollBehavior {
    ///     ScrollBehavior::material().with_scrollbars(false)
    /// }
    /// ```
    ///
    /// A subtree can put another in force with a [`frus_widgets::ScrollConfiguration`],
    /// and a single scrollable can still ask for its own physics or scrollbars.
    ///
    /// **Breaking** (milestone 616): this replaces `scroll_physics()`, `scrollbars()` and
    /// `overscroll_indicator()`, each of which decided one of these on its own, from the
    /// build target.
    fn scroll_behavior(&self) -> frus_widgets::ScrollBehavior {
        frus_widgets::ScrollBehavior::material()
    }

    /// **When the focus is shown** — a ring around the widget that holds it (milestone 752).
    ///
    /// The default, [`frus_widgets::FocusHighlightStrategy::Automatic`], follows the last
    /// input: a touch or a click hides the rings, a key from a keyboard or a remote shows
    /// them. The system's Back and the keys an on-screen keyboard types are not keyboard
    /// use. An application driven by a remote alone may answer `AlwaysTraditional`; one
    /// that draws its own focus, `AlwaysTouch`.
    fn focus_highlight_strategy(&self) -> frus_widgets::FocusHighlightStrategy {
        frus_widgets::FocusHighlightStrategy::Automatic
    }

    /// **The languages this application has** (`app.dart`'s `supportedLocales`), best
    /// first — the answer to *what can I actually show this reader?*
    ///
    /// The default is `["en"]`, which is what every string in the framework was written in
    /// before any of them could be translated. **The order matters**: it decides ties, so
    /// an application listing `en-US` before `en-GB` has said which English a reader who
    /// asked only for `en` should get, and the first entry is what a reader whose
    /// languages are all unavailable ends up with.
    ///
    /// An application that translates nothing can leave this alone and lose nothing: the
    /// resolution then always answers `en`, which is where it was.
    fn supported_locales(&self) -> Vec<Locale> {
        vec![Locale::default()]
    }

    /// **A language pinned by the application**, over the reader's own (`app.dart`'s
    /// `locale`); `None` — the default — follows the device.
    ///
    /// This is what an application's *Language* setting writes to. It is still resolved
    /// against [`supported_locales`](Application::supported_locales), so pinning one the
    /// application does not have gives the nearest thing it does have rather than nothing.
    fn locale(&self) -> Option<Locale> {
        None
    }

    /// **Which language the interface ends up in**, given what the reader prefers.
    ///
    /// `preferred` is the platform's list, best first. An application that pinned a
    /// [`locale`](Application::locale) replaces that list with the one it named — the
    /// reference does the same, resolving the pin rather than obeying it blindly — and
    /// everything then goes through [`locale::resolve`](frus_widgets::locale::resolve),
    /// which is the reference's `basicLocaleListResolution` (`app.dart:146`).
    ///
    /// **The framework calls this every frame** and installs the answer, so a language
    /// setting changed while the application is running is obeyed on the next one.
    /// Override it to negotiate differently — the reference's `localeListResolutionCallback`.
    fn resolved_locale(&self, preferred: &[Locale]) -> Locale {
        let supported = self.supported_locales();
        match self.locale() {
            Some(pinned) => frus_widgets::locale::resolve(&[pinned], &supported),
            None => frus_widgets::locale::resolve(preferred, &supported),
        }
    }

    /// **The words the framework says on this application's behalf**, in the reader's
    /// language: the label on a back arrow, the word on a notification's cross, a
    /// calendar's month names and *which day its weeks start on*.
    ///
    /// `None` — the default — gives the framework's own table for the language
    /// [`resolved_locale`](Application::resolved_locale) chose
    /// ([`localizations::for_locale`](frus_widgets::localizations::for_locale)): English,
    /// French, German, Spanish, Japanese, Thai or Vietnamese, and English for any other. So
    /// listing a language in [`supported_locales`](Application::supported_locales) is enough
    /// for the framework to speak it. Answer with a table of your own — for a language the
    /// framework has none for, or to change a few of its words — and the shell installs that
    /// instead. Either way it is installed **every frame**, so an application that changes
    /// language while it is running is obeyed on the next one.
    ///
    /// See [`frus_widgets::localizations`].
    fn localizations(&self) -> Option<std::rc::Rc<dyn Localizations>> {
        None
    }

    /// Called when the surface's **logical** size changes, whether the window was
    /// resized **or** the density changed. It lets the app react to a **breakpoint
    /// change** in its own logic — closing a drawer as things narrow, say — beyond
    /// simply re-rendering.
    fn on_resize(&mut self, _width: f32, _height: f32) {}

    /// Called at every **lifecycle transition** (see [`Lifecycle`]): `Resumed` in the
    /// foreground, `Inactive` when the window loses focus, `Paused` in the background
    /// with the surface lost, `Detached` just before closing. The default does
    /// nothing. This is where an app suspends and resumes its work — timers, sensors —
    /// or persists its state.
    fn on_lifecycle(&mut self, _state: Lifecycle) {}

    /// Called when the **window insets** change, split by nature: `padding` is the
    /// system bars and the notch, which are static, while `view_insets` is the
    /// software keyboard, which is dynamic — avoiding the keyboard means pushing the
    /// content away by `insets.safe()`. In **logical** px. Always zero on desktop.
    fn on_insets(&mut self, _insets: WindowInsets) {}

    /// Called when the **system switches between light and dark** while the application
    /// runs: the user flipped the setting, or the system did at sunset. The theme follows
    /// on its own under [`ThemeMode::System`], with [`MediaQuery::platform_brightness`]
    /// rebuilt to match; this is for whatever the application keeps outside the widget
    /// tree, such as a map style or a native view's colours. The default does nothing.
    ///
    /// [`MediaQuery::platform_brightness`]: frus_widgets::MediaQuery::platform_brightness
    fn on_platform_brightness(&mut self, _brightness: Brightness) {}

    /// **Live reload**, in development: a serialised snapshot of the state, captured
    /// just before a recompiled binary relaunches the application (`FRUS_WATCH=1`).
    /// `None`, the default, means the app opts out, and a reload then starts from a
    /// fresh state. The byte format belongs to the app.
    fn save_state(&self) -> Option<Vec<u8>> {
        None
    }

    /// Rehydrates the state from an [`Application::save_state`] snapshot taken by the
    /// **previous** binary; called before [`Application::init`]. The bytes come from
    /// another version of the code, so tolerate unexpected formats — ignoring beats
    /// panicking.
    fn restore_state(&mut self, _bytes: &[u8]) {}

    /// Can the app go back? This enables the edge back gesture.
    fn can_go_back(&self) -> bool {
        false
    }

    /// Whether the **system's** Back — Android's back button, a back key — is the
    /// application's to answer ([`Application::go_back`]) rather than leaving it. The same as
    /// [`Application::can_go_back`] unless the application says otherwise: a router on the
    /// first page of a tab that is not the first shows the first tab, which no gesture does.
    fn can_handle_back(&self) -> bool {
        self.can_go_back()
    }

    /// The back gesture is progressing (`0 → 1`), so `view` can preview it.
    fn back_gesture(&mut self, _progress: f32) {}

    /// The back gesture was released, with the finger's velocity in fractions per
    /// second. It is up to the app to commit or cancel, usually through an animated
    /// settle in `tick`.
    fn back_gesture_end(&mut self, _velocity: f32) {}

    /// **The system asked to go back** — Android's back button, the browser's Back, a back
    /// key — with no finger on the page: a pop, played as a page leaves, not as a swipe
    /// let go (milestone 622). Called only when [`Application::can_go_back`] says yes.
    ///
    /// The default plays it as a back gesture let go at once, which is all an application
    /// that only answers the gesture can do. One that pops its own pages overrides it; an
    /// application built from components does, through its router.
    fn go_back(&mut self) {
        self.back_gesture(0.0);
        self.back_gesture_end(5.0);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`FrusApp`]: an application made of components.
//!
//! An application here is a root widget, and whatever it builds. Nothing else is
//! declared: no message type, no `update`, no `view`. State lives in the components that
//! use it, and an interaction runs the closure the widget was given.
//!
//! ```ignore
//! use frus::{button, column, text, FrusApp};
//!
//! frus::main!(FrusApp::from_fn(|cx| {
//!     let count = cx.use_state(|| 0);
//!     let add = count.clone();
//!     Box::new(column![
//!         text(format!("{}", count.get())),
//!         button("+", move || add.update(|n| *n += 1)),
//!     ])
//! }));
//! ```
//!
//! It is an [`Application`] like any other — the shell drives it through the same
//! contract — whose message is a [`Callback`] and whose `update` runs it.

use std::rc::Rc;

use frus_widgets::host::{self, Effect};
use frus_widgets::{
    BuildContext, Callback, Component, GoRouter, Locale, Localizations, OverlayPortal, Placement,
    SizedBox, StatefulWidget, StatelessWidget, Theme, ThemeMode, Widget,
};

use crate::application::{Application, Lifecycle, LocationStrategy};
use crate::command::Command;
use crate::subscription::Subscription;

/// What a live reload keeps, and what it hands back.
type Save = Box<dyn Fn() -> Option<Vec<u8>>>;
type Restore = Box<dyn Fn(&[u8])>;

/// What builds the root: called on every rebuild.
type Root = Rc<dyn Fn(&BuildContext) -> Box<dyn Widget>>;

/// What goes around the root: called on every rebuild, with the root to put inside.
type Wrap = Rc<dyn Fn(&BuildContext, Box<dyn Widget>) -> Box<dyn Widget>>;

/// What builds another window's interface, from its id (milestone 827).
type WindowView = Rc<dyn Fn(&BuildContext, &str) -> Box<dyn Widget>>;

/// How many popped pages a router keeps on the Web, for the browser's Forward button.
#[cfg(web)]
const WEB_KEPT_PAGES: usize = 4;

/// An application: a root component, and how it is dressed.
///
/// ```
/// use frus_shell::FrusApp;
/// use frus_widgets::{text, Theme, ThemeMode};
///
/// let app = FrusApp::from_fn(|_| Box::new(text("hello")))
///     .title("Hello")
///     .theme(Theme::light())
///     .dark_theme(Theme::dark())
///     .theme_mode(ThemeMode::System);
/// # let _ = app;
/// ```
///
/// How it is dressed — its title, themes, language, zoom — is kept where a component can reach
/// it too, in [`host::app`]: what the builders here set, a component changes with the same
/// names (`host::app().set_theme_mode(..)`), and the shell reads it every frame.
pub struct FrusApp {
    root: Root,
    builder: Option<Wrap>,
    router: Option<GoRouter>,
    window_size: Option<(f32, f32)>,
    remember_window: bool,
    decorative_frame_rate: Option<f32>,
    icon: crate::AppIcon,
    on_start: Option<Box<dyn FnOnce()>>,
    on_share: Option<Box<dyn Fn(crate::SharedContent)>>,
    on_notification: Option<Box<dyn Fn(crate::NotificationClick)>>,
    on_lifecycle: Option<Box<dyn Fn(Lifecycle)>>,
    tray: Option<Box<dyn Fn() -> crate::Tray<Callback>>>,
    taskbar: Option<Box<dyn Fn() -> crate::Taskbar>>,
    shortcuts: Option<Box<dyn Fn() -> Vec<crate::GlobalShortcut<Callback>>>>,
    windows: Option<Box<dyn Fn() -> Vec<crate::Window<Callback>>>>,
    window_view: Option<WindowView>,
    save: Option<Save>,
    restore: Option<Restore>,
    strategy: LocationStrategy,
    instance: Option<String>,
    restoration: Option<String>,
}

impl FrusApp {
    /// An application whose interface is the [`StatelessWidget`] `root`.
    pub fn new(root: impl StatelessWidget) -> Self {
        Self::with_root(Rc::new(move |cx| root.build(cx)))
    }

    /// An application whose interface is a function of the build context — hooks may be
    /// called in it.
    pub fn from_fn(root: impl Fn(&BuildContext) -> Box<dyn Widget> + 'static) -> Self {
        Self::with_root(Rc::new(root))
    }

    /// An application whose root is a [`StatefulWidget`]. It is configuration, made again
    /// on every rebuild — hence `Clone`.
    pub fn stateful<W: StatefulWidget + Clone>(root: W) -> Self {
        Self::with_root(Rc::new(move |_| {
            Box::new(Component::stateful(root.clone()))
        }))
    }

    /// An application whose pages are the routes of `router`: the router builds the interface,
    /// moves it when told a location, and answers the back gesture.
    ///
    /// ```
    /// use frus_shell::FrusApp;
    /// use frus_widgets::{text, GoRoute, GoRouter};
    ///
    /// let router = GoRouter::new(vec![
    ///     GoRoute::new("/", |_, _| text("home")),
    ///     GoRoute::new("/about", |_, _| text("about")),
    /// ]);
    /// let app = FrusApp::router(router).title("Pages");
    /// # let _ = app;
    /// ```
    ///
    /// On the Web, a router that keeps no popped page is made to keep a few
    /// ([`GoRouter::keep_popped_pages`]): the browser's Forward button returns to a page the
    /// person went back from, and finds it as it was left — its fields filled in.
    pub fn router(router: GoRouter) -> Self {
        #[cfg(web)]
        if router.popped_pages_kept() == 0 {
            router.set_keep_popped_pages(WEB_KEPT_PAGES);
        }
        let building = router.clone();
        let mut app = Self::with_root(Rc::new(move |cx| building.build(cx)));
        app.router = Some(router);
        app
    }

    fn with_root(root: Root) -> Self {
        // A new application starts from the defaults, whatever the last one left behind.
        let app = host::app();
        app.set_title("frus".to_string());
        app.set_theme(Theme::light());
        app.set_dark_theme(None);
        app.set_theme_mode(ThemeMode::System);
        app.set_density(1.0);
        app.set_locale(None);
        app.set_supported_locales(Vec::new());
        app.set_localizations(None);
        Self {
            root,
            builder: None,
            router: None,
            window_size: None,
            remember_window: true,
            decorative_frame_rate: Some(crate::DECORATIVE_FRAME_RATE),
            icon: crate::AppIcon::Frus,
            on_start: None,
            on_share: None,
            on_notification: None,
            on_lifecycle: None,
            tray: None,
            taskbar: None,
            shortcuts: None,
            windows: None,
            window_view: None,
            save: None,
            restore: None,
            strategy: LocationStrategy::Hash,
            instance: None,
            restoration: None,
        }
    }

    /// **What goes around the application's pages**: `builder` is handed them, as `child`, and
    /// returns what the window shows. The place for what belongs to the window rather than to
    /// a page — what must stay put while the pages change under it, and stay there whichever
    /// page is on show: a [`WindowMenuBar`](frus_widgets::WindowMenuBar), a banner across every
    /// page.
    ///
    /// ```
    /// use frus_shell::FrusApp;
    /// use frus_widgets::{
    ///     text, Callback, GoRoute, GoRouter, MenuBar, MenuPath, SubmenuButton, WindowMenuBar,
    /// };
    ///
    /// let router = GoRouter::new(vec![GoRoute::new("/", |_, _| text("home"))]);
    /// let app = FrusApp::router(router).builder(|cx, pages| {
    ///     // Which menu is open: the window's to keep, as the bar is.
    ///     let menus = cx.use_state(MenuPath::closed);
    ///     let set = menus.clone();
    ///     let bar = MenuBar::new(&menus.get(), move |path: MenuPath| {
    ///         let set = set.clone();
    ///         Callback::new(move || set.set(path.clone()))
    ///     })
    ///     .menu(SubmenuButton::new("File"));
    ///     Box::new(WindowMenuBar::new(bar, pages))
    /// });
    /// # let _ = app;
    /// ```
    ///
    /// `child` is built where `builder` puts it, so what it reads of the window there — a
    /// [`MediaQuery`](frus_widgets::MediaQuery) a wrapper narrowed — is what its pages are built
    /// for. `builder` may call hooks, and reach the router with
    /// [`BuildContext::router`](frus_widgets::BuildContext::router).
    ///
    /// Keep the shape of what it returns: the pages are kept under their place in the tree,
    /// and a `child` that moves loses their state. A wrapper that is sometimes not needed is
    /// told so — `WindowMenuBar::new(None, child)` — rather than left out.
    pub fn builder(
        mut self,
        builder: impl Fn(&BuildContext, Box<dyn Widget>) -> Box<dyn Widget> + 'static,
    ) -> Self {
        self.builder = Some(Rc::new(builder));
        self
    }

    /// Makes the application **one window** on a desktop, named `id` — a reverse domain such as
    /// `com.example.myapp`. A second process started with a link (`myapp://orders/42`, how a
    /// desktop opens a registered scheme) hands it to the first, which opens the location it
    /// names, and ends. See [`Application::instance_id`].
    pub fn single_instance(mut self, id: impl Into<String>) -> Self {
        self.instance = Some(id.into());
        self
    }

    /// How the router's location is written in a browser's address bar: after a `#` (the
    /// default, which any static host serves) or as a path (which needs the server to answer
    /// every address with the page). Only the web has an address bar to show it in. See
    /// [`LocationStrategy`].
    pub fn location_strategy(mut self, strategy: LocationStrategy) -> Self {
        self.strategy = strategy;
        self
    }

    /// Turns **state restoration** on (milestone 753), the application's values kept under
    /// `id`: when the system ends the process in the background — a phone short of memory
    /// does — the person comes back to the page they left, scrolled where it was, with what
    /// they had typed. See [`Application::restoration_scope_id`].
    ///
    /// ```
    /// use frus_shell::FrusApp;
    /// use frus_widgets::{text, GoRoute, GoRouter};
    ///
    /// let router = GoRouter::new(vec![GoRoute::new("/", |_, _| text("home"))]);
    /// let app = FrusApp::router(router).restoration_scope_id("app");
    /// # let _ = app;
    /// ```
    ///
    /// The router's stack is then kept on its own; what a page keeps is what it registers —
    /// [`BuildContext::use_restorable_state`](frus_widgets::BuildContext::use_restorable_state),
    /// [`BuildContext::use_restorable_text_controller`](frus_widgets::BuildContext::use_restorable_text_controller),
    /// a field's or a list's `restoration_id`.
    pub fn restoration_scope_id(mut self, id: impl Into<String>) -> Self {
        self.restoration = Some(id.into());
        self
    }

    /// The window's title.
    pub fn title(self, title: impl Into<String>) -> Self {
        host::app().set_title(title.into());
        self
    }

    /// The application's theme — its light one, where it has two.
    pub fn theme(self, theme: Theme) -> Self {
        host::app().set_theme(theme);
        self
    }

    /// The theme for a dark interface. With one, the application follows the system's
    /// brightness, or [`theme_mode`](Self::theme_mode).
    pub fn dark_theme(self, theme: Theme) -> Self {
        host::app().set_dark_theme(Some(theme));
        self
    }

    /// Which of the two themes is on display: the system's choice by default.
    pub fn theme_mode(self, mode: ThemeMode) -> Self {
        host::app().set_theme_mode(mode);
        self
    }

    /// The languages the application has, best first. The framework resolves the device's
    /// list against them.
    pub fn supported_locales(self, locales: Vec<Locale>) -> Self {
        host::app().set_supported_locales(locales);
        self
    }

    /// The words the framework says on the application's behalf, where its own table for the
    /// resolved language will not do: a language it has no table for, or words of your own.
    pub fn localizations(self, table: std::rc::Rc<dyn Localizations>) -> Self {
        host::app().set_localizations(Some(table));
        self
    }

    /// Runs `start` once, when the application starts and before anything is drawn: the place
    /// for what has to be true from the first frame — registering data, opening a store.
    pub fn on_start(mut self, start: impl FnOnce() + 'static) -> Self {
        self.on_start = Some(Box::new(start));
        self
    }

    /// Hands `receive` **what another application shares into this one** (milestone 801): text,
    /// a subject, files, from the system's share sheet. See
    /// [`Application::on_share`](crate::Application::on_share) for when it comes; the interface
    /// is built again afterwards, so a state `receive` sets shows at once.
    ///
    /// ```
    /// use frus_shell::FrusApp;
    /// use frus_widgets::text;
    ///
    /// let app = FrusApp::from_fn(|_| Box::new(text("Notes"))).on_share(|shared| {
    ///     if let Some(text) = shared.text {
    ///         frus_shell::log::info!("shared with us: {text}");
    ///     }
    /// });
    /// # let _ = app;
    /// ```
    pub fn on_share(mut self, receive: impl Fn(crate::SharedContent) + 'static) -> Self {
        self.on_share = Some(Box::new(receive));
        self
    }

    /// Hands `clicked` **the notification of an earlier run that the person clicked**, or whose
    /// button they pressed (milestone 1059). See
    /// [`Application::on_notification`](crate::Application::on_notification) for when it comes; the
    /// interface is built again afterwards, so a state `clicked` sets shows at once.
    ///
    /// ```
    /// use frus_shell::FrusApp;
    /// use frus_widgets::text;
    ///
    /// let app = FrusApp::from_fn(|_| Box::new(text("Notes"))).on_notification(|click| {
    ///     match click.button.as_deref() {
    ///         Some("done") => { /* mark the note `click.data` */ }
    ///         _ => { /* open the note `click.data` */ }
    ///     }
    /// });
    /// # let _ = app;
    /// ```
    pub fn on_notification(mut self, clicked: impl Fn(crate::NotificationClick) + 'static) -> Self {
        self.on_notification = Some(Box::new(clicked));
        self
    }

    /// Tells `changed` when the application comes to the foreground, loses the focus, goes to
    /// the background or is about to end (milestone 1036): see [`Lifecycle`]. The place to stop
    /// what is not worth doing while nobody looks, and to start it again.
    ///
    /// ```
    /// use frus_shell::{FrusApp, Lifecycle};
    /// use frus_widgets::text;
    ///
    /// let app = FrusApp::from_fn(|_| Box::new(text("Messages"))).on_lifecycle(|state| {
    ///     match state {
    ///         Lifecycle::Resumed => frus_shell::log::info!("ask the server for news"),
    ///         Lifecycle::Paused => frus_shell::log::info!("stop asking"),
    ///         _ => {}
    ///     }
    /// });
    /// # let _ = app;
    /// ```
    ///
    /// It is told once per change, `Resumed` at the start included. On a desktop and in a
    /// browser a window without the focus is `Inactive`: it may still be in view.
    pub fn on_lifecycle(mut self, changed: impl Fn(Lifecycle) + 'static) -> Self {
        self.on_lifecycle = Some(Box::new(changed));
        self
    }

    /// Keeps what `save` returns across a live reload, and hands it to `restore` afterwards.
    /// A development convenience: the state of an application survives a recompilation.
    pub fn persist(
        mut self,
        save: impl Fn() -> Option<Vec<u8>> + 'static,
        restore: impl Fn(&[u8]) + 'static,
    ) -> Self {
        self.save = Some(Box::new(save));
        self.restore = Some(Box::new(restore));
        self
    }

    /// The application's icon. The frus logo is the default — an application has it without
    /// writing a line — and this is how to change it: `.icon(AppIcon::from_png(include_bytes!(
    /// "../assets/icon.png")))`, or `.icon(AppIcon::none())` for none of the framework's. On
    /// Android the launcher icon is the manifest's instead; see [`AppIcon`](crate::AppIcon).
    pub fn icon(mut self, icon: crate::AppIcon) -> Self {
        self.icon = icon;
        self
    }

    /// The application's **tray icon** (milestone 706): `tray` is asked for it after every
    /// change, as a component is asked for its tree, and the shell makes the system's tray
    /// follow. Its items' callbacks run like any other. See [`Tray`](crate::Tray).
    pub fn tray(mut self, tray: impl Fn() -> crate::Tray<Callback> + 'static) -> Self {
        self.tray = Some(Box::new(tray));
        self
    }

    /// **The windows the application wants open besides its main one** (milestone 827):
    /// `windows` is asked after every change, from the state it reads, and the shell opens a
    /// window newly listed, closes one no longer listed and retitles one whose title changed.
    /// Each is built by [`window_view`](Self::window_view). Desktops only; see
    /// [`Application::windows`].
    ///
    /// ```
    /// use std::{cell::Cell, rc::Rc};
    ///
    /// use frus_shell::{FrusApp, Window};
    /// use frus_widgets::{button, text, BuildContext, Widget};
    ///
    /// let open = Rc::new(Cell::new(false));
    /// let (opener, listed, closer) = (open.clone(), open.clone(), open.clone());
    /// let app = FrusApp::from_fn(move |_: &BuildContext| -> Box<dyn Widget> {
    ///     let opener = opener.clone();
    ///     Box::new(button("Open the inspector", move || {
    ///         opener.set(true);
    ///         frus_widgets::request_rebuild();
    ///     }))
    /// })
    /// .windows(move || {
    ///     let closer = closer.clone();
    ///     match listed.get() {
    ///         true => vec![Window::new("inspector", move || closer.set(false)).title("Inspector")],
    ///         false => Vec::new(),
    ///     }
    /// })
    /// .window_view(|_: &BuildContext, id: &str| -> Box<dyn Widget> {
    ///     Box::new(text(format!("The {id} window")))
    /// });
    /// # let _ = app;
    /// ```
    pub fn windows(mut self, windows: impl Fn() -> Vec<crate::Window<Callback>> + 'static) -> Self {
        self.windows = Some(Box::new(windows));
        self
    }

    /// **Builds the interface of the window listed as `id`** by [`windows`](Self::windows)
    /// (milestone 827): a function of the build context, as [`from_fn`](Self::from_fn)'s, so
    /// hooks may be called in it. Its components keep their state for as long as the window
    /// stays open.
    pub fn window_view(
        mut self,
        view: impl Fn(&BuildContext, &str) -> Box<dyn Widget> + 'static,
    ) -> Self {
        self.window_view = Some(Rc::new(view));
        self
    }

    /// What the application's **taskbar button** shows (milestone 708): `taskbar` is asked
    /// after every change, and the shell makes the button follow. See
    /// [`Taskbar`](crate::Taskbar).
    pub fn taskbar(mut self, taskbar: impl Fn() -> crate::Taskbar + 'static) -> Self {
        self.taskbar = Some(Box::new(taskbar));
        self
    }

    /// The application's **global shortcuts** (milestone 709): `shortcuts` is asked after every
    /// change, and the shell registers what it declares. See
    /// [`GlobalShortcut`](crate::GlobalShortcut).
    pub fn global_shortcuts(
        mut self,
        shortcuts: impl Fn() -> Vec<crate::GlobalShortcut<Callback>> + 'static,
    ) -> Self {
        self.shortcuts = Some(Box::new(shortcuts));
        self
    }

    /// The window's initial size, in logical pixels. On a desktop the window then comes back
    /// as it was left (see [`remember_window`](Self::remember_window)), so this is the size of
    /// the first run.
    pub fn window_size(mut self, width: f32, height: f32) -> Self {
        self.window_size = Some((width, height));
        self
    }

    /// Whether the desktop window comes back as it was left — its size, its place, maximized
    /// or not (milestone 783). On by default; `false` opens it at
    /// [`window_size`](Self::window_size) every time. See
    /// [`Application::remember_window`].
    ///
    /// ```
    /// use frus_shell::FrusApp;
    /// use frus_widgets::text;
    ///
    /// let app = FrusApp::from_fn(|_| Box::new(text("kiosk")))
    ///     .window_size(1024.0, 768.0)
    ///     .remember_window(false);
    /// # let _ = app;
    /// ```
    pub fn remember_window(mut self, remember: bool) -> Self {
        self.remember_window = remember;
        self
    }

    /// How many frames a second decoration — a spinner, a placeholder's pulse — is drawn at
    /// when nothing else moves (milestone 783): 30 by default, `None` for the display's rate.
    /// See [`Application::decorative_frame_rate`].
    ///
    /// ```
    /// use frus_shell::FrusApp;
    /// use frus_widgets::text;
    ///
    /// let app = FrusApp::from_fn(|_| Box::new(text("loading"))).decorative_frame_rate(Some(24.0));
    /// # let _ = app;
    /// ```
    pub fn decorative_frame_rate(mut self, fps: Option<f32>) -> Self {
        self.decorative_frame_rate = fps;
        self
    }

    /// A zoom on the whole interface, on top of the system's scale.
    pub fn density(self, density: f32) -> Self {
        host::app().set_density(density);
        self
    }

    /// What the application builds: its root, under the builder when it has one.
    fn pages(&self) -> Box<dyn Widget<Callback>> {
        let root = self.root.clone();
        let Some(builder) = self.builder.clone() else {
            return Box::new(Component::stateless(move |cx: &BuildContext| root(cx)));
        };
        let router = self.router.clone();
        Box::new(Component::stateless(move |cx: &BuildContext| {
            // The router provides itself when it builds the pages, which is after this; the
            // builder reaches it from the first frame.
            if let Some(router) = &router {
                cx.runtime().states.provide(Rc::new(router.clone()));
            }
            // The pages are a component of their own, built where the builder puts them —
            // under what it says of the window there.
            let root = root.clone();
            let pages: Box<dyn Widget> =
                Box::new(Component::stateless(move |cx: &BuildContext| root(cx)));
            builder(cx, pages)
        }))
    }
}

/// The application's pages, with the snack bar `host::show_snack_bar` asked for over them.
///
/// The pages are always a portal's anchor, with or without a bar, so that a bar coming or
/// going never moves them in the tree: what they keep stays theirs. The bar itself is built
/// by a component, at every rebuild, from the queue the host keeps (milestone 716).
fn with_snack_bars(pages: Box<dyn Widget<Callback>>) -> Box<dyn Widget<Callback>> {
    let bar = Component::stateless(|_: &BuildContext| -> Box<dyn Widget> {
        host::current_snack_bar_widget().unwrap_or_else(|| Box::new(SizedBox::empty()))
    });
    Box::new(OverlayPortal::new_boxed(pages).overlay(bar, Placement::Notification))
}

impl Application for FrusApp {
    type Message = Callback;

    fn update(&mut self, callback: Callback) -> Command<Callback> {
        callback.call();
        Command::none()
    }

    /// A handler changes components' state, which marks them: they are what is built again.
    fn messages_rebuild_view(&self) -> bool {
        false
    }

    fn init(&mut self) -> Command<Callback> {
        if let Some(start) = self.on_start.take() {
            start();
        }
        self.effects()
    }

    fn effects(&mut self) -> Command<Callback> {
        Command::batch(host::take_effects().into_iter().map(|effect| match effect {
            Effect::Focus(key) => Command::focus_hashed(key),
            Effect::Scroll(key, to) => Command::scroll_hashed(key, to),
            Effect::Sheet(key, to) => Command::sheet_hashed(key, to),
            Effect::Spawn(task) => Command::run(task),
            Effect::After(delay, callback) => Command::after(delay, callback),
            Effect::Async(task) => Command::run_async(task),
        }))
    }

    fn save_state(&self) -> Option<Vec<u8>> {
        self.save.as_ref().and_then(|save| save())
    }

    fn restore_state(&mut self, bytes: &[u8]) {
        if let Some(restore) = &self.restore {
            restore(bytes);
        }
    }

    fn view(&self, _theme: &Theme) -> Box<dyn Widget<Callback>> {
        with_snack_bars(self.pages())
    }

    fn taskbar(&self) -> crate::Taskbar {
        self.taskbar
            .as_ref()
            .map(|taskbar| taskbar())
            .unwrap_or_default()
    }

    fn global_shortcuts(&self) -> Vec<crate::GlobalShortcut<Callback>> {
        self.shortcuts
            .as_ref()
            .map(|shortcuts| shortcuts())
            .unwrap_or_default()
    }

    fn windows(&self) -> Vec<crate::Window<Callback>> {
        self.windows
            .as_ref()
            .map(|windows| windows())
            .unwrap_or_default()
    }

    fn window_view(&self, id: &str, _theme: &Theme) -> Box<dyn Widget<Callback>> {
        let Some(view) = self.window_view.clone() else {
            return Box::new(SizedBox::empty());
        };
        let id = id.to_string();
        Box::new(Component::stateless(move |cx: &BuildContext| view(cx, &id)))
    }

    fn tray(&self) -> Option<crate::Tray<Callback>> {
        self.tray.as_ref().map(|tray| tray())
    }

    fn subscription(&self) -> Subscription<Callback> {
        // The timers the components of the latest build asked for. The shell diffs them: a
        // timer whose component no longer asks for it is stopped.
        Subscription::batch(frus_widgets::intervals().into_iter().map(|interval| {
            let callback = interval.callback;
            Subscription::every_keyed(interval.id, interval.period, move |_| callback.clone())
        }))
    }

    fn tick(&mut self, dt: f32) -> bool {
        // The pages' own transition, and the controllers the components drive (milestone 716).
        let paging = self.router.as_ref().is_some_and(|router| router.tick(dt));
        frus_widgets::tick_animations(dt) | paging
    }

    fn location(&self) -> Option<String> {
        self.router.as_ref().map(GoRouter::location)
    }

    fn location_replaces(&self) -> bool {
        self.router.as_ref().is_some_and(GoRouter::replaced)
    }

    fn location_stack(&self) -> Vec<String> {
        self.router
            .as_ref()
            .map(GoRouter::locations)
            .unwrap_or_default()
    }

    fn open_location(&mut self, location: &str) -> Command<Callback> {
        if let Some(router) = &self.router {
            router.open(location);
        }
        Command::none()
    }

    fn on_lifecycle(&mut self, state: Lifecycle) {
        if let Some(changed) = &self.on_lifecycle {
            changed(state);
        }
    }

    fn on_share(&mut self, shared: crate::SharedContent) -> Command<Callback> {
        if let Some(receive) = &self.on_share {
            receive(shared);
        }
        Command::none()
    }

    fn on_notification(&mut self, click: crate::NotificationClick) -> Command<Callback> {
        if let Some(clicked) = &self.on_notification {
            clicked(click);
        }
        Command::none()
    }

    fn location_strategy(&self) -> LocationStrategy {
        self.strategy
    }

    fn prerendered_paths(&self) -> Vec<String> {
        self.router
            .as_ref()
            .map(GoRouter::prerendered_paths)
            .unwrap_or_default()
    }

    fn instance_id(&self) -> Option<String> {
        self.instance.clone()
    }

    fn restoration_scope_id(&self) -> Option<String> {
        self.restoration.clone()
    }

    fn can_go_back(&self) -> bool {
        // What an open menu or dialog takes first is not the router's to answer.
        !frus_widgets::back_blocked()
            && self
                .router
                .as_ref()
                .is_some_and(|router| router.can_go_back())
    }

    fn can_handle_back(&self) -> bool {
        // A router's Back also switches to the first tab of a shell (milestone 781).
        !frus_widgets::back_blocked() && self.router.as_ref().is_some_and(GoRouter::can_pop)
    }

    fn back_gesture(&mut self, progress: f32) {
        if let Some(router) = &self.router {
            router.back_gesture(progress);
        }
    }

    fn back_gesture_end(&mut self, velocity: f32) {
        if let Some(router) = &self.router {
            router.back_gesture_end(velocity);
        }
    }

    /// The router pops: the page leaves with its transition, as it does for a back
    /// button in the reference, and not as a swipe let go (milestone 622).
    fn go_back(&mut self) {
        if let Some(router) = &self.router {
            router.pop();
        }
    }

    fn theme(&self) -> Theme {
        host::app().theme()
    }

    fn dark_theme(&self) -> Option<Theme> {
        host::app().dark_theme()
    }

    fn theme_mode(&self) -> ThemeMode {
        host::app().theme_mode()
    }

    fn supported_locales(&self) -> Vec<Locale> {
        host::app().supported_locales()
    }

    fn locale(&self) -> Option<Locale> {
        host::app().locale()
    }

    fn localizations(&self) -> Option<std::rc::Rc<dyn Localizations>> {
        host::app().localizations()
    }

    fn title(&self) -> String {
        host::app().title()
    }

    fn window_size(&self) -> Option<(f32, f32)> {
        self.window_size
    }

    fn remember_window(&self) -> bool {
        self.remember_window
    }

    fn decorative_frame_rate(&self) -> Option<f32> {
        self.decorative_frame_rate
    }

    fn icon(&self) -> crate::AppIcon {
        self.icon.clone()
    }

    fn density(&self) -> f32 {
        host::app().density()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::Driver;
    use frus_widgets::{Container, Point, State, StateContext};
    use std::cell::RefCell;

    const SIDE: f32 = 200.0;
    type Seen = Rc<RefCell<Vec<i32>>>;

    /// A window-sized target: a tap anywhere lands on it.
    fn target(on_tap: impl Into<Callback>) -> Box<dyn Widget> {
        Box::new(Container::new().width(SIDE).height(SIDE).on_click(on_tap))
    }

    /// Milestone 1036: the application is told of the foreground and the background.
    #[test]
    fn a_change_of_lifecycle_reaches_the_application() {
        let seen: Rc<RefCell<Vec<Lifecycle>>> = Rc::default();
        let told = seen.clone();
        let mut app = FrusApp::from_fn(|_| Box::new(frus_widgets::text("Messages")))
            .on_lifecycle(move |state| told.borrow_mut().push(state));
        Application::on_lifecycle(&mut app, Lifecycle::Resumed);
        Application::on_lifecycle(&mut app, Lifecycle::Paused);
        assert_eq!(*seen.borrow(), [Lifecycle::Resumed, Lifecycle::Paused]);
    }

    /// **What goes around the pages reaches the router from the first frame** (milestone
    /// 642): the router provides itself when it builds the pages, which is after the
    /// builder has run.
    #[test]
    fn the_builder_reaches_the_router_from_the_first_frame() {
        let router = GoRouter::new(vec![frus_widgets::GoRoute::new("/", |_, _| {
            frus_widgets::text("home")
        })]);
        let seen: Rc<RefCell<Option<String>>> = Rc::default();
        let app = {
            let seen = seen.clone();
            FrusApp::router(router).builder(move |cx, pages| {
                *seen.borrow_mut() = Some(cx.router().location());
                pages
            })
        };
        let mut driver = Driver::new(app, SIDE, SIDE);
        driver.frame(0.016);
        assert_eq!(seen.borrow().as_deref(), Some("/"));
        assert!(
            driver.texts().iter().any(|(text, _)| text == "home"),
            "and the pages are there"
        );
    }

    /// A form's button that sends: busy, the answer awaited, the answer shown.
    struct Sender;

    struct SenderState {
        status: String,
    }

    impl frus_widgets::StatefulWidget for Sender {
        type State = SenderState;
        fn create_state(&self) -> SenderState {
            SenderState {
                status: "idle".into(),
            }
        }
    }

    impl State for SenderState {
        type Widget = Sender;
        fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
            Box::new(
                frus_widgets::Stack::new()
                    .layer(target(cx.async_callback(|state| async move {
                        state.set_state(|s| s.status = "sending".into());
                        let answer = answer_from_another_thread(7).await;
                        state.set_state(|s| s.status = format!("sent {answer}"));
                    })))
                    .layer(frus_widgets::text(self.status.clone())),
            )
        }
    }

    type Slot = std::sync::Arc<std::sync::Mutex<(Option<i32>, Option<std::task::Waker>)>>;

    /// `value`, given 20 ms from now by another thread — as a response would be.
    fn answer_from_another_thread(value: i32) -> impl std::future::Future<Output = i32> {
        let slot: Slot = Default::default();
        let given = slot.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let waker = {
                let mut slot = given.lock().unwrap();
                slot.0 = Some(value);
                slot.1.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        });
        std::future::poll_fn(move |cx| {
            let mut slot = slot.lock().unwrap();
            match slot.0 {
                Some(value) => std::task::Poll::Ready(value),
                None => {
                    slot.1 = Some(cx.waker().clone());
                    std::task::Poll::Pending
                }
            }
        })
    }

    fn shows(driver: &Driver<FrusApp>, text: &str) -> bool {
        driver.texts().iter().any(|(shown, _)| shown == text)
    }

    /// **An async handler changes the state around what it awaits** (milestone 714): the
    /// press shows "sending" at the next frame, and the answer, which another thread gives
    /// later, is shown in a frame after it came — through the shell's own frames.
    #[test]
    fn an_async_handler_shows_its_progress_and_its_answer() {
        let app = FrusApp::from_fn(|_| {
            Box::new(frus_widgets::StatefulWidget::into_widget(Sender)) as Box<dyn Widget>
        });
        let mut driver = Driver::new(app, SIDE, SIDE);
        driver.frame(1.0 / 60.0);
        assert!(shows(&driver, "idle"), "{:?}", driver.texts());

        tap(&mut driver);
        driver.frame(1.0 / 60.0);
        assert!(
            shows(&driver, "sending"),
            "busy at once: {:?}",
            driver.texts()
        );

        let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !shows(&driver, "sent 7") {
            assert!(
                std::time::Instant::now() < end,
                "never answered: {:?}",
                driver.texts()
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            driver.frame(1.0 / 60.0);
        }
    }

    fn tap(driver: &mut Driver<FrusApp>) {
        let at = Point::new(SIDE / 2.0, SIDE / 2.0);
        driver.press(at);
        driver.release(at);
        driver.frame(1.0 / 60.0);
    }

    /// **Every application has the frus logo** until it says otherwise, and can say otherwise or
    /// say none: the default costs no line, the change costs one.
    #[test]
    fn an_application_has_the_frus_logo_until_it_names_its_own_icon() {
        use crate::{AppIcon, Application};
        let plain = FrusApp::from_fn(|_| target(|| {}));
        assert!(
            matches!(Application::icon(&plain), AppIcon::Frus),
            "the default"
        );
        let own = FrusApp::from_fn(|_| target(|| {})).icon(AppIcon::from_png(&b"png"[..]));
        assert_eq!(Application::icon(&own).png(), Some(&b"png"[..]));
        let none = FrusApp::from_fn(|_| target(|| {})).icon(AppIcon::none());
        assert_eq!(Application::icon(&none).png(), None);
    }

    #[test]
    fn a_hook_survives_a_tap_and_the_view_is_built_again_with_the_new_value() {
        let seen: Seen = Rc::default();
        let probe = seen.clone();
        let mut driver = Driver::new(
            FrusApp::from_fn(move |cx| {
                let count = cx.use_state(|| 0);
                probe.borrow_mut().push(count.get());
                let add = count.clone();
                target(move || add.update(|n| *n += 1))
            }),
            SIDE,
            SIDE,
        );
        driver.frame(1.0 / 60.0);
        assert_eq!(*seen.borrow(), [0], "built once to begin with");
        tap(&mut driver);
        tap(&mut driver);
        tap(&mut driver);
        assert_eq!(
            seen.borrow().last(),
            Some(&3),
            "three taps, three changes, each kept: {:?}",
            seen.borrow()
        );
    }

    #[derive(Clone)]
    struct Counter {
        seen: Seen,
    }

    struct CounterState {
        count: i32,
        seen: Seen,
    }

    impl StatefulWidget for Counter {
        type State = CounterState;
        fn create_state(&self) -> CounterState {
            CounterState {
                count: 100,
                seen: self.seen.clone(),
            }
        }
    }

    impl State for CounterState {
        type Widget = Counter;
        fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
            self.seen.borrow_mut().push(self.count);
            target(cx.callback(|state| state.count += 1))
        }
    }

    #[test]
    fn a_stateful_root_keeps_its_state_between_taps() {
        let seen: Seen = Rc::default();
        let mut driver = Driver::new(
            FrusApp::stateful(Counter { seen: seen.clone() }),
            SIDE,
            SIDE,
        );
        driver.frame(1.0 / 60.0);
        tap(&mut driver);
        tap(&mut driver);
        assert_eq!(seen.borrow().last(), Some(&102), "{:?}", seen.borrow());
    }

    #[test]
    fn a_value_handler_that_returns_nothing_runs_once_per_event() {
        use frus_widgets::Checkbox;
        let toggles: Rc<RefCell<Vec<bool>>> = Rc::default();
        let log = toggles.clone();
        let mut driver = Driver::new(
            FrusApp::from_fn(move |_| {
                let log = log.clone();
                Box::new(Checkbox::new(false).on_toggle(move |on| log.borrow_mut().push(on)))
            }),
            SIDE,
            SIDE,
        );
        driver.frame(1.0 / 60.0);
        // a checkbox is small, and at the window's corner
        let at = Point::new(12.0, 12.0);
        driver.press(at);
        driver.release(at);
        driver.frame(1.0 / 60.0);
        assert_eq!(*toggles.borrow(), [true], "one tap, one call");
    }

    #[test]
    fn a_timer_a_component_asks_for_is_a_subscription_while_it_asks() {
        let on = Rc::new(std::cell::Cell::new(true));
        let wanted = on.clone();
        let mut driver = Driver::new(
            FrusApp::from_fn(move |cx| {
                if wanted.get() {
                    cx.use_interval(std::time::Duration::from_secs(1), || {});
                }
                target(|| {})
            }),
            SIDE,
            SIDE,
        );
        assert!(driver.app().subscription().is_empty(), "nothing built yet");
        driver.frame(1.0 / 60.0);
        assert_eq!(driver.app().subscription().ids().len(), 1);
        on.set(false);
        frus_widgets::request_rebuild();
        driver.frame(1.0 / 60.0);
        assert!(
            driver.app().subscription().is_empty(),
            "and it stops when it is not asked for"
        );
    }

    #[test]
    fn an_effect_runs_after_the_frame_and_a_change_it_makes_is_shown() {
        let seen: Seen = Rc::default();
        let probe = seen.clone();
        let mut driver = Driver::new(
            FrusApp::from_fn(move |cx| {
                let count = cx.use_state(|| 0);
                probe.borrow_mut().push(count.get());
                let set = count.clone();
                cx.use_effect((), move || set.set(7));
                target(|| {})
            }),
            SIDE,
            SIDE,
        );
        driver.frame(1.0 / 60.0);
        driver.frame(1.0 / 60.0);
        assert_eq!(
            *seen.borrow(),
            [0, 7],
            "built with 0, the effect set 7, and the next frame built with it"
        );
    }
}

#[cfg(test)]
mod router_tests {
    use super::*;
    use crate::app::testing::Driver;
    use frus_widgets::{component, Container, GoRoute, Point};
    use std::cell::RefCell;

    const SIDE: f32 = 200.0;

    fn target(on_tap: impl Into<Callback>) -> Box<dyn Widget> {
        Box::new(Container::new().width(SIDE).height(SIDE).on_click(on_tap))
    }

    fn tap(driver: &mut Driver<FrusApp>) {
        let at = Point::new(SIDE / 2.0, SIDE / 2.0);
        driver.press(at);
        driver.release(at);
        driver.frame(1.0 / 60.0);
    }

    /// Two pages: the first counts its taps in a hook and pushes the second; the second pops.
    fn app(seen: Rc<RefCell<Vec<i32>>>) -> (FrusApp, GoRouter) {
        let router = GoRouter::new(vec![
            GoRoute::new("/", move |_, _| {
                let seen = seen.clone();
                component(move |cx| {
                    let visits = cx.use_state(|| 0);
                    seen.borrow_mut().push(visits.get());
                    let router = cx.router();
                    target(move || {
                        visits.update(|n| *n += 1);
                        router.push("/second");
                    })
                })
            }),
            GoRoute::new("/second", |cx, _| {
                let router = cx.router();
                target(move || {
                    router.pop();
                })
            }),
        ]);
        (FrusApp::router(router.clone()), router)
    }

    #[test]
    fn a_tap_pushes_a_page_and_the_covered_page_keeps_what_its_components_hold() {
        let seen = Rc::default();
        let (app, router) = app(Rc::clone(&seen));
        let mut driver = Driver::new(app, SIDE, SIDE);
        driver.frame(1.0 / 60.0);
        assert_eq!((router.location(), router.depth()), ("/".to_string(), 1));

        tap(&mut driver);
        driver.run(1.5);
        assert_eq!(router.location(), "/second", "the tap pushed a page");
        assert_eq!(router.depth(), 2);
        assert_eq!(
            seen.borrow().last(),
            Some(&1),
            "the page underneath is still built, holding what it held: {:?}",
            seen.borrow()
        );

        tap(&mut driver);
        driver.run(1.5);
        assert_eq!(
            router.location(),
            "/",
            "the tap on the second page went back"
        );
        assert_eq!(
            seen.borrow().last(),
            Some(&1),
            "and the first page is shown again with its state, not made anew"
        );
    }

    /// **The system's Back pops the page** (milestone 622): the page leaves with its own
    /// transition, at once the stack's, rather than as a swipe let go — which would keep it
    /// on the stack until a settle had carried it off.
    #[test]
    fn the_system_back_pops_the_page() {
        let (app, router) = app(Rc::default());
        let mut driver = Driver::new(app, SIDE, SIDE);
        driver.frame(1.0 / 60.0);
        router.push("/second");
        driver.run(1.5);
        assert_eq!(router.depth(), 2);

        assert!(driver.system_back(), "there was a page to go back from");
        assert_eq!(
            (router.location(), router.depth()),
            ("/".to_string(), 1),
            "popped at once: a pop, not a swipe settling"
        );
        driver.run(1.5);
        assert!(
            !driver.system_back(),
            "and with nothing left to go back from, Back leaves the application"
        );
    }

    #[test]
    fn a_back_gesture_carries_the_top_page_away() {
        let (app, router) = app(Rc::default());
        let mut driver = Driver::new(app, SIDE, SIDE);
        driver.frame(1.0 / 60.0);
        router.push("/second");
        driver.run(1.5);
        assert!(FrusApp::router(router.clone()).can_go_back());

        router.back_gesture(0.9);
        driver.frame(1.0 / 60.0);
        router.back_gesture_end(0.0);
        driver.run(1.5);
        assert_eq!((router.location(), router.depth()), ("/".to_string(), 1));
    }

    #[test]
    fn a_popped_page_is_disposed_once_its_transition_is_over() {
        let disposed = Rc::new(std::cell::Cell::new(0));
        let counted = disposed.clone();
        let router = GoRouter::new(vec![
            GoRoute::new("/", |_, _| Container::new().width(SIDE).height(SIDE)),
            GoRoute::new("/gone", move |_, _| {
                let counted = counted.clone();
                component(move |cx| {
                    let counted = counted.clone();
                    cx.use_effect((), move || move || counted.set(counted.get() + 1));
                    Box::new(Container::new().width(SIDE).height(SIDE)) as Box<dyn Widget>
                })
            }),
        ]);
        let mut driver = Driver::new(FrusApp::router(router.clone()), SIDE, SIDE);
        driver.frame(1.0 / 60.0);
        router.push("/gone");
        driver.run(1.5);
        assert_eq!(disposed.get(), 0, "on the stack, it is alive");
        router.pop();
        driver.run(1.5);
        assert_eq!(disposed.get(), 1, "popped and gone, its cleanup has run");
    }

    /// A page wrapped in a refusing `PopScope`, counting the Backs it refused.
    fn refusing(refused: Rc<std::cell::Cell<u32>>, can_pop: bool) -> Box<dyn Widget> {
        Box::new(
            frus_widgets::PopScope::new(Container::new().width(SIDE).height(SIDE))
                .can_pop(can_pop)
                .on_pop_invoked(Callback::new(move || refused.set(refused.get() + 1))),
        )
    }

    /// **At the root, a refusing scope keeps the application** (milestone 945): Back sends its
    /// message instead of leaving, and leaves once the scope lets it.
    #[test]
    fn a_refusing_scope_keeps_the_application_open() {
        let refused = Rc::new(std::cell::Cell::new(0));
        let may_leave = Rc::new(std::cell::Cell::new(false));
        let (count, leave) = (refused.clone(), may_leave.clone());
        let mut driver = Driver::new(
            FrusApp::from_fn(move |_| refusing(count.clone(), leave.get())),
            SIDE,
            SIDE,
        );
        driver.frame(1.0 / 60.0);
        assert!(
            driver.system_back(),
            "Back was taken: the application stays"
        );
        assert_eq!(refused.get(), 1, "and the page heard of it");

        may_leave.set(true);
        frus_widgets::request_rebuild();
        driver.frame(1.0 / 60.0);
        assert!(!driver.system_back(), "now Back leaves the application");
        assert_eq!(refused.get(), 1);
    }

    /// **A pushed page that refuses is not popped**, and a refusing scope on the page under it
    /// does not stop Back on the page on top.
    #[test]
    fn a_refusing_scope_keeps_its_page_and_only_its_page() {
        let (below, above) = (
            Rc::new(std::cell::Cell::new(0)),
            Rc::new(std::cell::Cell::new(0)),
        );
        let top_refuses = Rc::new(std::cell::Cell::new(true));
        let (b, a, refuse) = (below.clone(), above.clone(), top_refuses.clone());
        let router = GoRouter::new(vec![
            GoRoute::new("/", move |_, _| refusing(b.clone(), false)),
            GoRoute::new("/edit", move |_, _| refusing(a.clone(), !refuse.get())),
        ]);
        let mut driver = Driver::new(FrusApp::router(router.clone()), SIDE, SIDE);
        driver.frame(1.0 / 60.0);
        router.push("/edit");
        driver.run(1.5);

        assert!(driver.system_back());
        assert_eq!(router.depth(), 2, "the page that refused stays");
        assert_eq!((above.get(), below.get()), (1, 0), "and only it heard");

        top_refuses.set(false);
        frus_widgets::request_rebuild();
        driver.frame(1.0 / 60.0);
        assert!(driver.system_back());
        assert_eq!(
            (router.location(), router.depth()),
            ("/".to_string(), 1),
            "the page under it refusing did not stop the pop"
        );
        assert_eq!(below.get(), 0);

        driver.run(1.5);
        assert!(driver.system_back(), "now the root page refuses");
        assert_eq!(below.get(), 1);
    }
}

#[cfg(test)]
mod host_tests {
    use super::*;
    use crate::app::testing::Driver;
    use frus_widgets::{component, Container, GoRoute, ScrollTo};
    use std::cell::{Cell, RefCell};

    const SIDE: f32 = 200.0;

    fn target(on_tap: impl Into<Callback>) -> Box<dyn Widget> {
        Box::new(Container::new().width(SIDE).height(SIDE).on_click(on_tap))
    }

    fn quiet() -> FrusApp {
        FrusApp::from_fn(|_| target(|| {}))
    }

    #[test]
    fn the_builders_and_a_component_write_to_the_same_settings_the_shell_reads() {
        let app = quiet()
            .title("first")
            .theme_mode(ThemeMode::Light)
            .density(1.1);
        assert_eq!(Application::title(&app), "first");
        assert_eq!(Application::theme_mode(&app), ThemeMode::Light);
        assert_eq!(Application::density(&app), 1.1);
        // What a handler does from inside the tree.
        host::app().set_title("second".to_string());
        host::app().set_theme_mode(ThemeMode::Dark);
        host::app().set_dark_theme(Some(Theme::dark()));
        assert_eq!(Application::title(&app), "second");
        assert_eq!(Application::theme_mode(&app), ThemeMode::Dark);
        assert!(Application::dark_theme(&app).is_some());
    }

    #[test]
    fn a_new_application_starts_from_the_defaults_not_from_the_last_one() {
        host::app().set_theme_mode(ThemeMode::Dark);
        host::app().set_density(1.4);
        host::app().set_locale(Some(Locale::new("fr")));
        let app = quiet();
        assert_eq!(Application::theme_mode(&app), ThemeMode::System);
        assert_eq!(Application::density(&app), 1.0);
        assert_eq!(Application::locale(&app), None);
    }

    #[test]
    fn the_language_a_component_picks_is_the_one_the_application_answers() {
        let app = quiet().supported_locales(vec![Locale::new("en"), Locale::new("fr")]);
        assert_eq!(Application::supported_locales(&app).len(), 2);
        host::app().set_locale(Some(Locale::new("fr")));
        assert_eq!(Application::locale(&app), Some(Locale::new("fr")));
    }

    #[test]
    fn what_a_component_asks_of_the_shell_becomes_a_command_once() {
        let mut app = quiet();
        let _ = host::take_effects();
        assert!(app.effects().is_empty(), "nothing asked, nothing to run");
        host::focus("name");
        host::scroll_to("list", ScrollTo::start());
        host::after(std::time::Duration::from_secs(1), || {});
        host::spawn(|| 1 + 1, |_| {});
        assert!(!app.effects().is_empty());
        assert!(app.effects().is_empty(), "and taken once");
    }

    /// **An awaited work a component asks for is awaited by the shell**: one future, run like
    /// any `Command::run_async`, not a blocking task and not dropped.
    #[test]
    fn an_awaited_work_becomes_an_awaited_command() {
        let mut app = quiet();
        let _ = host::take_effects();
        host::spawn_async(async { 1 + 1 }, |_| {});
        let parts = app.effects().into_parts();
        assert_eq!(parts.async_tasks.len(), 1);
        assert!(parts.tasks.is_empty(), "not a blocking task");
    }

    #[test]
    fn on_start_runs_once_before_the_first_frame() {
        let started = Rc::new(Cell::new(0));
        let count = started.clone();
        let mut app = quiet().on_start(move || count.set(count.get() + 1));
        let _ = app.init();
        let _ = app.init();
        assert_eq!(started.get(), 1);
    }

    #[test]
    fn a_state_can_be_kept_across_a_live_reload() {
        let held = Rc::new(RefCell::new(0u8));
        let (read, write) = (held.clone(), held.clone());
        let mut app = quiet().persist(
            move || Some(vec![*read.borrow()]),
            move |bytes| *write.borrow_mut() = bytes[0],
        );
        *held.borrow_mut() = 7;
        let bytes = app.save_state().expect("something to keep");
        *held.borrow_mut() = 0;
        app.restore_state(&bytes);
        assert_eq!(*held.borrow(), 7);
        assert!(quiet().save_state().is_none(), "nothing kept unless asked");
    }

    #[test]
    fn a_page_is_told_how_far_in_it_is_while_it_arrives() {
        let seen = Rc::new(RefCell::new(Vec::<f32>::new()));
        let log = seen.clone();
        let router = GoRouter::new(vec![GoRoute::new("/", |_, _| target(|| {})).routes(vec![
            GoRoute::new("second", move |_, state| {
                log.borrow_mut().push(state.entering());
                target(|| {})
            }),
        ])]);
        let mut driver = Driver::new(FrusApp::router(router.clone()), SIDE, SIDE);
        driver.frame(1.0 / 60.0);
        router.push("/second");
        driver.run(1.5);
        let seen = seen.borrow();
        assert!(
            seen.iter().any(|e| (0.0..1.0).contains(e)),
            "it was built part of the way in: {seen:?}"
        );
        assert!(
            seen.windows(2).all(|w| w[1] >= w[0] - 1e-3),
            "and only ever further in: {seen:?}"
        );
        assert_eq!(seen.last(), Some(&1.0), "settled, it is all the way in");
    }

    #[test]
    fn an_open_menu_takes_the_back_gesture_before_the_router_does() {
        let open = Rc::new(Cell::new(false));
        let asked = open.clone();
        let router = GoRouter::new(vec![GoRoute::new("/", |_, _| target(|| {})).routes(vec![
            GoRoute::new("second", move |_, _| {
                let asked = asked.clone();
                component(move |cx| {
                    cx.block_back(asked.get());
                    target(|| {})
                })
            }),
        ])]);
        let mut driver = Driver::new(FrusApp::router(router.clone()), SIDE, SIDE);
        driver.frame(1.0 / 60.0);
        assert!(
            !driver.app().can_go_back(),
            "nowhere to go back to from the first page"
        );
        router.push("/second");
        driver.run(1.5);
        assert!(driver.app().can_go_back(), "a page to go back to");
        open.set(true);
        frus_widgets::request_rebuild();
        driver.frame(1.0 / 60.0);
        assert!(
            !driver.app().can_go_back(),
            "the menu is open: back closes it, it does not leave the page"
        );
        open.set(false);
        frus_widgets::request_rebuild();
        driver.frame(1.0 / 60.0);
        assert!(driver.app().can_go_back(), "and once it is shut, it does");
    }
}

#[cfg(test)]
mod address_tests {
    use super::*;
    use crate::history::{History, Step};
    use frus_widgets::{text, GoRoute};

    fn router() -> GoRouter {
        GoRouter::new(vec![
            GoRoute::new("/", |_, _| text("home"))
                .routes(vec![GoRoute::new("users/:id", |_, _| text("user"))]),
            GoRoute::new("/settings", |_, _| text("settings")),
        ])
    }

    #[test]
    fn an_application_of_pages_reports_the_page_it_is_on() {
        let router = router();
        let app = FrusApp::router(router.clone());
        assert_eq!(app.location(), Some("/".to_string()));
        router.push("/settings");
        assert_eq!(app.location(), Some("/settings".to_string()));
    }

    #[test]
    fn an_application_with_no_router_has_no_address() {
        let mut app = FrusApp::from_fn(|_| Box::new(text("one screen")));
        assert_eq!(app.location(), None);
        let _ = app.open_location("/anywhere");
        assert_eq!(app.location(), None, "nothing to move");
    }

    #[test]
    fn an_address_opens_the_page_it_names_with_the_pages_before_it_underneath() {
        let router = router();
        let mut app = FrusApp::router(router.clone());
        let _ = app.open_location("/users/42");
        assert_eq!(router.location(), "/users/42");
        assert_eq!(router.depth(), 2, "home is underneath, to go back to");
        assert!(
            !app.tick(1.0),
            "opened at an address, nothing slides: there was no page to leave"
        );
    }

    #[test]
    fn the_same_address_twice_changes_nothing() {
        let router = router();
        let mut app = FrusApp::router(router.clone());
        let _ = app.open_location("/settings");
        let _ = app.open_location("/settings");
        assert_eq!(router.depth(), 1);
    }

    #[test]
    fn the_strategy_is_the_hash_unless_the_application_says_otherwise() {
        let app = FrusApp::router(router());
        assert_eq!(Application::location_strategy(&app), LocationStrategy::Hash);
        let app = app.location_strategy(LocationStrategy::Path);
        assert_eq!(Application::location_strategy(&app), LocationStrategy::Path);
    }

    /// The application and the browser's history, wired the way the shell wires them, with
    /// the router as the application.
    #[test]
    fn a_page_opened_deep_gets_the_pages_beneath_it_as_entries_so_its_own_back_goes_back() {
        let router = router();
        let mut app = FrusApp::router(router.clone());
        let mut history = History::new();
        history.opened(Some("/users/42".to_string()), None);
        let _ = app.open_location("/users/42");
        assert_eq!(app.location_stack(), ["/", "/users/42"]);
        assert_eq!(
            history.seed(&app.location_stack()),
            [
                (Step::Replace("/".to_string()), 0),
                (Step::Push("/users/42".to_string()), 1)
            ],
            "the entry the page opened at becomes home, and the deep page is pushed on it"
        );
        assert_eq!(history.reflect(&app.location().unwrap(), false), None);

        router.pop();
        assert_eq!(router.location(), "/");
        assert_eq!(
            history.reflect(&app.location().unwrap(), false),
            Some(Step::Go(-1)),
            "back in the browser's list, not a copy of home on top of it"
        );
    }

    #[test]
    fn a_swapped_page_is_reported_as_swapped_and_only_until_the_next_move() {
        let router = router();
        let app = FrusApp::router(router.clone());
        assert!(!app.location_replaces());
        router.push("/settings");
        assert!(!app.location_replaces());
        router.replace("/users/1");
        assert!(app.location_replaces(), "a swap: the entry is swapped too");
        router.push("/settings");
        assert!(!app.location_replaces());
        router.replace("/users/2");
        router.pop();
        assert!(!app.location_replaces(), "a pop is not a swap");
    }

    #[test]
    fn a_redirect_at_the_door_is_the_first_address() {
        let router = GoRouter::new(vec![
            GoRoute::new("/", |_, _| text("home")),
            GoRoute::new("/login", |_, _| text("login")),
        ])
        .redirect(|state| (state.location() != "/login").then(|| "/login".to_string()));
        let mut app = FrusApp::router(router);
        let mut history = History::new();
        history.opened(Some("/private".to_string()), None);
        let _ = app.open_location("/private");
        assert_eq!(app.location(), Some("/login".to_string()));
        assert_eq!(
            history.reflect("/login", false),
            Some(Step::Replace("/login".to_string())),
            "the address the page opened at is replaced, so back has no `/private` to bounce off"
        );
    }
}

/// Work that finishes later, in a component, driven through the shell and its executor
/// (milestone 585).
#[cfg(test)]
mod async_builder_tests {
    use super::*;
    use crate::app::testing::Driver;
    use frus_widgets::{
        text, ConnectionState, FutureBuilder, StreamBuilder, ValueListenableBuilder, ValueNotifier,
    };
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// The texts on screen.
    fn texts(d: &Driver<FrusApp>) -> Vec<String> {
        d.texts().into_iter().map(|(text, _)| text).collect()
    }

    /// Frames until `wanted` is on screen, for up to two seconds of real time: the work runs
    /// on the executor's threads, and arrives when it arrives.
    fn until(d: &mut Driver<FrusApp>, wanted: &str) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            d.frame(1.0 / 60.0);
            if texts(d).iter().any(|t| t == wanted) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// **A future's value is shown once it comes**, waiting until then; and the future is
    /// started once, however many frames are built while it runs.
    #[test]
    fn a_future_is_shown_when_it_comes_and_started_once() {
        let started = Arc::new(AtomicUsize::new(0));
        let counted = started.clone();
        let app = FrusApp::from_fn(move |_| {
            let counted = counted.clone();
            Box::new(FutureBuilder::new(
                (),
                move |_| {
                    counted.fetch_add(1, Ordering::SeqCst);
                    async {
                        std::thread::sleep(Duration::from_millis(30));
                        42
                    }
                },
                |_, snapshot| {
                    Box::new(text(match (snapshot.state, snapshot.data) {
                        (ConnectionState::Done, Some(value)) => format!("done {value}"),
                        (ConnectionState::Waiting, None) => "waiting".to_string(),
                        other => format!("{other:?}"),
                    }))
                },
            ))
        });
        let mut d = Driver::new(app, 200.0, 200.0);
        d.frame(1.0 / 60.0);
        assert!(
            texts(&d).contains(&"waiting".to_string()),
            "{:?}",
            texts(&d)
        );
        assert!(until(&mut d, "done 42"), "{:?}", texts(&d));
        for _ in 0..10 {
            d.frame(1.0 / 60.0);
        }
        assert_eq!(started.load(Ordering::SeqCst), 1, "started once");
    }

    /// **A new key starts a new future**, and the old one's value is not shown.
    #[test]
    fn a_new_key_starts_again() {
        let key = Rc::new(Cell::new(1));
        let read = key.clone();
        let app = FrusApp::from_fn(move |_| {
            Box::new(FutureBuilder::new(
                read.get(),
                |k: &i32| {
                    let k = *k;
                    async move { k * 10 }
                },
                |_, snapshot| Box::new(text(format!("{:?}", snapshot.data))),
            ))
        });
        let mut d = Driver::new(app, 200.0, 200.0);
        assert!(until(&mut d, "Some(10)"), "{:?}", texts(&d));
        key.set(2);
        frus_widgets::request_rebuild();
        assert!(until(&mut d, "Some(20)"), "{:?}", texts(&d));
    }

    /// **A stream shows its latest value while it runs, and its last one when it is done.**
    #[test]
    fn a_stream_shows_its_latest_then_is_done() {
        let app = FrusApp::from_fn(|_| {
            Box::new(StreamBuilder::new(
                (),
                |_, sink| async move {
                    for n in 1..=3 {
                        sink.add(n);
                        std::thread::sleep(Duration::from_millis(10));
                    }
                },
                |_, snapshot| Box::new(text(format!("{:?} {:?}", snapshot.state, snapshot.data))),
            ))
        });
        let mut d = Driver::new(app, 200.0, 200.0);
        assert!(until(&mut d, "Done Some(3)"), "{:?}", texts(&d));
    }

    /// **A value listened to is shown again when it changes.**
    #[test]
    fn a_value_listened_to_is_shown_when_it_changes() {
        let count = ValueNotifier::new(1);
        let shown = count.clone();
        let app = FrusApp::from_fn(move |_| {
            Box::new(ValueListenableBuilder::new(shown.clone(), |_, n: &i32| {
                Box::new(text(format!("count {n}")))
            }))
        });
        let mut d = Driver::new(app, 200.0, 200.0);
        d.frame(1.0 / 60.0);
        assert!(
            texts(&d).contains(&"count 1".to_string()),
            "{:?}",
            texts(&d)
        );
        count.set(5);
        d.frame(1.0 / 60.0);
        assert!(
            texts(&d).contains(&"count 5".to_string()),
            "{:?}",
            texts(&d)
        );
    }
}

/// **A field's clickable suffix did nothing in a real application** (the reveal-password
/// eye). A field answers no tap of its own, so it was never a hit target, and the shell
/// only asked a widget it had hit for its positional click: `on_suffix` worked when called
/// on the widget and never through the pointer.
#[cfg(test)]
mod suffix_tests {
    use super::*;
    use crate::app::testing::Driver;
    use frus_widgets::{Container, Icons, Point, State, StateContext, TextField};
    use std::cell::RefCell;

    const SIDE: f32 = 200.0;
    /// The field's corner, inside the card's padding.
    const PAD: f32 = 16.0;
    const FIELD: f32 = 160.0;

    #[derive(Clone)]
    struct Password {
        seen: Rc<RefCell<Vec<bool>>>,
    }

    struct PasswordState {
        revealed: bool,
        seen: Rc<RefCell<Vec<bool>>>,
    }

    impl StatefulWidget for Password {
        type State = PasswordState;
        fn create_state(&self) -> PasswordState {
            PasswordState {
                revealed: false,
                seen: self.seen.clone(),
            }
        }
    }

    impl State for PasswordState {
        type Widget = Password;
        fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
            self.seen.borrow_mut().push(self.revealed);
            Box::new(
                Container::new().padding_each(13.0, PAD, 13.0, PAD).child(
                    TextField::new("secret")
                        .width(FIELD)
                        .borderless()
                        .obscure(!self.revealed)
                        .suffix_icon(Icons::VISIBILITY)
                        .on_suffix(cx.callback(|s: &mut PasswordState| s.revealed = !s.revealed)),
                ),
            )
        }
    }

    fn tap(driver: &mut Driver<FrusApp>, at: Point) {
        driver.press(at);
        driver.release(at);
        driver.frame(1.0 / 60.0);
    }

    #[test]
    fn a_tap_on_a_fields_suffix_reaches_the_state_and_a_tap_on_its_text_does_not() {
        let seen: Rc<RefCell<Vec<bool>>> = Rc::default();
        let mut driver = Driver::new(
            FrusApp::stateful(Password { seen: seen.clone() }),
            SIDE,
            SIDE,
        );
        driver.frame(1.0 / 60.0);
        let y = 13.0 + 10.0;

        tap(&mut driver, Point::new(PAD + 20.0, y));
        assert_eq!(
            seen.borrow().last(),
            Some(&false),
            "the text: {:?}",
            seen.borrow()
        );

        let eye = Point::new(PAD + FIELD - 8.0, y);
        tap(&mut driver, eye);
        assert_eq!(
            seen.borrow().last(),
            Some(&true),
            "revealed: {:?}",
            seen.borrow()
        );
        tap(&mut driver, eye);
        assert_eq!(
            seen.borrow().last(),
            Some(&false),
            "hidden again: {:?}",
            seen.borrow()
        );
    }
}

/// Tabs through the whole application: the frame, the bar, the system's Back (milestone 781).
#[cfg(test)]
mod shell_route_tests {
    use super::*;
    use crate::app::testing::Driver;
    use frus_widgets::{
        button, component, text, BottomNavigationBar, BottomNavigationBarItem, Flex, GoRoute,
        Icons, Scaffold, ShellBranch,
    };

    const W: f32 = 400.0;
    const H: f32 = 700.0;

    /// A bottom bar over two tabs. The first counts its taps in a hook and opens a page of its
    /// own; the second says what it is.
    fn app() -> (FrusApp, GoRouter) {
        let router = GoRouter::new(vec![GoRoute::shell(
            |_, shell, body| {
                let tabs = shell.clone();
                Scaffold::new().body(body).bottom_navigation_bar(
                    BottomNavigationBar::new(shell.current_index(), move |i| tabs.go_branch(i))
                        .items(vec![
                            BottomNavigationBarItem::new(Icons::HOME, "Home"),
                            BottomNavigationBarItem::new(Icons::SEARCH, "Search"),
                        ]),
                )
            },
            vec![
                ShellBranch::new(vec![GoRoute::new("/home", |_, _| {
                    component(|cx| {
                        let count = cx.use_state(|| 0);
                        let router = cx.router();
                        Box::new(
                            Flex::column()
                                .child(text(format!("home {}", count.get())))
                                .child(button("count", move || count.update(|n| *n += 1)))
                                .child(button("more", move || router.push("/home/details"))),
                        ) as Box<dyn Widget>
                    })
                })
                .routes(vec![GoRoute::new("details", |_, _| text("details"))])]),
                ShellBranch::new(vec![GoRoute::new("/search", |_, _| text("search"))]),
            ],
        )])
        .initial_location("/home");
        (FrusApp::router(router.clone()), router)
    }

    fn shows(driver: &Driver<FrusApp>, label: &str) -> bool {
        driver.texts().iter().any(|(text, _)| text == label)
    }

    #[test]
    fn tabs_keep_their_pages_and_back_unwinds_them() {
        let (app, router) = app();
        let mut driver = Driver::new(app, W, H);
        driver.frame(1.0 / 60.0);
        assert!(shows(&driver, "home 0") && shows(&driver, "Search"));

        assert!(driver.tap_text("count"));
        driver.run(0.5);
        assert!(shows(&driver, "home 1"));

        assert!(driver.tap_text("Search"));
        driver.run(1.0);
        assert_eq!(router.location(), "/search");
        assert!(shows(&driver, "search") && !shows(&driver, "home 1"));

        assert!(driver.tap_text("Home"));
        driver.run(1.0);
        assert!(
            shows(&driver, "home 1"),
            "the first tab as it was left, its hook's count kept: {:?}",
            driver.texts()
        );

        // A page of the tab opens under the frame: the bar stays.
        assert!(driver.tap_text("more"));
        driver.run(1.0);
        assert_eq!(router.location(), "/home/details");
        assert!(shows(&driver, "details") && shows(&driver, "Search"));
        let page = driver
            .texts()
            .into_iter()
            .find(|(text, _)| text == "details")
            .unwrap()
            .1;
        let bar = driver
            .texts()
            .into_iter()
            .find(|(text, _)| text == "Search")
            .unwrap()
            .1;
        assert!(page.y + page.height <= bar.y, "the page is above the bar");

        // Back: the tab's own page, then — from the other tab — the first tab, then out.
        assert!(driver.system_back());
        driver.run(1.0);
        assert!(shows(&driver, "home 1"));
        assert!(driver.tap_text("Search"));
        driver.run(1.0);
        assert!(
            driver.system_back(),
            "Back on the second tab shows the first"
        );
        driver.run(1.0);
        assert_eq!(router.location(), "/home");
        assert!(shows(&driver, "home 1"));
        assert!(
            !driver.system_back(),
            "and on the first tab's first page, Back leaves"
        );
    }

    /// The edge gesture starts only where it can take a page off: never on a tab's first page,
    /// where the system's Back still has the first tab to show.
    #[test]
    fn the_gesture_and_the_system_back_answer_differently_on_a_tabs_first_page() {
        let (app, router) = app();
        let mut driver = Driver::new(app, W, H);
        driver.frame(1.0 / 60.0);
        router.go_branch(1);
        driver.run(0.5);
        assert!(!driver.app().can_go_back());
        assert!(driver.app().can_handle_back());
    }
}

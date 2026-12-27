// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **More windows than one** (milestone 827, #218): a window is a value the application's
//! state describes, not a handle it keeps.
//!
//! The application lists the windows it wants open besides its main one —
//! [`Application::windows`](crate::Application::windows) — and builds each one's interface —
//! [`Application::window_view`](crate::Application::window_view). The shell compares the list
//! with the windows it has after every turn of the loop: a window newly listed is opened, one
//! no longer listed is closed, and a title that changed is set. Closing a window by its close
//! button only asks: its [`on_close`](Window::new) message is sent, and the window goes when
//! the state stops listing it.
//!
//! A window may be **owned** by another one (milestone 1021, #593): a dialog, a popup or a
//! tooltip ([`WindowKind`]) stays above its owner, has no taskbar entry of its own, and a popup
//! or a tooltip is placed where its owner says, past the owner's edges if need be.

/// **A window the application wants open**, besides its main one (milestone 827).
///
/// Listed by [`Application::windows`](crate::Application::windows), from the state: opening a
/// window is a message that adds it to the state, closing one a message that takes it out.
///
/// ```
/// use frus_shell::Window;
///
/// #[derive(Clone)]
/// enum Msg {
///     CloseInspector,
/// }
///
/// let inspector: Window<Msg> = Window::new("inspector", Msg::CloseInspector)
///     .title("Inspector")
///     .size(420.0, 560.0);
/// assert_eq!(inspector.id(), "inspector");
/// ```
#[derive(Clone, Debug)]
pub struct Window<Msg> {
    id: String,
    title: Option<String>,
    size: Option<(f32, f32)>,
    min_size: Option<(f32, f32)>,
    kind: WindowKind,
    owner: Option<String>,
    position: Option<(f32, f32)>,
    modal: bool,
    on_close: Msg,
}

/// **What a window is to the others** (milestone 1021): a window of its own, or one owned by
/// another window, its [owner](Window::owner).
///
/// An owned window stays above its owner, is hidden and shown with it, and has no taskbar
/// entry of its own.
///
/// | Kind | Frame | Takes the focus | Closes |
/// |---|---|---|---|
/// | `Regular` | the system's | yes | by its close button |
/// | `Dialog` | the system's | yes | by its close button; [modal](Window::modal) or not |
/// | `Popup` | none | yes | when it loses the focus, on Escape, or by a click elsewhere |
/// | `Tooltip` | none | no | when the state stops listing it |
///
/// "Closes" means its [`on_close`](Window::new) message is sent: the window goes when the
/// state stops listing it, as every window does.
///
/// On Windows the owner is the system's owner window. On X11 the window says its type to
/// the window manager, and a tooltip is placed without it. Wayland has no way to say either
/// in the toolkit frus uses: there a popup or a tooltip is a frameless window of its own,
/// placed by the compositor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowKind {
    /// A window of its own, with its taskbar entry. The default.
    #[default]
    Regular,
    /// A dialog: framed and titled with only a close button, above its owner, centred over it
    /// unless it is [placed](Window::position). Modeless unless made [modal](Window::modal).
    Dialog,
    /// A popup, a menu that may leave its owner's edges: frameless, placed by its owner, and
    /// closed lightly.
    Popup,
    /// A tooltip: frameless, placed by its owner, never taking the focus.
    Tooltip,
}

impl WindowKind {
    /// Whether a window of this kind belongs to an owner.
    pub fn is_owned(self) -> bool {
        self != Self::Regular
    }

    /// Whether it has the system's frame and title bar.
    pub fn is_framed(self) -> bool {
        matches!(self, Self::Regular | Self::Dialog)
    }

    /// Whether it takes the focus when it opens and when it is clicked.
    pub fn takes_focus(self) -> bool {
        self != Self::Tooltip
    }

    /// Whether losing the focus or Escape closes it.
    pub fn closes_lightly(self) -> bool {
        self == Self::Popup
    }
}

impl<Msg> Window<Msg> {
    /// A window known as `id` — what [`window_view`](crate::Application::window_view) is
    /// asked to build for, and what keeps it the same window from one list to the next — and
    /// the message its close button sends.
    ///
    /// The close button does not close the window by itself: the message's handler takes the
    /// window out of the state, or keeps it (a document with unsaved changes asks first).
    pub fn new(id: impl Into<String>, on_close: impl Into<Msg>) -> Self {
        Self {
            id: id.into(),
            title: None,
            size: None,
            min_size: None,
            kind: WindowKind::Regular,
            owner: None,
            position: None,
            modal: false,
            on_close: on_close.into(),
        }
    }

    /// What the window is to the others: a window of its own (the default), a dialog, a popup
    /// or a tooltip (milestone 1021). Read when the window opens.
    pub fn kind(mut self, kind: WindowKind) -> Self {
        self.kind = kind;
        self
    }

    /// The window that owns this one, by its id: the main window when none is given, or when
    /// no window listed is called so. Only an owned [kind](WindowKind::is_owned) reads it.
    /// Read when the window opens.
    pub fn owner(mut self, id: impl Into<String>) -> Self {
        self.owner = Some(id.into());
        self
    }

    /// Where an owned window opens: its top-left corner, in logical pixels from its owner's
    /// top-left content corner, past the owner's edges if need be, kept on the owner's
    /// screen. A dialog with no position is centred over its owner. Read when the window
    /// opens.
    pub fn position(mut self, x: f32, y: f32) -> Self {
        self.position = Some((x, y));
        self
    }

    /// The window's title: the application's own when none is given. A title that changes in
    /// the state changes on the window.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// The size the window opens at, in logical pixels: the system's choice when none is given.
    /// Read when the window opens; the reader resizes it after that.
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.size = Some((width, height));
        self
    }

    /// The smallest the reader may make the window, in logical pixels: the main window's
    /// minimum when none is given.
    pub fn min_size(mut self, width: f32, height: f32) -> Self {
        self.min_size = Some((width, height));
        self
    }

    /// What the window is known as.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The title it asks for, if any.
    pub fn title_text(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The size it asks to open at, if any.
    pub fn opening_size(&self) -> Option<(f32, f32)> {
        self.size
    }

    /// The smallest size it asks for, if any.
    pub fn smallest_size(&self) -> Option<(f32, f32)> {
        self.min_size
    }

    /// Makes a [dialog](WindowKind::Dialog) **modal** (milestone 1021): while it is open its
    /// owner takes no pointer, wheel, touch or key input, and a click on the owner brings the
    /// dialog to the front. Other kinds are never modal. Read while the window is open: a
    /// dialog may stop being modal without closing.
    pub fn modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }

    /// Whether it blocks its owner: a dialog made [modal](Self::modal).
    pub fn is_modal(&self) -> bool {
        self.modal && self.kind == WindowKind::Dialog
    }

    /// What it is to the others.
    pub fn window_kind(&self) -> WindowKind {
        self.kind
    }

    /// The id of the window it asks to be owned by, if it named one.
    pub fn owner_id(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// Where it asks to open, from its owner's content corner, if it said.
    pub fn opening_position(&self) -> Option<(f32, f32)> {
        self.position
    }

    /// The message its close button sends.
    pub fn close_message(&self) -> &Msg {
        &self.on_close
    }

    /// The same window, sending another kind of message: what a component application's
    /// builder needs to hand its windows to the shell.
    pub fn map<N>(self, f: impl FnOnce(Msg) -> N) -> Window<N> {
        Window {
            id: self.id,
            title: self.title,
            size: self.size,
            min_size: self.min_size,
            kind: self.kind,
            owner: self.owner,
            position: self.position,
            modal: self.modal,
            on_close: f(self.on_close),
        }
    }
}

/// What the shell does to bring its windows to what the application lists (milestone 827):
/// the windows to open, those to close, and the titles to set. Pure, so that it is tested
/// without a display.
#[derive(Debug, Default, PartialEq)]
#[cfg_attr(not(desktop), allow(dead_code))]
pub(crate) struct WindowChanges {
    /// The positions, in the list, of the windows to open.
    pub open: Vec<usize>,
    /// The ids of the windows to close.
    pub close: Vec<String>,
    /// The ids of the windows whose title is to change, with the new one.
    pub retitle: Vec<(String, String)>,
}

/// Compares what is open — each window's id and title — with what the application `wanted`;
/// a window with no title of its own is titled `fallback`, the application's. A window listed
/// twice is opened once: the first wins.
#[cfg_attr(not(desktop), allow(dead_code))]
pub(crate) fn window_changes<Msg>(
    open: &[(&str, &str)],
    wanted: &[Window<Msg>],
    fallback: &str,
) -> WindowChanges {
    let mut changes = WindowChanges::default();
    let mut seen = std::collections::HashSet::new();
    for (at, window) in wanted.iter().enumerate() {
        if !seen.insert(window.id()) {
            continue;
        }
        let title = window.title_text().unwrap_or(fallback);
        match open.iter().find(|(id, _)| *id == window.id()) {
            None => changes.open.push(at),
            Some((_, shown)) if *shown != title => changes
                .retitle
                .push((window.id().to_string(), title.to_string())),
            Some(_) => {}
        }
    }
    for (id, _) in open {
        if !seen.contains(id) {
            changes.close.push(id.to_string());
        }
    }
    changes
}

/// A rectangle in physical pixels: `(x, y, width, height)`.
pub(crate) type PixelRect = (i32, i32, u32, u32);

/// Where an owned window's outer top-left corner goes, in physical pixels on the desktop
/// (milestone 1021): `position` (logical, from the owner's content corner) when it has one,
/// centred over the owner's content otherwise; then moved, without resizing, so that `size`
/// fits on `screen` as far as it can.
#[cfg_attr(not(desktop), allow(dead_code))]
pub(crate) fn owned_placement(
    owner_content: PixelRect,
    scale: f64,
    position: Option<(f32, f32)>,
    size: (u32, u32),
    screen: Option<PixelRect>,
) -> (i32, i32) {
    let (ox, oy, ow, oh) = owner_content;
    let (w, h) = (size.0 as i32, size.1 as i32);
    let (mut x, mut y) = match position {
        Some((px, py)) => (
            ox + (f64::from(px) * scale).round() as i32,
            oy + (f64::from(py) * scale).round() as i32,
        ),
        None => (ox + (ow as i32 - w) / 2, oy + (oh as i32 - h) / 2),
    };
    if let Some((sx, sy, sw, sh)) = screen {
        let (right, bottom) = (sx + sw as i32, sy + sh as i32);
        x = x.min(right - w).max(sx);
        y = y.min(bottom - h).max(sy);
    }
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_placed_window_opens_from_its_owners_content_corner_in_physical_pixels() {
        let at = owned_placement(
            (100, 50, 800, 600),
            1.5,
            Some((40.0, 20.0)),
            (300, 200),
            None,
        );
        assert_eq!(at, (160, 80));
    }

    #[test]
    fn a_window_may_leave_its_owner_but_not_its_screen() {
        let screen = Some((0, 0, 1920, 1080));
        // Past the owner's right edge, still on the screen: kept there.
        let past = owned_placement(
            (100, 100, 400, 300),
            1.0,
            Some((380.0, 10.0)),
            (200, 150),
            screen,
        );
        assert_eq!(past, (480, 110));
        // Past the screen's right and bottom edges: moved back on, whole.
        let off = owned_placement(
            (1700, 1000, 200, 80),
            1.0,
            Some((150.0, 60.0)),
            (300, 200),
            screen,
        );
        assert_eq!(off, (1620, 880));
        // Above and left of the screen: moved back on too.
        let before = owned_placement(
            (10, 10, 200, 80),
            1.0,
            Some((-50.0, -40.0)),
            (100, 100),
            screen,
        );
        assert_eq!(before, (0, 0));
    }

    #[test]
    fn a_dialog_with_no_position_is_centred_over_its_owner() {
        let at = owned_placement((100, 100, 800, 600), 1.0, None, (400, 200), None);
        assert_eq!(at, (300, 300));
    }

    #[test]
    fn the_kinds_say_frame_focus_and_light_closing() {
        assert!(!WindowKind::Regular.is_owned());
        assert!(WindowKind::Dialog.is_owned() && WindowKind::Dialog.is_framed());
        assert!(!WindowKind::Popup.is_framed() && WindowKind::Popup.closes_lightly());
        assert!(!WindowKind::Tooltip.takes_focus() && !WindowKind::Tooltip.closes_lightly());
        let popup: Window<()> = Window::new("menu", ())
            .kind(WindowKind::Popup)
            .owner("doc")
            .position(4.0, 8.0);
        let mapped = popup.map(|()| 1);
        assert_eq!(mapped.window_kind(), WindowKind::Popup);
        assert_eq!(mapped.owner_id(), Some("doc"));
        assert_eq!(mapped.opening_position(), Some((4.0, 8.0)));
        assert!(!mapped.is_modal());
        let dialog: Window<()> = Window::new("find", ()).kind(WindowKind::Dialog).modal(true);
        assert!(dialog.is_modal());
        assert!(!Window::<()>::new("tip", ())
            .kind(WindowKind::Tooltip)
            .modal(true)
            .is_modal());
    }

    fn listed(ids: &[(&str, Option<&str>)]) -> Vec<Window<()>> {
        ids.iter()
            .map(|(id, title)| {
                let window = Window::new(*id, ());
                match title {
                    Some(title) => window.title(*title),
                    None => window,
                }
            })
            .collect()
    }

    #[test]
    fn a_window_newly_listed_opens_and_one_no_longer_listed_closes() {
        let changes = window_changes(
            &[("a", "App"), ("b", "App")],
            &listed(&[("b", None), ("c", None)]),
            "App",
        );
        assert_eq!(changes.open, vec![1]);
        assert_eq!(changes.close, vec!["a".to_string()]);
        assert!(changes.retitle.is_empty());
    }

    #[test]
    fn a_title_that_changed_in_the_state_changes_on_the_window() {
        let changes = window_changes(
            &[("doc", "Untitled")],
            &listed(&[("doc", Some("Report.txt"))]),
            "App",
        );
        assert_eq!(
            changes.retitle,
            vec![("doc".to_string(), "Report.txt".to_string())]
        );
        assert!(changes.open.is_empty() && changes.close.is_empty());
    }

    #[test]
    fn a_window_without_a_title_takes_the_applications() {
        let changes = window_changes(&[("doc", "App")], &listed(&[("doc", None)]), "App");
        assert_eq!(changes, WindowChanges::default());
    }

    #[test]
    fn a_window_listed_twice_opens_once() {
        let changes = window_changes::<()>(&[], &listed(&[("a", None), ("a", None)]), "App");
        assert_eq!(changes.open, vec![0]);
    }

    #[test]
    fn nothing_listed_and_nothing_open_changes_nothing() {
        assert_eq!(
            window_changes::<()>(&[], &[], "App"),
            WindowChanges::default()
        );
    }
}

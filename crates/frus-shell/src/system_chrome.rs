// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Showing and hiding the system bars** (milestone 898): the status bar and the
//! navigation bar, for a video played full screen, a game, a reader that wants every pixel.
//!
//! ```no_run
//! use frus_shell::system_chrome::{set_enabled_system_ui_mode, SystemUiMode};
//!
//! // The video goes full screen: both bars away, a swipe from an edge shows them a moment.
//! set_enabled_system_ui_mode(SystemUiMode::ImmersiveSticky);
//! // And back:
//! set_enabled_system_ui_mode(SystemUiMode::EdgeToEdge);
//! ```
//!
//! **The layout follows by itself.** A hidden bar gives its room back to the window: the
//! safe area the screen is told about shrinks to nothing on that side, and a scaffold, a
//! `SafeArea` or anything else that reads the insets lays out again over the whole screen.
//! A bar shown for a moment by a swipe in [`SystemUiMode::ImmersiveSticky`] lies over the
//! content and moves nothing.
//!
//! **The mode is kept.** The platform clears a hidden bar's state on its own — the person
//! opens the notifications, another application comes in front, a dialog of the system
//! takes the focus — and the mode asked for is set again each time the window gets the
//! focus back, so an application asks once and does not have to watch for it.
//!
//! What the bars look like while they show — their colours, icons, divider, contrast — is a
//! different question, answered by the screen under them: see `SystemUiOverlayStyle` and
//! `AnnotatedRegion` in the widgets.
//!
//! What each platform does:
//!
//! - **Android**: the window's insets controller from Android 11, the decor view's
//!   visibility flags before it.
//! - **Windows, macOS, Linux, the web and iOS**: nothing, for now. The calls are accepted
//!   everywhere, so the same code builds and runs on every platform.

use std::sync::Mutex;

/// Which system bars show, and how a hidden one comes back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SystemUiMode {
    /// Both bars shown. The application still draws behind them and is told where they
    /// are, as always. The mode every application starts in.
    #[default]
    EdgeToEdge,
    /// Both bars hidden. A swipe from the edge of the screen brings them back, and they
    /// stay until the mode is set again — which happens by itself the next time the window
    /// gets the focus back.
    Immersive,
    /// Both bars hidden. A swipe from an edge shows them for a few seconds, translucent and
    /// over the content, and they hide again by themselves: for games and full-screen video.
    ImmersiveSticky,
    /// Both bars hidden until the screen is touched anywhere: for watching, where touching
    /// the screen means wanting the controls back.
    LeanBack,
    /// Each bar shown or hidden as asked. A hidden bar comes back the way the platform
    /// brings it back by default.
    Manual {
        /// Whether the status bar shows.
        status_bar: bool,
        /// Whether the navigation bar shows.
        navigation_bar: bool,
    },
}

impl SystemUiMode {
    /// The mode the way the platform side reads it: one of `FrusSystemBars.MODE_*`, and
    /// whether each bar shows.
    #[cfg_attr(not(android), allow(dead_code))]
    fn platform(self) -> (i32, bool, bool) {
        match self {
            SystemUiMode::EdgeToEdge => (0, true, true),
            SystemUiMode::Immersive => (1, false, false),
            SystemUiMode::ImmersiveSticky => (2, false, false),
            SystemUiMode::LeanBack => (3, false, false),
            SystemUiMode::Manual {
                status_bar,
                navigation_bar,
            } => (4, status_bar, navigation_bar),
        }
    }
}

/// The mode last asked for, or `None` while the application never asked: the platform's
/// own state is then never touched.
static MODE: Mutex<Option<SystemUiMode>> = Mutex::new(None);

/// Asks for `mode`. It takes effect at once on a window that is up, and as soon as the
/// window shows otherwise; it is set again whenever the window gets the focus back.
pub fn set_enabled_system_ui_mode(mode: SystemUiMode) {
    *MODE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(mode);
    reapply();
    bars_moved();
}

/// The mode last asked for: [`SystemUiMode::EdgeToEdge`] until something else is.
pub fn enabled_system_ui_mode() -> SystemUiMode {
    MODE.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .unwrap_or_default()
}

/// Sets the mode asked for again, if one was: the window got the focus back, and the
/// platform may have shown a hidden bar meanwhile.
pub(crate) fn reapply() {
    let Some(mode) = *MODE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) else {
        return;
    };
    #[cfg(android)]
    {
        let (code, status, navigation) = mode.platform();
        crate::android_system_bars::set_mode(code, status, navigation);
    }
    #[cfg(not(android))]
    let _ = mode;
}

/// Until when the shell keeps asking for frames after the bars moved: the content rect
/// follows a shown or hidden bar a few frames late, and nothing else tells the shell.
#[cfg(android)]
static SETTLE_UNTIL: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Whether the inset baseline is to be taken again: the bars, not a keyboard, moved the
/// bottom inset.
#[cfg(android)]
static REBASELINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The bars were asked to move, or the window was laid out again (`FrusSystemBars`' layout
/// listener): a frame now, more for a moment, and the insets measured afresh.
pub(crate) fn bars_moved() {
    #[cfg(android)]
    {
        *SETTLE_UNTIL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) =
            Some(std::time::Instant::now() + std::time::Duration::from_millis(400));
        REBASELINE.store(true, std::sync::atomic::Ordering::Relaxed);
        crate::android_ime::wake();
    }
}

/// Whether the shell should ask for another frame: the bars moved a moment ago.
#[cfg(android)]
pub(crate) fn settling() -> bool {
    let mut until = SETTLE_UNTIL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match *until {
        Some(at) if std::time::Instant::now() < at => true,
        Some(_) => {
            *until = None;
            false
        }
        None => false,
    }
}

/// Whether the bars moved since the last call, so that the inset baseline — the bottom
/// inset without a keyboard — is to be taken again. A bar that came back is not a keyboard.
#[cfg(android)]
pub(crate) fn take_rebaseline() -> bool {
    REBASELINE.swap(false, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **Each mode reaches the platform as the constant it defines**, with the bars it
    /// shows: a mismatch here is a game that asked for sticky bars and got bars that stay.
    #[test]
    fn each_mode_reaches_the_platform_as_its_constant() {
        assert_eq!(SystemUiMode::EdgeToEdge.platform(), (0, true, true));
        assert_eq!(SystemUiMode::Immersive.platform(), (1, false, false));
        assert_eq!(SystemUiMode::ImmersiveSticky.platform(), (2, false, false));
        assert_eq!(SystemUiMode::LeanBack.platform(), (3, false, false));
        assert_eq!(
            SystemUiMode::Manual {
                status_bar: true,
                navigation_bar: false
            }
            .platform(),
            (4, true, false)
        );
    }

    /// **The mode asked for is kept**, and read back; before any is asked, the answer is
    /// the one every application starts in.
    #[test]
    fn the_mode_asked_for_is_kept() {
        assert_eq!(SystemUiMode::default(), SystemUiMode::EdgeToEdge);
        set_enabled_system_ui_mode(SystemUiMode::LeanBack);
        assert_eq!(enabled_system_ui_mode(), SystemUiMode::LeanBack);
        set_enabled_system_ui_mode(SystemUiMode::EdgeToEdge);
        assert_eq!(enabled_system_ui_mode(), SystemUiMode::EdgeToEdge);
    }
}

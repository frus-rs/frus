// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **A notification clicked when nobody waited for its answer any more** (milestone 1059): the
//! application had been closed since, and the click opened it again. On Android too (milestone
//! 1060), where a button does not open it: `FrusNotifications` in the bundled dex, and
//! `FrusNotificationReceiver` in the package.

use std::sync::Mutex;

/// What the person did with a notification an earlier run of the application showed: handed to
/// [`Application::on_notification`](crate::Application::on_notification) or to
/// [`FrusApp::on_notification`](crate::FrusApp::on_notification).
///
/// While the application that showed it still runs, whoever called
/// `SystemNotification::show` gets the answer instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct NotificationClick {
    /// What the notification was given with `SystemNotification::data`: how the application knows
    /// which one it was. Empty when it was given none.
    pub data: String,
    /// The id of the button pressed; `None` for a click on the notification itself.
    pub button: Option<String>,
    /// On Android, the click was on the **heading** the application's notifications are gathered
    /// under (milestone 1060): the `data` of each it held, oldest first, with `data` itself empty.
    /// They have left the shade. Empty for any other click.
    pub gathered: Vec<String>,
}

impl NotificationClick {
    /// Reads what the receiver on Android hands the entry point: `<length of the button>;<button>
    /// <data>`, the length in characters.
    pub(crate) fn read(written: &str) -> Option<Self> {
        let (length, rest) = written.split_once(';')?;
        let length: usize = length.parse().ok()?;
        let end = match rest.char_indices().nth(length) {
            Some((at, _)) => at,
            None if rest.chars().count() == length => rest.len(),
            None => return None,
        };
        Some(Self {
            data: rest[end..].to_owned(),
            button: Some(rest[..end].to_owned()),
            gathered: Vec::new(),
        })
    }
}

/// The clicks the application was not told of yet, oldest first.
static CLICKS: Mutex<Vec<NotificationClick>> = Mutex::new(Vec::new());

/// Queues a click for the interface.
#[cfg_attr(
    not(any(android, all(windows, feature = "notifications"))),
    allow(dead_code)
)]
pub(crate) fn push(click: NotificationClick) {
    CLICKS
        .lock()
        .unwrap_or_else(|lock| lock.into_inner())
        .push(click);
}

/// The clicks since the last call, oldest first.
#[cfg_attr(not(any(windows, android)), allow(dead_code))]
pub(crate) fn take() -> Vec<NotificationClick> {
    std::mem::take(&mut *CLICKS.lock().unwrap_or_else(|lock| lock.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A press is read whole**, whatever characters its button and its data hold.
    #[test]
    fn a_press_is_read() {
        let press = |data: &str, button: &str| {
            Some(NotificationClick {
                data: data.into(),
                button: Some(button.into()),
                gathered: Vec::new(),
            })
        };
        assert_eq!(
            NotificationClick::read("4;donetask/42"),
            press("task/42", "done")
        );
        assert_eq!(NotificationClick::read("3;é🌱;a;b"), press("a;b", "é🌱;"));
        assert_eq!(NotificationClick::read("0;"), press("", ""));
        assert_eq!(NotificationClick::read("4;done"), press("", "done"));
        for broken in ["", "done", "x;done", "9;done"] {
            assert_eq!(NotificationClick::read(broken), None, "{broken}");
        }
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **A notification clicked when nobody waited for its answer any more** (milestone 1059): the
//! application had been closed since, and the click opened it again.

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
}

/// The clicks the application was not told of yet, oldest first.
static CLICKS: Mutex<Vec<NotificationClick>> = Mutex::new(Vec::new());

/// Queues a click for the interface.
#[cfg_attr(not(all(windows, feature = "notifications")), allow(dead_code))]
pub(crate) fn push(click: NotificationClick) {
    CLICKS
        .lock()
        .unwrap_or_else(|lock| lock.into_inner())
        .push(click);
}

/// The clicks since the last call, oldest first.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn take() -> Vec<NotificationClick> {
    std::mem::take(&mut *CLICKS.lock().unwrap_or_else(|lock| lock.into_inner()))
}

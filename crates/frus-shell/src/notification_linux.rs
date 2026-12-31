// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Taking a notification away on Linux (milestone 1061). The desktop's server knows a notification
//! by a number of its own, and may be asked by another process than the one that showed it: the
//! number is kept in a file named after the key.
//!
//! A number is worth nothing once the server started again, when it may be another application's
//! notification. So the file also says which server gave it.

use std::path::{Path, PathBuf};

use crate::desktop_bus::{owner, session, BUS, NOTIFICATIONS, NOTIFICATIONS_PATH};
use crate::notification::{folder, mark, NotificationError};

fn file(key: &str) -> Option<PathBuf> {
    Some(folder()?.join("notifications").join(mark(key)))
}

/// The server that runs now: its name on the bus, never given twice, and the bus.
async fn server(bus: &zbus5::Connection) -> Result<String, zbus5::Error> {
    let name = owner(bus, NOTIFICATIONS).await?;
    let id: String = bus
        .call_method(Some(BUS), "/", Some(BUS), "GetId", &())
        .await?
        .body()
        .deserialize()?;
    Ok(format!("{id} {name}"))
}

/// The notification shown for `key` has the number `id`.
pub(crate) fn keep(key: &str, id: u32) {
    let Some(file) = file(key) else {
        return;
    };
    let kept = async_io::block_on(async {
        let server = server(&session().await?).await?;
        Ok::<_, zbus5::Error>(write(&file, id, &server))
    });
    if !matches!(kept, Ok(Ok(()))) {
        log::debug!("notifications: the number of one could not be kept ({kept:?})");
    }
}

fn write(file: &Path, id: u32, server: &str) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, format!("{id} {server}"))
}

/// The number in `text`, if `server` gave it.
fn read(text: &str, server: &str) -> Option<u32> {
    let (id, by) = text.split_once(' ')?;
    (by == server).then(|| id.parse().ok())?
}

/// The person answered number `id`: there is nothing left to take away for `key`, unless another
/// was shown since.
pub(crate) fn forget(key: &str, id: u32) {
    let Some(file) = file(key) else {
        return;
    };
    let kept = std::fs::read_to_string(&file).unwrap_or_default();
    if kept.split(' ').next() == Some(&id.to_string()) {
        let _ = std::fs::remove_file(file);
    }
}

/// Takes away the notification shown for `key`, if it is still there. Whoever waits for it hears
/// from the server that it closed.
pub(crate) fn dismiss(key: &str) -> Result<(), NotificationError> {
    let Some(file) = file(key) else {
        return Ok(());
    };
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Ok(());
    };
    let _ = std::fs::remove_file(&file);
    async_io::block_on(async {
        let bus = session().await?;
        // No server, no notification.
        let Ok(server) = server(&bus).await else {
            return Ok(());
        };
        if let Some(id) = read(&text, &server) {
            let closed = bus
                .call_method(
                    Some(NOTIFICATIONS),
                    NOTIFICATIONS_PATH,
                    Some(NOTIFICATIONS),
                    "CloseNotification",
                    &id,
                )
                .await;
            // Some servers answer an error for one that closed meanwhile.
            if let Err(zbus5::Error::MethodError(..)) = closed {
                return Ok(());
            }
            closed?;
        }
        Ok(())
    })
    .map_err(|why: zbus5::Error| NotificationError(why.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A number counts for the server that gave it**, and no other.
    #[test]
    fn a_number_is_its_servers() {
        let file = std::env::temp_dir()
            .join(format!("frus-notified-{}", std::process::id()))
            .join("key");
        write(&file, 7, "bus :1.4").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(read(&text, "bus :1.4"), Some(7));
        assert_eq!(read(&text, "bus :1.40"), None);
        assert_eq!(read(&text, "other :1.4"), None);
        assert_eq!(read("", "bus :1.4"), None);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}

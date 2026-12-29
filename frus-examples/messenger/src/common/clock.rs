//! The time, as messages carry it and as the person reads it.

use chrono::{DateTime, Local, Utc};

/// Now, in milliseconds since 1970, UTC.
pub fn now() -> i64 {
    Utc::now().timestamp_millis()
}

/// A message's time as [`frus::ChatMessage`] wants it: in seconds, as the clock on the wall
/// here says, summer time of that day included.
pub fn local_seconds(at: i64) -> i64 {
    let offset = DateTime::from_timestamp_millis(at).map_or(0, |time| {
        time.with_timezone(&Local).offset().local_minus_utc()
    });
    at.div_euclid(1000) + i64::from(offset)
}

/// Today here, in days since 1970.
pub fn today() -> i64 {
    local_seconds(now()).div_euclid(86_400)
}

/// For the list of conversations: the time today, the date before.
pub fn short(at: i64) -> String {
    let at = local_seconds(at);
    match at.div_euclid(86_400) == today() {
        true => frus::chat_time(at),
        false => DateTime::from_timestamp(at, 0)
            .map(|time| time.format("%d/%m/%Y").to_string())
            .unwrap_or_default(),
    }
}

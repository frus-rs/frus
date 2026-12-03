//! What `GET /get` (and `/delay/{n}`) echoes back.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The server's description of the request it received. The app shows the query it parsed,
/// the headers it saw — the `Authorization` the interceptor added among them — and where
/// it thinks the request came from.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct EchoResponse {
    /// The query parameters the server parsed from the address.
    #[serde(default)]
    pub args: BTreeMap<String, String>,
    /// Every header the request arrived with.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The address the request reached, with its query string.
    #[serde(default)]
    pub url: String,
    /// The client's address, as the server saw it.
    #[serde(default)]
    pub origin: String,
}

impl EchoResponse {
    /// The `Authorization` header the server echoed — proof the auth interceptor ran,
    /// since no page sets it.
    pub fn authorization(&self) -> Option<&str> {
        self.headers.get("Authorization").map(String::as_str)
    }
}

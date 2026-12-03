//! The JSON the server echoes back, as plain structs.
//!
//! <https://httpbin.org> answers with an object describing the request it received. These
//! models pick out the fields the app shows; serde drops the rest, so the structs stay
//! small.

pub mod echo;
pub mod upload;

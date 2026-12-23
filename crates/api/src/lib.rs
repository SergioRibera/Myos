//! `myos-api`: the JSON API of the Myos server (everything but the binary
//! sync messages of [`myos_sync_wire`]).
//!
//! Request and response bodies are shared by the server and the client so
//! both validate the same limits. Instants are Unix milliseconds (`*_ms`),
//! local days are days since 1970-01-01 (`*_day`), binary values are
//! standard base64. Errors come back as [`ErrorBody`] with an
//! [`ErrorCode`]. `docs/api.md` lists every endpoint.

pub mod account;
pub mod auth;
pub mod common;
pub mod deliveries;
pub mod links;
pub mod orgs;
pub mod push;
pub mod report;
pub mod shares;
pub mod strava;
pub mod summary;

pub use common::{
    Bytes, CURSOR_AHEAD_HEADER, CycleLevel, EPOCH_HEADER, ErrorBody, ErrorCode, GrantCategory,
    Secret,
};

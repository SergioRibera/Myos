//! `myos-sync-wire`: what devices and the server agree on, without I/O.
//!
//! - [`tlv`]: the tag-length-value codec of every payload.
//! - [`protocol`]: push / pull messages.
//! - [`merge`]: the conflict rules both sides apply.
//! - [`message`]: binary encoding of the messages for transports.
//! - [`category`]: consent, export and deletion groups of entities.
//! - [`dating`]: the day and owning row of a payload, for consent windows.
//! - [`share`]: routine share payloads and content the server reads.

pub mod category;
pub mod dating;
pub mod merge;
pub mod message;
pub mod protocol;
pub mod share;
pub mod tlv;

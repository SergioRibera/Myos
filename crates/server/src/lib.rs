//! `myos-server`: sync, sign-in, accounts, consent and the professional
//! API. The store is `PostgreSQL` with row-level security on every table;
//! conflicts follow the rules in [`myos_sync_wire::merge`], the same the
//! devices apply. Request and response types live in [`myos_api`].

pub mod auth;
pub mod config;
pub mod db;
pub mod http;
pub mod identity;
pub mod limit;
pub mod mail;
pub mod oidc;
pub mod push;
pub mod secret;
pub mod strava;

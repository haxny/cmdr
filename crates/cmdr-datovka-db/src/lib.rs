// The lint set this crate is held to lives in the workspace root's
// `[workspace.lints]`, opted into by `Cargo.toml`'s `lints.workspace = true`.
// `unused_crate_dependencies` can't go with them: it's judged per compilation
// unit, so it belongs on the lib alone. `missing_docs` and `unreachable_pub` are
// this crate's own contract, as in every crate whose surface is capped.
#![warn(unused_crate_dependencies)]
#![warn(unreachable_pub)]
#![deny(missing_docs)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_methods,
        reason = "tests list their own scratch folder on the local disk"
    )
)]

//! Reads a desktop Datovka (CZ.NIC) message database into the folders of a
//! read-only tree: one folder per message, holding what the `.zfo` reader
//! (`cmdr-zfo`) makes of the signed message stored in the row. Volume-free: a path
//! in, `(name, bytes)` entries out; the archive backend (`cmdr-archive`) turns them
//! into a browsable tree.
//!
//! STRICTLY read-only: the database opens read-only and immutable, so SQLite
//! creates no journal, no `-wal`, and no `-shm` next to the user's file. Nothing
//! here verifies a signature, and the stored `is_verified` column is never shown.
//!
//! Why the shapes, the schema evidence, and the limits: `DETAILS.md`.

// We dev-depend on ourselves so the `testing` feature is on for dev targets and
// off for the lib (see `Cargo.toml`); that makes `cmdr_datovka_db` an extern crate of
// its own test target, which `unused_crate_dependencies` reports.
#[cfg(test)]
use cmdr_datovka_db as _;

mod error;
mod fallback;
mod folder;
mod list;
mod open;
mod schema;
mod text;
mod time;

/// Builders for SYNTHETIC Datovka databases, for this crate's tests and the
/// archive backend's.
#[cfg(any(test, feature = "testing"))]
pub mod test_fixtures;

#[cfg(test)]
#[path = "db_test.rs"]
mod db_test;

pub use cmdr_zfo::{Limits, ZfoEntry};
pub use error::DbError;
pub use list::{MessageHead, MessageList};
pub use open::{DatovkaDb, has_unfinished_journal, is_message_database, looks_like_sqlite};

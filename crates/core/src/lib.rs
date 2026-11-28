//! The Messenger domain's typed vocabulary and operation contracts.
//!
//! Runtime adapters supply Memory and Emission; this library speaks no text
//! unless its consumer explicitly enables the `datom` feature.

// The generated Operation names its schemas as crates: `messenger::Subject`,
// `meta_signal::Setting`. One crate holds them all, so each schema's crate
// name is this crate's root, and the root re-exports what the name must reach.
extern crate self as messenger;
extern crate self as meta_signal;

#[path = "generated/messenger.rs"]
mod vocabulary;
pub use vocabulary::*;
#[path = "generated/emission.rs"]
pub mod emission;
/// The hearing listener's one datom. Tentative: it is the hearing
/// translator's, typed here beside the vocabulary it names.
#[path = "generated/hearing-command.rs"]
pub mod hearing_command;
#[path = "generated/memory.rs"]
pub mod memory;
#[path = "generated/meta-signal.rs"]
pub mod meta_signal_schema;
pub use meta_signal_schema::Setting;
#[path = "generated/operation.rs"]
pub mod operation;
#[path = "generated/signal.rs"]
pub mod signal;

pub mod operations;
pub mod translation;

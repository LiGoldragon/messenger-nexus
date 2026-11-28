//! The communication translator that calls Matrix Commander.
//!
//! One run of the one-shot command takes the lock over the Place's state, reads
//! one datom, runs one operation on the file Memory and the Commander, and
//! prints the typed answer. No daemon holds anything between two runs.

pub mod commander;
pub mod flow_client;
pub mod lock;
pub mod memory;
pub mod one_shot;
pub mod state;
pub mod time_limit;

pub use commander::{Argument, Commander, CommanderCall};
pub use flow_client::FlowClient;
pub use lock::StateLock;
pub use memory::FileMemory;
pub use one_shot::{Answer, Command, Fault, OneShot};
pub use state::StateDirectory;
pub use time_limit::{SUBPROCESS_TIME_LIMIT, TimeLimit};

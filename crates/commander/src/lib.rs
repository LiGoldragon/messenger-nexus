//! The communication translator that calls Matrix Commander.
//!
//! One run of the one-shot command reads one datom, the Place paired with the
//! Signal input, takes the lock over the State of that Place, runs one operation on the file Memory and the Commander, and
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
pub use one_shot::{Admitting, Answer, Command, Fault, OneShot, Placed};
pub use state::StateDirectory;
pub use time_limit::{SUBPROCESS_TIME_LIMIT, TimeLimit};

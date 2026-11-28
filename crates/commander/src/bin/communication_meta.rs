//! `communication-meta <state dir> '<meta Signal datom>'`: the one-shot command
//! of the meta Signal.

use std::process::ExitCode;

use communication_commander::Command;

fn main() -> ExitCode {
    Command::Meta.run(std::env::args_os().skip(1))
}

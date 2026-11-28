//! `communication '{ <Place> <Signal input> }'`: the one-shot command.

use std::process::ExitCode;

use communication_commander::Command;

fn main() -> ExitCode {
    Command::Ordinary.run(std::env::args_os().skip(1))
}

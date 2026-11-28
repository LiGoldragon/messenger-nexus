//! `communication-meta <state dir> '<meta Signal datom>'`: the one-shot command
//! of the meta Signal.

use std::process::ExitCode;

use communication_commander::{OneShot, one_shot::Answer};

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let [state, datom] = arguments.as_slice() else {
        eprintln!("usage: communication-meta <state dir> '<meta Signal datom>'");
        return ExitCode::from(2);
    };
    let Some(datom) = datom.to_str() else {
        eprintln!("the datom is not UTF-8");
        return ExitCode::from(2);
    };
    match OneShot::new(state).meta(datom) {
        Ok(Answer { text, refused }) => {
            println!("{text}");
            ExitCode::from(u8::from(refused))
        }
        Err(fault) => {
            eprintln!("{fault}");
            ExitCode::from(2)
        }
    }
}

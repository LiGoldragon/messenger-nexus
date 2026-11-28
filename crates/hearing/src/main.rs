//! `communication-hearing login <state> <homeserver URL> <passphrase entry>`
//! `communication-hearing listen <state> <room alias> [--once]`

use std::{path::PathBuf, process::ExitCode};

use communication_hearing::{listen::listen, login::login, secret::SecretEntry, stop::Stop};

const USAGE: &str = "usage:
  communication-hearing login <state> <homeserver URL> <passphrase entry>
  communication-hearing listen <state> <room alias> [--once]";

fn run(arguments: Vec<String>) -> Result<(), Stop> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(Stop::failed)?;
    match arguments.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["login", state, homeserver, entry] => {
            runtime.block_on(login(&PathBuf::from(state), homeserver, &SecretEntry::new(*entry)))
        }
        ["listen", state, alias] => runtime.block_on(listen(&PathBuf::from(state), alias, false)),
        ["listen", state, alias, "--once"] => {
            runtime.block_on(listen(&PathBuf::from(state), alias, true))
        }
        _ => Err(Stop::Usage(USAGE.to_owned())),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(stop) => {
            eprintln!("communication-hearing: {stop}");
            ExitCode::from(stop.exit_code())
        }
    }
}

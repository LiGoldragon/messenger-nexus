//! `communication-hearing '<HearingCommand datom>'`: one datom, a variant per
//! subcommand and a field per argument.
//!
//! ```text
//! communication-hearing 'Login.{ <Place> «<homeserver URL>» «<passphrase entry>» }'
//! communication-hearing 'ListenOnce.{ <Place> «<room alias>» }'
//! communication-hearing 'ListenOn.{ <Place> «<room alias>» }'
//! ```

use std::{path::PathBuf, process::ExitCode};

use communication_commander::OneShot;
use communication_hearing::{
    listen::{Listening, listen},
    login::login,
    secret::SecretEntry,
    stop::Stop,
};
use messenger_core::{Place, hearing_command::HearingCommand};

const USAGE: &str = "usage:
  communication-hearing 'Login.{ <Place> «<homeserver URL>» «<passphrase entry>» }'
  communication-hearing 'ListenOnce.{ <Place> «<room alias>» }'
  communication-hearing 'ListenOn.{ <Place> «<room alias>» }'";

/// The State of the Place: the directory the hearing device and the Memory are in.
fn state(place: &Place) -> PathBuf {
    PathBuf::from(&place.state_path.0)
}

fn run(arguments: Vec<String>) -> Result<(), Stop> {
    let [datom] = arguments.as_slice() else {
        return Err(Stop::Usage(USAGE.to_owned()));
    };
    let command = OneShot::read::<HearingCommand>(datom)
        .map_err(|fault| Stop::Usage(format!("{fault}\n{USAGE}")))?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(Stop::failed)?;
    match command {
        HearingCommand::Login(login_data) => runtime.block_on(login(
            &state(&login_data.place),
            &login_data.homeserver.0,
            &SecretEntry::new(login_data.passphrase_entry.0),
        )),
        HearingCommand::ListenOnce(listening) => runtime.block_on(listen(
            &state(&listening.place),
            &listening.room_id.0,
            Listening::Once,
        )),
        HearingCommand::ListenOn(listening) => runtime.block_on(listen(
            &state(&listening.place),
            &listening.room_id.0,
            Listening::On,
        )),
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

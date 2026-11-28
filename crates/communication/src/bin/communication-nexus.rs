//! Provisional: this process stands where the paired translator and the
//! nexus-serving will stand. It holds the Communication organism and answers
//! datom text over a Unix socket, so that a shell can ask it an Open and a
//! Show before those exist.
//!
//! One argument, one datom of two positions, the Place then the seed:
//! `{ { PlaceName Runtime State } { Memory ReceptorBound EmissionBound } }`.
//! Each connection is one outside sender: it writes one line holding a
//! `signal::Input` in datom text and reads one line holding the `Output`.
//! The translator is made on the Place's State, where the sending device's
//! credentials and store, and the lock over them, are found, and is given
//! at start beside the seed, with the probes.

use std::path::PathBuf;
use std::process::ExitCode;

use communication::Translator;
use communication::matrix::Memory;
use communication::organism::{Handle, Organism, Probes, Seed, Translators};
use communication::signal::Input;
use datom_codec::{Actualizing, Budget, Datomizable, Potential};
use organic_runtime::Bound;
use protos::{Compactable, Protosizable, ReaderBudget};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::signal::unix::{SignalKind, signal};

/// Where the process lives: its name, the directory of its socket, the
/// directory of its state.
#[derive(Debug, Clone, PartialEq, Eq, datom_codec::Datomizable, datom_codec::Composing)]
struct Place {
    place_name: String,
    runtime: String,
    state: String,
}

/// The seed as text: the memory, then the two bounds as integers.
#[derive(Debug, Clone, PartialEq, Eq, datom_codec::Datomizable, datom_codec::Composing)]
struct SeedText {
    memory: Memory,
    receptor_bound: i64,
    emission_bound: i64,
}

/// The one argument: the Place, then the seed.
#[derive(Debug, Clone, PartialEq, Eq, datom_codec::Datomizable, datom_codec::Composing)]
struct Invocation {
    place: Place,
    seed: SeedText,
}

impl SeedText {
    fn into_seed(self) -> Result<Seed, organic_runtime::Refusal> {
        Ok(Seed {
            memory: self.memory,
            bound: Bound::new(self.receptor_bound)?,
            emission: Bound::new(self.emission_bound)?,
        })
    }
}

/// The largest line a connection may send.
const LINE_LIMIT: u64 = 1 << 20;

fn budget() -> Budget {
    Budget {
        remaining: 1 << 20,
        reader: ReaderBudget::try_from(1 << 20).expect("a reader budget"),
        depth: 0,
        maximum_depth: 4_096,
    }
}

fn text_of<T: Datomizable>(value: &T) -> String {
    value.datomize(Vec::new()).protosize().compact()
}

/// One outside sender: reads a line, asks, answers a line, closes.
async fn serve(stream: UnixStream, handle: Handle) {
    let (read, mut write) = stream.into_split();
    let mut line = String::new();
    let mut reader = BufReader::new(tokio::io::AsyncReadExt::take(read, LINE_LIMIT));
    let answer = match reader.read_line(&mut line).await {
        Ok(_) => match Potential::<Input>::from(line.trim_end()).actualize(&mut budget()) {
            Ok(input) => match handle.ask(input).await {
                Ok(output) => text_of(&output),
                Err(_) => "Dead".to_owned(),
            },
            Err(error) => text_of(&error),
        },
        Err(error) => format!("Unreadable.«{error}»"),
    };
    let _ = write.write_all(format!("{answer}\n").as_bytes()).await;
    let _ = write.shutdown().await;
}

async fn run(invocation: Invocation) -> Result<(), String> {
    let Invocation { place, seed } = invocation;
    let seed = seed
        .into_seed()
        .map_err(|refusal| format!("the seed's bound is refused: {refusal:?}"))?;
    let runtime = PathBuf::from(&place.runtime);
    std::fs::create_dir_all(&runtime).map_err(|error| format!("{}: {error}", place.runtime))?;
    let socket = runtime.join("communication.sock");
    let _ = std::fs::remove_file(&socket);
    let listener =
        UnixListener::bind(&socket).map_err(|error| format!("{}: {error}", socket.display()))?;
    let mut terminate = signal(SignalKind::terminate()).map_err(|error| error.to_string())?;
    let mut interrupt = signal(SignalKind::interrupt()).map_err(|error| error.to_string())?;
    let translators = Translators {
        emission: Translator::new(&place.state),
    };
    // An ordinary build gives no probe; built with trace, its record is read
    // by nobody.
    let probes = Probes {
        #[cfg(feature = "trace")]
        trace: organic_runtime::trace::Record::default().trace(),
    };
    let (handle, life) = Organism::start(seed, translators, probes);
    loop {
        tokio::select! {
            _ = terminate.recv() => break,
            _ = interrupt.recv() => break,
            accepted = listener.accept() => {
                if let Ok((stream, _)) = accepted {
                    tokio::spawn(serve(stream, handle.clone()));
                }
            }
        }
    }
    let death = life.stop().await;
    let _ = std::fs::remove_file(&socket);
    eprintln!("{}: stopped, {death:?}", place.place_name);
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let (Some(argument), None) = (arguments.next(), arguments.next()) else {
        eprintln!(
            "usage: communication-nexus '{{ {{ PlaceName Runtime State }} {{ Memory Integer Integer }} }}'"
        );
        return ExitCode::from(2);
    };
    let invocation = match Potential::<Invocation>::from(argument.as_str()).actualize(&mut budget())
    {
        Ok(invocation) => invocation,
        Err(error) => {
            eprintln!("the argument is unreadable: {}", text_of(&error));
            return ExitCode::from(2);
        }
    };
    match run(invocation).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

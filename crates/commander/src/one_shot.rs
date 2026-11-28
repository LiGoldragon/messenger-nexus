//! The one-shot command: one datom in, one operation, one datom out.
//!
//! `communication <state dir> '<Signal datom>'` and
//! `communication-meta <state dir> '<meta Signal datom>'` each take the lock
//! over the state, decode the datom, run one operation on the file Memory and
//! the Commander, and print the typed answer. Nothing runs between two calls.

use std::{
    ffi::OsString,
    future::Future,
    path::PathBuf,
    pin::pin,
    process::ExitCode,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
};

use datom_codec::{Actualizing, Budget, Composing, Datomizable, Path, Potential};
use messenger_core::{
    meta_signal_schema::{Input as MetaInput, Output as MetaOutput},
    operation::{Operation, Outcome},
    operations::{Attempting, Messenger},
    signal::{Input, Output},
    translation::Unanswerable,
};
use protos::{Protosizable, ReaderBudget, Textualizable};

use crate::{commander::Commander, lock::StateLock, memory::FileMemory, state::StateDirectory};

/// Why a call ended before any answer: its datom did not read, the state could
/// not be locked, or the operation's outcome does not answer this Signal.
#[derive(Debug)]
pub enum Fault {
    Datom(String),
    State(String),
    Unanswerable(Box<Unanswerable>),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Datom(words) => write!(formatter, "the datom did not read: {words}"),
            Self::State(words) => write!(formatter, "the state could not be used: {words}"),
            Self::Unanswerable(unanswerable) => {
                write!(formatter, "the outcome answers no such Signal: {:?}", unanswerable.0)
            }
        }
    }
}

impl std::error::Error for Fault {}

/// The typed answer as datom text, and whether it refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub refused: bool,
}

/// A Signal output that may refuse: the one-shot command ends non-zero then.
pub trait Refusable {
    fn is_refusal(&self) -> bool;
}

impl Refusable for Output {
    fn is_refusal(&self) -> bool {
        matches!(self, Self::Refused(_))
    }
}

impl Refusable for MetaOutput {
    fn is_refusal(&self) -> bool {
        matches!(self, Self::Refused(_))
    }
}

/// Wakes the thread that waits on a future.
struct Parked(Thread);

impl Wake for Parked {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Runs a future to its end on the calling thread. The Commander's calls
/// block, so its futures end at their first poll.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(Parked(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => thread::park(),
        }
    }
}

/// The nodes and bytes a datom may spend in reading.
const READING_LIMIT: u32 = 1_000_000;

pub struct OneShot {
    state: StateDirectory,
}

impl OneShot {
    pub fn new(state: impl Into<PathBuf>) -> Self {
        Self {
            state: StateDirectory::new(state),
        }
    }

    pub fn state(&self) -> &StateDirectory {
        &self.state
    }

    pub fn read<Signal: Composing>(text: &str) -> Result<Signal, Fault> {
        let mut budget = Budget {
            remaining: i64::from(READING_LIMIT),
            reader: ReaderBudget::try_from(READING_LIMIT as usize)
                .map_err(|error| Fault::Datom(format!("{error:?}")))?,
            depth: 0,
            maximum_depth: 4_096,
        };
        Potential::<Signal>::from(text)
            .actualize(&mut budget)
            .map_err(|error| Fault::Datom(format!("{error:?}")))
    }

    pub fn write<Signal: Datomizable>(signal: &Signal) -> String {
        signal.datomize(Path::new()).protosize().textualize()
    }

    /// One call: decode, lock, run, answer. The lock is held from before the
    /// memory is recalled until the operation, with its last write and
    /// Matrix Commander call, has ended.
    fn run<Request, Answering>(&self, text: &str) -> Result<Answer, Fault>
    where
        Request: Composing + Into<Operation>,
        Answering: TryFrom<Outcome, Error = Unanswerable> + Datomizable + Refusable,
    {
        let request = Self::read::<Request>(text)?;
        self.run_typed::<Request, Answering>(request)
    }

    /// The same call for a Signal input already typed: no text is read.
    fn run_typed<Request, Answering>(&self, request: Request) -> Result<Answer, Fault>
    where
        Request: Into<Operation>,
        Answering: TryFrom<Outcome, Error = Unanswerable> + Datomizable + Refusable,
    {
        let operation: Operation = request.into();
        let lock = StateLock::acquire(&self.state)
            .map_err(|error| Fault::State(format!("locking: {error}")))?;
        let mut messenger = Messenger {
            memory: FileMemory::new(self.state.memory_path()),
            emission: Commander::new(&self.state, &lock),
        };
        let outcome = block_on(messenger.attempt(operation));
        drop(messenger);
        drop(lock);
        let answer = Answering::try_from(outcome).map_err(|unanswerable| Fault::Unanswerable(Box::new(unanswerable)))?;
        Ok(Answer {
            text: Self::write(&answer),
            refused: answer.is_refusal(),
        })
    }

    /// A call of the ordinary Signal with a typed input, as a listener makes it.
    pub fn ordinary_input(&self, input: Input) -> Result<Answer, Fault> {
        self.run_typed::<Input, Output>(input)
    }

    /// A call of the ordinary Signal, `communication`.
    pub fn ordinary(&self, text: &str) -> Result<Answer, Fault> {
        self.run::<Input, Output>(text)
    }

    /// A call of the meta Signal, `communication-meta`.
    pub fn meta(&self, text: &str) -> Result<Answer, Fault> {
        self.run::<MetaInput, MetaOutput>(text)
    }
}

/// A one-shot command: the Signal it answers. Each binary is one of these run
/// on its arguments, so the command a person runs and the one a test runs are
/// the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// `communication <state dir> '<Signal datom>'`
    Ordinary,
    /// `communication-meta <state dir> '<meta Signal datom>'`
    Meta,
}

impl Command {
    fn usage(self) -> &'static str {
        match self {
            Self::Ordinary => "usage: communication <state dir> '<Signal datom>'",
            Self::Meta => "usage: communication-meta <state dir> '<meta Signal datom>'",
        }
    }

    /// One call from the arguments after the program's name: the answer
    /// printed, ending 0, or 1 where it refuses; 2 where no answer was reached.
    pub fn run(self, arguments: impl IntoIterator<Item = OsString>) -> ExitCode {
        let arguments: Vec<OsString> = arguments.into_iter().collect();
        let [state, datom] = arguments.as_slice() else {
            eprintln!("{}", self.usage());
            return ExitCode::from(2);
        };
        let Some(datom) = datom.to_str() else {
            eprintln!("the datom is not UTF-8");
            return ExitCode::from(2);
        };
        let one_shot = OneShot::new(state);
        let answered = match self {
            Self::Ordinary => one_shot.ordinary(datom),
            Self::Meta => one_shot.meta(datom),
        };
        match answered {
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
}

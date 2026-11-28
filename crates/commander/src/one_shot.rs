//! The one-shot command: one datom in, one operation, one datom out.
//!
//! `communication '<OneShotInput datom>'` and
//! `communication-meta '<meta OneShotInput datom>'` each decode the one datom,
//! which pairs the Place with the Signal input, take the lock over the State
//! of that Place, run one operation on the file Memory and the Commander, and
//! print the typed answer. Nothing runs between two calls.
//!
//! The paired input is the one-shot's while no Nexus runs; it falls away when a
//! running Nexus is started with its Place and its CLI takes the input alone.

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
    Place,
    memory::{Admitted, Hearing, Since},
    meta_signal_schema::{
        Input as MetaInput, OneShotInput as MetaOneShotInput, Output as MetaOutput,
    },
    operation::{Operation, Outcome},
    operations::{Attempting, Messenger, Remembering},
    signal::{Input, OneShotInput, Output},
    translation::Unanswerable,
};
use protos::{Protosizable, ReaderBudget, Textualizable};

use crate::{commander::Commander, lock::StateLock, memory::FileMemory, state::StateDirectory};

/// Why a call ended before any answer: its datom did not read, the state could
/// not be locked, the memory could not be read or written, or the operation's
/// outcome does not answer this Signal.
#[derive(Debug)]
pub enum Fault {
    Datom(String),
    State(String),
    Memory(String),
    Unanswerable(Box<Unanswerable>),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Datom(words) => write!(formatter, "the datom did not read: {words}"),
            Self::State(words) => write!(formatter, "the state could not be used: {words}"),
            Self::Memory(words) => write!(formatter, "the memory could not be used: {words}"),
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

/// What became of an event the hearing translator admits: the Memory had it
/// already, so nothing ran, or the operation ran and answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admitting {
    AlreadyAdmitted,
    Answered(Answer),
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

/// A one-shot datom: the Place it runs in, paired with the Signal input.
pub trait Placed {
    type Input: Into<Operation>;
    fn into_parts(self) -> (Place, Self::Input);
}

impl Placed for OneShotInput {
    type Input = Input;
    fn into_parts(self) -> (Place, Input) {
        (self.place, self.input)
    }
}

impl Placed for MetaOneShotInput {
    type Input = MetaInput;
    fn into_parts(self) -> (Place, MetaInput) {
        (self.place, self.input)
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

/// The translator in one Place: the State it locks and remembers in.
pub struct OneShot {
    state: StateDirectory,
}

impl OneShot {
    pub fn new(state: impl Into<PathBuf>) -> Self {
        Self {
            state: StateDirectory::new(state),
        }
    }

    /// The translator in the State of a Place.
    pub fn placed(place: &Place) -> Self {
        Self {
            state: StateDirectory::from(place),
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

    /// One call from its one datom: decode the Place and the input, then run
    /// the input in that Place.
    fn run<Call, Answering>(text: &str) -> Result<Answer, Fault>
    where
        Call: Composing + Placed,
        Answering: TryFrom<Outcome, Error = Unanswerable> + Datomizable + Refusable,
    {
        let (place, input) = Self::read::<Call>(text)?.into_parts();
        Self::placed(&place).run_typed::<Call::Input, Answering>(input)
    }

    /// One call of a Signal input already typed: lock, run, answer. The lock is
    /// held from before the memory is recalled until the operation, with its
    /// last write and Matrix Commander call, has ended.
    fn run_typed<Request, Answering>(&self, request: Request) -> Result<Answer, Fault>
    where
        Request: Into<Operation>,
        Answering: TryFrom<Outcome, Error = Unanswerable> + Datomizable + Refusable,
    {
        let lock = self.lock()?;
        self.run_locked::<Request, Answering>(&lock, request)
    }

    fn lock(&self) -> Result<StateLock, Fault> {
        StateLock::acquire(&self.state).map_err(|error| Fault::State(format!("locking: {error}")))
    }

    fn memory(&self) -> FileMemory {
        FileMemory::new(self.state.memory_path())
    }

    /// The call under a lock the caller holds.
    fn run_locked<Request, Answering>(&self, lock: &StateLock, request: Request) -> Result<Answer, Fault>
    where
        Request: Into<Operation>,
        Answering: TryFrom<Outcome, Error = Unanswerable> + Datomizable + Refusable,
    {
        let operation: Operation = request.into();
        let mut messenger = Messenger {
            memory: self.memory(),
            emission: Commander::new(lock),
        };
        let outcome = block_on(messenger.attempt(operation));
        let answer = Answering::try_from(outcome).map_err(|unanswerable| Fault::Unanswerable(Box::new(unanswerable)))?;
        Ok(Answer {
            text: Self::write(&answer),
            refused: answer.is_refusal(),
        })
    }

    /// What the Memory holds of hearing: the time from which it hears and
    /// every event already admitted.
    pub fn hearing(&self) -> Result<Hearing, Fault> {
        let _lock = self.lock()?;
        self.memory()
            .recall()
            .map(|state| state.hearing)
            .map_err(|refusal| Fault::Memory(format!("{refusal:?}")))
    }

    /// Remembers the time from which the Nexus hears: the hearing device's login.
    pub fn begin_hearing(&self, since: Since) -> Result<(), Fault> {
        self.remember_hearing(|hearing| hearing.since_option = Some(since))
    }

    /// Changes what is remembered of hearing, under the state lock: the
    /// Memory is recalled, changed and replaced whole.
    pub fn remember_hearing(&self, change: impl FnOnce(&mut Hearing)) -> Result<(), Fault> {
        let _lock = self.lock()?;
        let mut memory = self.memory();
        let mut state = memory.recall().map_err(|refusal| Fault::Memory(format!("{refusal:?}")))?;
        change(&mut state.hearing);
        memory.replace(state).map_err(|refusal| Fault::Memory(format!("{refusal:?}")))
    }

    /// An event the hearing translator admits, run once: under one lock, an
    /// event the Memory has already admitted runs nothing; any other runs its
    /// input, and is remembered as admitted once the operation accepted it.
    pub fn admit(&self, admitted: Admitted, input: Input) -> Result<Admitting, Fault> {
        let lock = self.lock()?;
        let mut memory = self.memory();
        let already = memory
            .recall()
            .map_err(|refusal| Fault::Memory(format!("{refusal:?}")))?
            .hearing
            .admitted_vector
            .contains(&admitted);
        if already {
            return Ok(Admitting::AlreadyAdmitted);
        }
        let answer = self.run_locked::<Input, Output>(&lock, input)?;
        if !answer.refused {
            let mut state = memory.recall().map_err(|refusal| Fault::Memory(format!("{refusal:?}")))?;
            state.hearing.admitted_vector.push(admitted);
            memory.replace(state).map_err(|refusal| Fault::Memory(format!("{refusal:?}")))?;
        }
        Ok(Admitting::Answered(answer))
    }

    /// A call of the ordinary Signal with a typed input, as a listener makes it.
    pub fn ordinary_input(&self, input: Input) -> Result<Answer, Fault> {
        self.run_typed::<Input, Output>(input)
    }

    /// A call of the meta Signal with a typed input.
    pub fn meta_input(&self, input: MetaInput) -> Result<Answer, Fault> {
        self.run_typed::<MetaInput, MetaOutput>(input)
    }

    /// A call of the ordinary Signal, `communication`: one `OneShotInput` datom.
    pub fn ordinary(text: &str) -> Result<Answer, Fault> {
        Self::run::<OneShotInput, Output>(text)
    }

    /// A call of the meta Signal, `communication-meta`: one meta
    /// `OneShotInput` datom.
    pub fn meta(text: &str) -> Result<Answer, Fault> {
        Self::run::<MetaOneShotInput, MetaOutput>(text)
    }
}

/// A one-shot command: the Signal it answers. Each binary is one of these run
/// on its arguments, so the command a person runs and the one a test runs are
/// the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// `communication '<OneShotInput datom>'`
    Ordinary,
    /// `communication-meta '<meta OneShotInput datom>'`
    Meta,
}

impl Command {
    fn usage(self) -> &'static str {
        match self {
            Self::Ordinary => "usage: communication '{ <Place> <Signal input> }'",
            Self::Meta => "usage: communication-meta '{ <Place> <meta Signal input> }'",
        }
    }

    /// One call from the arguments after the program's name: the answer
    /// printed, ending 0, or 1 where it refuses; 2 where no answer was reached.
    pub fn run(self, arguments: impl IntoIterator<Item = OsString>) -> ExitCode {
        let arguments: Vec<OsString> = arguments.into_iter().collect();
        let [datom] = arguments.as_slice() else {
            eprintln!("{}", self.usage());
            return ExitCode::from(2);
        };
        let Some(datom) = datom.to_str() else {
            eprintln!("the datom is not UTF-8");
            return ExitCode::from(2);
        };
        let answered = match self {
            Self::Ordinary => OneShot::ordinary(datom),
            Self::Meta => OneShot::meta(datom),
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

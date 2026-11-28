# Messenger Nexus research prototype

An isolated implementation of MessengerNexus.2: a Matrix room, one thread
per subject, with each thread owned by the flow that opened it. Room-level
messages go to the configured Communicator.

## Contract

The six schemas under `crates/core/ethos/` describe Library
(`messenger.ethos`), ordinary Signal (`signal.ethos`), meta Signal
(`meta-signal.ethos`), Operation, Memory and Emission. They build on the
design at `/home/li/primary/flows/1e2133/proposals/messenger-nexus-2.md`.
The Rust under `crates/core/src/generated/` is generated from them by Ethos
Zero 30.1.0 alone; the flake's `ethos-generated` check fails where it is
not what Ethos Zero generates.

The ordinary Signal takes `Open.{ Address Subject Content }`,
`Say.{ ThreadId Content }`, `Heard.{ Option<ThreadId> Content }` and
`Unread`, and answers `Opened.ThreadId`, `Said`, `HeardAccepted`,
`UnreadAccepted` or `Refused.Refusal`. Open takes an explicit opener
Address, a tentative stand-in for process-derived caller identity. The meta
Signal takes `Configure.Setting` and `Observe`, and answers `Configured`,
`Observed.Configuration` or `Refused.Reason`. A Setting sets one value of
the Configuration: `Homeserver`, `RoomId`, `LivingUserId`, `CommanderPath`,
`Communicator.Address` or `FlowClientPath`.

A `Channel.{ Homeserver RoomId CommanderPath }` is what the room is reached
through: the one configured part an emission to the room carries.
`CommanderPath` (a tentative name) is the path of the Matrix Commander
executable. Open and Say post text or an image (`Image.FilePath`): an image
is uploaded encrypted, then posted as an `m.image` event, at the root or in
the thread. A Heard image is refused.

The one-notice rule: an `Unread` (a message that could not be decrypted)
posts one room-level notice; every further `Unread` is withheld, answered
`UnreadAccepted` with no post, until a message has next been Heard; after
that, an `Unread` posts again.

## Crates

`messenger-core` (`crates/core`) is the transport-independent library: the
generated vocabulary, the capability traits (Memory as `Remembering`,
Emission as `Emitting`) and the operation bodies in `operations.rs`, and
the Signal translation in `translation.rs`. Its `datom` feature adds the
datom codec to every generated type.

`communication-commander` (`crates/commander`) is the communication
translator that sends through Matrix Commander. Its two binaries are
one-shot commands: one datom in, one operation, one datom out, and nothing
runs between two calls.

```sh
communication <state> '<Signal datom>'
communication-meta <state> '<meta Signal datom>'

communication-meta "$STATE" 'Configure.Communicator.{ Psyche core Fable }'
communication "$STATE" 'Open.{ { Mind core Sol } «The reset rule» Text.«Reset.2 is published.» }'
```

Each prints the answer as a datom and ends 0, or 1 where it refuses;
a datom that does not read, or a state that cannot be used, ends 2.

The state directory a command is given is the Place, laid out so:

```text
<state>/lock                       the one lock over everything below
<state>/memory                     the file Memory: thread records, configuration, notice
<state>/sending/credentials.json   the sending device's credentials
<state>/sending/store              the sending device's crypto store
```

The lock is an exclusive `flock(2)` on `<state>/lock`, taken before the
memory is recalled and held until the last write and the Matrix Commander
call have ended; a second caller waits. The memory is the rkyv archive of
the generated `State`, rewritten whole through a rename. Each post is one
Matrix Commander call with `-c <state>/sending/credentials.json` and
`-s <state>/sending/store`; a heard message is delivered by one run of the
Flow client at `FlowClientPath`, a `MiddleAbrupt.Living` Send to the
thread's owner or, outside every thread, to the Communicator.

## Tests and checks

The tests live apart, in
[messenger-nexus-tests](https://github.com/LiGoldragon/messenger-nexus-tests),
pinned to a commit of this repository. Here, `nix flake check` (or
`nix-fast-build` over `.#checks`) builds and lints each crate and runs the
checks the build base gives (`cargo-nix`, `crate-versions`,
`crate-features`) and `ethos-generated`.

## Hearing

Sending works through Matrix Commander. Hearing, which receives decrypted
room messages and forms `Heard` and `Unread`, is being built on matrix-sdk
on its own branch.

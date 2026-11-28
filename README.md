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
`Unread.EventId`, and answers `Opened.ThreadId`, `Said.EventId`,
`HeardAccepted`, `UnreadAccepted` or `Refused.Refusal`. Every post the
Commander makes returns its event id: an opened thread is named by its
root's, `Said` carries the post's in the thread, and the room-level notice's
stays with the operation's outcome (`Announced.EventId`). Open takes an explicit opener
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

A call that ended before its outcome was seen, and may have posted, fails
`Unobserved`: the commander was killed by a signal, its end could not be
awaited, or it ended with status 0 and printed no event id. The one-shot
answers it typed, `Refused.MatrixFailure.Unobserved`. Matrix Commander prints
an event id only once its post is made, so a printed event id is the post's
however the call then ended: posted, with that id.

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
<state>/hearing/                   the hearing device's files: see below
```

The state directory is made mode 700 and the lock and memory files 600,
whatever the umask: the memory holds thread subjects, addresses and the
configuration, and what a commander is told passes through the lock file.

The lock is an exclusive `flock(2)` on `<state>/lock`, taken before the
memory is recalled and held until the last write and the Matrix Commander
call have ended; a second caller waits. Matrix Commander is given the locked
file as its standard input, so it holds the lock to its own end even where
its caller is killed. The memory is the rkyv archive of the generated
`State`, rewritten whole through a rename. Each post is one Matrix Commander
call with `--credentials=<state>/sending/credentials.json` and
`--store=<state>/sending/store`, every value joined to its option by `=`.
The words of a post, at the root or in a thread, go to it as a Matrix JSON
event on standard input (`--event=-`), never on its command line, where any
local user could read them; the Flow client takes its one datom as its
argument, so a heard message's words are on the Flow client's command line
for its run. A heard message is delivered by one run of the Flow client at
`FlowClientPath`, a `MiddleAbrupt.Living` Send to the thread's owner or,
outside every thread, to the Communicator.

The configured `RoomId` is the room's alias, such as
`#athena-communication-nexus:matrix.org`: Matrix Commander cannot address a
room version 12 room id, so the commander posts to the alias, and the
hearing listener checks that the alias it is given and the configured
`RoomId` are the same room.

### The time limit

Every subprocess run under the state lock, each Matrix Commander call and
each Flow client run, has a time limit, `SUBPROCESS_TIME_LIMIT` in
`crates/commander/src/time_limit.rs`: 120 seconds. Past it the child is
killed and awaited, so the lock, which the commander holds through its
standard input, is let go only once the child is gone. A killed call may
have made its post or its Send: a commander is reported
`MatrixFailure.Unobserved`, a Flow client `FlowFailure.Signalled`. The limit
is a named constant for now; it is configuration to come, carried in the
emission like `CommanderPath`. A killed child's own children are not
killed with it; Matrix Commander and the Flow client start none.

### The Flow edge

The edge to the flows is still text. The Flow client's reply on status 0 is
read by its heads: `SendAccepted.{ RequestId Cursor State }` with a state in
which the message goes on toward its recipient (`Queued`, `Attempting`,
`Retryable`, `Uncertain`, `Delivered`, `Read`, `Archived`) is `Delivered`;
`SendRefused`, `Failed`, or an accepted Send in state `Failed` or
`Withdrawn`, is `Undelivered.FlowFailure.Refused` with the reply; any other
reply, an empty one among them, is `Undelivered.FlowFailure.Unrecognised`
with what came back, never taken as delivered. A client that exits non-zero
is `Exited`, one a signal ended (the time limit among them) is `Signalled`,
one that did not start is `Unstarted`.

### Departures, pending Fable's mr54 build

This prototype departs from the Nexus design in two ways, kept until the
mr54 build replaces them:

- The operation core and its translator run in one process: the one-shot
  command, and the hearing listener calling it in-process, build the core's
  `Messenger` over the file Memory and the Commander. The design has the
  translator a program beside the core. This is the prototype's only.
- The translator keeps files in the Place: the sending device's credentials
  and store under `<state>/sending`, and the hearing device's session,
  login time, seen, pending and undecrypted events and store under
  `<state>/hearing`. The design has the translator keep nothing.

## Tests and checks

The tests live apart, in
[messenger-nexus-tests](https://github.com/LiGoldragon/messenger-nexus-tests),
pinned to a commit of this repository. Here, `nix flake check` (or
`nix-fast-build` over `.#checks`) builds and lints each crate and runs the
checks the build base gives (`cargo-nix`, `crate-versions`,
`crate-features`) and `ethos-generated`.

## The hearing listener

`crates/hearing` (package `communication-hearing`) is the hearing side of the
Communication Nexus, merged on research/d69736: a matrix-sdk 0.19.1 device
named "Communication Nexus hearing" that turns what it hears in one room into
the core's Signal inputs `Heard` and `Unread`. It is built apart: excluded
from the workspace, with its own `Cargo.lock` and `Cargo.nix`, and a flake
package of its own, `nix build .#communication-hearing`, that uses the build
base's toolchain and crate overrides but none of its crate sets, feature sets
or checks. matrix-sdk and all it brings are in that crate alone; the core's
checks do not see them.

```sh
communication-hearing login <state> <homeserver URL> <passphrase entry>
communication-hearing listen <state> <room alias> [--once]
```

Its files are under `<state>/hearing`, the directory mode 700 and each file
600:

```text
<state>/hearing/session.json   the homeserver, the passphrase entry's name and the session
<state>/hearing/since          the unix milliseconds of the login
<state>/hearing/seen           the event ids already admitted, one line per id and kind
<state>/hearing/pending        the events heard and not yet accepted: id and time only
<state>/hearing/undecrypted    the encrypted events admitted as Unread, ciphertext only,
                               kept until their key arrives
<state>/hearing/reached        the newest event time processed, where a backfill stops
<state>/hearing/store          the sqlite store, encrypted by the passphrase
<state>/hearing/sso-url        the SSO URL, while a login waits for its redirect
```

`login` is the legacy SSO login. It opens no browser: it writes the SSO URL to
`<state>/hearing/sso-url` and waits for the redirect on the sdk's local
server. The sqlite store is encrypted with a passphrase the program reads by
running `gopass show -o <passphrase entry>`; the entry's name is kept in
`session.json`, the passphrase is never printed. `login` refuses where a
session or a store stands. It writes the login time, then the session last;
where either is not written, the new device is logged out again and the
store and session removed.

`listen` refuses to start without a configured `LivingUserId` and without a
configured `RoomId`, and where the alias it is given names another room than
the configured `RoomId`. It hears only the living: each `m.room.message` of
that room from the configured `LivingUserId`, with the thread root from an
`m.thread` relation, and each event from the living it cannot decrypt as
`Unread` with the event id; every other sender is skipped. An encrypted
reaction or edit it cannot decrypt is skipped too: its relation is in the
clear. Each event is written to `pending` as soon as its sync returns, then
run through the core operation in this process by the commander crate's
`OneShot::ordinary_input`, under the state lock, oldest first. It leaves
`pending` once the operation accepted it (its `seen` line written) or refused
it for good; any other refusal keeps it, and it is tried again. A limited
sync is read back from the homeserver's history; an Unread is tried again
with the keys held later, and heard once it decrypts. SIGINT and SIGTERM are
answered at the boundary of a sync and of an event. `--once` is one sync,
then exit, ending 1 where events are left waiting.

Nothing older than the login is heard (a new device's first sync carries the
room's history); edits and images are skipped for now. It logs event ids and
outcomes to standard error, never bodies, and a refusal by its kind alone,
without the words a Flow client or Matrix Commander gave back.

Cross-signing is never created and recovery is never set up: see the module
documentation of `crates/hearing/src/lib.rs` for the places where the library
may stop and ask. The run ends with status 3 and a plain message if a
homeserver answers with interactive authentication.

Its tests are in `crates/hearing/tests` and need no network. matrix-sdk's
sqlite store links the system `libsqlite3`, so they run in the dev shell with
sqlite on the library path:
`cd crates/hearing && cargo test`.

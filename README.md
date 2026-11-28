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
`Communicator.Address`, `FlowClientPath`, `CredentialsPath` or `StorePath`.

A `Place.{ PlaceName RuntimePath StatePath }` is where a Nexus is: a Nexus
starts with one datom, its Place.

A `Channel.{ Homeserver RoomId CommanderPath CredentialsPath StorePath }` is
what the room is reached through: the configured part an emission to the
room carries. `CommanderPath` (a tentative name) is the path of the Matrix
Commander executable; `CredentialsPath` and `StorePath` are the sending
device's credentials file and crypto store. They are kept in the
Configuration, in the Memory, and reach the translator inside the emission;
the translator keeps none of them. They may point under the State of the
Place. Open and Say post text or an image (`Image.FilePath`): an image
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

While no Nexus runs, the one datom pairs the Place with the input: a
`OneShotInput.{ Place Input }` of the Signal, or of the meta Signal. The type
is the one-shot's own; it falls away when a running Nexus is started with
its Place and its CLI takes the input alone.

```sh
communication '{ <Place> <Signal input> }'
communication-meta '{ <Place> <meta Signal input> }'

PLACE='{ «communication» «/run/user/1000/communication» «/home/li/.local/state/communication» }'
communication-meta "{ $PLACE Configure.Communicator.{ Psyche core Fable } }"
communication-meta "{ $PLACE Configure.CredentialsPath.«/home/li/.local/state/communication/sending/credentials.json» }"
communication-meta "{ $PLACE Configure.StorePath.«/home/li/.local/state/communication/sending/store» }"
communication "{ $PLACE Open.{ { Mind core Sol } «The reset rule» Text.«Reset.2 is published.» } }"
```

Each prints the answer as a datom and ends 0, or 1 where it refuses;
a datom that does not read, or a state that cannot be used, ends 2.

What the translator keeps in the State of the Place (its `StatePath`) is:

```text
<state>/lock      the one lock over the memory and every Matrix Commander call
<state>/memory    the file Memory: thread records, configuration, notice, hearing
<state>/hearing/  the hearing device's files: see below
```

The `RuntimePath` and `PlaceName` are not yet read by the one-shot. The
sending device's credentials and store are at the configured
`CredentialsPath` and `StorePath`: those files belong to Matrix Commander, as
a repository belongs to git, and the translator keeps nothing of them; they
may lie under the State, as `<state>/sending/credentials.json` and
`<state>/sending/store` did before.

The state directory is made mode 700 and the lock and memory files 600,
whatever the umask: the memory holds thread subjects, addresses and the
configuration, and what a commander is told passes through the lock file.

The lock is an exclusive `flock(2)` on `<state>/lock`, taken before the
memory is recalled and held until the last write and the Matrix Commander
call have ended; a second caller waits. Matrix Commander is given the locked
file as its standard input, so it holds the lock to its own end even where
its caller is killed. The memory is the rkyv archive of the generated
`State`, rewritten whole through a rename; a memory written before the
Configuration carried `CredentialsPath` and `StorePath` and the State its
`Hearing` does not decode, and is configured anew. Each post is one Matrix
Commander call with `--credentials=<CredentialsPath>` and
`--store=<StorePath>` from the channel, every value joined to its option by
`=`. The words of a post, at the root or in a thread, go to it as a Matrix
JSON event on standard input (`--event=-`), never on its command line, where
any local user could read them; the Flow client takes its one datom as its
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

The edge is signal-flow's (0.70.0) both ways. The argument is its `Input`,
a `Send` whose `MiddleAbrupt.Living.{ Context Verbatim }` carries what the
words were about (the thread's subject, or `«outside any thread»`) and his
words exactly as the room gave them, written compact on one line by the
datom codec; the reply the client prints on status 0 is decoded as its
`Output`. An ongoing `SendAccepted` is `Delivered`; `SendRefused`, `Failed`
or an ended `SendAccepted` (`Failed`, `Withdrawn`) is
`Undelivered.FlowFailure.Refused` with the reply; a reply that does not
decode, or is no Send reply, an empty one among them, is
`Undelivered.FlowFailure.Unrecognised` with what came back, never taken as
delivered. A client that exits non-zero is `Exited`, one a signal ended (the
time limit among them) is `Signalled`, one that did not start is
`Unstarted`.

### Departures

This prototype departs from the Nexus design in two ways:

- The operation core and its translator run in one process: the one-shot
  command, and the hearing listener calling it in-process, build the core's
  `Messenger` over the file Memory and the Commander. The design has the
  translator a program beside the core. Ruling (c) accepts this for the
  prototype only.
- The hearing listener keeps three files of its own under `<state>/hearing`:
  the events pending, the undecrypted events and how far it reached (see
  below). By ruling (b) they are what the Nexus remembers of hearing and
  belong in the Memory, beside `since` and the events admitted, which are
  there already; they are files until that move is made.

## Rulings

Rulings mr54 of the Psyche seat (Fable), unreviewed by the living; where a
ruling of that seat goes against vision:nexus:1, the vision holds. They
replace the earlier ruling (nzvu (a)) that the translator keeps the sending
device's credentials and store, found in its Place.

- (a) One datom. A Nexus starts with one datom, its Place, typed as
  `Place.{ PlaceName RuntimePath StatePath }`. While no Nexus runs, the
  one-shot takes one datom pairing the Place with the input
  (`OneShotInput`, a type of its own that falls away when a running Nexus is
  started with its Place and its CLI takes the input alone); the same for
  `communication-meta`. The hearing CLI likewise takes one datom, a variant
  per subcommand and a field per argument; listening once and listening on
  are two variants, not a boolean.
- (b) The translator keeps nothing of its own. The credentials path and the
  store path are in the Configuration (Settings `CredentialsPath` and
  `StorePath`), kept in the Memory, and reach the translator inside the
  emission (`Channel`), as homeserver, room and the commander path do; they
  may point under the State of the Place. The files at those paths
  (credentials, crypto store, session) belong to the Matrix client program,
  as a repository belongs to git. `since` and `seen` are what the Nexus
  remembers of hearing: they live in the Memory alone.
- (c) Core and translator in one process: accepted for the prototype only.
  This is a departure from the line that the translator is a program beside
  the core: here the one-shot runs the core's operation and the translator's
  Memory and Emission in one process, and the hearing listener runs them in
  its own.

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

It takes one datom, a `HearingCommand` (`crates/core/ethos/hearing-command.ethos`,
tentative): a variant per subcommand and a field per argument, the Place
first. Listening once and listening on are two variants.

```sh
communication-hearing 'Login.{ <Place> «<homeserver URL>» «<passphrase entry>» }'
communication-hearing 'ListenOnce.{ <Place> «<room alias>» }'
communication-hearing 'ListenOn.{ <Place> «<room alias>» }'
```

`<state>` below is the `StatePath` of the Place. The hearing device's files
are under `<state>/hearing`, the directory mode 700 and each file 600:

```text
<state>/hearing/session.json   the homeserver, the passphrase entry's name and the session
<state>/hearing/store          the sqlite store, encrypted by the passphrase
<state>/hearing/sso-url        the SSO URL, while a login waits for its redirect
<state>/hearing/pending        the events heard and not yet accepted: id and time only
<state>/hearing/undecrypted    the encrypted events admitted as Unread, ciphertext only,
                               kept until their key arrives
<state>/hearing/reached        the newest event time processed, where a backfill stops
```

The session and the store are the Matrix client's. The login's time and the
events admitted are remembered in the Memory
(`Hearing.{ Option<Since> Vector<Admitted> }`, an admission `Heard`, `Unread`
or `Gap`); `pending`, `undecrypted` and `reached` are still files (see the
departures above).

`Login` is the legacy SSO login. It opens no browser: it writes the SSO URL to
`<state>/hearing/sso-url` and waits for the redirect on the sdk's local
server. The sqlite store is encrypted with a passphrase the program reads by
running `gopass show -o <passphrase entry>`; the entry's name is kept in
`session.json`, the passphrase is never printed. `Login` refuses where a
session or a store stands. It remembers the login time in the Memory, then
writes the session last; where either is not written, the new device is
logged out again and the store and session removed.

`ListenOnce` and `ListenOn` refuse to start without a login time in the
Memory, without a configured `LivingUserId` and without a configured
`RoomId`, and where the alias given names another room than the configured
`RoomId`. They hear only the living: each `m.room.message` of that room from
the configured `LivingUserId`, with the thread root from an `m.thread`
relation, and each event from the living the device cannot decrypt as
`Unread` with the event id; every other sender is skipped. An encrypted
reaction or edit it cannot decrypt is skipped too: its relation is in the
clear. Each event is written to `pending` as soon as its sync returns, then
run through the core operation in this process by the commander crate's
`OneShot::admit`, under the state lock, oldest first: whether the Memory has
admitted the event already is asked, the input run, and the admission
remembered, under the one lock of that call. It leaves `pending` once the
operation accepted it or refused it for good; any other refusal keeps it, and
it is tried again. A limited sync is read back from the homeserver's history,
down to an event already admitted, pending or older than `reached`; where it
reaches none, a `Gap` is admitted, an Unread before the oldest event read. An
Unread is tried again with the keys held later, and heard once it decrypts.
SIGINT and SIGTERM are answered at the boundary of a sync and of an event.
`ListenOnce` is one sync, then exit, ending 1 where events are left waiting.
Tentative: the hearing translator writes its part of the Memory itself,
beside the core's operations, in the one process of ruling (c).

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

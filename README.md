# Messenger Nexus research prototype

An isolated implementation of MessengerNexus.2: a Matrix room, one thread
per subject, with each thread owned by the flow that opened it. Room-level
messages go to the configured Communicator. Matrix SDK event handlers receive
messages; a server-held sync connection supplies events.

## Contract checkpoint

The six schemas under `crates/core/ethos/` describe Library, ordinary and
meta Signal, Operation, Memory, and Emission. They build on the design at
`/home/li/primary/flows/1e2133/proposals/messenger-nexus-2.md`.
All six pass `Check` and `Generate` with published Ethos Zero 30.1.0.
Generated Rust is committed under `crates/core/src/generated/`.
Generation alone does not prove Rust compilation. `operations.rs` declares
the runtime capability contracts before their implementations.

Psyche core Opus filled the research contract in request `zs5u`: Open takes
an explicit opener Address as a tentative prototype stand-in. The
translator filters the configured room/user and deduplicates Matrix event
identities before forming Heard. Memory keeps thread records and meta
configuration. A separate typed Deliver emission calls the Flow CLI until
a typed Flow edge exists. Text works first; images follow later.

Request `4gtr` additionally rules SDK failures as a tentative typed enum;
only the Flow subprocess has a native exit status. Configuration is set one
value at a time and observed as a snapshot followed by changes.

## Research boundaries

The intended transport is matrix-sdk 0.19.1 with E2EE and a persistent
SQLite crypto store. Its published crate declares Rust 1.96 as its minimum.
The prototype uses throwaway accounts and an isolated room. No living
account, room, credentials, or device verification is used.

The first Cargo member is `messenger-core`, a transport-independent library
with generated vocabulary, trait-first contracts, and hand-written operation
bodies. The operation bodies have been parsed/formatted but not compiled. A lock,
Cargo.nix, build-base feature/version registration, Rust compilation,
runtime adapters, clients and tests remain to be completed.

An isolated, ready-built Synapse 1.164.2 fixture was set up in private
scratch space: two throwaway users joined one encrypted room, encryption
state was confirmed, and the server shut down cleanly. Zero messages were
sent. This proves fixture setup, not SDK E2EE or thread delivery. Live
fixture state and credentials are not repository content.

## The hearing listener

`crates/hearing` (package `communication-hearing`) is the hearing side of the
Communication Nexus: a matrix-sdk 0.19.1 device named "Communication Nexus
hearing" that turns what it hears in one room into the core's Signal inputs
`Heard` and `Unread`. It is built apart: excluded from the workspace, with its
own `Cargo.lock` and `Cargo.nix`, and a flake package of its own,
`nix build .#communication-hearing`, that uses the build base's toolchain and
crate overrides but none of its crate sets, feature sets or checks. matrix-sdk
and all it brings are in that crate alone; the core's checks do not see them.

```sh
communication-hearing login <state> <homeserver URL> <passphrase entry>
communication-hearing listen <state> <room alias> [--once]
```

`login` is the legacy SSO login. It opens no browser: it writes the SSO URL to
`<state>/hearing/sso-url` (mode 600) and waits for the redirect on the sdk's
local server. The sqlite store at `<state>/hearing/store` is encrypted with a
passphrase the program reads by running `gopass show -o <passphrase entry>`;
the entry's name is kept in `session.json`, the passphrase is never printed.
`login` refuses where a session or a store stands.

`listen` restores the session, resolves the alias, and syncs (`--once`: one
sync, then exit). It hears each `m.room.message` of that room from a sender
other than its own user, with the thread root from an `m.thread` relation,
and each event it cannot decrypt as `Unread` with the event id; each is run
through the core operation in this process by the commander crate's
`OneShot::ordinary_input`, under the state lock. Nothing older than the login
is heard (a new device's first sync carries the room's history), edits and
images are skipped for now, and an event admitted is remembered in
`<state>/hearing/seen`, one line per event id and kind, only once the operation
accepted it. It logs event ids and outcomes to standard error, never bodies.

Cross-signing is never created and recovery is never set up: see the module
documentation of `crates/hearing/src/lib.rs` for the places where the library
may stop and ask. The run ends with status 3 and a plain message if a
homeserver answers with interactive authentication.

The unit tests need no network. matrix-sdk's sqlite store links the system
`libsqlite3`, so they run in the dev shell with sqlite on the library path:
`cd crates/hearing && cargo test`.

# Messenger Nexus research prototype

An isolated implementation of MessengerNexus.2: a Matrix room, one thread
per subject, with each thread owned by the flow that opened it. Room-level
messages go to the configured Communicator. Matrix SDK event handlers receive
messages; a server-held sync connection supplies events.

## Contract checkpoint

The contract, `messenger-core`, and the Commander that runs Matrix
Commander, `communication-commander`, live on branch `research/d69736`, where
the six schemas and their generated Rust are kept and checked. This branch
holds one member, `crates/communication`, the Communication Nexus held as an
organism, and takes both crates by git at one revision, so the contract has
one source in the graph.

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

An isolated, ready-built Synapse 1.164.2 fixture was set up in private
scratch space: two throwaway users joined one encrypted room, encryption
state was confirmed, and the server shut down cleanly. Zero messages were
sent. This proves fixture setup, not SDK E2EE or thread delivery. Live
fixture state and credentials are not repository content.

# ADR 0007: No mailbox; stateless wake-up server with sealed tokens

- **Status:** accepted; partly superseded by ADR 0043 (friends' phones may hold sealed mail; firl's servers still hold nothing)
- **Date:** 2026-12-11
- **Consensus-critical:** no

## Context
Sleeping phones need waking; the user wants servers to hold no data.

## Decision
**No store-and-forward mailbox.** A **stateless wake-up server**: phones carry their push token encrypted to the server's key (**sealed token**); senders forward it only when the recipient is unreachable; the server opens it in memory, sends a content-free push and forgets. Members relay messages for each other.

## Alternatives considered
- Mailbox holding ciphertext: messages arrive even if the sender goes offline, but the server holds data.

## Consequences
- Messages wait if nobody who has them is online.
- Firl must host the server (push credentials belong to the publisher).

## Affected modules, flows and docs
- firl-wake-server, firl-ports (WakeSender), flows/receive-and-wake.md

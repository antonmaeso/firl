# ADR 0007: No mailbox; stateless wake-up server with sealed tokens

- **Status:** accepted; **partly superseded** on 2026-12-19 by the mailbox decision (see the update below)
- **Date:** 2026-12-11
- **Consensus-critical:** no

## Update 2026-12-19: mailboxes run by people, not by firl

- **firl's servers still hold no data.** The wake-up server stays stateless and firl runs no mailbox. Nothing in this update changes that.
- **Mailboxes and relays may be run by users** on devices they keep on: a Raspberry Pi, a PC, a Mac, or a phone on a charger. These are a separate standalone app (working name `firl-mailbox`). They hold sealed, padded blobs until the recipient picks them up, and forward encrypted QUIC bytes between phones that can't reach each other directly.
- **Who may leave mail:** the mailbox owner decides, through access tickets they sign, bound to a person's device and not transferable (see the mailbox app spec). Strangers can use a mailbox only with a ticket from its owner.
- The rule "members relay messages for each other" stays. Mail held for someone who isn't online now lives on a user's mailbox as well as with members.
- Detail: ADR 0043 (friend relays and mailboxes) and the mailbox app spec (`/mnt/project-files/scope/mailbox-relay-app-spec.md`, to be moved to the repo as a protocol doc with `docs/protocol/mailbox-interface.md`).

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

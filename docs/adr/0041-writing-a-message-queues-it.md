# ADR 0041: Writing a message keeps it on the phone; it's sent in the background

- **Status:** proposed
- **Date:** 2026-12-14
- **Consensus-critical:** no

## Context
Sending caught up with the chat first (ADR 0028, K21), then posted. With
someone out of reach that took a whole timeout per person, the Send button
stayed busy, and a message written just before the app was closed was lost:
it only existed in the screen's text field. Once posted, a message already
reached people later (pokes retried, K36), but nothing showed that it hadn't.

## Decision
- **Writing a message only saves it**, in a new `unsent` table on this phone
  (SQLCipher, like everything else), and returns at once, also offline.
- **The driver sends unsent messages in the order written**, each group caught
  up with first, as before (ADR 0028). Each message leaves `unsent` in the same
  batch that saves it as a message: it's sent once, never twice, never lost.
  A restart picks them up again.
- **One the rules refuse** (e.g. the writer was removed meanwhile) stays,
  marked refused, until the owner removes it. Any other error keeps it for
  the next try, with back-off.
- **Nothing new goes over the wire**: the protocol and records don't change.
- **The app shows how far one's own message got by colour** (navy, maroon and
  gold theme): gold while no other phone has it (waiting to send, or everyone
  away), maroon with a gold edge when only some phones have it, plain maroon
  once all have it, paper with a red edge when it was refused. Tapping one's
  own message lists whose phones have it and whose don't yet (PR #52's
  delivery marks, per person). It never says who read it.

## Alternatives considered
- **Queue in the app (Kotlin):** lost when Android stops the app, and iPhone
  would need its own copy.
- **Post first, catch up after:** a removal not heard of yet would get the new
  key (K21). Not allowed.

## Consequences
- Good: Send never waits; nothing written is lost; a message's colour says
  whether it has left the phone and reached the others.
- Bad / costs: the text sits unencrypted for the group (but inside the
  encrypted database) until sent, as received messages already do once
  decrypted. A message refused later needs a tap to remove.
- Follow-up: the chats list still previews the last *sent* message (K45).

## Affected modules, flows and docs
- Modules: `firl-node` (`unsent`, `Driver::queue`, `Driver::send_queued`), `firl-ffi` (`send`, `discard_unsent`, `Message.unsent`, `Delivery.have/waiting`), `:domain`, `:designsystem` (`BubbleTone`), `:feature-chat`, `:testing`
- Flows: `docs/architecture/flows/send-message.md`
- Protocol docs: none (no change).

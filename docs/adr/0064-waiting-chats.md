# ADR 0064: A chat whose members' phones don't answer waits and is made later

- **Status:** accepted
- **Date:** 2026-12-16
- **Consensus-critical:** no

## Context
A chat with two or more others needs a MetCert for every two of them (the
all-pairs rule). For two members who aren't the creator, only their phones
hold that proof. When neither answers (their apps are closed), making the
chat failed with "X's phone can't be reached right now", and the owner had
to try again by hand later (user report, 2026-12-16: "a chat can only be
created if both phones are open"). A chat with one other person needs no
one else's proof and already worked with their app closed.

## Decision
- `Driver::create_chat` makes the chat as before; when it fails only because
  phones whose proof is needed don't answer (`OutOfReach`), it keeps a
  **waiting chat** (name, members, when) in the store (`waiting_chats`
  table) and returns `Created::Waiting(n)`.
- The driver tries waiting chats again with the retries (`Driver::retry`):
  after 15 s, then at doubling waits up to 2 min while the app runs; the
  background catch-up (`Driver::catch_up`, every 15 min with the app
  closed) tries all of them. A restarted phone tries them at once.
- A try is a whole new `create_group`: proofs are asked for again and the
  rules check everything again. Nothing is skipped, relaxed or remembered
  from a failed try. Once made it is delivered like any new chat.
- If an answering phone shows that two of them never met, or a member is
  no longer a contact, the waiting chat stops and keeps the reason until
  the owner removes it. The owner can cancel one any time.
- The app lists waiting chats (id `waiting-N`) with "Waiting for their
  phones…" and opens them to a page that explains and offers Cancel; once
  made, the page moves on to the chat.

## Alternatives considered
- **Make the group without the missing proofs and add them later:** breaks
  the all-pairs rule (never weaken a validation check).
- **Make it with the members who are reachable, add the rest later:** a
  different chat from the one asked for, and still needs the same proofs.
- **Ask the members' phones to keep their proofs with every contact
  beforehand:** shares who met whom more widely than needed (ADR 0018);
  may be revisited with friend-relay mail (ADR 0043).

## Consequences
- Good: starting a chat never fails just because phones are closed; no
  protocol or rule change.
- Bad / costs: with all the others' apps fully closed, the chat is made
  only when the creator's background turn overlaps with one of theirs
  (both run about every 15 minutes) until wake-ups exist (K100/K101).
- Follow-up work: wake the members' phones when a waiting chat is tried
  (with K101).

## Affected modules, flows and docs
- Modules: `firl-node` (`waiting_chat`, `driver`, `persist`, `watch`),
  `firl-ffi` (`Chat.waiting`, `made_chat`, `leave_chat` cancels),
  `:domain`, `:feature-chat`, `:testing`, `:app`.
- Flows: `docs/architecture/flows/group-membership-change.md`
- Protocol docs: none (nothing new on the wire).

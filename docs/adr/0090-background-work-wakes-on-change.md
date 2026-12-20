# ADR 0090: The core's background work sleeps until something changes or comes due

- **Status:** proposed (number may change)
- **Date:** 2026-12-17
- **Consensus-critical:** no

## Context
ADR 0035 left the app's core looking for changes twice a second, running
its network work (`Driver::step`, `Driver::retry`) every 2 s, and
decrypting a whole chat again whenever anything in it changed (K39). That
keeps a phone's CPU waking up all the time while the app runs, for
nothing most of the time. The fix needs no protocol or rule change: only
when `firl-node` and `firl-ffi` do their work.

## Decision
1. **A change signal.** `Driver` has a `Signal` (`Driver::changes`): a
   counter with the wakers waiting on it, runtime-free. It is told when
   the node is let go after a change was saved (`Node::revision`, counted
   in `commit`) or the meeting on the screen changed (`NodeGuard`, what
   `Driver::node` now returns), when a contact pokes or fetches
   (`Inbound::answer`), and when something is left to `Driver::retry` (a
   poke or sync that failed: nothing is saved then). Reads, and rounds of
   work that find nothing new, never tell it.
2. **Due times instead of a timer.** `Driver::step_due` (pokes waiting:
   now; acknowledgements: when owed, `Node::tick_due`; pairwise messages
   still waiting for someone: every 30 s) and `Driver::retry_due` (each
   contact's backoff, unsent messages after an error, waiting chats) say
   when there is work without news; `None` means nothing until a change.
3. **`firl-ffi` sleeps.** Each background loop runs, waits at least 2 s
   (so work due again at once can't spin), then sleeps until the signal
   moves or its due time comes. It waits for a change since before the
   round, so one made meanwhile isn't missed. The event watcher sleeps until the signal
   moves, then waits 250 ms so a sync storing messages one by one is
   reported in one go. The directory loop (60 s) and the start-up catch-up
   are unchanged.
4. **Decrypted texts are kept in memory** (`opened.rs`), by group, author
   and number, with a keyed hash of the ciphertext they came from. Locked
   messages aren't kept, so they're tried again once a key arrives.
   `messages`, `summary`, `mark_read` and the watcher decrypt each message
   once per start.

## Alternatives considered
- **Keep the decrypted texts in the database** (K39's first idea): would
  survive restarts, but puts every message's text in a second place on
  disk, and needs a schema change and deletion rules (leaving a group,
  removing a contact). Memory is enough to stop the repeated work; one
  decryption per message per start is cheap.
- **Longer timers** (e.g. every 30 s): simpler, but news arrives late and
  the CPU still wakes for nothing.
- **A tokio `Notify` in `firl-node`:** would tie the driver to tokio, which
  `firl-node` only pulls in with `host`; the `Signal` is a few lines.

## Consequences
- Good: an idle app does no work at all until a contact pokes, the user
  does something, or a retry comes due; news is acted on at once instead of
  up to 2 s later; opening a long chat after a change decrypts only what is
  new.
- Bad / costs: every saved change wakes the watcher (cheap: it decrypts
  nothing new). Decrypted texts sit in memory while the app runs (they were
  already on screen). The battery effect isn't measured yet (K190).
- Follow-up: measure battery on phones (K190); run each poker's work as its
  own task (K38).

## Affected modules, flows and docs
- Modules: `firl-node` (`driver`, `node`, `unread`, `opened`), `firl-ffi`
  (`FirlNode::start`).
- Flows: none change shape (`docs/architecture/flows/` describe messages
  between phones, not when a phone wakes).
- Docs: `docs/known-issues.md` (K39 closed, K190), ADR 0035 consequence.

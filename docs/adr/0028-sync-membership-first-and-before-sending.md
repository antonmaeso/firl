# ADR 0028: Sync fetches membership changes first, and phones sync before sending

- **Status:** proposed (for the user's review in the 1.8 sync v2 PR)
- **Date:** 2026-12-12
- **Consensus-critical:** yes (sync protocol message); no change to the group rules

## Context
Roadmap 1.8 (sync v2) asks for "revocations first". Known issue K21: a
member who hasn't yet learned of a removal still encrypts for the removed
person, because their phone seals with the members it knows of. The planner
(ADR 0018) only knew message *numbers*, so it fetched membership changes and
chat in whatever order the ranges fell, and nothing made a phone catch up
before it sealed a message.

## Decision
- **The sync summary names membership changes.** `Response::Summary` now
  carries a `Summary { have, membership }`: `have` is the version vector as
  before; `membership` gives, for each author, the number of their latest
  held message that can change membership or keys (any body but `Chat` and
  `Seen`; `firl_rules::Group::membership_heads`).
- **The planner fetches up to those first.** For each summary it returns
  first the ranges from what this phone has up to each author's membership
  head, then the rest. A removal (and the author's earlier messages it
  depends on) therefore arrives before later chat, even if a sync is cut
  short. First-responder assignment is unchanged.
- **Sync before sending.** Before sealing a chat message, the phone syncs the
  group with every member it can reach, so the readers it seals for reflect
  every change those members know of.
- The protocol version stays 1 (nothing has shipped yet). The group rules
  and the records are unchanged.

## Alternatives considered
- **Mark each message's kind in the version vector** (a list of numbers per
  author): more precise, but grows with history; the head is enough because
  an author's messages are fetched as one range.
- **Fetch the causal closure of each membership change**: needs `deps` the
  asking phone doesn't have yet; the head ordering gets most of the benefit
  with no extra round trips.
- **Refuse to send while a sync is overdue**: left to the app (Phase 3): it
  trades availability for a window that is already short.

## Consequences
- Good: K21's window shrinks to "no reachable member knows of the removal
  yet", which no protocol without a server can close. Removals land before
  chat in interrupted syncs.
- Bad / costs: the summary reveals to other *members* which of an author's
  messages are membership changes (they learn that anyway on fetching).
  Sending waits for a sync with reachable members.
- Follow-up work: the app may warn or hold a message when no member has been
  reachable for a long time (K21, narrowed).

## Affected modules, flows and docs
- Modules: `firl-engine` (`sync::Summary`, `Planner::on_summary`),
  `firl-rules` (`membership_heads`, a query), `firl-prototype` (simulator
  syncs before `send`)
- Flows: `docs/architecture/flows/sync-catch-up.md`, `send-message.md`
- Protocol docs: none yet (sync requests aren't framed records; they get
  their wire form with the transport in Phase 2)

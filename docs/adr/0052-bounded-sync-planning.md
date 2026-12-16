# ADR 0052: The sync planner plans a bounded window per summary

- **Status:** accepted (the user accepted the Gate 1 review's
  recommendations, K47 among them, 2026-12-14)
- **Date:** 2026-12-15
- **Consensus-critical:** yes (the sync protocol in `firl-engine`); no wire
  or rule change

## Context
K47 (found while writing the `sync` fuzz target, roadmap 1.11):
`Planner::on_summary` listed every missing message number one by one. A
contact whose sealed sync reply (ADR 0030) claims 2^60 messages from an
author made the asking phone loop and fill its memory. The fuzz target
skipped such summaries (`PLAN_LIMIT`, 100,000) to stay usable.

## Decision
- **One summary plans a bounded window.** For each author, at most
  `PLAN_AHEAD_PER_AUTHOR` (2,000) messages beyond what the phone holds; at
  most `PLAN_PER_SUMMARY` (20,000) messages in all, however many authors
  the summary names. Membership changes first within the window
  (ADR 0028), first responder first (ADR 0018), as before.
- **Ask again later, in the same sync.** The planner keeps the summaries
  and moves "what I hold" forward as messages arrive in order. When every
  member was asked and every fetch answered, `firl-node` calls
  `Planner::next_window`, which plans the next window from the summaries of
  peers that haven't failed. It returns nothing once no claim can be
  planned, which ends the sync.
- **A liar's claim ends with the liar.** A peer that doesn't deliver what it
  was asked for fails (`on_peer_failed`); its part moves to the next phone
  that claimed it, if any, and its summary is skipped from then on. So time
  and memory grow with messages that really arrive, never with a claim.
- Numbers near `u64::MAX` are handled without overflow.
- The fuzz target's `PLAN_LIMIT` is gone: it plans any summary.

Nothing on the wire changes (`Summary`, `Request::Fetch` are the same) and
the rules don't change: the same messages arrive, in windows. Protocol
version stays **1**: nothing has shipped (the user's rule, as in ADR 0021,
0022, 0027).

## Alternatives considered
- **Plan with ranges instead of single numbers:** removes the cost of a
  claim in the planner, but `on_peer_failed` and the bookkeeping of what
  arrived would need range arithmetic everywhere; and the fetches still go
  out one range at a time. Windows keep the planner simple and bound it.
- **Refuse a summary that claims more than N beyond what is held:** an
  honest phone far behind (a long trip) would then never catch up from that
  peer.
- **Cap per summary without later windows:** honest long catch-ups would
  wait for the next sync (15 minutes, ADR 0041) per window.

## Consequences
- Good: a hacked contact can't make a phone loop or fill its memory through
  a summary; the fuzz target covers every summary.
- Bad / costs: a phone more than 2,000 messages behind on one author fetches
  them in several windows within one sync (one round of fetches each).
- Follow-up work: the simulator (`firl-prototype`) still uses one window per
  sync (honest runs never reach the limits); it moves onto `firl-node` in
  Phase 2 (K10/K35).

## Affected modules, flows and docs
- Modules: `firl-engine` (`Planner`, `PLAN_AHEAD_PER_AUTHOR`,
  `PLAN_PER_SUMMARY`, `next_window`), `firl-node` (`SyncRun::next_request`),
  `core/fuzz` (`sync` target).
- Flows: `docs/architecture/flows/sync-catch-up.md`
- Protocol docs: none (no wire change).

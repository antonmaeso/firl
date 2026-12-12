# Known issues (to resolve later)

Issues found while building that are deliberately left for later. Each has
where it came from, why it's acceptable for now, and when it should be fixed.
Remove an entry (in the same change) once it's resolved. 🔒 = security.

| # | Issue | Found in | Why it can wait | Resolve by |
|---|---|---|---|---|
| K1 🔒 | **Withheld `Seen` keeps an add unsettled.** A member colluding with a revoker can withhold their acknowledgement, so a later stale-`deps` revocation can still void the add (and the newcomer's history). A long-offline phone has the same effect, honestly. | 1.4, ADR 0022 | Needs a colluding member *and* a party to the revoked meeting/approval; finality already blocks the lone attacker. | Phase 1 review / 1.10 property tests; options: count acks from a majority, or time-bound once most members acked |
| K2 🔒 | **Self-claimed times.** `sent_at` and record `created_at` are the author's claim. A completing voter could backdate their vote so older votes still count as live (votes live 7 days); a guardian end could be backdated. | 1.4 | Votes still need a real majority of members; backdating only stretches the 7-day window. | Before Gate 1: require `sent_at` ≥ the `sent_at` of everything it depends on, and judge vote liveness against that |
| K3 | **Full replay on every insert** (O(n²) over a group's life), all in memory. | 1.4 | Fine for the simulator and small groups. | 1.7 (storage): snapshots or incremental replay giving identical results (property-tested against full replay) |
| K4 🔒 | **`pending` is unbounded.** Correctly signed messages waiting for dependencies are kept without a limit. | 1.4 | Sync only fetches from members; strangers can't enter the log. | 1.8 (sync v2) in `firl-engine`: cap per author / per group |
| K5 | **A loser of a race (or a removed member) can't learn it.** Other phones deny them sync; their own phone still thinks they're in. | 1.4 | Safe (they can't read or write); only UX. | 1.8: a signed "you're not a member as of …" reply, shown by the app |
| K6 | **Racing adds of people who did meet: the later one is void** (neither Add carries the newcomers' mutual MetCert); the adder must add again. | 1.4, ADR 0022 | Safe (never admits strangers); rare. | App (Phase 3): retry automatically after sync when an own Add turned void with `HaveNotMet` between two newcomers |
| K7 | **Cut-off replay is bounded** (8 rounds, then every cut-off found is kept). In theory this could cut off more than strictly needed in a pathological history. | 1.4 | Deterministic either way, so phones still agree; never seen in tests. | 1.10: property tests at 10,000+ runs; prove a fixed point or adjust |
| K8 | **Revocations posted by non-members still count** against concurrent adds (the record is authentic even if its message is void). | 1.4 | Conservative (makes adds harder, never easier). | Phase 1 review: decide whether only applied revocation messages should count |
| K9 | **Every membership change costs one `Seen` per member**, and they shift message numbers. | 1.4, ADR 0022 | Adds are rare; messages are tiny. | 1.6/1.8: piggyback acks on the next chat message when one is sent soon |
| K10 | **Prototype-only helpers** (`Replica::forge`, `Sim::post_held`, phones' `held` revocations) stand in for the engine. | 1.4 | `firl-prototype` is a test bed. | When `firl-engine` / `firl-sim` replace the prototype (1.8/1.9) |
| K11 | **Tooling not run locally:** `cargo deny`, `cargo audit`, `cargo llvm-cov` aren't installed here, so coverage thresholds (consensus ≥ 90%) aren't measured. | 1.1–1.4 | CI runs `cargo deny`/`audit`. | Install locally, or check CI coverage before Gate 1 |
| K12 | **PLAN.md §4 "lower hash wins" wording** was made precise (the first in the deterministic order; the hash breaks ties at the same causal depth). | 1.4 | Same answer in the simple two-add case. | User to confirm at the Phase 1 review |

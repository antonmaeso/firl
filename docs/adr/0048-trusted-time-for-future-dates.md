# ADR 0048: A deterministic bound on future dates ("trusted time")

- **Status:** proposed (the user chose K29 (b) at the Gate 1 review,
  2026-12-14; this ADR found a cost that review didn't weigh, so it is
  **not built** until the user decides on it, see "Open question")
- **Date:** 2026-12-15
- **Consensus-critical:** yes

## Context
K29: a message's `sent_at` is the author's claim. ADR 0027 stops dates from
going *back* along causality, and the engine holds back messages dated more
than 5 minutes ahead of the receiving phone's clock (`firl_engine::sync::admit`,
`MAX_AHEAD_SECS`). The rules themselves accept any future date. The Gate 1
review recommended (b), "a deterministic bound in the rules, e.g. relative to
the causal past", because K1 (c) and K16 need dates the rules can trust; the
user accepted it on 2026-12-14.

Where a *later* date gives a message more power:
- `Create` / `Add` are checked at their `sent_at`, so a date past a guardian
  link's `ends_at` treats the child as no longer supervised.
- A friends-signed rotation or revocation counts once `sent_at ≥ effective_at`
  (48 h after its `created_at`).
- A vote dated ahead stays live longer (only that voter's own vote).
- Later, K1 (c) ("final once most members acknowledged *and some time has
  passed*") and K16 (b) would read dates too.

## The problem with a bound relative to the causal past
Nothing in a message's causal past says what time it is *now*. In a group
where nobody wrote for a week, an honest message is correctly dated a week
after everything it had seen. So:
- **"Void if dated more than X after its causal past"** voids honest messages
  after any quiet period longer than X, chat included. Not acceptable.
- **A cap on the time used for time checks** ("trusted time", below) never
  voids chat, but makes time checks *stricter* after a quiet period.
- **Counting the author's own earlier messages** in the anchor bounds
  nothing: a hacked app posts N messages, each X later than the one before.

## Proposed decision (not built)
Each stored message gets a **trusted time**, computed from the log alone and
independent of outcomes (so it belongs with the order and the time floors):

    trusted(M) = min(M.sent_at, anchor(M) + TRUST_AHEAD_SECS)
    anchor(M)  = the latest trusted time of a message in M's causal past
                 written by someone other than M's author, or of the group's
                 own Create (0 if none)
    trusted(Create) = Create.sent_at

with `TRUST_AHEAD_SECS` = 1 hour. Time checks that a later date would loosen
use `trusted(M)` instead of `M.sent_at`: guardian `ends_at` in the policies
(`Context::now` for `Create` / `Add`) and the friends' 48 h wait
(`NotYetEffective`). `sent_at` stays as it is for everything else (the
ADR 0027 floor, vote liveness, the time a phone writes next). The engine's
5-minute hold stays.

Why this shape:
- **Recursive** (built from trusted times, not raw dates): a message dated
  2099 doesn't lift anyone who builds on it past `anchor + 1 h`.
- **Other authors only:** a lone member can't raise their own trusted time.
  Honest phones don't build on a far-future message (the engine's hold), so
  a single dishonest member stays within an hour of the honest members' real
  times. Two colluding members can still raise it by an hour per exchange.
- **Never voids a message for its date alone**: chat always works.

## Open question for the user (why it isn't built)
With trusted time, **after a quiet period of more than an hour, a time check
waits for another member's message**:
- A friends' recovery posted 48 h after it was signed, into a group where
  nobody wrote meanwhile, is judged at "last message + 1 h" and is void
  (`NotYetEffective`); it works once any other member has written after the
  48 h. Today's test `friends_need_to_wait_48_hours` is exactly this case
  (a Create at t = 1, the move at 48 h) and would fail.
- A supervised child whose link ended by date (`ends_at`) can't add or be
  grouped with unapproved people in a quiet group until someone else writes;
  a `Create` has no anchor but itself, so it is judged at its own date.
- An honest phone would have to check a time-sensitive action on a copy
  and hold it until another member writes (or ask them to send a `Seen`).

Social recovery (PLAN.md §15.6b) and guardian end dates (§4) are decided
rules; this makes them slower in quiet groups. The review's recommendation
didn't cover that cost, so per `CLAUDE.md` the work stops here until the user
chooses one of:
1. **Build trusted time as above** and accept that time-sensitive actions in
   quiet groups wait for another member's message (the app shows "waiting for
   someone in the group"; it posts the action once the group's trusted time
   allows it).
2. **A larger `TRUST_AHEAD_SECS`** (e.g. 24 h): fewer waits, but a single
   member can end a guardian link or shorten a friends' wait by up to that
   much.
3. **Keep (a)** (the engine's hold only) and give K1 (c) / K16 (b) their own
   time rule when they are designed (e.g. "the median of the acknowledging
   members' dates"), which doesn't need a general bound.

Protocol version stays **1** whichever is chosen: nothing has shipped (the
user's rule, as in ADR 0021, 0022, 0027).

## Alternatives considered
- **Void messages dated more than X after their causal past:** voids honest
  chat after quiet periods (above).
- **A bound from witnesses (the dates of later messages that saw M):** under
  ADR 0027 every message that saw M is dated at least M's date, so witnesses
  carry no information unless the floor itself changes.
- **The median of the members' latest dates as the anchor:** robust against
  a minority of colluders, but lags behind real time whenever some members
  are quiet, so it waits more often than option 1.

## Consequences
- Good (if built): a single member can't end a guardian link or a friends'
  wait early by dating ahead, on any phone, whatever its clock; K1 (c) and
  K16 (b) get a date they can rely on.
- Bad / costs: the waits above; two colluding members still move it forward
  an hour per exchange.
- Follow-up work: the user's choice; then tests (unit: a far-future `Add`
  judged at the trusted time, a member's own chain not raising it;
  simulator: a recovery in a quiet group; property: trusted times equal in
  every delivery order and never above `sent_at`). Independently, the app
  should warn when the phone's clock is far off (K120).

## Affected modules, flows and docs
- Modules: `firl-rules` (`Derived`, policies' `now`, `authority_rank`),
  `firl-prototype` and `firl-node` (hold a time-sensitive action until the
  trusted time allows it).
- Flows: `docs/architecture/flows/group-membership-change.md`,
  `docs/architecture/flows/recovery-qr.md`
- Protocol docs: `docs/protocol/records.md` (`Message` row).

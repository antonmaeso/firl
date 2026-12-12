# ADR 0029: A sync refusal carries the signed messages that put the requester out

- **Status:** accepted (the user chose this option for K5, 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes (sync protocol message); no change to the group rules

## Context
Known issue K5: a member who was removed, or whose add lost a race, is
denied sync by everyone, but their own phone still thinks they are in. They
can't read or write, so it is safe, but the app can't tell them anything.

## Decision
- `Response::Denied` becomes `Denied { proof }`. A phone refusing someone
  who was ever named in the group (its `Create`, an `Add`, or a move to that
  key; `Group::was_named`) sends `proof`: the messages, per author `1..=n`,
  given by `Group::exit_proof(requester)`. That is the causal past of every
  stored message concerning the requester (written by them, naming them,
  voting on them, revoking something of theirs, moving their key), checked
  by replaying just that part; if that replay still shows them active, the
  whole log. Strangers get an empty proof.
- The refused phone handles the proof with `firl_engine::sync::learn_exit`:
  each message goes through `admit` and `Group::insert` like any received
  message, and the rules decide. If its own copy now shows it out, the app
  says so.
- No new record and no new rule: the proof is ordinary signed group
  messages, so one dishonest member can't fake a removal. The protocol
  version stays 1.

## Alternatives considered
- **A signed "you're not a member as of …" statement** from the refusing
  phone: simpler, but one dishonest member could make someone's app say
  they were removed.
- **Send the whole log**: always enough, but tells a removed member about
  every later membership change (who joined after they left). Used only as
  the fallback when the focused proof isn't enough.

## Consequences
- Good: the removed member (or race loser) learns it from records their own
  phone checks; their copy then agrees with everyone else's.
- Bad / costs: the proof can be large for an old group (it carries the
  history up to the removal, chat ciphertext included); messages the removed
  person can't read stay sealed. The fallback reveals later membership.
- Follow-up work: the app (Phase 3) shows "You're no longer in <group>"
  when `learn_exit` returns `true`.

## Affected modules, flows and docs
- Modules: `firl-engine` (`sync::Response::Denied`, `learn_exit`),
  `firl-rules` (`exit_proof`, `was_named`, queries), `firl-prototype`
  (simulator, `SyncReport::out`)
- Flows: `docs/architecture/flows/sync-catch-up.md`
- Protocol docs: none yet (sync requests aren't framed records)

# ADR 0027: Message times never go back along causality

- **Status:** accepted (the user approved the K2 fix, 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes

## Context
Known issue K2: a message's `sent_at` and its records' `created_at` are
whatever the author claims (ADR 0022). The rules judge times only against
other records' times, never a phone's clock, so every phone agrees, but an
author could date a message before things it had already seen. The clearest
abuse is with votes (ADR 0010): votes live 7 days, and liveness was judged at
the completing vote's own `created_at`. A voter could date their vote back to
when an older vote was still live and so complete a majority with an
expired vote.

## Decision
- **A message can't be dated before anything it had seen.** Each stored
  message has a *time floor*: the latest `sent_at` in its causal past (its
  author's earlier messages and its `deps`, transitively, whatever their
  outcomes). A message with `sent_at` below its floor is **void**
  (`Reject::Backdated`). It is stored and relayed like every void message,
  so every phone still holds the same log. The check runs after the
  membership check, so strangers and removed members keep their own reasons.
- **Votes are judged at their message's time.** A vote counts toward a
  majority with the votes that are live at the completing message's
  `sent_at`, which the rule above keeps honest. A vote record dated *after*
  its own message (`created_at > sent_at`) is void (`Backdated`): it would
  otherwise stay live for longer.
- **Honest phones never send a backdated message.** A phone uses
  `max(own clock, Group::latest_time())` for the next message, and the same
  time for a vote it carries. A phone whose clock is behind therefore still
  sends valid messages.

Protocol version stays **1**: nothing has shipped (as in ADR 0021, 0022).

## Alternatives considered
- **Refuse backdated messages at the door (not stored):** the check needs the
  dependencies, so it could only run on promotion from `pending`; and a phone
  that refused a message would hold a different log than one that had not
  checked yet. Void keeps logs identical.
- **Compare only with direct `deps`:** cheaper, but a message could go back
  before something it saw through a void (backdated) parent. The transitive
  floor costs one pass over the order.
- **Require a vote's `created_at` to equal its message's `sent_at`:**
  stricter than needed; only a vote dated *later* than its post gains
  anything.

## Consequences
- Good: a member can't date a vote, an add checked against guardian end
  dates or any other message back past what they had seen. Backdating can now only reach back to the
  newest message the author had seen, which in an active group is close to
  now.
- Bad / costs: a future-dated message drags honest phones' times forward
  (they must not go back below it). Future-dating was already possible and
  is now tracked as K29.
- Follow-up work: K29 (bound future dates, e.g. hold messages dated well
  ahead of the receiving phone's clock); a convergence property for times in
  1.10.

## Affected modules, flows and docs
- Modules: `firl-rules` (`Group::latest_time`, `Reject::Backdated`, time
  floors in the replay, vote liveness), `firl-prototype` (`Replica::compose`
  and `Sim::vote` use the latest time seen).
- Flows: `docs/architecture/flows/send-message.md`,
  `docs/architecture/flows/group-membership-change.md`
- Protocol docs: `docs/protocol/records.md` (`Message` and `RemovalVote`
  rows). Amends ADR 0022 ("votes still live at the completing vote's
  `created_at`").

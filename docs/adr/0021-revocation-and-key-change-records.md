# ADR 0021: Revocation, key-change and vote records

- **Status:** accepted (approved by the user 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes

## Context
Roadmap 1.3 adds the records behind recovery (ADR 0008), unfriending
(ADR 0005), guardian mode (ADR 0009) and majority-vote removal (ADR 0010):
`KeyRotation`, `KeyRevocation`, `ContactRevocation`, `ApprovalRevocation`,
`GuardianshipEnd`, `RemovalVote`. Their exact fields and self-checks are
consensus-critical. The rules that apply them come in 1.4 and 1.5.

## Decision
- **Records check only themselves** (version, shape, signatures);
  `firl-rules` decides whether they apply in context.
- **Key changes name an `Authority`:** `Device` (the key itself),
  `RecoveryKey(k)`, `Friends([k…])` (≥ 3, strictly sorted, so distinct, with
  one encoding) or `Parent(k)`. The record carries one signature per
  authority key, in order. An authority can't be one of the keys the record
  is about. Whether the recovery key, friends or parent really have that
  power over this key is a rule (1.5 and Phase 5).
- **Rotations are co-signed by the new key**, so nobody can be "moved" onto a
  key they don't hold.
- **48-hour delay for `Friends`**, on rotations *and* revocations
  (`effective_at = created_at + 48 h`); every other authority takes effect
  at once. The old key's cancel record comes with 1.5.
- **Dated revocations:** `ContactRevocation`, `ApprovalRevocation` and
  `GuardianshipEnd` cancel the matching records dated **at or before**
  them. A later meeting, approval or link counts again (this is how a parent
  "approves again"). So **`Approval` gains `created_at`** (signed).
- **When guardians disagree, the revocation wins:** an `ApprovalRevocation`
  from either parent cancels earlier approvals of that contact from both
  parents (PLAN.md §4 "revocations win").
- **`GuardianCert` gains an optional signed `ends_at`** ("an end date set at
  creation", PLAN.md §4). It must be after `created_at`.
- **Votes expire 7 days after `created_at`.** "Is it live?" is asked about a
  time taken from another record (e.g. the vote completing the majority),
  never the phone's clock, so every phone gets the same answer.
- New domain labels: `firl/key-rotation`, `firl/key-revocation`,
  `firl/unfriend`, `firl/approval-revocation`, `firl/guardianship-end`,
  `firl/removal-vote`. Frame kinds 5–10, in that order.
- `Approval` and `GuardianCert` change shape **within protocol version 1**:
  nothing has shipped, so no version bump is needed yet.

## Alternatives considered
- **Revocations without dates (cancel forever):** a parent could never
  re-approve, and two friends could never make up.
- **Only the revoking parent's approvals are cancelled:** the other parent's
  older approval would keep a contact the first parent just removed.
- **Votes expire by the receiving phone's clock:** phones would disagree.
- **No new-key signature on rotations:** an authority could hand someone's
  identity to a key controlled by someone else.

## Consequences
- Good: each record is fully specified and tested for valid, forged and
  expired cases; malleable encodings are ruled out (sorted friends, signed
  dates).
- Bad / costs: record times are claimed by their signers. Rules must not
  trust them blindly (e.g. a backdated approval). 1.4 decides how far
  record times may run ahead of the log.
- Follow-up: 1.4 applies them (unfriender leaves groups, revocations win,
  majority votes); 1.5 binds recovery keys to identities and adds the
  cancel record.

## Affected modules, flows and docs
- Modules: `firl-protocol` (records), `firl-prototype` (`Identity::approve` takes a time).
- Flows: none change yet (they're applied from 1.4: `unfriend.md`,
  `key-revocation.md`, `removal-vote.md`, `guardian-approve-revoke.md`).
- Protocol docs: `docs/protocol/records.md`, `docs/protocol/wire-format.md`.

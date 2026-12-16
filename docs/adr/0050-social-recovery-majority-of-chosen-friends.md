# ADR 0050: Social recovery needs a majority of the chosen friends, at least 3

- **Status:** accepted (the user accepted K70 (c) at the Gate 1 review,
  2026-12-14)
- **Date:** 2026-12-15
- **Consensus-critical:** yes

## Context
PLAN.md §3.5 and §15.6 said "3 of your 5 chosen friends". The code
(ADR 0023) let a person choose any number of friends from 3 up in their
`RecoveryCert`, and any 3 of them could move or revoke the key after the
48-hour wait (K70). With 20 chosen, any 3 of 20 could: much weaker than
PLAN.md meant. Options at the review: (a) exactly 5, (b) at most 5, (c) a
threshold that grows with the list. The user chose (c).

## Decision
A friends-signed `KeyRotation` or `KeyRevocation` counts only if its friends
are all among the key's chosen friends (as before) **and** there are at least

    recovery_friends_needed(chosen) = max(3, chosen / 2 + 1)

of them: a strict majority of the chosen friends, never fewer than 3. So 3 of
3, 4 or 5 (PLAN.md's "3 of 5" is unchanged); 4 of 6 or 7; 5 of 8 or 9; 11 of
20. Otherwise the change is void with `Reject::NoAuthority`.

- The function lives in `firl-protocol` (`records::recovery_friends_needed`),
  next to `MIN_RECOVERY_FRIENDS`, so the app can show the number when people
  choose friends. The check is in `firl-rules` (`authority_rank`), because the
  chosen list is in the key's recovery cert as registered in the group
  (ADR 0023), which the record itself doesn't carry.
- A `RecoveryCert` still accepts 3 or more chosen friends, with no upper
  limit: a longer list now needs more signatures, so it is no weaker.
- The 48-hour wait and the old key's cancel are unchanged.

Protocol version stays **1**: nothing has shipped (the user's rule, as in
ADR 0021, 0022, 0027). No encoding changes; a record that was valid under the
old rule with too few friends is now void.

## Alternatives considered
- **(a) Exactly 5 friends:** simple and matches PLAN.md's words, but forces
  everyone to find exactly five people, and a lost friend makes recovery
  impossible until the cert is redone.
- **(b) At most 5:** caps the list, so it can't grow weaker; but people with
  more friends they trust can't use them, and "any 3 of 5" stays fixed.
- **Two-thirds instead of a majority:** stronger against colluding friends,
  harder to gather in person; a majority already means two disjoint groups of
  friends can never both move the key, and the old key can still cancel.

## Consequences
- Good: a longer list is never weaker than a shorter one; two disjoint sets
  of friends can't both reach the threshold.
- Bad / costs: someone with many chosen friends needs more of them in person.
- Follow-up work: the Phase 5 social-recovery screens show "you need N of
  your M friends" with `recovery_friends_needed`.

## Affected modules, flows and docs
- Modules: `firl-protocol` (`recovery_friends_needed`), `firl-rules`
  (`authority_rank`).
- Flows: `docs/architecture/flows/recovery-qr.md` (unchanged steps; social
  recovery has no flow yet, Phase 5).
- Protocol docs: `docs/protocol/records.md` (`Friends` authority, `KeyChange`
  row); `docs/PLAN.md` §3.5 and §15 (decision 6).

# ADR 0051: Recovery hands back guardian links; supervision known without the child's help

- **Status:** part 1 accepted and built (the user accepted K72 (a) at the
  Gate 1 review, 2026-12-14); part 2 **proposed** (K72 (b), "as an ADR
  only"): not built, needs the user's approval
- **Date:** 2026-12-15
- **Consensus-critical:** part 1 no (the simulator's recovery hand-over);
  part 2 yes (a record and a rule change)

## Context
K72: in a new group, a supervised child is treated as supervised only if
someone's `Create`/`Add` carries the child's `GuardianCert` (ADR 0022,
`GuardianPolicy`). Recovery with the words handed back MetCerts, recovery
certs and group logs, but not guardian links or approvals. A child restored
from the 24 words was therefore unsupervised in every group made later
(`a_child_who_recovered_with_the_words_is_still_supervised_k72`, ignored
until now). More generally, a modified app on the child's phone can leave
its own link out of a new group.

## Decision
### Part 1 (built): recovery hands back guardian links and approvals
During the hand-over (`Sim::recover_from_words`), each reachable contact
gives the new phone every guardian link and approval that names the old
key: the parent's phone holds its child's link and the approvals it signed;
the child's phone holds its parents' links; an approved contact holds its
approval. The new phone keeps one copy of each and carries them, as before,
in the `Create`/`Add` of new groups. They were made with the old key; the
carried move (ADR 0031) makes them count for the new key (ADR 0023: records
made with a moved key count for its new key). No rule changes.

`firl-node` has no guardians or approvals yet (K71); when it gets them, its
hand-over answer (`ProofsAsk`, ADR 0047) must carry them the same way.

### Part 2 (proposed): supervision known without the child's help
Supervision should not depend on the child's phone choosing to carry its
link. Proposal:
1. **A supervised child's MetCerts say so.** `CertBody` gains
   `supervised: Vec<[u8; 32]>`, the hashes of the child's guardian links in
   force at the meeting, co-signed by both people like the rest of the cert.
2. **The rule:** a `Create`/`Add` that counts a MetCert marked supervised for
   a member must carry (or the group must already hold) a guardian link with
   that hash, or it is void (`Reject::MissingGuardianLink`). Every contact
   who met the child then holds proof that the child is supervised, and an
   honest contact's phone can't make a group with the child that leaves the
   link out, whatever the child's phone does later.
3. **At the meeting** the child's app fills in the hashes. A modified child
   app could leave them out; release builds require key attestation at the
   meeting (ADR 0003, roadmap Phase 3), which proves an unmodified app, so
   this needs a modified app *and* a broken attestation. OS parental
   controls (PLAN.md §9) remain the last line.
4. **Ending:** a `GuardianshipEnd` or the link's `ends_at` frees the child as
   today; a MetCert's mark only asks for the link, which then says whether it
   is still in force.

Protocol version stays **1** whichever way the user decides: nothing has
shipped (the user's rule, as in ADR 0021, 0022, 0027).

## Alternatives considered
- **The parent's phone posts the link into the child's groups:** the parent
  isn't a member, so the rules would need outsider posts, and the parent's
  phone would have to learn which groups the child is in, which the child's
  phone again controls.
- **The parent is asked before every group with the child:** strongest, but
  the parent's phone must be reachable for every group, and it leaks every
  group to the parent (more than PLAN.md's approvals do).
- **Rely on OS parental controls only (today):** keeps the protocol simple;
  the review asked for this ADR because one modified app defeats supervision
  in every new group.

## Consequences
- Good: part 1 fixes the honest case now; part 2 would make each meeting a
  lasting proof of supervision held by the other person.
- Bad / costs (part 2): a field in the MetCert (a record change in a
  consensus-critical crate), one more check per pair in `Create`/`Add`, and
  the child's app must have its links before meeting anyone.
- Follow-up work: the user's decision on part 2; guardians in `firl-node`
  (K71), with part 1's hand-over.

## Affected modules, flows and docs
- Modules: part 1: `firl-prototype` (`Sim::recover_from_words`). Part 2:
  `firl-protocol` (`CertBody`), `firl-rules` (`GuardianPolicy`), `firl-meet`
  and `firl-node` (fill in the hashes at the meeting).
- Flows: `docs/architecture/flows/recovery-qr.md`; part 2 also
  `docs/architecture/flows/meeting.md`.
- Protocol docs: part 2: `docs/protocol/records.md` (`MetCert`).

# Flow: a group membership change (add, leave, vote, unfriend, approval revoked)

**Status:** rules implemented in `firl-rules` (roadmap 1.4, ADR 0022) and played out in the `firl-prototype` simulator; the app path arrives in Phases 2–3.
**Modules:** `:feature-groups`, `firl-ffi`, `firl-node`, `firl-engine`, `firl-rules`, `firl-protocol`, `firl-ports` (DeviceSigner, Store, Transport).

```mermaid
sequenceDiagram
    participant UI as Alice app (:feature-groups)
    participant N as Alice core (firl-node)
    participant R as firl-rules (Group)
    participant S as DeviceSigner
    participant B as Bob's phone (firl-rules)
    UI->>N: Add / Leave / Vote / Unfriend / (parent) RevokeApproval
    N->>N: build Body (Add with MetCerts, Leave, Vote(RemovalVote), Revoke(record))
    N->>S: sign envelope (seq, deps, sent_at, body)
    S-->>N: signature
    N->>R: insert on a copy: would it apply?
    R-->>N: applied, or Reject (nothing sent)
    N->>R: insert for real
    N-->>UI: GroupChanged(members)
    N->>B: offer record (sync)
    B->>B: store if signed, not equivocating, deps present
    B->>B: apply on top (saw everything) or replay the log in the deterministic order
    B-->>B: same members as Alice (or the action is void on every phone)
```

## Steps
1. A command from the app: add someone (with the MetCerts they hand over), leave, vote to remove, unfriend, or, on a parent's phone, revoke an approval or end guardianship.
2. The core builds the message body. An unfriend is posted only into groups where both people are active. An approval revocation goes to the child and the contact, whose phones post it into their groups. Each phone keeps the revocations it holds and posts them again after each sync wherever they now apply.
3. The envelope (next `seq`, `deps` = what this phone has from every other author, `sent_at` = the phone's clock, or the latest `sent_at` in the group if that is later (ADR 0027); a vote carries the same time) is signed through `DeviceSigner`.
4. `firl-rules` checks it on a copy of the group. If it would be void (e.g. `HaveNotMet`, `NotApprovedByParent`, `AlreadyMember`), nothing is sent and the app shows the reason.
5. Otherwise it's stored and offered to members (`send-message.md`, `sync-catch-up.md`).
6. Every receiving phone stores it once its dependencies are present, puts the whole log in the deterministic order (causal order, ties by entry id) and replays it. If the message had seen everything the phone holds, it is last in that order and is applied on top of the current state instead, with exactly the same result (ADR 0026):
   - `Add`: policies against current members and against every revocation that hadn't seen the add ("revocations win"), unless the add was already **final** for it (every other member had acknowledged the add before learning of the revocation); then the add stands and the revocation's effect applies right after it.
   - `Seen`: no effect; receiving phones post one after a membership change they hadn't acknowledged, unless a message of theirs acknowledged it first (step 8).
   - `Leave`: the author leaves. Their messages the leave hadn't seen are void.
   - `Vote`: removes the target once votes live at this message's `sent_at` come from more than half of the other active members; the target's racing messages are void.
   - Any message dated before something it had seen is void (`Backdated`, ADR 0027).
   - Unfriend between two active members: the unfriender leaves (ADR 0005).
   - Approval revocation from a guardian, child and contact both active: the child leaves (ADR 0009).
7. Phones with the same messages end with the same members and the same void/applied outcome for every message (`same_messages_same_state_in_any_order`).
8. Each phone that received a `Create`/`Add` its latest message hadn't seen owes an acknowledgement, so the change can become final. Any message it posts afterwards is one (finality counts the first message that saw the change), so it waits a minute for a chat message to carry it and posts a content-free `Seen` only if none went out (K9).

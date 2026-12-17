# Flow: a group membership change (add, leave, vote, unfriend, approval revoked)

**Status:** rules implemented in `firl-rules` (roadmap 1.4, ADR 0022) and played out in the `firl-prototype` simulator; adding, leaving and unfriending work in the app (unfriending: ADR 0039); the rest of the app path arrives in Phases 2–3.
**Modules:** `:feature-groups`, `:feature-contacts`, `firl-ffi`, `firl-node`, `firl-engine`, `firl-rules`, `firl-protocol`, `firl-ports` (DeviceSigner, Store, Transport).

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
   - `Add`: policies against current members and against every revocation that hadn't seen the add ("revocations win"), unless the add was already **final** for it (every other member had acknowledged the add before learning of the revocation); then the add stands and the revocation's effect applies right after it; the revocation itself is applied too when its turn comes, never void by its own effect (ADR 0049), and runs its effect then if it took nobody out at the add (ADR 0067).
   - `Seen`: no effect; receiving phones post one after a membership change they hadn't acknowledged, unless a message of theirs acknowledged it first (step 8).
   - `Leave`: the author leaves. Their messages the leave hadn't seen are void.
   - `Vote`: removes the target once votes live at this message's `sent_at` come from more than half of the other active members; the target's racing messages are void.
   - Any message dated before something it had seen is void (`Backdated`, ADR 0027).
   - Unfriend between two active members: the unfriender leaves (ADR 0005).
   - Approval revocation from a guardian, child and contact both active: the child leaves (ADR 0009).
7. Phones with the same messages end with the same members and the same void/applied outcome for every message (`same_messages_same_state_in_any_order`).
8. Each phone that received a `Create`/`Add` its latest message hadn't seen owes an acknowledgement, so the change can become final. Any message it posts afterwards is one (finality counts the first message that saw the change), so it waits a minute for a chat message to carry it and posts a content-free `Seen` only if none went out (K9).

## Adding and leaving, on the phones
- **Add:** `:feature-groups` calls `addMember` (`firl-ffi`: `add_member`, `Driver::add_member`). The phone syncs the group, asks the newcomer for their MetCerts with the members, posts `Add` and pokes everyone. If two people haven't met, nothing is posted and the app names them.
- **Start, with phones closed (ADR 0064):** `createChat` (`create_chat`, `Driver::create_chat`) asks every member for their MetCerts. If the only phones that can show two of them met don't answer, the chat is kept as a waiting chat (`waiting_chats` table) and listed as `waiting-N`. `Driver::retry` (from 15 s up to every 2 min) and `Driver::catch_up` (background, every 15 min) start it again from the beginning, asking for the proofs and checking the rules each time. Once a phone answers it is made and delivered like any new chat (`ChatChanged` for `waiting-N`; `madeChat` names the new chat). If two of them never met, it stops and says so; the owner can cancel it with `leaveChat`.
- **Leave:** `leaveChat` (`leave_chat`, `Node::leave`) posts `Leave` at once, without a network. The others hear through farewells, as in steps 3 and 4 below.
- **Notes:** every phone shows "Priya added Jo, …" and "Jo left" between the messages, from the group's own log (`Node::notes`), at the same places. Someone who left because they removed a contact just "left": the reason isn't shown (ADR 0039).

## Removing a contact, on the phones (ADR 0039)
1. `:feature-contacts` asks to confirm, then calls `removeContact` (`firl-ffi`: `remove_contact`, `firl-node`: `Node::unfriend`). No network is needed.
2. The phone signs a `ContactRevocation`, moves the person from its contacts to its removed ones and posts `Revoke` into each group both are in. It leaves those groups; `ContactRemoved` and `ChatChanged` follow.
3. It saves a farewell for every member it left behind. `Driver::retry` pokes them, and a farewell ends when that member asks for the group. A member who still pokes about the group gets a new one.
4. Each of them syncs the group from the poker and applies the `Revoke` (steps 6 and 7 above).
5. The removed person's phone finds the unfriend in the log, checks its signature and date, and removes the unfriender from its contacts too (`ContactRemoved` there).
6. After every sync the phone posts its unfriends again wherever both are active: someone who didn't know may have started a group with both.

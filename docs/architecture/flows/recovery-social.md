# Flow: Three Amigos recovery (friends vouch in person)

**Status:** implemented in `firl-node`, `firl-ffi`, the CLI and the Android app (ADR 0063, protocol version 2); tested in memory, over real connections with a local DHT, and on one phone with terminal friends (`scripts/three-amigos.sh`). The old phone's cancel is built in `firl-node` (K153: daily look-up, a kept move, cancel in shared groups and in the vouched slots, which contacts check); the kept move is saved across restarts, and the You screen shows the warning (`docs/known-issues.md`).
**Modules:** `:feature-recovery` (Recovery friends, Lost your phone?), `:feature-contacts` ("Vouch: this is the new phone of…"), `:feature-settings` (entries, dev "Move the clock on"), `:feature-onboarding` (the welcome's link), `:domain` (`Messenger.chooseRecoveryFriends`, `vouchFor`, `lostPhone`, `chooseVouchers`, `askVouches`, `DevClock`), `:app` (routes, unlock), `firl-ffi`, `firl-cli`, `firl-node` (`amigos.rs`, `vouch.rs`, `directory.rs`), `firl-protocol` (`KeyChange::RecoveryUpdate`, vouching packets), `firl-rules` (`cert_at`, friends authority), `firl-ports` (Directory), `firl-net-iroh` (Mainline DHT).

```mermaid
sequenceDiagram
    participant K as Sam's old phone (key K)
    participant F as Friends F1–F3 (chosen by K)
    participant N as Sam's new phone (key N)
    participant D as Directory (Mainline DHT)
    participant C as Contact C of K
    participant G as Group members (firl-rules)
    K->>K: You → Recovery friends: sign RecoveryCert(K, friends [F1, F2, F3])
    K->>G: post KeyChange::RecoveryUpdate(cert) (counts 48 h after its message)
    K->>F: Proofs{recovery: [cert]} to every contact (C too), a known list is replaced 48 h after it arrives
    Note over K: K is lost
    N->>F: meet F1 by touch (MetCert N–F1)
    F->>F: People → N → "Vouch: this is the new phone of…" K (F1 in K's cert, no other phone of K in 30 days)
    F->>N: LostCert(K's cert)
    N->>N: only on a new phone: no groups, no move, met only K's friends
    N->>N: Lost your phone? → choose vouchers (a majority, ≥ 3) → RotationBody(K → N, Friends[…])
    N->>F: VouchAsk(body), as each friend is met and named N's owner
    F-->>N: Vouch{body, sig}
    N->>N: all signed → KeyRotation (friends' sigs + N's) → kept as N's move
    N->>F: Vouched(rotation)
    N->>D: rotation at slot(K, Fi) for each voucher, own card at slot(N)
    F->>D: rotation at slot(K, F) (daily, 30 days)
    Note over C: K silent ≥ 3 days, ≤ 3 contacts a round, each ≤ once a day, + a random slot per lookup
    C->>D: lookup slot(K, Fi) for K's friends
    D-->>C: rotations (unchecked)
    C->>C: verify: signers ⊆ friends of the cert that counted at created_at, enough of them, 48 h passed, ≤ 30 days, not before the meeting
    C->>D: lookup slot(N) → N's endpoint and keys · publish own card
    C->>N: Proofs{MetCert(K, C), K's cert} (hand-over)
    N-->>C: Proofs{moves: [rotation]}
    C->>C: contact K → N · Olm Hello
    C->>G: post KeyChange::Rotation into every group where K is active · poke
    G->>G: replay: Friends authority by cert_at(created_at), effective after 48 h → K moved, N active
    N->>D: lookup slot(C) → C is a contact · N syncs its groups
```

## Steps
1. **Choosing friends** (`:feature-recovery` `FriendsScreen` → `Messenger.chooseRecoveryFriends` → `FirlNode::choose_recovery_friends` → `Driver::choose_recovery_friends` → `Node::choose_recovery_friends`): at least 3 contacts; with recovery words set up they must be typed (the recovery key signs too, so they stay valid). The new `RecoveryCert` is posted into every group as `KeyChange::RecoveryUpdate` (protocol v2), counting there 48 hours after its message unless the key cancels (`firl-rules` `cert_at`), and handed to every contact in a `Proofs` packet; contacts not reached get it at the next catch-up (`Node::recovery_cert_owed`). A contact's first cert counts at once; a later one 48 hours after it arrived (`Node::contact_recovery_at`).
2. **A friend vouches** (`:feature-contacts` `PersonScreen` → `Messenger.vouchFor` → `Driver::vouch_for` → `Node::vouch_for`): after meeting the new phone by touch, the friend names whose phone it is. Refused unless the lost key's cert names this friend, and if the friend signed a rotation of that key to another new phone in the last 30 days. Sends `Packet::LostCert`.
3. **The new phone takes the cert** (`Node::on_lost_cert`, from `Node::handle`): only from a contact named in the cert, and only while the phone is new (no groups, no move, every contact one of the lost key's friends).
4. **Choosing vouchers** (`LostPhoneScreen` → `Messenger.chooseVouchers` → `Node::choose_vouchers`): a majority of the friends, at least 3 (`recovery_friends_needed`); the `RotationBody(K → N, created_at, Authority::Friends(sorted))` is fixed then. `Driver::ask_vouches` (after each meeting, "Ask again", and the catch-up) sends `Packet::VouchAsk` to those met; each friend signs only the body for the pair it was told (`Node::on_vouch_ask`) and answers `Packet::Vouch`.
5. **Assembling** (`Node::on_vouch`): each signature checked; with all, `KeyRotation::sign` puts the friends' signatures and N's together, the move is kept (`my_moves`, with K's cert) and N is "recovering" for 30 days. `Packet::Vouched` goes to each voucher; N and the vouchers publish the rotation sealed in the vouched slots (`directory::seal_vouched`).
6. **Contacts look** (`Driver::directory_round` → `Node::vouch_lookups`): contacts silent for 3 days, at most 3 a round, each at most once a day (saved), each lookup with a random decoy slot. `Node::on_vouched_lookup` keeps a rotation only if it holds on its own and counts (step diagram); then N's own card gives its endpoint (`on_vouched_card`) and the hand-over goes as with the words (`Node::on_handover`, vouched branch).
7. **Taking the move** (`Node::on_vouched_answer` → `take_move`): N replaces K as a contact (a friend who met N keeps its own meeting), the rotation is posted into every shared group, and a session starts. In a group the rules accept it only by the cert that counted when it was made and after its 48 hours; a list changed less than 48 hours before is refused there (`friends_chosen_just_now_dont_move_an_older_group`).
8. **Dev testing** (ADR 0063 part 8): `You → Move the clock on` (dev builds, `DevClock` → `FirlNode::move_clock_on` → `driver::dev_clock`) and the CLI's `later <hours>` move a phone's clock; every phone in a test moves together. The rules (48 hours, at least 3 vouchers) never change in any build.

Dev builds only (ADR 0066): every phone in a test can lower how many friends must vouch to 1 or 2 (You → Friends needed to vouch; `needed <n>` in the terminal), so steps 2–5 work with one friend.

# Flow: recovering with the recovery words / QR

**Status:** recovery key in `firl-crypto`, rules in `firl-rules` (roadmap 1.5, ADR 0023); played out in the `firl-prototype` simulator; on real phones in `firl-node` and the CLI, found through the Mainline DHT (roadmap 2.5, ADR 0047, proposed); in the Android app: the Recover screen, and the directory in the background work (roadmap 3.2, ADR 0062, proposed). QR comes later (K144).
**Modules:** `:feature-recovery` (Recover screen), `:feature-settings` ("Lost phone? Recover"), `:feature-onboarding` (the welcome's link), `:domain` (`Messenger.recover`), `:app` (routes, `FLAG_SECURE`, catch-up worker), `firl-ffi` (`recover`, `recovery`, `use_directory`, `check_recovery_words`, background loop), `firl-cli`, `firl-node`, `firl-crypto` (recovery key), `firl-protocol`, `firl-rules`, `firl-engine` (sessions), `firl-ports` (DeviceSigner, Transport, Directory), `firl-net-iroh` (iroh, Mainline DHT).

```mermaid
sequenceDiagram
    participant U as Alice (new phone: Recover screen in :feature-recovery, or firl-cli restore)
    participant F as firl-ffi (FirlNode, background loop)
    participant N as New phone core (firl-node, key N)
    participant D as Directory (Mainline DHT)
    participant C as Bob's phone (contact of old key K)
    participant G as Group members (firl-rules)
    U->>U: each word checked as typed (check_recovery_words), then all 24 add up
    U->>F: Messenger.recover(words) → FirlNode.recover
    F->>N: Driver::recover(words)
    N->>N: RecoverySecret::from_words → R · sign RecoveryCert(N, R) with N and R · secret in memory only
    N->>D: publish moved card {EndpointCert N, DeviceKeys N, RecoveryCert(N, R)} sealed, at slot(R)
    Note over C: K out of reach → directory_round (FirlNode.start loop: 10 s after start, then every minute, also in the catch-up worker)
    C->>D: lookup slot(R) (R from K's RecoveryCert, got at the meeting)
    D-->>C: cards (unchecked)
    C->>C: open, verify: cert signed by registered R, not older than K's, ≤ 30 days
    C->>D: publish own card at slot(C)
    C->>N: Proofs{MetCert(K, C), RecoveryCert(K, R), RecoveryCert(C, Rc)} (hand-over)
    N->>N: check MetCert pairs K with the caller · sign KeyRotation(K → N, RecoveryKey R)
    N-->>C: Proofs{RecoveryCert(N, R), moves: [CarriedMove]}
    C->>C: verify rotation · contact K → N · Olm Hello to N
    C->>G: post KeyChange::Rotation into every group where K is active · poke
    G->>G: replay: R is K's registered recovery key → K Moved, N active
    N->>D: lookup slot(C)
    D-->>N: C's card → C is a contact · Olm session completes
    C-->>N: pokes · N syncs its groups (sealed replies), reads only new messages
    N-->>U: contacts and groups back, no old history
```

## Steps
0. In the app (roadmap 3.2, ADR 0062): on a phone nobody knows yet (`Node::can_recover`), the welcome's "Recover with your 24 words" or **You** > "Lost phone? Recover" opens the Recover screen (`:feature-recovery`, `FLAG_SECURE` from `:app`). `RecoverViewModel` checks each word as it is finished (`FirlNode.check_recovery_words`: known words only), then all 24 together (checksum), and calls `Messenger.recover` → `FirlNode.recover`, which refuses without a directory. `FirlMessenger` started the directory when the phone opened (`FirlNode.use_directory`, the usual DHT bootstrap nodes, K142), and `FirlNode.start` runs `Driver::directory_round(false)` 10 s after starting and every minute after (every 10 s while waiting for cards), so it also runs in the 15-minute catch-up worker (ADR 0041). After a restart before anyone answered, `FirlNode.recovery` says `needs_words` and the app opens on the Recover screen to take them again.
1. The user types the 24 words (the CLI reads them from a file: `restore <file>`). `firl-crypto` checks the checksum and derives the recovery key `R`, the same on every platform. `Node::begin_recovery` signs `RecoveryCert(N, R)` with the new device key and `R`; the secret stays in memory only (a restart forgets it; typing the words again resumes). A recovery cert this phone set up itself (the welcome's words) is replaced: nobody has it yet.
2. `Driver::recover` publishes the moved card in `R`'s moved slot (`firl_node::directory`, ADR 0047): existing signed records, sealed with a key derived from `R`, so the DHT sees random bytes. It republishes hourly for 30 days.
3. Contacts got `R` right after the meeting (a touch, over Bluetooth or NFC: `Driver::retry` sends the `RecoveryCert` in a `Packet::Proofs` until they answer, `a_friend_met_by_touch_finds_the_recovered_phone`; the dev code carries it itself) or with proofs. When the old key `K` is out of reach (at most every 6 h; `find` in the CLI at once), `Driver::directory_round` looks up `K`'s moved slot. `Node::on_moved_lookup` keeps only a card whose recovery cert is for another key, signed by the recovery key registered for `K`, not older than `K`'s cert, for a key it doesn't know yet, at most 30 days old and not from the future; forged, replayed and stale cards are refused.
4. The contact leaves its own card in its own slot, then sends the hand-over (`Packet::Proofs`) to the card's endpoint. The new phone, while recovering, accepts a stranger's stream for this packet only, and answers only if a MetCert pairs `K` with the caller and `K`'s recovery cert names `R`. It signs `KeyRotation { old: K, new: N, authority: RecoveryKey(R) }` once per old key and answers with it; the caller waits (saved) until its card is found.
5. `Node::on_handover_answer` checks the rotation, replaces the contact `K` by `N` (same name, unless it was only made from `K`: then from `N`, so the name they send at the next meeting counts; the MetCert with `K` counts for `N` through the move), posts `Body::KeyChange(Rotation)` into every group where `K` is active, pokes the members and sends the Olm Hello (K30). `firl-rules` accepts the rotation only if `R` is `K`'s first registered recovery cert in that group. `K` becomes `Moved` (its messages the rotation hadn't seen are void), and `N` becomes active with the same standing.
6. The new phone looks up the contact's card slot (`Node::on_card_lookup`): the contact's signed device keys and endpoint make it a contact, and the pairwise session completes. The contact's pokes now get through, and the new phone syncs its groups. The group logs stay locked on the new phone: it gets no old Megolm keys, only keys of sessions started after the move (fresh start; ADR 0024, `a_recovered_phone_starts_fresh`, `a_phone_restored_from_the_words_is_found_and_chats_again`).
   The new phone keeps its signed moves and carries them, with the old key's recovery cert, in the `Create`/`Add` of groups made later, so the MetCerts with `K` count there too, with no new meeting (K15, ADR 0031, `new_groups_after_recovery_need_no_new_meeting`).
   In the simulator (`firl-prototype`), the hand-over also gives back the guardian links and parent approvals that name `K` (a parent's phone holds its child's link and approvals; a child's phone holds its parents'), so a recovered child stays supervised in groups made later (K72, ADR 0051, `a_child_who_recovered_with_the_words_is_still_supervised_k72`). `firl-node` has no guardians yet (K71); when it gets them, its `ProofsAsk` answer must carry them the same way.
7. A thief with the old phone can't win: a `Device` move of `K` ranks below the recovery key, in either order, and the old key's later messages are void (`the_recovery_key_beats_a_thief_with_the_old_phone_in_either_order`, `a_thief_with_the_old_phone_is_cut_off`).

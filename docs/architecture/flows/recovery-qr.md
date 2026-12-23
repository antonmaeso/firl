# Flow: recovering with the recovery words / QR

**Status:** recovery key in `firl-crypto`, rules in `firl-rules` (roadmap 1.5, ADR 0023); played out in the `firl-prototype` simulator; on real phones in `firl-node` and the CLI, found through the Mainline DHT (roadmap 2.5, ADR 0047, proposed); the Android app recovers with words and friends (ADR 0069). The 24 words are removed from the calls (`set_up_recovery`, `recover`, `check_recovery_words`); the old 24-word directory path is still in the core (K225).
**Modules:** `:app` (catch-up worker), `firl-ffi` (`startWordsRecovery`, `recovery`, `use_directory`, background loop), `firl-cli`, `firl-node`, `firl-crypto` (recovery key), `firl-protocol`, `firl-rules`, `firl-engine` (sessions), `firl-ports` (DeviceSigner, Transport, Directory), `firl-net-iroh` (iroh, Mainline DHT).

```mermaid
sequenceDiagram
    participant U as Alice (new phone: firl-cli restore)
    participant F as firl-ffi (FirlNode, background loop)
    participant N as New phone core (firl-node, key N)
    participant D as Directory (Mainline DHT)
    participant C as Bob's phone (contact of old key K)
    participant G as Group members (firl-rules)
    U->>U: the words are typed and checked against the setup (words_check_fit)
    U->>F: FirlNode.startWordsRecovery(words)
    F->>N: words_recovery_begin (the words are kept in memory only)
    N->>N: friends' shares, each at a meeting, rebuild the secret · words_recovery_move signs KeyRotation(K → N, Words R)
    N->>D: publish the move in R's words slot (words_move_slot), sealed with a key derived from K and R
    Note over C: K out of reach → directory_round (FirlNode.start loop: 10 s after start, then every minute, also in the catch-up worker)
    C->>D: lookup the words slot of (K, R) (R from K's RecoveryCert, got at the meeting)
    D-->>C: values (unchecked)
    C->>C: open and verify the move: signed under R, effective 48 h after first sight, ≤ 30 days old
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
0. Terminal client only. The Android app has no 24-word screens any more; its recovery is ADR 0069 (`recovery-words.md`). The directory works the same for both: `FirlMessenger` starts it when the phone opens (`FirlNode.use_directory`, K142), and `FirlNode.start` runs `Driver::directory_round(false)` 10 s after starting and every minute after, also in the 15-minute catch-up worker (ADR 0041).
1. (Words path, ADR 0069.) A recovery starts only on a phone with no contact, group, waiting chat or removed contact (`words_recovery_begin` refuses the rest, `holds_account`); a run saved before a restart is not refused. The user types the words, which the friends' shares rebuild with the owner's chip; `words_recovery_begin` keeps them in memory only (a restart forgets them; typing them again resumes). The recovery key `R` is the one the setup made.
2. `words_recovery_move` signs `KeyRotation(K → N)` with `Authority::Words(R)` and publishes it in the words slot of `(K, R)` (`firl_node::directory::seal_words_move`), sealed with a key derived from `K` and `R`, so the DHT sees random bytes. The 24-word moved card (ADR 0047, `Kind::Moved`) is no longer written.
3. (Words path.) Contacts got `R` right after the meeting (a touch, over Bluetooth or NFC: `Driver::retry` sends the `RecoveryCert` in a `Packet::Proofs` until they answer, `a_friend_met_by_touch_finds_the_recovered_phone`; the dev code carries it itself) or with proofs. When the old key `K` is out of reach (at most every 6 h; `find` in the CLI at once), `Driver::directory_round` looks up `K`'s moved slot. `Node::on_moved_lookup` keeps only a card whose recovery cert is for another key, signed by the recovery key registered for `K`, not older than `K`'s cert, for a key it doesn't know yet, at most 30 days old and not from the future; forged, replayed and stale cards are refused.
4. The contact leaves its own card in its own slot, then sends the hand-over (`Packet::Proofs`) to the card's endpoint. The new phone, while recovering, accepts a stranger's stream for this packet only, and answers only if a MetCert pairs `K` with the caller and `K`'s recovery cert names `R`. It signs `KeyRotation { old: K, new: N, authority: RecoveryKey(R) }` once per old key and answers with it; the caller waits (saved) until its card is found.
5. `Node::on_handover_answer` checks the rotation, replaces the contact `K` by `N` (same name, unless it was only made from `K`: then from `N`, so the name they send at the next meeting counts; the MetCert with `K` counts for `N` through the move), posts `Body::KeyChange(Rotation)` into every group where `K` is active, pokes the members and sends the Olm Hello (K30). `firl-rules` accepts the rotation only if `R` is `K`'s first registered recovery cert in that group. `K` becomes `Moved` (its messages the rotation hadn't seen are void), and `N` becomes active with the same standing.
6. The new phone looks up the contact's card slot (`Node::on_card_lookup`): the contact's signed device keys and endpoint make it a contact, and the pairwise session completes. The contact's pokes now get through, and the new phone syncs its groups. The group logs stay locked on the new phone: it gets no old Megolm keys, only keys of sessions started after the move (fresh start; ADR 0024, `a_recovered_phone_starts_fresh`, `a_phone_restored_from_the_words_is_found_and_chats_again`).
   The new phone keeps its signed moves and carries them, with the old key's recovery cert, in the `Create`/`Add` of groups made later, so the MetCerts with `K` count there too, with no new meeting (K15, ADR 0031, `new_groups_after_recovery_need_no_new_meeting`).
   In the simulator (`firl-prototype`), the hand-over also gives back the guardian links and parent approvals that name `K` (a parent's phone holds its child's link and approvals; a child's phone holds its parents'), so a recovered child stays supervised in groups made later (K72, ADR 0051, `a_child_who_recovered_with_the_words_is_still_supervised_k72`). `firl-node` has no guardians yet (K71); when it gets them, its `ProofsAsk` answer must carry them the same way.
7. A thief with the old phone can't win: a `Device` move of `K` ranks below the recovery key, in either order, and the old key's later messages are void (`the_recovery_key_beats_a_thief_with_the_old_phone_in_either_order`, `a_thief_with_the_old_phone_is_cut_off`).

# Flow: recovering with the recovery words / QR

**Status:** recovery key in `firl-crypto`, rules in `firl-rules` (roadmap 1.5, ADR 0023); played out in the `firl-prototype` simulator. The directory lookup (`MovedNotice`) arrives with networking (2.5), the screens in Phase 3.
**Modules:** `:feature-recovery`, `firl-ffi`, `firl-node`, `firl-engine` (recovery), `firl-crypto` (recovery key), `firl-protocol`, `firl-rules`, `firl-ports` (DeviceSigner, Transport).

```mermaid
sequenceDiagram
    participant U as Alice (new phone, :feature-recovery)
    participant N as New phone core (firl-node)
    participant S as DeviceSigner (new key)
    participant C as Bob's phone (a contact)
    participant G as Group members (firl-rules)
    U->>N: RestoreFromWords(24 words) / scan QR
    N->>N: RecoverySecret::from_words → recovery key R (firl-crypto)
    N->>C: who has recovery key R? (directory / MovedNotice, 2.5)
    C-->>N: RecoveryCert(old key K, R), checked
    N->>S: sign rotation K → N (and new RecoveryCert N, R)
    N->>N: sign rotation with R, then forget R
    N->>C: KeyChange::Rotation
    C->>G: post KeyChange into every group where K is active
    G->>G: replay: R is K's registered recovery key → K Moved, N active
    C-->>N: MetCert(K, Bob), Bob's RecoveryCert, group logs
    N-->>U: Recovered: groups and contacts back, no old history
```

## Steps
1. The user types the 24 words or scans the QR. `firl-crypto` checks the checksum and derives the recovery key `R` (the same on every platform).
2. The new phone finds which identity `R` protects: a contact who holds a `RecoveryCert` naming `R` hands it over; the phone checks both signatures. (In 2.5 a signed `MovedNotice` in the directory replaces this lookup.)
3. The new phone signs `KeyRotation { old: K, new: N, authority: RecoveryKey(R) }` with `R` and with its new key through `DeviceSigner`, and makes a new `RecoveryCert(N, R)`. The recovery secret is wiped from memory.
4. Each reachable contact who knew `K` posts `Body::KeyChange(Rotation)` into every group where `K` is active. `firl-rules` accepts it only if `R` is `K`'s first registered recovery cert in that group. `K` becomes `Moved` (its messages the rotation hadn't seen are void), and `N` becomes active with the same standing.
5. Contacts hand back their MetCert with `K` (which counts for `N`), their recovery certs and the group logs, and swap signed `DeviceKeys` with the new phone to start a pairwise Olm session. The group logs stay locked on the new phone: it gets no old Megolm keys, only keys of sessions started after the move (fresh start; ADR 0024, `a_recovered_phone_starts_fresh`).
   The new phone keeps its signed move and the old key's recovery cert and carries them in the `Create`/`Add` of groups it joins later, so the MetCerts with `K` count there too, with no new meeting (K15, ADR 0031, `new_groups_after_recovery_need_no_new_meeting`).
6. A thief with the old phone can't win: a `Device` move of `K` ranks below the recovery key, in either order, and the old key's later messages are void (`the_recovery_key_beats_a_thief_with_the_old_phone_in_either_order`, `a_thief_with_the_old_phone_is_cut_off`).

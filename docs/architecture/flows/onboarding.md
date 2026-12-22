# Flow: the welcome and setting up the recovery words

**Status:** implemented in the Android app (roadmap 3.2 screens 1 and 8, ADR 0062, proposed); recovery words made by `firl-node` (roadmap 2.5). The welcome also takes a photo, and the name and photo are sent at meetings (ADR 0065). No QR (K144).
**Modules:** `:app` (routes, `FLAG_SECURE`), `:feature-onboarding` (set-up, welcome), `:feature-recovery` (words screen), `:feature-settings` (You > Recovery), `:domain` (`Messenger.recovery`, `setUpRecovery`), `:platform-api` (`Settings.ownName`, `welcomed`), `firl-ffi` (`set_up_recovery`, `recovery`), `firl-node` (`Node::set_up_recovery`, `can_recover`), `firl-crypto` (the words).

```mermaid
sequenceDiagram
    participant S as Set-up (:feature-onboarding)
    participant W as Welcome (:feature-onboarding)
    participant R as Words screen (:feature-recovery, FLAG_SECURE)
    participant D as Messenger (:domain)
    participant F as FirlNode (firl-ffi)
    participant N as Node (firl-node)
    S->>D: PhoneSession.open, then recovery()
    D->>F: recovery()
    F-->>S: NotSetUp, can_recover (nobody knows this phone)
    S->>W: not welcomed and can_recover → welcome
    W->>W: name (Settings.ownName, this phone only), Next or Skip
    W->>R: Show my words (or Later → welcomed, chats)
    R->>D: setUpRecovery()
    D->>F: set_up_recovery()
    F->>N: set_up_recovery(now): new recovery key, RecoveryCert signed by the device key and R, saved
    N-->>R: 24 words (returned once, never kept)
    R->>R: shown, then 3 random words asked back, one by one
    R->>R: checked → words dropped from memory → Settings.welcomed, chats
```

## Steps
1. The set-up screen shows only that firl is starting (never the relay: that is asked only if the build has none, or after a failure on request) and opens the phone (`PhoneSession.open`; `FirlMessenger` also starts the directory, ADR 0047) and reads `Messenger.recovery()`. `afterSetup` sends a phone that wasn't welcomed and that nobody knows (`can_recover`: no contacts, removed contacts, groups, hand-overs or moves) to the welcome; a recovery that forgot its words to the Recover screen (`recovery-qr.md`); everything else to the chats. Older installs with friends never see the welcome.
2. The welcome asks for a name, kept in `Settings.ownName` on this phone only (names are never sent), or **Skip**; then explains the recovery words: **Show my words**, or **Later** (sets `Settings.welcomed`). "Recover with your 24 words" opens the Recover screen instead ("Lost your phone? Your recovery friends bring you back" opens Three Amigos recovery, `recovery-social.md`) (`recovery-qr.md`).
3. The words screen (`WordsViewModel`) calls `Messenger.setUpRecovery` → `FirlNode::set_up_recovery` → `Node::set_up_recovery`: a new recovery key from random bytes, its `RecoveryCert` signed by the device key and the recovery key, saved; the 24 words are returned once and not kept. `:app` sets `FLAG_SECURE` while the screen is shown (`Routes.secure`).
4. After "I wrote them down", 3 words at random positions are asked back, one by one; a wrong one says so and the words can be seen again. Once all 3 are right the words are dropped from the view model, `Settings.welcomed` is set, and the app goes to the chats (or back to You).
5. If the app is killed before the check, the welcome comes back and new words replace the unchecked ones: until the first meeting nobody can have the recovery cert (`new_words_replace_unused_ones_until_the_first_meeting`). After it, the words can't be replaced (K145) and You says they can't be shown again.
6. The recovery cert reaches contacts at the next meeting (the meeting code carries it) or with proofs (ADR 0047), so they can find this phone's successor.

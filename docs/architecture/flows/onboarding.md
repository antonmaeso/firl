# Flow: the welcome and setting up recovery

**Status:** implemented in the Android app (roadmap 3.2 screens 1 and 8; ADR 0062, 0069). The welcome also takes a photo, and the name and photo are sent at meetings (ADR 0065). Never run on real phones yet (manual cases FD1 to FD12).
**Modules:** `:app` (routes, `FLAG_SECURE`, `NewWordsEntry`, `MeetingHandoff`), `:feature-onboarding` (set-up, welcome), `:feature-recovery` (the screens and `WordsRecoveryViewModel`), `:feature-settings` (You > Recovery), `:domain` (`WordsRecovery`, `Messenger.recovery`), `:platform-api` (`Settings.ownName`, `welcomed`), `firl-ffi` (`begin_words_setup`, `check_setup_words`, `enrol_friend`, `words_status`), `firl-node` (the setup and its exchange), `firl-crypto` (the secret and its pieces).

```mermaid
sequenceDiagram
    participant S as Set-up (:feature-onboarding)
    participant W as Welcome (:feature-onboarding)
    participant R as Words and friends (:app, FLAG_SECURE)
    participant D as WordsRecovery (:domain)
    participant F as FirlNode (firl-ffi)
    participant B as A friend's phone
    S->>D: PhoneSession.open, then Messenger.recovery()
    S->>W: not welcomed and can_recover → welcome
    W->>W: name (Settings.ownName), Next or Skip
    W->>R: Set up recovery (or Later → welcomed, chats)
    R->>D: beginSetup()
    D->>F: set_words_shape, begin_words_setup
    F-->>R: 6 words (returned once, the secret sealed under the phone's key)
    R->>R: shown until ticked as written down, then dropped
    loop each friend, on any day
        R->>F: check_setup_words(typed words), with the owner's unlock
        R->>B: a meeting in person, confirmed on both phones
        R->>F: enrol_friend(friend, typed words)
        F->>B: the blinded exchange, then the friend's piece
    end
    F-->>R: words_status: friends enrolled, contacts without the recovery cert
```

## Steps
1. The set-up screen shows only that firl is starting (never the relay: that is asked only if the build has none, or after a failure on request) and opens the phone (`PhoneSession.open`; `FirlMessenger` also starts the directory, ADR 0047) and reads `Messenger.recovery()`. `afterSetup` sends a phone that wasn't welcomed and that nobody knows (`can_recover`) to the welcome, everything else to the chats. Older installs with friends never see the welcome.
2. The welcome asks for a name, or **Skip**; then explains recovery: **Set up recovery**, or **Later** (sets `Settings.welcomed`). "Recover with your words and friends" opens the recovery on a new phone instead (`recovery-words.md`), and "Lost your phone? Your recovery friends bring you back" the Three Amigos recovery (`recovery-social.md`).
3. **Make the words** calls `WordsRecovery.beginSetup`: the core makes six words, returns them once, and seals the setup's secret under this phone's own key. `:app` sets `FLAG_SECURE` on these routes in release builds (`Routes.secure`). A dev build also offers a setup with 2 friends, which the release core refuses (`two_friends_are_refused_in_a_release_build`) and the release app doesn't hold (`scripts/check-release-apk.sh`).
4. For each friend the owner types the words again. An unknown word and words that aren't this setup's are refused before anyone is met (`check_setup_words`). Then the ordinary meeting runs, and `MeetingHandoff` gives the person met to `enrol_friend`. The typed words are dropped once the friend is added, on **Back**, and when the app goes to the background. **Change friends or words** makes a new setup (`begin_words_setup` again): the earlier one works until enough new friends are added, and `cancel_words_setup` goes back to it before that.
5. Three friends are enough and five the most. The setup screen says "Almost ready" until every contact has the owner's recovery cert (`contacts_without_cert`): a contact without it couldn't follow the move.

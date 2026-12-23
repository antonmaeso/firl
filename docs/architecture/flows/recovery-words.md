# Flow: recovering with words and friends

**Status:** implemented in the core and the Android app (ADR 0069, consensus-critical parts under protocol 3). Tested with simulated phones (`two_friends_recover_a_phone_that_was_closed_in_between`, `a_new_phone_recovers_with_three_of_five_friends`); never run on real phones yet (manual cases FD1 to FD12).
**Modules:** `:app` (`NewRecover`, `RecoveryHub`, `MeetingHandoff`, `FriendRequestGate`, `OldPhoneWarningGate`, `FLAG_SECURE`), `:feature-recovery` (`NewPhoneViewModel` and the screens), `:domain` (`WordsRecovery`, `FirlWordsRecovery`), `:platform-android` (the phones' keys and unlock prompts), `firl-ffi` (`start_words_recovery`, `recovery_hold_in_meeting`, `recovery_ask_in_meeting`, `words_meeting_end`, `finish_words_recovery`), `firl-node`, `firl-crypto`, `firl-rules` (the 48 hours in chats).

```mermaid
sequenceDiagram
    participant N as New phone
    participant F as Friend's phone
    participant D as Directory (Mainline DHT)
    participant C as Contacts and chats
    N->>N: start_words_recovery(words), typed once
    loop each friend, on any day
        F->>F: Help a friend recover: picks the old name (open_help_for, ten minutes)
        N->>F: a meeting in person, confirmed on both phones
        N->>F: hold: what do you keep for the owner?
        N->>F: ask, blinded, again and again
        F->>F: Approve, and unlock
        F-->>N: the answer, used once
        N->>N: words_meeting_end, save_words_recovery (sealed, with an unlock)
    end
    N->>N: finish_words_recovery: the secret is rebuilt and checked, the move signed
    N->>D: the signed move, at the owner's slot
    C->>D: the old phone is silent for three days: look it up
    C->>C: 48 hours from when they first see it, then they follow
```

## Steps
1. The person opens **Recover my account** (the welcome's link, or You > "Recovery with words and friends" > **Recover on this phone**). `NewPhoneViewModel.startRecovery` first tries a recovery saved on this phone, with an unlock. If nothing is saved, the six words are typed; each must be in the word list. Whether they are the right words shows only once enough friends have answered.
2. A saved recovery that can't go on says why: from an older firl, or unreadable (`WordsRecoveryStatus.saved_problem`, `a_saved_recovery_that_wont_open_says_so`). It stays saved until the person taps **Start again**.
3. The friend picks who they are helping before the meeting. Their phone answers nothing for anyone else, and nothing after ten minutes.
4. After both confirm, `MeetingHandoff` starts `FirlWordsRecovery.meetFriend`: hold, then ask until the friend has approved and unlocked (at most four minutes), then the meeting ends for the core too. The answers are sealed under the phone's key, so the app can be closed between friends.
5. With the last friend, `finish_words_recovery` rebuilds the secret, checks it against the recovery key, and signs the move. The new phone shows its own 48 hours.
6. Each contact and each chat counts its own 48 hours, from when someone there first sees the move. The new phone isn't in the chats yet, so it can't show their waits (`words_chat_wait` says `NotInChat` there). The old phone, if it is still around, shows a warning and can cancel.

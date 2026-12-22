# Flow: mail through a friend (ADR 0043)

**Status:** implemented; not yet tried on phones (manual cases M1–M12).
**Modules:** `firl-mailbox` (sealing, holder's limits), `firl-engine` (sessions), `firl-protocol` (`DirectBody::Relay`, mailbox packets), `firl-node` (`relay.rs`, `mailbox.rs`, `driver/mail.rs`), `firl-rules`, `firl-ports` (Store, Transport), `firl-ffi`, `:domain`, `:feature-contacts` (ask, answer, stop), `:feature-settings` (on/off, sizes, monitor), `:feature-chat` ("Waiting with a friend").

Alice and Bob are contacts. Carol met Bob and agreed to hold his mail. Dan
knows Alice and Carol, and happens to be online.

```mermaid
sequenceDiagram
    participant A as Alice
    participant D as Dan (go-between)
    participant C as Carol (holder)
    participant B as Bob
    Note over B,C: once, over Olm (RelayNote)
    B->>C: Ask
    Note over C: Carol's owner says yes
    C->>B: Answer(her mailbox key)
    B->>A: Mailbox(his mailbox key, holders = Carol)
    Note over B: Bob goes offline
    A-xB: Poke fails
    A->>A: seal what Bob is missing into letters, save them
    A->>D: MailboxPass(Carol, deposit)
    D-->>A: Ack (will try)
    D->>C: MailboxDeposit(deposit)
    C->>C: open the deposit, check consent and limits, save the letter
    C-->>D: MailboxKept(until, proof)
    D->>A: MailboxPassed(deposit hash, receipt)
    A->>A: check Carol's proof, letter counts as held
    Note over A: Alice may go offline now
    B->>C: MailboxFetch
    C-->>B: MailboxBlobs(letters)
    B->>B: open, Olm decrypt, rules decide, save
    B->>C: MailboxAck(ids)
    C->>C: delete them
```

## Steps
1. **Asking.** `Node::ask_to_hold(friend)` queues `RelayNote::Ask`. The friend's phone lists it (`hold_requests`; `Event::MailChanged` tells the screens), and only its owner's yes, given in a dialog that says what it means (`answer_hold`), starts anything. The answer carries that phone's X25519 mailbox key. An answer nobody asked for is ignored. Either side stops with `stop_asking` or `stop_holding`; `set_relay_for_friends(false)` stops it for everyone.
2. **Telling contacts.** Bob sends each contact a `MailboxList`: his own mailbox key and up to 3 holders with theirs. It goes out again whenever it changes, and to every contact a new pairwise session starts with. An older list never replaces a newer one.
3. **Writing letters.** When a retry or a catch-up can't reach Bob, Alice's driver calls `leave_mail`. `Node::write_letters` seals, in order: the pairwise messages waiting in her outbox (key shares), then her own messages Bob isn't known to hold, each as a sync reply over Olm. Each is sealed once more to Bob's mailbox key and padded (`firl_mailbox::seal_letter`). The letters and the moved ratchet are saved before anything leaves (K32). At most 32 wait per contact, fewer than the 40 skipped keys Olm keeps.
4. **Leaving them.** Each letter goes to up to 2 holders. The deposit (Bob's key, a new random receipt key and the letter) is sealed to the holder. Alice asks a contact who answered in the last 10 minutes to pass it on, never one of Bob's holders. If nobody can, she gives it to the holder herself, if they met. A holder who refuses or doesn't answer is skipped for that round.
5. **Passing on.** Dan takes at most 8 deposits per friend and 32 in all, only for his own contacts, and forwards them in his next `step`. He sees Carol's name and a sealed blob, not Bob's name.
6. **Keeping.** Carol's phone opens the deposit, refuses it unless her owner said yes to Bob, applies the limits of `firl-mailbox`, saves the letter and makes a receipt with the receipt key inside (`mailbox::receipt`). It needs no identity key, so it works while her phone is locked. She sees that Dan left something for Bob, its padded size and the time.
7. **The receipt.** Dan reports back with `MailboxPassed`; only the go-between a deposit was given to may. Alice checks the receipt against the key she put in the deposit, which Dan can't open. `Node::with_a_friend(group, seq, now)` then names Bob, and the message shows "Waiting with a friend" (`Delivery.with_friend`). Without a report within 60 seconds, or with a wrong receipt, another way is tried.
8. **Picking up.** Bob's driver asks every holder at start, every 10 minutes while the app runs, and in each `catch_up`. Friends who stopped are still asked for 14 days. What a letter holds is treated as if Alice had delivered it: Olm proves it's from her, only messages she wrote count, and `firl-rules` decides the rest. A second copy doesn't open and is dropped.
9. **Done.** Bob's phone says what it holds the next time it reaches Alice (`send-message.md`, step 6), or its own messages say so through her mailbox. Her letter is deleted then. After 14 days the holder drops the mail (`Node::drop_old_mail`, at each retry round) and Alice drops the letter's bytes; the message itself still waits on her phone and is delivered when they are both online.

**Seeing it work (dev builds only).** Every step above is told to
`Node::trace` (`firl_node::mail_log`). A dev build keeps the last 200 in
memory and shows them under You, "Mailbox monitor" (`mail_monitor`), with
what is held and left now. A release build has neither the log nor the call.

# Flow: sending a message

**Status:** design. Encryption implemented in `firl-engine` (1.6) and simulated in `firl-prototype`; node and app in Phases 2–3.
**Modules:** `:feature-chat`, `firl-ffi`, `firl-node`, `firl-engine` (sessions), `firl-rules`, `firl-protocol`, `firl-ports` (DeviceSigner, Store, Transport, WakeSender).

```mermaid
sequenceDiagram
    participant UI as Alice app (:feature-chat)
    participant N as Alice core (firl-node)
    participant E as firl-engine (sessions)
    participant T as Transport (iroh / BLE)
    participant W as Wake-up server
    participant B as Bob's phone
    UI->>N: SendMessage(group, text)
    N->>T: sync the group with reachable members first (ADR 0028)
    N->>E: encrypt with Alice's Megolm session
    E-->>N: ciphertext (rotate first if 100 msgs / 7 days / membership change)
    N->>N: build record (author, next seq, deps, sent_at, ciphertext), check rules (firl-rules), sign (DeviceSigner), append to log (Store)
    N-->>UI: MessageSent(local)
    N->>T: offer to each reachable member
    T->>B: record
    B-->>T: ack
    Note over N,W: member unreachable?
    N->>W: wake(sealed token)
    W->>B: content-free push
    B->>T: fetch missing records from Alice (sync)
    N->>B: what do you have? (sync summary)
    B-->>N: Alice's messages up to n
    N-->>UI: ChatChanged (delivered to n of m)
```

## Steps
1. `SendMessage` command. The node first syncs the group with every member it can reach (`sync-catch-up.md`), so a removal it hadn't heard of is applied before it picks the readers (K21, ADR 0028). The engine encrypts with the sender's Megolm session for the readers `firl-rules` reports (the other active members), rotating it first if due and sending the new key to each reader over Olm (ADR 0004, ADR 0024; `session-rotation.md`). The record carries `Body::Chat(Sealed)`: there is no plaintext chat on the wire.
2. The record (author, next per-author number, `deps` = what Alice has from everyone else, `sent_at` = her clock, or the latest `sent_at` she has seen if her clock is behind (ADR 0027), ciphertext) is checked against the rules on a copy of the group (`firl-rules`; a message that would be void is never sent; ADR 0022), signed via `DeviceSigner` and appended to the log. Event `MessageSent`.
3. The node offers the record to every reachable member over `Transport`.
4. For unreachable members it sends their **sealed token** to the wake-up server (`WakeSender`); the server stores nothing (ADR 0007).
5. Woken phones fetch the record directly from Alice (`sync-catch-up.md`).
6. **Delivered.** When a member fetches Alice's messages, her phone asks afterwards what they hold, with the ordinary sync summary: the answer to a fetch can get lost, so having sent it proves nothing. Every other sync and the `deps` of their messages say the same (`firl-node`, `delivery.rs`). The marks are kept in the database, the app gets `ChatChanged`, and `:feature-chat` shows "Delivered to n of m". It means their phone has the message. Nobody is told who read it.
7. **On Bob's phone.** A message that can be read becomes `MessageReceived`. `:domain`'s `Announcer` drops it if its chat is on the screen; otherwise `:platform-android` shows a notification, and tapping it opens the chat. With the app closed, `:app`'s `CatchUp` opens the phone every 15 minutes and asks every contact for news (`Driver::catch_up`), until the wake-up server exists (ADR 0041, K41).

# Flow: sending a message

**Status:** design. Implemented in Phases 1–3.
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
    N-->>UI: DeliveryUpdated(delivered to n of m)
```

## Steps
1. `SendMessage` command. The engine encrypts with the sender's Megolm session, rotating it first if due (ADR 0004).
2. The record (author, next per-author number, `deps` = what Alice has from everyone else, `sent_at`, ciphertext) is checked against the rules on a copy of the group (`firl-rules`; a message that would be void is never sent; ADR 0022), signed via `DeviceSigner` and appended to the log. Event `MessageSent`.
3. The node offers the record to every reachable member over `Transport`.
4. For unreachable members it sends their **sealed token** to the wake-up server (`WakeSender`); the server stores nothing (ADR 0007).
5. Woken phones fetch the record directly from Alice (`sync-catch-up.md`). Event `DeliveryUpdated`.

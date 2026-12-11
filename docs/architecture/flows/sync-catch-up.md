# Flow: catching up after being offline

**Status:** design; the planner is implemented and tested in `firl-prototype` (`sync.rs`). Moves to `firl-engine` in Phase 1.
**Modules:** `firl-node`, `firl-engine` (sync planner), `firl-rules` (validation), `firl-ports` (Transport, Store).

```mermaid
sequenceDiagram
    participant C as Carol (waking up)
    participant B as Bob (40 ms)
    participant A as Alice (180 ms)
    C->>B: Summary request (my version vector)
    C->>A: Summary request (my version vector)
    B-->>C: Bob's version vector (arrives first)
    C->>B: Fetch gaps Bob has (revocations first)
    A-->>C: Alice's version vector
    C->>A: Fetch gaps only Alice has
    B-->>C: records
    A-->>C: records
    C->>C: verify signatures + policies, append to log, emit events
```

## Steps
1. Carol pings every reachable member with her **version vector** (highest record number per author).
2. Replies are handled in arrival order. For each gap, she asks the **first responder that has it** (ADR 0018).
3. **Revocations are fetched before anything else.**
4. If a phone stops answering, its unfinished gaps go to the next responder that has them.
5. Every record is checked (signature, author membership, policies) before being appended. Bad records are rejected and fetched elsewhere.

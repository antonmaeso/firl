# Flow: group session rotation and key sharing

**Status:** implemented in `firl-engine` (roadmap 1.6, ADR 0024); driven by the `firl-prototype` simulator.
**Modules:** `firl-node`, `firl-engine` (sessions), `firl-rules`, `firl-protocol`, `firl-ports` (Transport).

```mermaid
sequenceDiagram
    participant N as Alice core (firl-node)
    participant R as firl-rules (Alice's copy)
    participant E as firl-engine (sessions)
    participant B as Bob (reader)
    participant C as Carol (removed)
    N->>R: active members of the group
    R-->>N: {Alice, Bob}
    N->>E: seal(group, readers = {Bob}, now, text)
    E->>E: readers changed (Carol gone) → new Megolm session
    E-->>N: Sealed + GroupKey shares (Olm) for Bob only
    N->>B: Direct(GroupKey) over Olm
    N->>B: Envelope(Body::Chat(Sealed)) via sync
    B->>B: open with Alice's new session ✓
    Note over C: has only Alice's old session → NoKey
```

## Steps
1. Before encrypting, the node asks `firl-rules` for the group's active members; the readers are everyone but the author.
2. `Sessions::seal` starts a new Megolm session if the readers differ from the current session's, or it has sent 100 messages, or it is 7 days old. Otherwise it reuses the session.
3. A new session's key goes to each reader as a `Direct` (`GroupKey`) over their Olm session, at the session's current index. Readers with no Olm session yet are reported as `missing`; the session remembers them, and once an Olm session with one appears (a meeting, or their Hello), `Sessions::reshare(peer)` sends them the key as it is then (K22). They read the session from there on; earlier messages stay locked.
4. The chat message travels as `Body::Chat(Sealed)` in the signed envelope, through sync like any message.
5. A reader opens it with the key stored under (group, author, session id). Anyone else (removed member, someone who left, a moved key, a relaying phone) gets `NoKey`.

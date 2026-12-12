# Flow: saving state and starting again after the app is killed

**Status:** implemented for the simulator (roadmap 1.7, ADR 0025): `firl-ports` `Store`, `firl-store-sqlcipher`, `firl-engine` save/restore, `firl-prototype` `persist`. The node and the app's key handling come in Phases 2–3.
**Modules:** `:platform-android` (database key), `firl-node`, `firl-store-sqlcipher`, `firl-ports` (Store), `firl-engine` (sessions), `firl-rules`.

```mermaid
sequenceDiagram
    participant P as Platform (:platform-android)
    participant N as Core (firl-node)
    participant S as Store (firl-store-sqlcipher)
    participant E as firl-engine (sessions)
    participant R as firl-rules
    Note over N,S: after every change
    N->>E: save(pickle key)
    E-->>N: encrypted pickles
    N->>S: write(Batch: records, sessions, group messages)
    Note over P,R: app killed, started again
    P->>N: database key + pickle key (unwrapped by hardware key)
    N->>S: open(path, key)
    S-->>N: ok / WrongKey
    N->>S: scan tables
    N->>E: restore(saved sessions, pickle key)
    N->>R: insert every saved message (replay)
    R-->>N: same group state as before
```

## Steps
1. After each change, the core writes one `Batch`: records (MetCerts, guardian links, approvals, recovery certs, device keys), held revocations and key changes, the sessions from `Sessions::save` (each vodozemac state an encrypted pickle), and every group message. The batch applies completely or not at all.
2. On start, the platform unwraps the database key and pickle key with its hardware key and passes them in. `SqlCipherStore::open` refuses a wrong key (`WrongKey`) without touching the file.
3. The core reads the tables, restores the sessions (`Sessions::restore`, which checks they belong to this identity) and re-inserts every saved message into `firl-rules`. Group state is rebuilt by replay, so it can't disagree with the rules.
4. Chat carries on: pairwise and group sessions continue where they were (`kill_and_restart_keeps_all_state`, `a_restart_while_keys_are_in_the_post`).

# Flow: saving state and starting again after the app is killed

**Status:** implemented (roadmap 1.7, ADR 0025; `firl-node` since fast track A.2; the Android keys since roadmap 3.1, ADR 0060): `firl-ports` `Store`, `firl-store-sqlcipher`, `firl-engine` save/restore, `firl-node` `persist` and `host::open_phone`, `:platform-android` `KeystoreSigner` and `KeystoreDbKey`.
**Modules:** `:app` (opening the phone), `:platform-android` (identity key, storage key), `firl-ffi`, `firl-node`, `firl-attest` (own key check), `firl-store-sqlcipher`, `firl-ports` (Store, DeviceSigner), `firl-engine` (sessions), `firl-rules`.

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
    P->>P: unwrap the storage key with the Keystore AES key
    P->>N: FirlNode.open(folder, HardwareKey, storage key)
    N->>N: check its own attestation (firl-attest), refuse in release if it fails
    N->>N: database, pickle and endpoint keys from the storage key
    N->>S: open(path, key)
    S-->>N: ok / WrongKey
    N->>S: scan tables
    N->>E: restore(saved sessions, pickle key)
    N->>R: insert every saved message (replay)
    R-->>N: same group state as before
```

## Steps
1. After each change, the core writes one `Batch`: records (MetCerts, guardian links, approvals, recovery certs, device keys), held revocations and key changes, the sessions from `Sessions::save` (each vodozemac state an encrypted pickle), and every group message. The batch applies completely or not at all.
2. On start, `:app` (`openHardwarePhone`) opens the identity key (`KeystoreSigner`: made on first use in StrongBox, else the TEE, with an attestation; software refused in release) and the storage key (`KeystoreDbKey`: 32 random bytes kept wrapped by a Keystore AES key in the no-backup files), and calls `FirlNode.open` with them (ADR 0060). Opening signs with the identity key: after the unlock window the signature is refused and `UnlockState` shows the prompt; `withUnlock` waits for the answer and opens again once the person unlocked (`WithUnlockTest`). `firl-node` (`host::open_phone`) checks the key's own attestation with `firl-attest`: a release build refuses to open if it fails, and asks everyone met for a key made by the same app; then it makes the database, pickle and endpoint keys from the storage key. `SqlCipherStore::open` refuses a wrong key (`WrongKey`) without touching the file (`a_dev_build_opens_a_phone_with_a_key_without_attestation`). Dev installs from before ADR 0060 open with `openDev` and their `secrets` file instead.
3. The core reads the tables, restores the sessions (`Sessions::restore`, which checks they belong to this identity) and re-inserts every saved message into `firl-rules`. Group state is rebuilt by replay, so it can't disagree with the rules.
4. Chat carries on: pairwise and group sessions continue where they were (`kill_and_restart_keeps_all_state`, `a_restart_while_keys_are_in_the_post`).

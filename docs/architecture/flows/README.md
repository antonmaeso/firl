# Flows

One file per cross-module flow, each with a Mermaid sequence diagram and a
step list naming the modules, commands, events and records involved.

**Rule:** any change to how modules call each other, to commands/events or to
records must update the affected flows in the same change (`CLAUDE.md`).

| Flow | Status |
|---|---|
| `meeting.md` | design |
| `send-message.md` | design |
| `sync-catch-up.md` | design (planner implemented in `firl-prototype`) |
| `group-membership-change.md` | rules implemented in `firl-rules` (1.4); simulated in `firl-prototype` |
| `recovery-qr.md` | key and rules implemented (1.5); simulated in `firl-prototype` |
| `receive-and-wake.md`, `create-group.md`, `guardian-link.md`, `guardian-approve-revoke.md`, `recovery-social.md`, `key-revocation.md`, `session-rotation.md` | to write in Phase 1–2 |

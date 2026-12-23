# Flows

One file per cross-module flow, each with a Mermaid sequence diagram and a
step list naming the modules, commands, events and records involved.

**Rule:** any change to how modules call each other, to commands/events or to
records must update the affected flows in the same change (`CLAUDE.md`).

| Flow | Status |
|---|---|
| `meeting.md` | design; Olm session set-up implemented (1.6) |
| `send-message.md` | design; encryption implemented (1.6) |
| `friend-mailbox.md` | mail through a friend (ADR 0043): implemented in the core; no screens yet |
| `app-restart.md` | implemented for the simulator (1.7) |
| `session-rotation.md` | implemented in `firl-engine` (1.6); simulated in `firl-prototype` |
| `sync-catch-up.md` | design (planner implemented in `firl-prototype`) |
| `group-membership-change.md` | rules implemented in `firl-rules` (1.4); simulated in `firl-prototype` |
| `recovery-qr.md` | key and rules implemented (1.5); simulated in `firl-prototype`; on real phones with directory discovery in `firl-node` (2.5); terminal client only |
| `recovery-words.md` | words and friends (ADR 0069): core and app; not run on real phones yet |
| `onboarding.md` | welcome (3.2) and setting up recovery with words and friends (ADR 0069) |
| `recovery-social.md` | Three Amigos recovery (ADR 0063): core and CLI only; the app no longer offers it (ADR 0069, point 8) |
| `receive-and-wake.md`, `create-group.md`, `guardian-link.md`, `guardian-approve-revoke.md`, `key-revocation.md` | to write in Phase 1–2 |

# ADR 0039: How a phone removes a contact

- **Status:** accepted (the user approved it, 2026-12-14)
- **Date:** 2026-12-14
- **Consensus-critical:** no (the record and the rules are ADR 0005, 0021 and 0022, unchanged; this is what one phone does with them)

## Context
ADR 0005 decided that one person is enough to unfriend, and that they leave
the groups both are in. The record and its rules exist since 1.3 and 1.4, but
only the simulator used them. On real phones some questions were open:
whoever leaves a group no longer pokes anyone about it, so who tells the
others? And what happens on the other person's phone?

## Decision
- **At once, and offline.** The phone signs the unfriend, moves the contact
  to its removed ones and posts the unfriend into every group both are in.
  The others hear when they are in reach.
- **Farewells.** The phone remembers, saved, which members of those groups
  still have to hear. It pokes them until each has asked for the group once.
  Someone who pokes about a group this phone left is told the same way.
- **One side is enough on both phones.** A phone that finds a valid unfriend
  of its owner in a group's log removes the signer from its contacts too. Only
  the signer's own signature counts, and never against a later meeting.
- **It stays private.** Someone who shares no group isn't told (ADR 0022). If
  another person later starts a group with both, the unfriender's phone posts
  the unfriend there and leaves.
- **A removed person still gets** a session and the groups they were left in:
  without those they could never learn it. They get no MetCerts, and can't
  invite this phone into new groups.
- **Only meeting again undoes it**, with codes from after the removal.
- Chats and messages stay on the phone, read-only.

## Alternatives considered
- **Forget the person at once:** in a chat of two nobody could tell the
  other, who would write into nothing for good.
- **Keep the remover in the other's contacts, marked:** honest, but the app
  would list someone it can't start a chat with.
- **Tell the other person always:** they would learn of it even without
  a shared group, against ADR 0022.

## Consequences
- Good: works offline, survives restarts, and nobody can be made to drop
  a contact by someone else.
- Bad / costs: someone who shared no group isn't told, so a chat they start
  stays empty for them (K44).
- Follow-up work: blocking, and deleting a chat's messages, are separate.

## Affected modules, flows and docs
- Modules: `firl-node`, `firl-ffi`, `:domain`, `:feature-contacts`, `:feature-chat`, `:app`
- Flows: `docs/architecture/flows/group-membership-change.md`
- Protocol docs: none (no record changes).

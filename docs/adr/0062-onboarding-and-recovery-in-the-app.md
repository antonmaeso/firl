# ADR 0062: Onboarding and recovery in the app: words once, checked, replaceable until the first meeting

- **Status:** proposed (waiting for the user's approval; number may change when the parallel branches merge)
- **Date:** 2026-12-15
- **Consensus-critical:** no (no record, rule, frame or protocol version changes; protocol version stays 1)

## Context
Roadmap 3.2, screens 1, 8 and 9: the welcome (name, recovery words with a
"check you saved it" step), the recovery part of Settings, and the Recover
screen. `firl-node` could already set up recovery and recover from the
words (roadmap 2.5, ADR 0047), but:
- `set_up_recovery` worked once only, and `begin_recovery` refused a phone
  with a recovery cert. So a phone that showed the welcome's words could
  never recover an old identity, and words not written down (app killed
  while they were shown) could never be replaced.
- Nothing in the app ran the directory: `directory_round` ran only in the CLI.
- The recovery secret is never saved, so a recovery restarted before any
  contact answered needs the words typed again, and the app must say so.

## Decision
1. **Words are made in the core, shown once, never stored by the app.**
   `FirlNode::set_up_recovery` returns the 24 words; the app keeps them only
   in the words screen's view model until the check passes, shows them on a
   `FLAG_SECURE` screen (no screenshots, blank in recent apps), never logs
   them (`toString()` of every state holding them leaves them out). The
   check asks **3 words at random positions** back, one at a time.
2. **Replaceable until someone may have them.** While nobody knows the
   phone (`Node::can_recover`: no contacts, removed contacts, groups,
   hand-overs or moves), new words may replace the old ones and a recovery
   may replace a recovery cert set up here (nobody has it). After the first
   meeting the words stay (groups keep the first recovery cert, ADR 0023).
   A recovering phone keeps the old identity's words.
3. **The directory runs in every build.** `FirlNode::use_directory(bootstrap)`
   starts a Mainline DHT client on the library's threads (empty: the
   usual bootstrap nodes); `FirlMessenger` calls it with the usual ones
   when the phone opens. `FirlNode::start` runs `directory_round(false)` 10 s
   after starting and then every minute (every 10 s while a recovered phone
   waits for the cards of contacts who answered it), so it also runs in the
   15-minute catch-up worker (ADR 0041). Lookups stay limited as in ADR 0047
   (only contacts out of reach, each at most every 6 h).
4. **Recover screen: word by word.** Each word is checked when finished
   (space or Next); unknown words stay in the field; the 24 are checked
   together (checksum) before the core starts. Typing or pasting all of
   them at once works too. QR scanning comes later (K144).
5. **Where the app goes after opening the phone:** the welcome while it
   wasn't done or skipped and nobody knows the phone; the Recover screen
   when a recovery needs its words again; else the chats. The welcome's name
   is kept on the phone only (`Settings.ownName`); names are never sent.

## Alternatives considered
- **Keep the words encrypted on the phone to show them again later:**
  rejected: a phone that holds them is exactly what a thief would have.
- **Ask the whole 24 words back, or none:** all 24 is tedious enough that
  people skip; none lets a mistake go unnoticed. 3 random ones catch a
  skipped or garbled paper most of the time.
- **Recovery cert replacement after meetings (a new recovery key):** needs a
  signed rotation of the recovery key that groups accept: a consensus
  change. Left as K145.
- **Directory only when the app is in front:** a recovered friend would only
  be found while the app is open; the worker's few seconds are enough.

## Consequences
- Good: a new phone can recover from the welcome or from Settings; lost
  (unwritten) words can be replaced before the first meeting; recovered
  friends are found in the background; a restarted recovery is resumed.
- Bad / costs:
  - Every phone runs a DHT client (UDP; DHT nodes see its IP as a client,
    K111) and looks up only contacts out of reach.
  - The words pass the FFI as plain `String`s, which the JVM can't wipe
    (K140).
  - The 6-hour lookup limit is in memory, so each new process may look up
    an away contact again (K141).
- Follow-up: QR (K144), photo (K143, done by ADR 0065, which also sends the name at meetings), choosing the DHT bootstrap in the app
  (K142), replacing words after meetings (K145).

## Affected modules, flows and docs
- Modules: `firl-node` (`recovery`, `directory::mainline`, `Driver::has_directory`),
  `firl-ffi`, `:domain`, `:testing`, `:platform-api`, `:platform-android`,
  `:feature-onboarding`, `:feature-recovery` (new), `:feature-settings`, `:app`.
- Flows: `docs/architecture/flows/recovery-qr.md`, `docs/architecture/flows/onboarding.md`.
- Protocol docs: none (no record or encoding change).

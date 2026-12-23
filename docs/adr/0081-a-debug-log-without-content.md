# ADR 0081: A debug log the person can share, which can't hold content

- **Status:** proposed (number may change: other work adds ADRs in parallel)
- **Date:** 2026-12-16
- **Consensus-critical:** no (the app only; no rule or protocol change)

## Context
firl logs nothing (K60, ADR 0070 decision 7): no logcat, no printing, a
Konsist rule against both. That keeps message text out of logs that other
apps, bug reports or a phone shop could read. But once friends use the
release build, "it crashed" or "my messages come late" can't be looked into:
there is nothing to look at.

## Decision
1. **A small log, on the phone only** (`DebugLog` in `:domain`), in the app's
   no-backup folder; the newest 1,500 lines (about two weeks of catch-ups).
   Nothing goes to logcat or anywhere else; ADR 0070's no-logging rule stays.
2. **It can't hold content, by its shape:** `note` takes a fixed
   `DebugEvent`, a number, an enum (whose name is fixed in the code) and an
   error, of which only the type names and code locations are kept, never
   the message (an error's message can quote a name, an address, anything).
   No parameter takes text (`notingTakesNoText`). The first line is the
   build, the Android version and the phone model, from the app's code.
3. **What it notes:** each start (version code), the phone opening or not
   (the problem's kind), each background catch-up (done, timed out, failed),
   a changed relay (not the address), and crashes (then Android's own crash
   handling, as before). Since 2026-12-18 also each step of meeting over
   Bluetooth (`BLUETOOTH`, ADR 0068): the step's fixed name (`TouchStep`)
   and a number (path loss in dB, Android's status code, chunks or bytes),
   given through the `TouchLog` port, so the same shape holds. Since
   2026-12-23 also each step of looking for a contact who moved to a new
   phone (`LOOK`, ADR 0069): when the next look is due, what a look found
   and why it stopped, as a fixed name (`LookStep`) and a number (hours or a
   count), from the core through `FirlNode.logLooks`. Never whose move.
4. **The person shares it** from **You → Help → Share debug log**, through
   Android's share sheet: it leaves the phone only when they pick an app.
   In every build, release included.

## Alternatives considered
- **Logcat in dev builds only:** friends have the release build; and
  logcat is readable over adb and in bug reports.
- **A crash-reporting service:** a company server learning who uses firl
  (PLAN §1 goal 7).
- **Free-text log lines, checked by a test for message text:** a test can't
  know every way text could slip in; a shape that takes no text can't.

## Consequences
- Good: crashes and background trouble can be looked into from a shared
  text, without any message, name, contact or address in it.
- Bad / costs: it holds when firl ran and the phone model; the person sees
  it before sending (share sheets show the text). Only what is noted can be
  seen: the core's other trouble (relay, sync) isn't in it yet.
- Follow-up: events from the core (relay reachable, sync rounds, counts
  only) with the event-driven core work (K39); a Konsist rule if `DebugLog`
  ever grows another way in.

## Affected modules, flows and docs
- Modules: `:domain` (`DebugLog`), `:platform-api` (`TextSharer`),
  `:platform-android` (`AndroidTextSharer`), `:feature-settings` (You → Help),
  `:app` (`DebugNotes.kt`, `FirlApp`, `CatchUp`, wiring).
- Flows: none.
- Docs: `docs/manual-testing.md` (D cases), `docs/running.md` §5,
  `docs/threat-model.md`, ADR 0070.

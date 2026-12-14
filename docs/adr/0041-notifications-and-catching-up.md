# ADR 0041: Notifications, and catching up every 15 minutes

- **Status:** proposed
- **Date:** 2026-12-14
- **Consensus-critical:** no

## Context
The app received only while it was open (K41), and nothing told anyone about
a new message. The wake-up server that will bring messages within seconds is
Phase 2.4. Until then the roadmap (3.1) names WorkManager for regular
syncing, and a foreground service only while a sync runs.

## Decision
- **Catching up:** once a phone was opened, WorkManager opens it every 15
  minutes (the shortest Android allows) while there is a network. It asks
  every contact for news side by side, so one out of reach holds up nobody,
  and stays 15 seconds more for what is still on its way. It asks even if
  the app was open all along: a phone puts apps in the background to sleep,
  and then nobody can tell them anything. It survives a restart of the phone. There is no service
  that runs all the time.
- **Notifications:** one per chat, with its latest message, for every message
  that arrives while its chat isn't on the screen (at most one a second). Tapping it opens the chat;
  opening the chat removes it.
- **What they say:** who and what, like other chat apps. Where the person
  hides private content on the lock screen, only "New message". They are made
  on the phone from what it decrypted; no server sees or sends them.
- **Permission:** asked when a chat is first opened, where Android wants it
  (13 and later). Without it everything else works.
- **Opening from outside:** any app can start ours with any text, so only
  something shaped like a chat's id is opened.

## Alternatives considered
- **A service that stays connected:** messages within seconds without any
  server, at the cost of a permanent notification and more battery. Android
  limits such services more with every version, and the roadmap decided
  against it. It can be added later as a choice for people who want it.
- **Wait for the wake-up server:** nothing would arrive in the background
  until Phase 2.4.
- **Never show the text:** safer if someone looks over a shoulder, but the
  phone's own setting covers the lock screen. A setting in the app can follow.

## Consequences
- Good: messages arrive without opening the app, and people hear about them.
- Bad / costs: up to 15 minutes late, and later while the phone sleeps deeply
  or where a maker limits background work. Two phones both asleep meet only
  if their turns overlap, or through a third one that is awake: a message
  between two closed apps can take several turns. One more dependency
  (androidx.work, which brings Room). The battery cost isn't measured.
- Follow-up work: the wake-up server (2.4), notifications in You, measuring
  battery (K39).

## Affected modules, flows and docs
- Modules: `:domain` (`Announcer`), `:platform-api` (`Notifier`),
  `:platform-android` (`AndroidNotifier`), `:app` (`CatchUp`).
- Flows: `docs/architecture/flows/send-message.md`.
- Protocol docs: none.

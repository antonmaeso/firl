# ADR 0040: Dev builds use a public test relay unless told otherwise

- **Status:** accepted (the user decided it, 2026-12-14)
- **Date:** 2026-12-14
- **Consensus-critical:** no

## Context
A dev build asked for a relay address before it did anything, and needed the
Raspberry Pi to be running and reachable, so it didn't work away from home.
iroh's makers (n0) run public relays, free for development and testing: rate
limited, with no promise of uptime. ADR 0033 had them off everywhere.

## Decision
- **A dev build starts on n0's European public relay** without asking. Another
  one (the Pi) can be set under **You** > **Relay**, which restarts the app. A
  relay chosen before this change is kept.
- **One fixed relay, not their whole set.** A phone's relay is part of its
  signed endpoint cert, and contacts look for it there. With the set, iroh
  moves between relays by itself and the cert would go out of date.
- **Dev only.** The address comes from `public_test_relay`, behind the Rust
  feature `dev`. Release builds use firl's own relays (PLAN.md, networking).
  Since ADR 0080 (ant, 2026-12-18) the build for friends starts on the same
  relay too, given as the build's default address (the release core still
  has no `public_test_relay`); store releases still don't.
- n0's address lookup stays off everywhere.

This changes point 4 of ADR 0033 for dev builds only.

## Alternatives considered
- **Fill in the address but still ask:** one more screen for nothing.
- **Move phones that use the Pi too:** if two friends move at the same time,
  each looks for the other at the old relay, and they have to meet again.

## Consequences
- Good: install and go, also on mobile data.
- Bad / costs: n0 sees which endpoint ids talk, when, how much and from which
  IP address. It can't read anything (QUIC between the phones, and ADR 0030).
  Fine for test phones, not for real use.
- The relay may be slow or gone; then type another one.

## Affected modules, flows and docs
- Modules: `firl-net-iroh`, `firl-node`, `firl-ffi`, `:domain`, `:feature-onboarding`, `:feature-settings`, `:platform-android`, `:app`
- Flows: none.
- Protocol docs: none.

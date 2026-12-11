# ADR 0005: Unfriend is one-sided; the unfriender leaves shared groups

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
What happens to shared groups when someone unfriends.

## Decision
One person unfriending is enough. The MetCert stops counting, and **the person who unfriended leaves every group they share** with the other.

## Alternatives considered
- Kick the unfriended person: anyone could empty a group by unfriending.

## Consequences
- Unfriending can't be used to remove others.

## Affected modules, flows and docs
- firl-rules (membership policy), flows/unfriend.md

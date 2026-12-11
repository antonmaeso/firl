# ADR 0010: Majority vote to remove a group member

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
Who can remove a group member.

## Decision
Removal needs signed votes from **more than half of the other members**; votes expire after 7 days. Anyone can leave.

## Alternatives considered
- Creator-only: too much power for one person.
- Any member: abusable.

## Consequences
- In a 3-person group, removal needs both others.

## Affected modules, flows and docs
- firl-rules (membership policy), flows/removal-vote.md

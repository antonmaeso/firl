# ADR 0014: Rules as plug-in policies

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
Several independent rule sets (meeting, guardian, membership, revocation).

## Decision
Each rule set implements one `Policy` interface; the policy engine runs all of them on every action and returns accept / wait / reject(reason). **Policies are consensus-critical and always compiled in**; only UI features are optional.

## Alternatives considered
- Hard-coded checks spread through the code.

## Consequences
- New rules are additive and testable in isolation.

## Affected modules, flows and docs
- firl-rules

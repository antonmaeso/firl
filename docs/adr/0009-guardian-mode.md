# ADR 0009: Opt-in guardian mode with parent approvals

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
Parents of younger teens want to approve contacts.

## Decision
**Opt-in guardian mode**: parent and child sign a GuardianCert in person; a child's contact counts only with a parent's Approval (either parent). Checked by every phone. **Revoking an approval makes the child leave every group containing that contact.**

## Alternatives considered
- App-side checks only: bypassed by modified clients.

## Consequences
- A child could reinstall the app to escape: mitigated with OS parental controls.

## Affected modules, flows and docs
- firl-rules (guardian policy), :feature-guardian, flows/guardian-*.md

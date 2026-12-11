# ADR 0017: Documentation and tests are mandatory and checked

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** no

## Context
The user wants every module documented, interaction docs kept current, and unit + integration + e2e tests.

## Decision
Every module has a README (template), flows document module interactions, ADRs record decisions; **CI checks** docs, dependency graph and flows. **Unit, integration and end-to-end tests are mandatory** with coverage floors. `CLAUDE.md` tells AI agents to read and update docs and add tests on every change.

## Alternatives considered
- Docs as an afterthought: they rot.

## Consequences
- Slightly slower changes; much safer ones.

## Affected modules, flows and docs
- all, CLAUDE.md, scripts/

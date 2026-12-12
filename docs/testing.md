# Testing

Policy: `docs/PLAN.md` section 19. Every change adds tests at each level it affects.

## Unit
```bash
cd core && cargo nextest run --workspace
```

## Integration
Today: the prototype's scenario tests (part of the command above).
From Phase 1: simulator, property tests, port contract tests, FFI tests.

## End-to-end
From Phase 3: Maestro flows on two emulators (`maestro test e2e/`) plus the real-device checklist.

## Manual
Hands-on cases on real phones, a bug template and a results log: `docs/manual-testing.md`.
Every manual failure becomes an automated test before it is fixed.
How to run everything: `docs/running.md`.

## Docs and boundaries
```bash
python3 scripts/check-docs.py && python3 scripts/check-deps.py && python3 scripts/gen-deps.py --check && python3 scripts/check-flows.py
```

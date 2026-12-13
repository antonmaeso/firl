# firl (friends in real life)

A peer-to-peer chat app where you can only talk to people you've met in
person. Groups require everyone to have met everyone, and parents can opt in
to approve their child's contacts.

**Status:** fast track to a working prototype (`docs/ROADMAP.md` §1a):
two computers chat through a Raspberry Pi relay (milestone A), and a dev-only
Android app meets and chats on two phones (B.3). Next: B.4, state kept
across restarts on a phone. Then Phase 1 resumes (1.11 fuzzing, 1.12, Gate 1).

| Where | What |
|---|---|
| `docs/PLAN.md` | Technology plan and all decisions |
| `docs/ROADMAP.md` | MVP, phases, Phase 0 guide |
| `docs/running.md` | **How to build, run and check everything** |
| `docs/manual-testing.md` | Hands-on test cases, bug template, results log |
| `docs/architecture/` | Overview, module dependencies, ports, flows |
| `docs/adr/` | Architecture decision records |
| `CLAUDE.md` | Rules for AI agents (and a good checklist for humans) |
| `core/` | Rust workspace |
| `app/` | Android app: dev-only shell for now (fast track B.3, ADR 0036) |
| `spikes/` | Phase 0 throwaway experiments |
| `devnet/` | Local test network (Phase 2) |
| `scripts/` | Doc and boundary checks, Android build, test drivers |

## Quick start
```bash
cd core && cargo run --example demo
```
More (two computers, the Android app on phones, troubleshooting): `docs/running.md`.

## Quick checks
```bash
cd core && cargo test
```
```bash
python3 scripts/check-docs.py && python3 scripts/check-deps.py && python3 scripts/gen-deps.py --check && python3 scripts/check-flows.py
```

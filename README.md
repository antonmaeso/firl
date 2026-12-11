# firl (friends in real life)

A peer-to-peer chat app where you can only talk to people you've met in
person. Groups require everyone to have met everyone, and parents can opt in
to approve their child's contacts.

**Status:** Phase 0 (foundations and experiments). See `docs/ROADMAP.md`.

| Where | What |
|---|---|
| `docs/PLAN.md` | Technology plan and all decisions |
| `docs/ROADMAP.md` | MVP, phases, Phase 0 guide |
| `docs/architecture/` | Overview, module dependencies, ports, flows |
| `docs/adr/` | Architecture decision records |
| `CLAUDE.md` | Rules for AI agents (and a good checklist for humans) |
| `core/` | Rust workspace |
| `app/` | Android app (Phase 3) |
| `spikes/` | Phase 0 throwaway experiments |
| `devnet/` | Local test network (Phase 2) |
| `scripts/` | Doc and boundary checks |

## Quick checks
```bash
cd core && cargo test
```
```bash
python3 scripts/check-docs.py && python3 scripts/check-deps.py && python3 scripts/gen-deps.py --check && python3 scripts/check-flows.py
```

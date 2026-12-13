#!/usr/bin/env python3
"""Fails if any crate depends on a firl crate not allowed by
docs/architecture/allowed-deps.json (PLAN.md 17.3, ADR 0013)."""
from _common import ROOT, allowed, workspace_crates, fail

rules = allowed()["crates"]
crates = workspace_crates()
errors = []
for name, info in sorted(crates.items()):
    if name not in rules:
        errors.append(f"{name}: not listed in allowed-deps.json (add it, with an ADR if it's a new boundary)")
        continue
    if rules[name]["status"] != "existing":
        errors.append(f"{name}: exists but allowed-deps.json says status '{rules[name]['status']}' (set it to 'existing')")
    for dep, kind in info["deps"]:
        if dep.startswith("firl-") and kind == "normal" and dep not in rules[name]["deps"]:
            errors.append(f"{name} → {dep}: dependency not allowed")
    if rules[name]["consensus"]:
        manifest = info["manifest"].read_text()
        if "[lints]" not in manifest or "workspace = true" not in manifest.split("[lints]")[1]:
            errors.append(f"{name}: consensus-critical crates must use the workspace lints (forbid unsafe)")
for name, rule in rules.items():
    if rule["status"] == "existing" and name not in crates:
        errors.append(f"{name}: marked existing in allowed-deps.json but not in the workspace")
# The seeded getrandom hook (ADR 0032) is for simulator runs only: the cfg
# that turns it on must never be set by a cargo config (it would reach
# every build), and only the never-shipped prototype may implement it.
SEEDED_CFG = "getrandom_backend"
for cfg in ROOT.glob("**/.cargo/config*"):
    if "target" not in cfg.parts and SEEDED_CFG in cfg.read_text():
        errors.append(f"{cfg.relative_to(ROOT)}: must not set {SEEDED_CFG} (seeded builds only via scripts/sim-seeded.sh)")
for src in ROOT.glob("core/crates/*/src/**/*.rs"):
    if "__getrandom_v03_custom" in src.read_text() and src.relative_to(ROOT).parts[2] != "firl-prototype":
        errors.append(f"{src.relative_to(ROOT)}: only firl-prototype may hold the seeded getrandom hook")
# Hour-long meeting codes (ADR 0034): only these two lines may name the
# feature, so nothing turns it on by default, and the release profile must
# keep refusing it.
TEST_CODES = {
    "core/crates/firl-node/Cargo.toml": 'test-codes = ["dev"]',
    "core/crates/firl-cli/Cargo.toml": 'test-codes = ["firl-node/test-codes"]',
}
for manifest in [ROOT / "core/Cargo.toml", *ROOT.glob("core/crates/*/Cargo.toml")]:
    name = str(manifest.relative_to(ROOT))
    section = ""
    for line in manifest.read_text().splitlines():
        line = line.split("#")[0].strip()
        if line.startswith("["):
            section = line
        if "test-codes" in line and line != TEST_CODES.get(name):
            errors.append(f"{name}: `{line}` must not turn on test-codes (ADR 0034)")
        if section.startswith("[profile.release") and "debug-assertions" in line:
            errors.append(f"{name}: the release profile must not set debug-assertions (it keeps test-codes out, ADR 0034)")
for f in (ROOT / "app").glob("**/*"):
    if f.is_file() and f.suffix in {".kts", ".gradle", ".sh", ".toml", ".properties"} and "test-codes" in f.read_text(errors="ignore"):
        errors.append(f"{f.relative_to(ROOT)}: the app must not use test-codes (ADR 0034)")
fail(errors, "crate dependency boundaries")

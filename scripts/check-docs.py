#!/usr/bin/env python3
"""Checks the documentation rules in PLAN.md section 18:
- every crate (and later every Gradle module) has a README with the required headings;
- every existing crate is in the architecture overview;
- required docs exist;
- every 'ADR NNNN' reference points to a real ADR."""
import re
from _common import ROOT, DOCS, workspace_crates, fail

REQUIRED_HEADINGS = [
    "## Purpose", "## Responsibilities", "## Public API", "## Commands / events",
    "## Ports", "## Depends on / used by", "## Invariants & security guarantees",
    "## Errors", "## Testing", "## Related flows & ADRs",
]
REQUIRED_FILES = [
    "CLAUDE.md", "docs/PLAN.md", "docs/ROADMAP.md", "docs/testing.md",
    "docs/running.md", "docs/manual-testing.md", "docs/known-issues.md",
    "docs/architecture/overview.md", "docs/architecture/ports.md",
    "docs/architecture/dependencies.md", "docs/architecture/allowed-deps.json",
    "docs/architecture/flows/README.md", "docs/protocol/wire-format.md",
    "docs/protocol/records.md", "docs/adr/README.md", "docs/threat-model.md",
    "docs/templates/module-readme.md", "docs/templates/adr.md",
]

errors = []

def check_readme(module_dir, label):
    readme = module_dir / "README.md"
    if not readme.exists():
        errors.append(f"{label}: missing README.md (copy docs/templates/module-readme.md)")
        return
    text = readme.read_text()
    for h in REQUIRED_HEADINGS:
        if h not in text:
            errors.append(f"{label}: README missing heading '{h}'")
    if "**Consensus-critical:**" not in text:
        errors.append(f"{label}: README missing the '**Consensus-critical:**' line")

overview = (DOCS / "architecture" / "overview.md").read_text()
for name, info in sorted(workspace_crates().items()):
    check_readme(info["manifest"].parent, name)
    if f"`{name}`" not in overview:
        errors.append(f"{name}: not in docs/architecture/overview.md module map")

# Gradle modules (from Phase 3): any directory under app/ with a build.gradle.kts, except app/ itself.
app = ROOT / "app"
for gradle in sorted(app.glob("**/build.gradle.kts")):
    if gradle.parent != app and "build" not in gradle.parts:
        check_readme(gradle.parent, f"app/{gradle.parent.relative_to(app)}")

for f in REQUIRED_FILES:
    if not (ROOT / f).exists():
        errors.append(f"missing required doc: {f}")

adr_numbers = {p.name[:4] for p in (DOCS / "adr").glob("[0-9][0-9][0-9][0-9]-*.md")}
for md in list(ROOT.glob("docs/**/*.md")) + list(ROOT.glob("core/crates/*/README.md")) + [ROOT / "CLAUDE.md"]:
    for n in re.findall(r"ADRs?:?\s*(\d{4})", md.read_text()):
        if n not in adr_numbers:
            errors.append(f"{md.relative_to(ROOT)}: refers to ADR {n}, which doesn't exist")

fail(errors, "documentation rules")

#!/usr/bin/env python3
"""Checks every flow in docs/architecture/flows/:
- has a Status line, a Mermaid sequence diagram and a Steps section;
- only names modules that exist or are planned in allowed-deps.json."""
import re
from _common import DOCS, allowed, fail

rules = allowed()
crates = set(rules["crates"])
android = set(rules["android_modules"])
errors = []
for flow in sorted((DOCS / "architecture" / "flows").glob("*.md")):
    if flow.name == "README.md":
        continue
    text = flow.read_text()
    for needed in ("**Status:**", "```mermaid", "sequenceDiagram", "## Steps"):
        if needed not in text:
            errors.append(f"{flow.name}: missing {needed}")
    for name in set(re.findall(r"`(firl-[a-z-]+)", text)):
        if name not in crates:
            errors.append(f"{flow.name}: unknown crate `{name}`")
    for name in set(re.findall(r"`(:[a-z-]+)`", text)):
        if name not in android:
            errors.append(f"{flow.name}: unknown Android module `{name}`")
fail(errors, "flow documents")

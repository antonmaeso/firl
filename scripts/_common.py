"""Shared helpers for the firl check scripts. Python 3.9+ standard library only."""
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CORE = ROOT / "core"
DOCS = ROOT / "docs"
ALLOWED = DOCS / "architecture" / "allowed-deps.json"


def allowed():
    return json.loads(ALLOWED.read_text())


def cargo_metadata():
    res = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=CORE, capture_output=True, text=True,
    )
    if res.returncode != 0:
        print("✗ cargo metadata failed (is core/ a valid workspace?):")
        print(res.stderr.strip())
        sys.exit(1)
    return json.loads(res.stdout)


def workspace_crates():
    """name -> {"manifest": Path, "deps": [(name, kind)]} for crates in core/."""
    meta = cargo_metadata()
    crates = {}
    for pkg in meta["packages"]:
        crates[pkg["name"]] = {
            "manifest": pathlib.Path(pkg["manifest_path"]),
            "deps": [(d["name"], d["kind"] or "normal") for d in pkg["dependencies"]],
        }
    return crates


def fail(errors, what):
    if errors:
        print(f"✗ {what}: {len(errors)} problem(s)")
        for e in errors:
            print(f"  - {e}")
        sys.exit(1)
    print(f"✓ {what}")

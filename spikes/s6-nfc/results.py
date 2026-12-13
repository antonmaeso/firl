#!/usr/bin/env python3
"""Sums up the touches both phones recorded (Spike S6). Phones on adb.

    python3 spikes/s6-nfc/results.py
"""
import collections
import json
import os
import shutil
import statistics
import subprocess
import sys

ADB = shutil.which("adb") or os.path.expanduser("~/Library/Android/sdk/platform-tools/adb")
listed = subprocess.run([ADB, "devices"], capture_output=True, text=True, check=True).stdout
lines = []
for serial in [l.split("\t")[0] for l in listed.splitlines() if l.endswith("\tdevice")]:
    r = subprocess.run([ADB, "-s", serial, "shell", "run-as dev.firl.spike.nfc cat files/touches.jsonl"],
                       stdin=subprocess.DEVNULL, capture_output=True, text=True)
    lines += [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]
if not lines:
    sys.exit("no touches recorded yet")

swaps = collections.defaultdict(dict)
for l in lines:
    if l["sid"]:
        swaps[l["sid"]][l["role"]] = l
done = [s for s in swaps.values() if all(s.get(r, {}).get("result") == "ok" for r in ("reader", "card"))]
half = [s for s in swaps.values() if sorted(x["result"] for x in s.values()) == ["lost", "ok"]]
broken = [l for l in lines if l["role"] == "reader" and l["result"] == "lost"]


def spread(ms):
    return f"typically {statistics.median(ms):.0f} ms, worst {max(ms)} ms"


print(f"{len(done)} touches finished on both phones")
print(f"{len(broken)} links broke first and were tried again")
print(f"{len(half)} finished on one phone only")
if done:
    print("400 bytes each way: ", spread([s["reader"]["steps"][0] for s in done]))
    print("4096 bytes each way:", spread([s["reader"]["steps"][1] for s in done]))
    print("all of it:          ", spread([s["reader"]["ms"] for s in done]))
    print("who read first:     ", dict(collections.Counter(s["reader"]["phone"] for s in done)))
for why, n in collections.Counter(l["why"] for l in broken).most_common():
    print(f"  broke {n}×: {why}")

#!/usr/bin/env python3
"""The other people in the Maestro flows (e2e/): `firl` terminal phones,
driven over a small HTTP server on this computer (127.0.0.1 only).

    python3 scripts/maestro-peer.py --device SERIAL [--port 7357] [--relay URL]

scripts/maestro-tests.sh starts it. Maestro's scripts run on this computer,
not on the phone, so they reach it at http://127.0.0.1:PORT. Every answer is
JSON. Dev only: the phones are throwaway ones in a temporary folder, and it
logs nothing they say.

    GET /start?name=Carol                 -> {"contact": "contact-ab12…"}  (how the app names Carol)
    GET /code?name=Carol                  -> {"code": "…"}
    GET /meet?name=Carol&code=…           Carol uses the app's code
    GET /meet_each_other?a=Carol&b=Dave   two terminal phones meet
    GET /create?name=Carol&group=g&with=contact-…,contact-…
    GET /say?name=Carol&group=g&text=…
    GET /wait?name=Carol&group=g&text=…   until Carol has that message (60 s)
    GET /type_code?name=Carol             types Carol's code into the phone's focused field
                                          (adb: Maestro types 800 letters slower than a code lasts)
    GET /touch?name=Carol                 Carol's phone touches the phone, which shows Meet someone
                                          (files in the dev app's folder stand in for the radio);
                                          gives the emoji's names, to compare
    GET /confirm?name=Carol               Carol confirms the meeting
    GET /piece?name=Carol                 Carol's phone answers one recovery request (ADR 0069) with
                                          her key, which this script holds in place of a phone's chip
    GET /help?name=Carol&contact=1        Carol helps her contact number 1 recover, for ten minutes
    GET /contacts?name=Carol              how many contacts Carol has, and their names
    GET /later?hours=96                   every terminal phone's clock moves on (dev only)
    GET /find?name=Carol                  Carol looks in the directory now
    GET /lose                             the phone "is lost": firl dev's data is cleared (software
                                          keys again, as scripts/maestro-tests.sh does before a flow)
    GET /stop                             stops every terminal phone
"""
import argparse
import http.server
import importlib.util
import json
import pathlib
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.parse

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("two_computers", HERE / "two-computers.py")
two_computers = importlib.util.module_from_spec(spec)
spec.loader.exec_module(two_computers)

PUBLIC_RELAY = "https://euc1-1.relay.n0.iroh.link/"  # firl_net_iroh::public_test_relay


APP = "dev.firl.dev"
TOUCH = "files/phone/e2e-touch"  # FileTouch.kt, dev builds only


def is_prime(n):
    """Miller and Rabin, 40 rounds."""
    if any(n % p == 0 for p in (3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37)):
        return False
    d, r = n - 1, 0
    while d % 2 == 0:
        d, r = d // 2, r + 1
    for _ in range(40):
        x = pow(secrets.randbelow(n - 3) + 2, d, n)
        if x in (1, n - 1):
            continue
        for _ in range(r - 1):
            x = x * x % n
            if x == n - 1:
                break
        else:
            return False
    return True


def rsa_key():
    """A throwaway RSA-2048 key, (modulus, private exponent): what a phone's chip would hold."""
    e = 65537
    def prime():
        while True:
            p = secrets.randbits(1024) | (3 << 1022) | 1
            if p % e != 1 and is_prime(p):
                return p
    p, q = prime(), prime()
    return p * q, pow(e, -1, (p - 1) * (q - 1))


class People:
    def __init__(self, relay, adb, device):
        self.relay, self.adb, self.device = relay, adb, device
        self.folder = pathlib.Path(tempfile.mkdtemp(prefix="firl-maestro-"))
        self.phones = {}
        self.keys = {}

    def phone(self, name):
        if name not in self.phones:
            raise two_computers.Failed(f"{name} wasn't started")
        return self.phones[name][0]

    def start(self, name):
        if name in self.phones:
            return {"contact": self.phones[name][1]}
        phone = two_computers.Phone(name, two_computers.firl_args(self.folder / name, self.relay, True))
        phone.start()
        m = phone.wait(r"^firl \(dev\) — key (\w+)\.|^! (.*)")
        if not m[1]:
            raise two_computers.Failed(f"{name} didn't start: {m[2]}")
        self.phones[name] = (phone, f"contact-{m[1]}")
        return {"contact": self.phones[name][1]}

    def code(self, name):
        return {"code": self.phone(name).ask("code", r"^([0-9a-f]{100,})$")[1]}

    def type_code(self, name):
        code = self.code(name)["code"]
        assert re.fullmatch(r"[0-9a-f]+", code)  # nothing for the phone's shell to read
        # In pieces: of a long text, the end gets lost (as in phone-tests.py).
        for at in range(0, len(code), 100):
            subprocess.run([self.adb, "-s", self.device, "shell", "input", "text", code[at:at + 100]],
                           check=True, timeout=60)
        return {"typed": len(code), "code": code}

    def meet(self, name, code):
        said = self.phone(name).ask(f"meet {code}", r"^(Waiting|Met|!.*)", 60)[1]
        if said.startswith("!"):
            raise two_computers.Failed(f"{name}: {said}")
        return {"said": said}

    def ask(self, name, command, pattern, timeout=60):
        """What `name` says to `command`; its own refusal (`! …`) is a failure at once."""
        said = self.phone(name).ask(command, rf"{pattern}|^!.*", timeout)
        if said[0].startswith("!"):
            raise two_computers.Failed(f"{name}: {said[0]}")
        return said

    def app(self, *command):
        """Runs a command as firl dev, in its folder."""
        return subprocess.run([self.adb, "-s", self.device, "shell", "run-as", APP, *command],
                              timeout=60, stdin=subprocess.DEVNULL, capture_output=True, text=True).stdout

    def touch(self, name):
        ours = self.ask(name, "touch", r"^Touch ([0-9a-f]+)$")[1]
        self.app("rm", "-f", f"{TOUCH}/out")
        self.app("sh", "-c", f"'echo {ours} > {TOUCH}/in.half && mv {TOUCH}/in.half {TOUCH}/in'")
        end = time.time() + 30
        while not re.fullmatch(r"[0-9a-f]+", theirs := self.app("cat", f"{TOUCH}/out").strip()):
            if time.time() > end:
                # `in` still there: the app didn't look, or takes no touch now.
                there = " ".join(self.app("ls", TOUCH).split())
                raise two_computers.Failed(f"the phone didn't take the touch (in the folder: {there or 'nothing'}); "
                                           f"reading its answer gave {theirs[:60]!r}")
            time.sleep(0.3)
        self.ask(name, f"touched {theirs}", r"^Touched")
        while (said := self.ask(name, "emoji", r"^(No meeting yet\.|.*\? (.+))$"))[2] is None:
            if time.time() > end:
                raise two_computers.Failed(f"{name}: no emoji to compare")
            time.sleep(0.3)
        return {"emoji": said[2].split(", ")}

    def confirm(self, name):
        return {"said": self.ask(name, "confirm", r"^(Met|Waiting).*")[0]}

    def piece(self, name):
        if name not in self.keys:
            self.keys[name] = rsa_key()
        n, d = self.keys[name]
        end = time.time() + 90
        while time.time() < end:
            since = len(self.phone(name).lines)
            waiting = self.ask(name, f"pieces {n:0512x}", r"^(\d+) waiting\.$")[1]
            if waiting != "0":
                request, message = self.phone(name).wait(r"^asks (\S+) ([0-9a-f]+)$", since, 1).groups()
                self.ask(name, f"piece {request} {pow(int(message, 16), d, n):0512x}", r"^Answered")
                return {"answered": True}
            time.sleep(0.5)
        raise two_computers.Failed(f"{name}: nobody asked for a piece")

    def help(self, name, contact="1"):
        return {"said": self.ask(name, f"help {int(contact)}", r"^Helping .*")[0]}

    def contacts(self, name):
        phone = self.phone(name)
        since = len(phone.lines)
        phone.ask("contacts", r"^1\. ")
        phone.ask("id", r"^listening on")  # whatever `contacts` said came before this
        names = [m[1] for line in phone.lines[since:] if (m := re.match(r"\d+\. (.+)$", line))]
        print(f"{name} has {len(names)} contacts", file=sys.stderr, flush=True)
        return {"count": len(names), "names": names}

    def later(self, hours):
        for name in self.phones:
            self.ask(name, f"later {int(hours)}", r"^Clock moved on")
        return {"hours": int(hours)}

    def find(self, name):
        self.ask(name, "find", r"^Looked\.", 120)
        for line in self.phone(name).lines:
            if line.startswith("probe: "):
                print(name, line, file=sys.stderr, flush=True)
        self.phone(name).lines[:] = [l for l in self.phone(name).lines if not l.startswith("probe: ")]
        return {"looked": True}

    def lose(self):
        run = lambda *a: subprocess.run([self.adb, "-s", self.device, "shell", *a], check=False, timeout=60,
                                        capture_output=True)
        run("pm", "clear", APP)
        run("pm", "grant", APP, "android.permission.POST_NOTIFICATIONS")
        run("run-as", APP, "sh", "-c", f"'mkdir -p {TOUCH} && touch files/phone/e2e-software-keys'")
        # A second after the clear, Android kills whatever still runs for the
        # app's removed task: also an app started again meanwhile, which then
        # never shows a screen. Let that pass first.
        time.sleep(3)
        return {"lost": True}

    def meet_each_other(self, a, b):
        # As two-computers.py: both codes first, then each meets.
        pa, pb = self.phone(a), self.phone(b)
        code_a, code_b = self.code(a)["code"], self.code(b)["code"]
        pa.ask(f"meet {code_b}", r"^(Waiting|Met)")
        pb.ask(f"meet {code_a}", r"^Met ")
        return {"met": True}

    def create(self, name, group, with_):
        p = self.phone(name)
        numbers = [p.number("contacts", c) for c in with_.split(",")]
        said = p.ask(f"create {group} {' '.join(numbers)}", r"^(Created.*|!.*)", 60)[1]
        if said.startswith("!"):
            raise two_computers.Failed(f"{name}: {said}")
        return {"said": said}

    def say(self, name, group, text):
        self.phone(name).say(group, text)
        return {"said": True}

    def wait(self, name, group, text):
        p = self.phone(name)
        p.wait(rf"^\[{re.escape(group)}\] contact-\w+: {re.escape(text)}$", 0, 60)
        return {"got": True}

    def stop(self):
        for phone, _ in self.phones.values():
            phone.close()
        self.phones.clear()
        self.keys.clear()
        shutil.rmtree(self.folder, ignore_errors=True)
        self.folder.mkdir()
        return {"stopped": True}


def serve(people, port):
    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            url = urllib.parse.urlsplit(self.path)
            q = {k: v[0] for k, v in urllib.parse.parse_qs(url.query).items()}
            action = url.path.strip("/")
            if "with" in q:
                q["with_"] = q.pop("with")
            try:
                if action not in ("start", "code", "type_code", "meet", "meet_each_other", "create", "say", "wait",
                                  "stop", "touch", "confirm", "piece", "help", "contacts", "later", "find",
                                  "lose"):
                    raise two_computers.Failed(f"no such thing: {action}")
                body, status = getattr(people, action)(**q), 200
            except (two_computers.Failed, TypeError, subprocess.SubprocessError) as e:
                body, status = {"error": str(e)}, 500
                print(f"/{action}: {e}", file=sys.stderr, flush=True)
            data = json.dumps(body).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *args):
            pass  # nothing logged: the queries hold message texts

    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
    print(f"maestro-peer on http://127.0.0.1:{port}", flush=True)
    try:
        server.serve_forever()
    finally:
        people.stop()
        shutil.rmtree(people.folder, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--device", required=True, help="the phone's serial, as `adb devices` lists it")
    ap.add_argument("--adb", default=shutil.which("adb") or str(pathlib.Path.home() / "Library/Android/sdk/platform-tools/adb"))
    ap.add_argument("--port", type=int, default=7357)
    ap.add_argument("--relay", default=PUBLIC_RELAY)
    args = ap.parse_args()
    if not two_computers.FIRL.exists():
        sys.exit("needs the terminal client: cd core && cargo build --release -p firl-cli")
    try:
        serve(People(args.relay, args.adb, args.device), args.port)
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()

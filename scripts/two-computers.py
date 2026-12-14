#!/usr/bin/env python3
"""Sends test messages from this computer to a phone on another one.

    python3 scripts/two-computers.py --setup --linux me@192.168.1.60
    python3 scripts/two-computers.py --linux me@192.168.1.60 --relay http://192.168.1.50:3340
    python3 scripts/two-computers.py --linux ... --relay ... --chat

Dev only. Alice and Carol are `firl` phones here, Bob is one on the other
computer. Bob answers messages such as `echo hello`, through the chat. SSH
only copies and starts Bob, swaps the meeting codes (instead of meeting in
person) and takes him offline on purpose: every test message and answer
travels through firl. `--linux local` runs Bob here, to try the harness.

Bob knows a fixed list of commands and never runs a shell, so a message
can't run programs on his computer.
"""
import argparse
import hashlib
import json
import pathlib
import platform
import re
import shlex
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse

ROOT = pathlib.Path(__file__).resolve().parent.parent
FIRL = ROOT / "core/target/release/firl"
REMOTE = "firl-test"  # folder in the other computer's home
MESSAGE = re.compile(r"^\[(\S+)\] (contact-\w+): (.*)$")
COMMAND = re.compile(r"^#(\d+) (\S+) ?(.*)$")


# ---------- Bob's commands ----------

def answers(command, rest):
    """Bob's answers to one message. Add new commands here."""
    if command == "echo":
        return [rest]
    if command == "ping":
        return ["pong"]
    if command == "system":
        return [f"{platform.system()} {platform.machine()}"]
    if command == "sha":
        return [hashlib.sha256(rest.encode()).hexdigest()]
    if command == "count" and rest.isdigit() and 1 <= int(rest) <= 100:
        return [f"{i} of {rest}" for i in range(1, int(rest) + 1)]
    if command == "big" and rest.isdigit() and 1 <= int(rest) <= 100_000:
        return ["x" * int(rest)]
    return [f"unknown command: {command}"]


# ---------- phones ----------

class Phone:
    """A `firl` process, driven through its terminal commands."""

    def __init__(self, name, args, on_line=None):
        self.name, self.args, self.on_line = name, args, on_line
        self.lines = []
        self.changed = threading.Condition()
        self.proc = None

    def start(self):
        self.proc = subprocess.Popen(
            self.args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, text=True, encoding="utf-8", bufsize=1)
        threading.Thread(target=self._read, args=(self.proc,), daemon=True).start()

    def _read(self, proc):
        for line in proc.stdout:
            self.heard(line.rstrip("\n"))

    def heard(self, line):
        with self.changed:
            self.lines.append(line)
            self.changed.notify_all()
        if self.on_line:
            self.on_line(line)

    def type(self, line):
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()

    def kill(self):
        """Dies on the spot, like a phone whose battery runs out."""
        self.proc.kill()
        self.proc.wait()

    def close(self):
        if self.proc and self.proc.poll() is None:
            self.kill()

    # What follows works the same for a phone here or elsewhere.

    def wait(self, pattern, since=0, timeout=60):
        """The first match of `pattern` in what it said from line `since` on."""
        end = time.time() + timeout
        with self.changed:
            while True:
                for line in self.lines[since:]:
                    if m := re.search(pattern, line):
                        return m
                left = end - time.time()
                if left <= 0:
                    said = [l[:120] for l in self.lines[since:][-3:]]
                    raise Failed(f"{self.name}: nothing like “{pattern}” in {timeout} s; it said {said}")
                self.changed.wait(left)

    def ask(self, command, pattern, timeout=60):
        since = len(self.lines)
        self.type(command)
        return self.wait(pattern, since, timeout)

    def number(self, listing, name, timeout=60):
        """The number `contacts` or `groups` gives `name`."""
        end = time.time() + timeout
        while True:
            try:
                return self.ask(listing, rf"^(\d+)\. {re.escape(name)}\b", 5)[1]
            except Failed:
                if time.time() > end:
                    raise

    def say(self, group, text):
        self.type(f"say {self.number('groups', group)} {text}")

    def messages(self, group):
        """Texts from others, once each (a restart prints old ones again)."""
        with self.changed:
            found = [MESSAGE.match(l) for l in self.lines]
        return list(dict.fromkeys(m[3] for m in found if m and m[1] == group))


class FarPhone(Phone):
    """Bob: a phone on the other computer, behind `--agent`."""

    def _read(self, proc):
        for line in proc.stdout:
            try:
                said = json.loads(line)
            except ValueError:
                said = {"line": f"! {line.rstrip()}"}  # e.g. an ssh error
            self.heard(said["line"])

    def _do(self, what, line=""):
        super().type(json.dumps({"do": what, "line": line}))

    def type(self, line):
        self._do("type", line)

    def offline(self):
        since = len(self.lines)
        self._do("kill")
        self.wait("^agent: phone stopped$", since)

    def online(self):
        self._do("start")

    def close(self):
        if self.proc and self.proc.poll() is None:
            try:
                self.proc.stdin.close()  # the agent stops its phone and cleans up
                self.proc.wait(10)
            except (OSError, subprocess.TimeoutExpired):
                self.proc.kill()


def firl_args(folder, relay, direct):
    return [str(FIRL), "--dir", str(folder), "--relay", relay] + ([] if direct else ["--relay-only"])


def check_relay(relay):
    url = urllib.parse.urlsplit(relay)
    try:
        socket.create_connection((url.hostname, url.port or (443 if url.scheme == "https" else 80)), timeout=5).close()
    except (OSError, TypeError) as e:
        raise Failed(f"can't reach the relay {relay} from {platform.node()}: {e}")


def agent(args):
    """Runs on Bob's computer until its input closes."""
    out = threading.Lock()

    def tell(line):
        with out:
            print(json.dumps({"line": line}), flush=True)

    done = set()

    def on_line(line):
        tell(line)
        m = MESSAGE.match(line)
        c = m and COMMAND.match(m[3])
        # A restarted phone prints old messages again: answer each once.
        if c and (m[2], c[1]) not in done:
            done.add((m[2], c[1]))
            threading.Thread(target=answer, args=(m[1], *c.groups()), daemon=True).start()

    def answer(group, number, command, rest):
        for text in answers(command, rest):
            bob.say(group, f"#{number} {text}")

    try:
        check_relay(args.relay)
    except Failed as e:
        return tell(f"! {e}")
    if not FIRL.exists():
        return tell("! firl isn't built here: run with --setup first")
    with tempfile.TemporaryDirectory(prefix="firl-bob-") as tmp:
        bob = Phone("Bob", firl_args(tmp, args.relay, args.direct), on_line)
        bob.start()
        try:
            for line in sys.stdin:
                order = json.loads(line)
                if order["do"] == "type":
                    bob.type(order["line"])
                elif order["do"] == "kill":
                    bob.kill()
                    tell("agent: phone stopped")
                elif order["do"] == "start":
                    bob.start()
        finally:
            bob.close()


# ---------- the test run ----------

class Failed(Exception):
    pass


def expect(condition, why):
    if not condition:
        raise Failed(why)


class Run:
    def __init__(self, alice, bob, carol, local):
        self.alice, self.bob, self.carol, self.local = alice, bob, carol, local
        self.next = int(time.time()) % 100_000 * 1000  # unique command numbers

    def send(self, text, group="duo", by=None):
        self.next += 1
        (by or self.alice).say(group, f"#{self.next} {text}")
        return self.next

    def reply(self, number, group="duo", to=None, timeout=60):
        pattern = rf"^\[{group}\] contact-\w+: #{number} (.*)$"
        return (to or self.alice).wait(pattern, timeout=timeout)[1]

    def call(self, text, **kw):
        return self.reply(self.send(text), **kw)

    def meet(self, a, b):
        codes = [p.ask("code", r"^([0-9a-f]{100,})$")[1] for p in (a, b)]
        a.ask(f"meet {codes[1]}", "^(Waiting|Met)")
        b.ask(f"meet {codes[0]}", "^Met")

    def prepare(self):
        for p in (self.alice, self.bob, self.carol):
            p.start()
        for p in (self.alice, self.bob, self.carol):
            started = p.wait(r"^firl \(dev\) — key (\w+)\.|^! (.*)")
            expect(started[1], f"{p.name} didn't start: {started[2]}")
            p.contact = f"contact-{started[1]}"
        time.sleep(3)  # let everyone reach the relay
        self.meet(self.alice, self.bob)
        self.meet(self.alice, self.carol)
        self.meet(self.carol, self.bob)
        bob, carol = (self.alice.number("contacts", p.contact) for p in (self.bob, self.carol))
        self.alice.ask(f"create duo {bob}", "^Created duo")
        self.alice.ask(f"create trio {bob} {carol}", "^Created trio")
        for p, g in ((self.bob, "duo"), (self.bob, "trio"), (self.carol, "trio")):
            p.number("groups", g)


# Scenarios: one function each, run in this order. The docstring is the name.

def echo(r):
    """echo hello"""
    got = r.call("echo hello")
    expect(got == "hello", f"got “{got}”")


def system(r):
    """the answer comes from the other computer"""
    got = r.call("system")
    expect(r.local or got.startswith("Linux"), f"it says it is “{got}”")
    return got


def latency(r):
    """ping, ten times"""
    took = []
    for _ in range(10):
        start = time.time()
        expect(r.call("ping") == "pong", "no pong")
        took.append(time.time() - start)
    return f"there and back: typically {sorted(took)[5]:.1f} s, worst {max(took):.1f} s"


def special(r):
    """accents, emoji and symbols"""
    text = "¿Qué tal? 日本語 🦀 <b>&amp; \"quotes\" $HOME `date` ; ls"
    got = r.call(f"echo {text}")
    expect(got == text, f"got “{got}”")


def no_shell(r):
    """🔒 a message can't run a program"""
    got = r.call("touch /tmp/firl-was-here")
    expect(got == "unknown command: touch", f"got “{got}”")


def long_message(r):
    """a 50,000-character message each way"""
    text = "".join(hashlib.sha256(str(i).encode()).hexdigest() for i in range(782))[:50_000]
    got = r.call(f"sha {text}")
    expect(got == hashlib.sha256(text.encode()).hexdigest(), "it arrived changed")
    expect(r.call("big 50000") == "x" * 50_000, "the answer arrived changed")


def burst(r):
    """20 messages at once: all answered, in order"""
    numbers = [r.send(f"echo message {i}") for i in range(20)]
    for i, n in enumerate(numbers):
        expect(r.reply(n, timeout=120) == f"message {i}", f"wrong answer to {i}")
    n = r.send("count 20")
    r.alice.wait(rf"#{n} 20 of 20$", timeout=120)
    got = [m.split(" ", 1)[1] for m in r.alice.messages("duo") if m.startswith(f"#{n} ")]
    expect(got == [f"{i} of 20" for i in range(1, 21)], f"got {got}")


def three(r):
    """a group of three: everyone sees everything"""
    n = r.send("echo hi both", group="trio")
    r.reply(n, "trio", to=r.alice)
    r.carol.wait(rf"^\[trio\] {r.alice.contact}: #{n} echo hi both$")
    r.carol.wait(rf"^\[trio\] {r.bob.contact}: #{n} hi both$")
    n = r.send("echo from carol", group="trio", by=r.carol)
    expect(r.reply(n, "trio", to=r.carol) == "from carol", "wrong answer")
    r.alice.wait(rf"^\[trio\] {r.carol.contact}: #{n} echo from carol$")


def far_offline(r):
    """the other computer's phone dies, misses three messages, catches up"""
    r.bob.offline()
    numbers = [r.send(f"echo missed {i}") for i in range(3)]
    time.sleep(10)
    expect(not any(m.startswith(f"#{numbers[0]} ") for m in r.alice.messages("duo")), "Bob wasn't offline")
    start = time.time()
    r.bob.online()
    for i, n in enumerate(numbers):
        expect(r.reply(n, timeout=120) == f"missed {i}", f"wrong answer to {i}")
    return f"caught up in {time.time() - start:.0f} s"


def near_offline(r):
    """this computer's phone dies; the group goes on; it catches up"""
    r.alice.kill()
    n = r.send("echo while alice was away", group="trio", by=r.carol)
    r.reply(n, "trio", to=r.carol, timeout=120)
    start = time.time()
    r.alice.start()
    r.alice.wait(rf"^\[trio\] {r.carol.contact}: #{n} ", timeout=120)
    r.alice.wait(rf"^\[trio\] {r.bob.contact}: #{n} while alice was away$", timeout=120)
    return f"caught up in {time.time() - start:.0f} s"


SCENARIOS = [echo, system, latency, special, no_shell, long_message, burst, three, far_offline, near_offline]


def run_all(r, only):
    failed = 0
    for s in SCENARIOS:
        if only and s.__name__ not in only:
            continue
        live = sys.stdout.isatty()
        if live:
            print(f"  …  {s.__doc__}", end="\r", flush=True)
        start = time.time()
        try:
            note, mark = s(r), "ok  "
        except (Failed, OSError) as e:
            note, mark = str(e), "FAIL"
            failed += 1
        print(f"{mark} {s.__doc__}  ({time.time() - start:.1f} s)" + (f"\n       {note}" if note else ""), flush=True)
    print(f"\n{'All passed.' if not failed else f'{failed} failed.'}")
    return failed


def chat(r):
    print("Type a message for Bob: echo <text>, ping, system, sha <text>, count <n>, big <n>.\n"
          "`offline` and `online` stop and restart his phone. Ctrl-D ends.", flush=True)
    sent, shown = {}, set()

    def on_line(line):
        m = MESSAGE.match(line)
        a = m and re.match(r"^#(\d+) (.*)$", m[3])
        if a and int(a[1]) in sent and m[3] not in shown:
            shown.add(m[3])
            command, at = sent[int(a[1])]
            text = a[2] if len(a[2]) <= 200 else f"{a[2][:200]}… ({len(a[2])} characters)"
            print(f"\rbob> {text}   ({command[:30]}, {time.time() - at:.1f} s)\nyou> ", end="", flush=True)

    r.alice.on_line = on_line
    while True:
        try:
            line = " ".join(input("you> ").split())
        except EOFError:
            return print()
        if line == "offline":
            r.bob.offline()
            print("Bob's phone is off. Messages you send now wait for him.")
        elif line == "online":
            r.bob.online()
        elif line:
            # Remembered before it's sent, so even a fast answer finds it.
            sent[r.next + 1] = (line, time.time())
            r.send(line)


# ---------- the other computer ----------

def ssh(host, script):
    return ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "ServerAliveInterval=15", "--", host, script]


def set_up(host):
    """Copies the last commit to the other computer and builds firl there."""
    print(f"Copying the last commit to {host}:~/{REMOTE} …", flush=True)
    archive = subprocess.Popen(["git", "-C", str(ROOT), "archive", "HEAD", "core", "scripts"], stdout=subprocess.PIPE)
    subprocess.run(ssh(host, f"mkdir -p ~/{REMOTE} && tar -x -C ~/{REMOTE}"), stdin=archive.stdout, check=True)
    print("Building firl there (about 10 minutes the first time) …", flush=True)
    subprocess.run(ssh(host, f'PATH="$HOME/.cargo/bin:$PATH"; cd ~/{REMOTE}/core && cargo build --release -p firl-cli'), check=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--linux", metavar="USER@HOST", help="the other computer, or `local` to run Bob here")
    ap.add_argument("--relay", help="the relay, e.g. http://192.168.1.50:3340")
    ap.add_argument("--setup", action="store_true", help="copy firl to the other computer and build it")
    ap.add_argument("--chat", action="store_true", help="type messages yourself instead of running the scenarios")
    ap.add_argument("--only", nargs="+", choices=[s.__name__ for s in SCENARIOS], help="run just these scenarios")
    ap.add_argument("--direct", action="store_true", help="allow direct connections (default: everything through the relay)")
    ap.add_argument("--agent", action="store_true", help=argparse.SUPPRESS)
    args = ap.parse_args()
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    if args.agent:
        return agent(args)
    if not args.linux or args.linux.startswith("-"):
        ap.error("--linux is needed: user@host, or `local`")
    local = args.linux == "local"
    if args.setup and not local:
        set_up(args.linux)
    if not args.relay:
        return print("Ready. Now run it with --relay.") if args.setup else ap.error("--relay is needed")
    if not FIRL.exists():
        sys.exit("build firl first: cd core && cargo build --release -p firl-cli")
    check_relay(args.relay)

    rest = ["--agent", "--relay", args.relay] + (["--direct"] if args.direct else [])
    if local:
        far = [sys.executable, "-u", __file__] + rest
    else:
        far = ssh(args.linux, f"exec python3 -u ~/{REMOTE}/scripts/two-computers.py {shlex.join(rest)}")
    with tempfile.TemporaryDirectory(prefix="firl-near-") as tmp:
        alice, carol = (Phone(n, firl_args(f"{tmp}/{n}", args.relay, args.direct)) for n in ("Alice", "Carol"))
        bob = FarPhone("Bob", far)
        r = Run(alice, bob, carol, local)
        try:
            print("Everyone meets and starts their groups …", flush=True)
            r.prepare()
            print(f"Alice and Carol are here, Bob is on {args.linux}.\n", flush=True)
            return chat(r) if args.chat else run_all(r, args.only)
        finally:
            for p in (alice, bob, carol):
                p.close()


if __name__ == "__main__":
    try:
        sys.exit(1 if main() else 0)
    except Failed as e:
        sys.exit(f"Failed: {e}")
    except subprocess.CalledProcessError as e:
        sys.exit(f"Failed: {shlex.join(map(str, e.cmd))[:200]}")
    except KeyboardInterrupt:
        sys.exit(130)

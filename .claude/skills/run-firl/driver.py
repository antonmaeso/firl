#!/usr/bin/env python3
"""Drives several `firl` phones on this computer from a script on stdin.

    python3 .claude/skills/run-firl/driver.py smoke
    python3 .claude/skills/run-firl/driver.py [--relay URL|local] [--state DIR] <<'END'
    meet alice bob
    alice: create pals 1
    alice: say 1 hello
    wait bob hello
    END

Dev only. Phones start the first time they are named. The whole conversation
is printed, one `name> typed` or `name| said` per line. Stops at the first
problem with exit code 1. See SKILL.md for the commands.
"""
import argparse
import pathlib
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time

ROOT = pathlib.Path(__file__).resolve().parents[3]
NAME = re.compile(r"^[a-z][a-z0-9]*$")
CODE = re.compile(r"^\S{80,}$")
MESSAGE = re.compile(r"^\[\S+\] contact-\w+: ")


class Failed(Exception):
    pass


def show(text):
    print(text if len(text) <= 200 else f"{text[:60]}… ({len(text)} characters)", flush=True)


class Phone:
    """One `firl` process."""

    def __init__(self, name, folder, firl, relay, quick):
        self.name, self.relay = name, relay
        self.args = [str(firl), "--dir", str(folder)]
        # Without a relay, phones are reached on this computer only.
        self.args += ["--relay", relay] if relay else ["--bind", "127.0.0.1:0"]
        if relay and not quick:
            self.args.append("--relay-only")
        self.proc, self.lines, self.marks = None, [], 0
        self.changed = threading.Condition()
        self.quiet = False  # hides the driver's own `id` and `direct`
        self.read_to = 0  # `wait` looks at what came after the last match

    def start(self):
        self.proc = subprocess.Popen(
            self.args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, text=True, encoding="utf-8", bufsize=1)
        threading.Thread(target=self._read, args=(self.proc,), daemon=True).start()
        self._until(r"Type help", len(self.lines), 60)
        self.read_to = len(self.lines)

    def _read(self, proc):
        for line in proc.stdout:
            line = line.rstrip("\n")
            if not self.quiet and "unknown command driver-mark-" not in line:
                show(f"{self.name}| {line}")
            with self.changed:
                self.lines.append(line)
                self.changed.notify_all()
        proc.wait()
        with self.changed:
            self.changed.notify_all()

    def _until(self, pattern, since, timeout, messages=False):
        """Index of the first line (or message text) from `since` on that matches."""
        end = time.time() + timeout
        with self.changed:
            while True:
                for i in range(since, len(self.lines)):
                    line = self.lines[i]
                    message = MESSAGE.match(line)
                    if messages:
                        line = line[message.end():] if message else None
                    if line is not None and re.search(pattern, line):
                        return i
                if self.proc.poll() is not None:
                    raise Failed(f"{self.name} stopped (exit code {self.proc.returncode}): {self.lines[-1:]}")
                left = end - time.time()
                if left <= 0:
                    raise Failed(f"{self.name} didn't say /{pattern}/ within {timeout:.0f} s")
                self.changed.wait(min(left, 1))

    def wait(self, pattern, timeout):
        """Waits for someone's message. Only looks at those: a search through
        everything would find "one" in "send it to the other phone"."""
        self.read_to = self._until(pattern, self.read_to, timeout, messages=True) + 1

    def run(self, command, timeout=90):
        """Types a command and returns what it printed. The prompt has no
        "done" sign, but it runs one command at a time: so an unknown one
        typed next is answered once this one is finished."""
        since, self.marks = len(self.lines), self.marks + 1
        mark = f"driver-mark-{self.marks}"
        self.proc.stdin.write(f"{command}\n{mark}\n")
        self.proc.stdin.flush()
        end = self._until(rf"unknown command {mark} ", since, timeout)
        return self.lines[since:end]

    def stop(self):
        """Quits like a user would."""
        if self.proc and self.proc.poll() is None:
            try:
                self.proc.stdin.write("quit\n")
                self.proc.stdin.flush()
                self.proc.wait(10)
            except (OSError, subprocess.TimeoutExpired):
                self.proc.kill()
                self.proc.wait()


class Session:
    def __init__(self, state, firl, relay, quick):
        self.state, self.firl, self.relay, self.quick = state, firl, relay, quick
        self.phones = {}

    def phone(self, name):
        if not NAME.match(name):
            raise Failed(f"{name!r} isn't a phone name (lower-case letters and digits)")
        if name not in self.phones:
            self.phones[name] = Phone(name, self.state / name, self.firl, self.relay, self.quick)
            self.start(name)
        p = self.phones[name]
        if p.proc.poll() is not None:
            raise Failed(f"{name} is stopped (use: start {name})")
        return p

    def start(self, name):
        phone = self.phones[name]
        phone.start()
        if not self.relay:
            # Its port is new each time: tell everyone, both ways.
            for other in self.phones.values():
                if other is not phone and other.proc.poll() is None:
                    phone.quiet = other.quiet = True
                    other.run("direct " + self.address(phone))
                    phone.run("direct " + self.address(other))
                    phone.quiet = other.quiet = False

    @staticmethod
    def address(phone):
        said = "\n".join(phone.run("id"))
        endpoint = re.search(r"endpoint ([0-9a-f]{64})", said)
        port = re.search(r"127\.0\.0\.1:(\d+)", said)
        if not endpoint or not port:
            raise Failed(f"{phone.name}: no address in: {said}")
        return f"{endpoint[1]} 127.0.0.1:{port[1]}"

    def typed(self, name, command):
        phone = self.phone(name)
        show(f"{name}> {command}")
        return phone.run(command)

    def meet(self, a, b):
        self.phone(a), self.phone(b)
        codes = []
        for name in (a, b):
            code = next((l for l in self.typed(name, "code") if CODE.match(l)), None)
            if not code:
                raise Failed(f"{name} showed no code")
            codes.append(code)
        # Just started, they may not be connected to the relay yet: then both
        # say "Waiting", and pasting the same code again completes it.
        said = []
        for _ in range(6):
            for name, code in ((a, codes[1]), (b, codes[0])):
                said = self.typed(name, f"meet {code}")
                if any(l.startswith("Met ") for l in said):
                    return
                if any(l.startswith("! ") for l in said):
                    raise Failed(f"{a} and {b} didn't meet: {said}")
            time.sleep(2)
        raise Failed(f"{a} and {b} didn't meet: {said}")

    def do(self, line):
        if m := re.match(r"([a-z][a-z0-9]*): *(.+)$", line):
            for said in self.typed(m[1], m[2]):
                if said.startswith("! "):
                    raise Failed(f"{m[1]}: {said}")
            return
        word, *rest = line.split(None, 2)
        if word == "refused" and len(rest) == 2:
            name = rest[0].rstrip(":")
            if not any(l.startswith("! ") for l in self.typed(name, rest[1])):
                raise Failed(f"{name} should have refused: {rest[1]}")
        elif word == "meet" and len(rest) == 2:
            self.meet(*rest)
        elif word == "wait" and len(rest) == 2:
            self.phone(rest[0]).wait(rest[1], 60)
        elif word == "stop" and len(rest) == 1:
            self.phone(rest[0]).stop()
            show(f"{rest[0]} stopped")
        elif word == "start" and len(rest) == 1:
            if rest[0] in self.phones and self.phones[rest[0]].proc.poll() is not None:
                self.start(rest[0])
            else:
                self.phone(rest[0])
        elif word == "sleep" and len(rest) == 1:
            time.sleep(float(rest[0]))
        else:
            raise Failed(f"don't understand: {line}")

    def close(self):
        for p in self.phones.values():
            p.stop()


SMOKE = r"""
meet alice bob
alice: create pals 1
alice: say 1 hello bob 🦀
wait bob ^hello bob 🦀$
bob: say 1 hi alice
wait alice ^hi alice$
stop bob
alice: say 1 while you were out
start bob
wait bob while you were out
bob: read 1
meet alice carol
refused alice: add 1 2
meet bob carol
alice: add 1 2
alice: say 1 welcome carol
wait carol welcome carol
"""


def local_relay(folder):
    """Our own relay on a free port, so a running one isn't disturbed."""
    binary = shutil.which("iroh-relay") or pathlib.Path.home() / ".cargo/bin/iroh-relay"
    if not pathlib.Path(binary).exists():
        raise Failed("iroh-relay isn't installed (see Prerequisites in SKILL.md)")
    with socket.create_server(("127.0.0.1", 0)) as s:
        port = s.getsockname()[1]
    config = folder / "relay.toml"
    config.write_text(f'http_bind_addr = "127.0.0.1:{port}"\nenable_metrics = false\n')
    proc = subprocess.Popen([binary, "--dev", "-c", config], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(100):
        try:
            socket.create_connection(("127.0.0.1", port), 1).close()
            return proc, f"http://127.0.0.1:{port}"
        except OSError:
            if proc.poll() is not None:
                break
            time.sleep(0.1)
    proc.kill()
    raise Failed("the local relay didn't start")


def main():
    ap = argparse.ArgumentParser(description="Drives firl phones from a script on stdin.")
    ap.add_argument("what", nargs="?", choices=["smoke"], help="run the built-in script")
    ap.add_argument("--relay", help="a relay's URL, or `local` to start one; default: direct connections")
    ap.add_argument("--direct-too", action="store_true", help="with --relay, also allow direct connections")
    ap.add_argument("--state", type=pathlib.Path, help="keep the phones in this folder, to go on later")
    ap.add_argument("--firl", type=pathlib.Path, default=ROOT / "core/target/debug/firl")
    args = ap.parse_args()
    if not args.firl.exists():
        sys.exit(f"{args.firl} doesn't exist: (cd core && cargo build -p firl-cli)")

    temp = tempfile.TemporaryDirectory(prefix="firl-driver-")
    state = args.state or pathlib.Path(temp.name)
    state.mkdir(parents=True, exist_ok=True)
    relay_proc, session, status = None, None, 0
    # `timeout` and `kill` must clean up like Ctrl-C does.
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    try:
        relay = args.relay
        if relay == "local":
            relay_proc, relay = local_relay(pathlib.Path(temp.name))
        session = Session(state, args.firl, relay, args.direct_too)
        for line in SMOKE.splitlines() if args.what else sys.stdin:
            line = line.strip()
            if line and not line.startswith("#"):
                session.do(line)
        print("OK")
    except (Failed, OSError) as e:
        print(f"FAILED: {e}", flush=True)
        status = 1
    except KeyboardInterrupt:
        status = 130
    finally:
        if session:
            session.close()
        if relay_proc:
            relay_proc.terminate()
            relay_proc.wait()
        temp.cleanup()
    sys.exit(status)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Two firl phones side by side in the browser, talking through a relay.

    python3 scripts/relay-demo.py http://192.168.1.50:3340

Dev only. Starts two throwaway `firl` phones (`--relay-only`) and serves a
page on this computer only. The phones reach the relay through a small
forwarder in this script, so the page can cut the connection and restore it
without touching the relay. Ctrl-C stops everything and deletes the phones.
"""
import argparse
import collections
import http.server
import json
import pathlib
import secrets
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import webbrowser

ROOT = pathlib.Path(__file__).resolve().parent.parent
FIRL = ROOT / "core/target/release/firl"
TOKEN = secrets.token_hex(16)
events = collections.deque(maxlen=200)


def log(text):
    events.append({"at": time.strftime("%H:%M:%S"), "text": text})


class Link:
    """Forwards TCP connections to the relay, unless cut."""

    def __init__(self, host, port):
        self.target = (host, port)
        self.up = True
        self.bytes = 0
        self.socks = set()
        self.lock = threading.Lock()
        self.server = socket.create_server(("127.0.0.1", 0))
        self.port = self.server.getsockname()[1]
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self):
        while True:
            client, _ = self.server.accept()
            threading.Thread(target=self._serve, args=(client,), daemon=True).start()

    def _serve(self, client):
        if not self.up:
            client.close()
            return
        try:
            relay = socket.create_connection(self.target, timeout=5)
            relay.settimeout(None)
        except OSError:
            client.close()
            return
        with self.lock:
            # Cut while we were connecting: don't let this one slip through.
            if self.up:
                self.socks |= {client, relay}
            else:
                client.close()
                relay.close()
                return
        threading.Thread(target=self._pump, args=(client, relay), daemon=True).start()
        self._pump(relay, client)

    def _pump(self, src, dst):
        try:
            while data := src.recv(65536):
                dst.sendall(data)
                with self.lock:
                    self.bytes += len(data)
        except OSError:
            pass
        for s in (src, dst):
            self._close(s)

    def _close(self, s):
        with self.lock:
            self.socks.discard(s)
        try:
            s.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        s.close()

    def connections(self):
        with self.lock:
            return len(self.socks) // 2

    def set_up(self, up):
        with self.lock:
            self.up = up
            live = list(self.socks)
        if not up:
            for s in live:
                self._close(s)


class Phone:
    """One `firl` process, driven through its terminal commands."""

    def __init__(self, name, folder, relay):
        self.name = name
        self.got = []  # (text, when) from the other phone
        self.sent = []  # (text, when)
        self.lines = []
        self.changed = threading.Condition()
        self.proc = subprocess.Popen(
            [FIRL, "--dir", folder, "--relay", relay, "--relay-only"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            bufsize=1,
        )
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.proc.stdout:
            line = line.rstrip("\n")
            with self.changed:
                self.lines.append(line)
                if line.startswith("[pals] "):
                    self.got.append((line.split(": ", 1)[-1], time.time()))
                    log(f"{self.name} received message {len(self.got)}")
                elif line.startswith("! "):
                    log(f"{self.name}: {line[2:]}")
                self.changed.notify_all()
        log(f"{self.name} stopped")

    def type(self, command):
        self.proc.stdin.write(command + "\n")
        self.proc.stdin.flush()

    def wait(self, find, timeout=30):
        """The first result of `find(lines)` that isn't None."""
        end = time.time() + timeout
        with self.changed:
            while (found := find(self.lines)) is None:
                if not self.changed.wait(end - time.time()) and time.time() >= end:
                    raise TimeoutError(f"{self.name} didn't answer; it said: {self.lines[-3:]}")
            return found

    def code(self):
        self.type("code")

        def find(lines):
            for i, l in enumerate(lines[:-1]):
                if l.startswith("Your code"):
                    return lines[i + 1]

        return self.wait(find)

    def say(self, text):
        self.sent.append((text, time.time()))
        log(f"{self.name} sent message {len(self.sent)}")
        self.type(f"say 1 {text}")


def starting(prefix):
    return lambda lines: next((l for l in lines if l.startswith(prefix)), None)


def set_up(a, b):
    """The two phones meet and start a group."""
    time.sleep(3)  # let both reach the relay
    code_a, code_b = a.code(), b.code()
    a.type(f"meet {code_b}")
    a.wait(starting("Waiting"))
    b.type(f"meet {code_a}")
    b.wait(starting("Met"))
    log("Alice and Bob met")
    a.type("create pals 1")
    a.wait(starting("Created"))
    for _ in range(20):
        b.type("groups")
        try:
            b.wait(starting("1. pals"), timeout=1)
            break
        except TimeoutError:
            pass
    else:
        raise TimeoutError("Bob never got the group")
    log("They share the group “pals”. Ready.")


def chat(me, other):
    """What one phone's screen shows, oldest first."""
    out = []
    for i, (text, at) in enumerate(me.sent):
        took = other.got[i][1] - at if i < len(other.got) else None
        out.append({"mine": True, "text": text, "at": at, "took": took})
    for i, (text, at) in enumerate(me.got):
        took = at - other.sent[i][1] if i < len(other.sent) else None
        out.append({"mine": False, "text": text, "at": at, "took": took})
    return sorted(out, key=lambda m: m["at"])


class Page(http.server.BaseHTTPRequestHandler):
    demo = None  # set in main

    def log_message(self, *_):
        pass

    def reply(self, body, kind="application/json", status=200):
        body = body.encode()
        self.send_response(status)
        self.send_header("Content-Type", f"{kind}; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def ours(self):
        # Refuses other websites reaching this port through the browser.
        port = self.server.server_address[1]
        return self.headers.get("Host") in (f"127.0.0.1:{port}", f"localhost:{port}")

    def do_GET(self):
        d = self.demo
        if not self.ours():
            self.reply("{}", status=403)
        elif self.path == "/":
            self.reply(HTML.replace("__TOKEN__", TOKEN), "text/html")
        elif self.path == "/state" and self.headers.get("X-Token") == TOKEN:
            a, b = d["phones"]
            self.reply(json.dumps({
                "now": time.time(),
                "ready": d["ready"],
                "error": d["error"],
                "relay": d["relay"],
                "up": d["link"].up,
                "connections": d["link"].connections(),
                "bytes": d["link"].bytes,
                "chats": [chat(a, b), chat(b, a)],
                "events": list(events),
            }))
        else:
            self.reply("{}", status=404)

    def do_POST(self):
        if not self.ours() or self.headers.get("X-Token") != TOKEN:
            return self.reply("{}", status=403)
        d = self.demo
        size = min(int(self.headers.get("Content-Length", 0)), 10_000)
        body = json.loads(self.rfile.read(size) or "{}")
        if self.path == "/say" and d["ready"]:
            text = " ".join(str(body.get("text", "")).split())[:2000]
            if text:
                d["phones"][1 if body.get("phone") == 1 else 0].say(text)
        elif self.path == "/link":
            up = bool(body.get("up"))
            d["link"].set_up(up)
            log("Connection to the relay restored" if up else "Connection to the relay cut")
        self.reply("{}")


HTML = r"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>firl through the relay</title>
<meta name="viewport" content="width=device-width,initial-scale=1">
<style>
:root{--bg:#f3f5f4;--card:#fff;--ink:#18211d;--soft:#5c6963;--line:#d8dfdb;--mine:#1f6f50;--mineink:#fff;--theirs:#e8edea;--ok:#1f6f50;--bad:#b3361e}
@media(prefers-color-scheme:dark){:root{--bg:#111614;--card:#1a211e;--ink:#e6ece9;--soft:#98a69f;--line:#2d3833;--mine:#2c8a65;--theirs:#27312c;--ok:#5cc79b;--bad:#f08a72}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink);font:15px/1.45 system-ui,sans-serif}
main{max-width:980px;margin:0 auto;padding:20px 16px;display:grid;gap:14px}
.card{background:var(--card);border:1px solid var(--line);border-radius:12px}
#link{display:flex;flex-wrap:wrap;gap:6px 20px;align-items:center;padding:12px 16px}
#link b{font-size:17px}#status.ok{color:var(--ok)}#status.bad{color:var(--bad)}
.soft{color:var(--soft);font-size:13px;font-variant-numeric:tabular-nums}
button{font:inherit;font-weight:600;border:1px solid var(--line);border-radius:8px;padding:8px 14px;background:var(--card);color:var(--ink);cursor:pointer}
button:disabled,input:disabled{opacity:.5;cursor:default}#cut{margin-left:auto}
button:focus-visible,input:focus-visible{outline:2px solid var(--ok);outline-offset:2px}
#phones{display:grid;grid-template-columns:1fr 1fr;gap:14px}@media(max-width:640px){#phones{grid-template-columns:1fr}}
.phone{display:flex;flex-direction:column;height:430px}.phone h2{margin:0;padding:12px 16px;font-size:16px;border-bottom:1px solid var(--line)}
.msgs{flex:1;overflow-y:auto;padding:12px 16px;display:flex;flex-direction:column;gap:8px}
.m{max-width:82%;align-self:flex-start}.m.mine{align-self:flex-end;text-align:right}
.m p{margin:0;padding:8px 12px;border-radius:12px;background:var(--theirs);overflow-wrap:anywhere;text-align:left;display:inline-block}
.m.mine p{background:var(--mine);color:var(--mineink)}.m .soft{display:block}.waiting{color:var(--bad)}
form{display:flex;gap:8px;padding:12px;border-top:1px solid var(--line)}
input{flex:1;min-width:0;font:inherit;padding:8px 12px;border:1px solid var(--line);border-radius:8px;background:var(--bg);color:var(--ink)}
#events{height:150px;overflow-y:auto;padding:10px 16px;margin:0;list-style:none}
</style></head><body><main>
<section id="link" class="card"><div><b id="status" role="status">Starting…</b><div class="soft" id="relay"></div></div>
<div class="soft" id="stats"></div><button id="cut" disabled>Cut connection</button></section>
<section id="phones"></section>
<section class="card"><ul id="events" class="soft" aria-label="What happened"></ul></section>
</main><script>
const H={"X-Token":"__TOKEN__","Content-Type":"application/json"},$=i=>document.getElementById(i);
const post=(p,b)=>fetch(p,{method:"POST",headers:H,body:JSON.stringify(b)}).then(tick);
const el=(t,c,x)=>{const e=document.createElement(t);if(c)e.className=c;if(x!=null)e.textContent=x;return e};
const boxes=["Alice","Bob"].map((name,i)=>{const p=el("div","card phone"),h=el("h2",null,name),m=el("div","msgs"),f=el("form"),t=el("input"),b=el("button",null,"Send");
t.placeholder="Message as "+name;t.setAttribute("aria-label",t.placeholder);t.disabled=b.disabled=true;f.append(t,b);p.append(h,m,f);$("phones").append(p);
f.onsubmit=e=>{e.preventDefault();if(t.value.trim())post("/say",{phone:i,text:t.value});t.value=""};return{m,t,b}});
let up=true;$("cut").onclick=()=>post("/link",{up:!up});
const secs=s=>s<1?"under 1 s":Math.round(s)+" s";
function fill(box,kids,key){if(box.dataset.k===key)return;const end=box.scrollHeight-box.scrollTop-box.clientHeight<40;box.dataset.k=key;box.replaceChildren(...kids);if(end)box.scrollTop=box.scrollHeight}
async function tick(){let s;try{s=await(await fetch("/state",{headers:H})).json()}catch{$("status").textContent="The demo script has stopped";$("status").className="bad";return}
up=s.up;const on=up&&s.connections>=2;
$("status").textContent=s.error?s.error:!up?"Connection cut":!on?"Reconnecting…":!s.ready?"Connected, phones are meeting…":"Both phones connected to the relay";
$("status").className=on&&!s.error?"ok":"bad";$("relay").textContent=s.relay;
$("stats").textContent=s.connections+" connections · "+(s.bytes/1024).toFixed(1)+" KB through the relay";
$("cut").textContent=up?"Cut connection":"Restore connection";$("cut").disabled=!s.ready;
boxes.forEach((b,i)=>{b.t.disabled=b.b.disabled=!s.ready;
const kids=s.chats[i].map(m=>{const d=el("div","m"+(m.mine?" mine":""));d.append(el("p",null,m.text));
const w=m.mine&&m.took==null;d.append(el("span","soft"+(w?" waiting":""),w?"waiting "+secs(s.now-m.at):(m.mine?"delivered in ":"arrived after ")+secs(m.took??0)));return d});
fill(b.m,kids,JSON.stringify(s.chats[i].map(m=>[m.text,m.took??Math.round(s.now-m.at)])))});
fill($("events"),s.events.map(e=>el("li",null,e.at+"  "+e.text)),JSON.stringify(s.events))}
setInterval(tick,700);tick();
</script></body></html>"""


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("relay", help="the relay, e.g. http://192.168.1.50:3340")
    ap.add_argument("--port", type=int, default=8765, help="the page's port (default 8765)")
    ap.add_argument("--no-open", action="store_true", help="don't open the browser")
    args = ap.parse_args()
    url = urllib.parse.urlsplit(args.relay)
    if url.scheme != "http" or not url.hostname:
        sys.exit("the relay must be an http:// address (iroh-relay --dev)")
    if not FIRL.exists():
        sys.exit("build firl first: cd core && cargo build --release -p firl-cli")
    target = (url.hostname, url.port or 80)
    try:
        socket.create_connection(target, timeout=5).close()
    except OSError as e:
        sys.exit(f"can't reach the relay at {args.relay}: {e}")
    # Being stopped any other way also deletes the phones.
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", args.port), Page)
    link = Link(*target)
    with tempfile.TemporaryDirectory(prefix="firl-demo-") as tmp:
        through = f"http://127.0.0.1:{link.port}"
        phones = [Phone(n, f"{tmp}/{n}", through) for n in ("Alice", "Bob")]
        demo = {"phones": phones, "link": link, "relay": args.relay, "ready": False, "error": None}
        Page.demo = demo

        def prepare():
            try:
                set_up(*phones)
                demo["ready"] = True
            except (TimeoutError, OSError) as e:
                demo["error"] = f"Setup failed: {e}"

        threading.Thread(target=prepare, daemon=True).start()
        page = f"http://127.0.0.1:{args.port}/"
        print(f"Open {page}   (Ctrl-C stops)", flush=True)
        if not args.no_open:
            webbrowser.open(page)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            for p in phones:
                p.proc.terminate()
            for p in phones:
                p.proc.wait()


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""End-to-end tests of the Android app on two real phones.

    python3 scripts/phone-tests.py          # the quick ones: start, meet, chat
    python3 scripts/phone-tests.py --all    # everything, before a release
    python3 scripts/phone-tests.py --relay http://192.168.1.50:3340
    python3 scripts/phone-tests.py --only chat restart
    python3 scripts/phone-tests.py --bluetooth   # more about meeting over Bluetooth
    python3 scripts/phone-tests.py --only contact_info   # names and photos reach the other phone
    python3 scripts/phone-tests.py --restore

Lay the two phones back to back for the whole run: they meet over Bluetooth.
Run by hand at key moments (docs/testing.md), never in CI: it needs two phones connected with adb (with
three, the two that aren't the main test phone, scripts/main-phone.sh), the dev
build on both, and a relay they can reach (by default the one the first phone
already uses). The computer must be a Mac with Xcode's command line tools,
which read screenshots. It taps and types like a person and reads the screen; nothing
is faked. Where a third person is needed, it's the `firl` terminal client on
this computer.

What firl already holds on the phones is set aside first and put back at the
end, also after a failure. The tests' firl uses software keys, so it needs no
fingerprint and leaves the Keystore keys of the owner's firl alone. If a phone is unplugged half way, `--restore`
puts it back. Don't use firl on the phones while this runs.
"""
import argparse
import concurrent.futures
import importlib.util
import os
import pathlib
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

HERE = pathlib.Path(__file__).resolve().parent
APP = "dev.firl.dev"
PUBLIC_RELAY = "https://euc1-1.relay.n0.iroh.link/"  # firl_net_iroh::public_test_relay
ACTIVITY = f"{APP}/dev.firl.app.MainActivity"
SOFTWARE_KEYS = "e2e-software-keys"  # DevVariant.kt: SOFTWARE_KEYS_FOR_TESTS
BLE_PERMISSIONS = ["BLUETOOTH_SCAN", "BLUETOOTH_ADVERTISE", "BLUETOOTH_CONNECT"]  # Android 12+ (ADR 0068 point 7)
EMOJI_NAMES = set(re.findall(r'\("[^"]+", "([^"]+)"\)',
                             (HERE.parent / "core/crates/firl-meet/src/emoji.rs").read_text(encoding="utf-8")))
DUMP = "/data/local/tmp/firl-phone-tests.xml"
CODE = re.compile(r"^[0-9a-f]{100,}$")

# The terminal client's driver is shared with the two-computer tests.
_spec = importlib.util.spec_from_file_location("two_computers", HERE / "two-computers.py")
two_computers = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(two_computers)
Failed, expect = two_computers.Failed, two_computers.expect


class Skipped(Exception):
    """This scenario can't run with what is connected."""


def build_reader(folder):
    """Builds the program that reads screenshots."""
    if not shutil.which("swiftc"):
        sys.exit("needs a Mac with Xcode or its command line tools, to read the phones' screenshots")
    reader = f"{folder}/read-screen"
    subprocess.run(["swiftc", "-O", "-o", reader, str(HERE / "read-screen.swift")], check=True)
    return reader


def find_adb():
    sdk = os.environ.get("ANDROID_HOME") or os.path.expanduser("~/Library/Android/sdk")
    adb = shutil.which("adb") or f"{sdk}/platform-tools/adb"
    if not os.path.exists(adb):
        sys.exit("adb not found: install the Android platform tools (docs/running.md §5)")
    return adb


# ---------- a phone ----------

# Run inside the app's own folder. Each step is a rename, and can be repeated
# after an interruption: something is only deleted once its original is safe
# in `e2e-kept` (`<name>.none`: there was no original).
SET_ASIDE = """mkdir -p e2e-kept
for d in files shared_prefs; do
  if [ -e e2e-kept/$d ] || [ -e e2e-kept/$d.none ]; then rm -rf $d
  elif [ -e $d ]; then mv $d e2e-kept/$d
  else mkdir e2e-kept/$d.none; fi
done"""
PUT_BACK = """for d in files shared_prefs; do
  if [ -e e2e-kept/$d ]; then rm -rf $d && mv e2e-kept/$d $d
  elif [ -e e2e-kept/$d.none ]; then rm -rf $d && rmdir e2e-kept/$d.none; fi
done
if [ -e e2e-kept ]; then rmdir e2e-kept; fi"""


class Phone:
    """The app on one phone, driven through adb."""

    def __init__(self, adb, serial):
        self.adb, self.serial = adb, serial
        self.model = self.sh("getprop ro.product.model")
        self.name = self.model
        self.contact = None  # what others call this phone, from the first meeting on
        self.screen_timeout = None
        self.bluetooth_was = None  # "1" or "0", before the tests
        self.reader = None

    @property
    def on_usb(self):
        """Not over Wi-Fi: adb survives switching the phone's Wi-Fi off."""
        return "_adb-tls-" not in self.serial and ":" not in self.serial

    def sh(self, command, timeout=60, check=True):
        try:
            r = subprocess.run([self.adb, "-s", self.serial, "exec-out", command + "; echo; echo =$?"],
                               stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            raise Failed(f"{self.serial}: no answer from the phone in {timeout} s")
        out, _, status = r.stdout.decode("utf-8", "replace").rstrip().rpartition("=")
        if r.returncode or not status.isdigit():
            raise Failed(f"{self.serial}: adb lost the phone: {r.stderr.decode('utf-8', 'replace').strip()[:200]}")
        if check and status != "0":
            raise Failed(f"{self.serial}: `{command[:60]}` failed: {out.strip()[:200]}")
        return out.strip()

    def in_app_folder(self, script):
        return self.sh(f"run-as {APP} sh -c {shlex.quote(script)}")

    # Before and after the tests.

    def saved_relay(self):
        found = self.in_app_folder("cat shared_prefs/*.xml e2e-kept/shared_prefs/*.xml 2>/dev/null || true")
        m = re.search(r">(https?://[^<]+)<", found)
        return m and m[1]

    def set_aside(self):
        self.close()
        # Or Android asks in the middle of a test (13 and later only).
        self.sh(f"pm grant {APP} android.permission.POST_NOTIFICATIONS", check=False)
        self.in_app_folder(SET_ASIDE)
        self.screen_timeout = self.sh("settings get system screen_off_timeout")
        self.sh("settings put system screen_off_timeout 1800000")
        self.bluetooth_was = self.sh("settings get global bluetooth_on", check=False)
        # Meeting over Bluetooth (ADR 0068) needs these; granted as a person
        # would on the first Bluetooth meeting (manual case T25 asks by hand).
        sdk = int(self.sh("getprop ro.build.version.sdk") or 0)
        for perm in (BLE_PERMISSIONS if sdk >= 31 else ["ACCESS_FINE_LOCATION"]):
            self.sh(f"pm grant {APP} android.permission.{perm}", check=False)
        # On only while a test meets (`meet_over_bluetooth`): the phones lie
        # back to back, and the Meet screen listens whenever it's shown.
        self.bluetooth(False)

    def put_back(self):
        self.close()
        self.in_app_folder(PUT_BACK)
        if (self.screen_timeout or "").isdigit():
            self.sh(f"settings put system screen_off_timeout {self.screen_timeout}")
        if self.bluetooth_was in ("0", "1"):
            self.bluetooth(self.bluetooth_was == "1")

    # The app.

    def open(self):
        # Software keys (DevVariant.kt): a test start then leaves the Keystore
        # keys of the owner's own firl alone (their names are fixed, so a new
        # key would replace them) and needs no fingerprint (2026-12-15 run).
        self.in_app_folder(f"mkdir -p files/phone && touch files/phone/{SOFTWARE_KEYS}")
        self.sh("input keyevent KEYCODE_WAKEUP")
        self.sh(f"am start -W -n {ACTIVITY}")
        if "mInTouchMode=false" in self.sh("dumpsys window | grep mInTouchMode", check=False):
            # Keys came last, so the app opened with its field focused (see
            # `nodes`). A touch in an empty spot ends that for good.
            w, h = self.size()
            self.sh(f"input tap {w // 2} {h * 85 // 100}")
            self.close()
            self.sh(f"am start -W -n {ACTIVITY}")

    def close(self):
        self.sh(f"am force-stop {APP}")

    def bluetooth(self, on):
        """Switches Bluetooth on or off, as in the quick settings."""
        want, value = ("enable", "1") if on else ("disable", "0")

        def switched():
            for _ in range(10):
                if self.sh("settings get global bluetooth_on", check=False) == value:
                    time.sleep(1)  # the adapter reports on a moment after the setting
                    return True
                time.sleep(0.5)
            return False

        if self.sh("settings get global bluetooth_on", check=False) == value:
            return
        # Android 13+, then 11+; before that adb's shell may not (no BLUETOOTH_ADMIN).
        for command in (f"cmd bluetooth_manager {want}", f"svc bluetooth {want}"):
            self.sh(command, check=False)
            if switched():
                return
        # Android 9 and 10: ask as an app would, and press Allow in the dialog.
        self.sh(f"input keyevent KEYCODE_WAKEUP; am start -a android.bluetooth.adapter.action.REQUEST_{want.upper()}")
        for _ in range(10):
            time.sleep(0.5)
            box = re.search(r'resource-id="android:id/button1"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"',
                            self.sh(f"uiautomator dump {DUMP} >/dev/null 2>&1; cat {DUMP}; rm -f {DUMP}", check=False))
            if box:
                self.tap_box([int(n) for n in box.groups()])
                if switched():
                    return
                break
        raise Failed(f"{self.name}: can't switch Bluetooth {'on' if on else 'off'} over adb")

    def can_scan_bluetooth(self):
        """Android 9 to 11 find no Bluetooth phone with Location off."""
        if int(self.sh("getprop ro.build.version.sdk") or 0) >= 31:
            return True
        return self.sh("settings get secure location_providers_allowed", check=False) not in ("", "null")

    def open_touch(self):
        """The Meet screen, listening over Bluetooth (ADR 0068). A phone with
        NFC uses it by default (ADR 0068 point 12); one switched to NFC is
        switched back with the toggle chip ("NFC is on"; kept from then on)."""
        self.to_chats()
        self.tap("Meet someone")
        shown = self.look(lambda ns: next((n[0] for n in ns if n[0] in (
            "Hold the phones together", "Bluetooth is off", "Allow Bluetooth", "Touch phones to meet", "NFC is off")
            or re.search(ASKED, n[0])), None), "Meet screen", 20)
        if shown in ("Touch phones to meet", "NFC is off"):
            self.tap("NFC is on" if shown == "Touch phones to meet" else "Bluetooth")  # the toggle chip
            self.look(lambda ns: any(n[0] in ("Hold the phones together", "Bluetooth is off", "Allow Bluetooth")
                                     for n in ns), "the Meet screen on Bluetooth", 20)

    def emoji(self, timeout=30):
        """The emoji names the confirm step shows, left to right: it may ask
        "Is this …?" a moment before they come."""
        def names(nodes):
            hits = []
            for text, _, _, box in nodes:
                # A merged emoji column reads "🐶, Dog" (or only the name).
                for part in text.split(", "):
                    if part in EMOJI_NAMES:
                        hits.append((box[1], box[0], part))
            return [name for _, _, name in sorted(hits)] if len(hits) >= 4 else None
        return self.look(names, "the 4 emoji", timeout)

    def all_nodes(self):
        """Everything on the screen, whichever app shows it: (text, description, bounds)."""
        out = self.sh(f"uiautomator dump {DUMP} >/dev/null 2>&1; cat {DUMP}; rm -f {DUMP}", check=False)
        found = []
        for node in re.findall(r"<node [^>]*>", out):
            box = re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', node)
            text = re.search(r' text="([^"]*)"', node)
            desc = re.search(r' content-desc="([^"]*)"', node)
            if box:
                found.append((text[1] if text else "", desc[1] if desc else "", [int(n) for n in box.groups()]))
        return found

    def set_name(self, name):
        """You > the name card > Your name: what each person met gets (ADR 0065)."""
        self.to_chats()
        self.tap("You")
        self.tap("Give your name: each person you meet gets it")
        self.see("^Kept on this phone only")
        save = self.button("Save")  # first: typing leaves the screen unreadable (see `nodes`)
        self.type(name)
        self.tap_box(save)
        # Android 9's reader loses the window once the dialog closes: come back to the screen.
        time.sleep(1)
        self.sh("input keyevent KEYCODE_BACK")
        self.to_chats()
        self.tap("You")
        self.see("^Each person you meet gets your name and photo$")
        self.see(f"^{re.escape(name)}$")

    def set_photo(self, file_name):
        """You > Add a photo, then the newest picture in Android's picker
        (the photo picker on Android 13+, the file picker before)."""
        self.to_chats()
        self.tap("You")
        self.tap("Add a photo", scroll=True)
        end = time.time() + 30
        while time.time() < end:
            time.sleep(1)
            nodes = self.all_nodes()
            pick = (next((b for t, d, b in nodes if file_name in t or file_name in d), None)
                    or next((b for t, d, b in nodes if self.just_taken(d)), None))
            if pick:
                self.tap_box(pick)
                time.sleep(1)
                # Newer pickers only select it: Done hands it over.
                done = next((b for t, d, b in self.all_nodes() if t == "Done"), None)
                if done:
                    self.tap_box(done)
                break
        else:
            self.close_picker()
            raise Failed(f"{self.name}: couldn't pick the test photo in Android's picker")
        try:
            self.see("^Change photo$", 30, scroll=True)
        except Failed:
            self.close_picker()
            raise

    def close_picker(self):
        """So it doesn't cover firl in the next test, nor show the owner's
        photos in the screenshot of a failure."""
        for _ in range(4):
            if APP in self.sh("dumpsys window | grep mCurrentFocus", check=False):
                return
            self.sh("input keyevent KEYCODE_BACK")
            time.sleep(1)
        self.sh("input keyevent KEYCODE_HOME")

    def just_taken(self, label):
        """Whether the photo picker's label ("Photo taken on 20 Dec 2026 14:21")
        is of the last 3 minutes by the phone's clock: the test photo, never
        one of the owner's. No match in another format, and the test fails."""
        if not re.match(r"^(Photo|Image)\b", label):
            return False
        now = int(self.sh("date +%s"))
        for ago in range(0, 4):
            day, hour24, hour12, iso = self.sh(
                f"date -d @{now - 60 * ago} '+%d %b %Y|%H:%M|%I:%M %p|%Y-%m-%d'").strip().split("|")
            day, hour12 = day.lstrip("0"), hour12.lstrip("0").lower()
            said = re.sub(r"\s+", " ", label).lower()
            if re.search(rf"\b0?{day.lower()},? (at )?(0?{hour12}|{hour24})(:\d\d)?$", said):
                return True
            # "2026-12-20 14:43:27", on Android 9.
            if re.search(rf" {iso} {hour24}(:\d\d)?$", said):
                return True
        return False

    def green_share(self):
        """How much of the screen is the test photo's green, from a screenshot."""
        with tempfile.TemporaryDirectory() as d:
            png, bmp = f"{d}/s.png", f"{d}/s.bmp"
            with open(png, "wb") as f:
                subprocess.run([self.adb, "-s", self.serial, "exec-out", "screencap", "-p"],
                               stdin=subprocess.DEVNULL, stdout=f, timeout=60)
            subprocess.run(["sips", "-s", "format", "bmp", png, "--out", bmp], capture_output=True, check=True)
            data = open(bmp, "rb").read()
        start, w, h, bpp = (int.from_bytes(data[10:14], "little"), int.from_bytes(data[18:22], "little", signed=True),
                            abs(int.from_bytes(data[22:26], "little", signed=True)), int.from_bytes(data[28:30], "little"))
        step, row = bpp // 8, (w * bpp // 8 + 3) // 4 * 4
        green = 0
        for y in range(0, h, 2):
            line = data[start + y * row:start + y * row + w * step]
            for x in range(0, w * step, step * 2):
                b, g, r = line[x], line[x + 1], line[x + 2]
                green += g > 180 and r < 90 and b < 90
        return green / ((h // 2) * (w // 2))

    def see_now(self, pattern):
        """Whether a text on the screen now matches, without waiting."""
        return any(re.search(pattern, t) for t in self.texts())

    def nodes(self, tries=3):
        """What the app shows now: (text, class, enabled, bounds), top to bottom.

        Nothing, after 10 s a try, on Android 9 while a text field has the
        focus: its blinking cursor means the screen is never idle, which
        uiautomator waits for. So the steps below find what they will tap
        before they type.
        """
        for _ in range(tries):
            out = self.sh(f"uiautomator dump {DUMP} >/dev/null 2>&1; cat {DUMP}; rm -f {DUMP}", check=False)
            start, end = out.find("<?xml"), out.rfind("</hierarchy>")
            if start >= 0 and end >= 0:
                break
            time.sleep(0.5)  # it was moving
        else:
            return []
        found = []

        def walk(node, enabled, button=None):
            # A button's text is inside it: the text itself always says enabled.
            enabled = enabled and node.get("enabled") != "false"
            box = [int(n) for n in re.findall(r"\d+", node.get("bounds", ""))]
            # Android 9 counts only the screen above its own buttons, so a tab's
            # name, just below that, has no size. Its tab does: that's tapped.
            if button and box == [0, 0, 0, 0]:
                box = button
            if node.get("package") == APP and len(box) == 4 and box[2] > box[0] and box[3] > box[1]:
                if node.get("clickable") == "true":
                    button = box
                found.append((node.get("text", ""), node.get("class", ""), enabled, box))
            for child in node:
                walk(child, enabled, button)

        walk(ET.fromstring(out[start:end + len("</hierarchy>")]), True)
        return sorted(found, key=lambda n: n[3][1])

    def texts(self):
        return [n[0] for n in self.nodes() if n[0]]

    def look(self, choose, what, timeout, scroll=False):
        """Looks until `choose(nodes)` finds something."""
        end = time.time() + timeout
        while True:
            nodes = self.nodes()
            found = choose(nodes)
            if found:
                return found
            if time.time() > end:
                said = [n[0][:80] for n in nodes if n[0]] or "nothing from firl (is the phone unlocked?)"
                raise Failed(f"{self.name}: no {what} in {timeout} s; it shows {said}")
            if scroll:
                self.hide_keyboard()
                self.scroll_down()
            else:
                time.sleep(0.5)

    def size(self):
        return [int(n) for n in re.findall(r"(\d+)x(\d+)", self.sh("wm size"))[-1]]

    def see(self, pattern, timeout=30, scroll=False):
        """The first match of `pattern` in a text on the screen."""
        return self.look(lambda ns: next((m for n in ns if (m := re.search(pattern, n[0]))), None),
                         f"“{pattern}”", timeout, scroll)

    def tap_box(self, box):
        self.sh(f"input tap {(box[0] + box[2]) // 2} {(box[1] + box[3]) // 2}")

    def tap(self, text, timeout=20, scroll=False):
        self.tap_box(self.look(lambda ns: next((n[3] for n in ns if n[0] == text and n[2]), None),
                               f"“{text}” to tap", timeout, scroll))

    def field(self, timeout=20, scroll=False):
        """The screen's text field: every screen has one at most."""
        return self.look(lambda ns: next((n for n in ns if n[1].endswith("EditText") and n[2]), None),
                         "text field", timeout, scroll)

    def hide_keyboard(self):
        if self.keyboard():
            self.sh("input keyevent KEYCODE_BACK")
            for _ in range(10):
                if not self.keyboard():
                    break
                time.sleep(0.3)
            time.sleep(0.3)

    def keyboard(self):
        return "mInputShown=true" in self.sh("dumpsys input_method | grep mInputShown", check=False)

    def type(self, text, scroll=False):
        """Types into the screen's empty field, which keeps the focus."""
        self.tap_box(self.field(scroll=scroll)[3])
        time.sleep(0.5)
        # In pieces: of a long text, the end gets lost. `input` reads %s as a space.
        for at in range(0, len(text), 100):
            self.sh(f"input text {shlex.quote(text[at:at + 100].replace(' ', '%s'))}")
        self.hide_keyboard()

    def button(self, text):
        """Where a button is, pressable or not."""
        return self.look(lambda ns: next((n[3] for n in ns if n[0] == text), None), f"“{text}”", 20)

    # What people do in it.

    def start(self, relay):
        """A first start needs no typing (ADR 0040); another relay is set in You."""
        self.open()
        self.skip_welcome()
        self.see("^You are me · 0 contacts$", 60)
        if relay != PUBLIC_RELAY:
            self.tap("You")
            self.tap("Relay", scroll=True)
            self.type(relay)
            self.tap("Save and restart")
            time.sleep(5)
            self.see("^You are me · 0 contacts$", 60)
        self.tap("You")
        # Below the Security and Look groups on a small screen (2026-12-15 run).
        self.see(re.escape(relay), scroll=True)
        self.to_chats()

    def skip_welcome(self):
        """A new phone shows the welcome first (ADR 0062): no name, words later."""
        first = self.look(lambda ns: next((n[0] for n in ns if n[0] == "Skip" or n[0].startswith("You are ")), None),
                          "the welcome or the chats", 60)
        if first == "Skip":
            self.tap("Skip")
            self.tap("Later")

    def set_up_words(self):
        """You > Set up recovery words: reads the 24 words off the screen
        (FLAG_SECURE stops screenshots, not the accessibility tree this
        reads), then answers the check. Returns them in order."""
        self.to_chats()
        self.tap("You")
        self.tap("Set up recovery words", scroll=True)
        self.see("^Write these 24 words", 30)
        words = {}
        for _ in range(10):
            texts = self.texts()
            for n, w in zip(texts, texts[1:]):
                if n.isdigit() and re.fullmatch(r"[a-z]+", w):
                    words[int(n)] = w
            if len(words) == 24:
                break
            self.scroll_down()
        expect(sorted(words) == list(range(1, 25)), f"{self.name}: read {len(words)} of the 24 words")
        self.tap("I wrote them down", scroll=True)
        for i in (1, 2, 3):
            n = int(self.see(rf"which is word (\d+)\? \({i} of 3\)$")[1])
            check = self.button("Check")  # first: typing leaves the screen unreadable (see `nodes`)
            self.type(words[n])
            self.tap_box(check)
        self.see("^Recovery is set up$")
        self.tap("Done")
        return [words[i] for i in range(1, 25)]

    def recover(self, words):
        """You > Lost phone? Recover, on a phone nobody knows: types the words."""
        self.to_chats()
        self.tap("You")
        self.tap("Lost phone? Recover", scroll=True)
        self.see("^Type your 24 recovery words")
        # All at once, as a script types: each space finishes a word.
        self.type(" ".join(words) + " ")
        self.see("^All 24 words add up$", 30)
        self.tap("Start recovering", scroll=True)
        self.see("^Recovering$", 120)
        self.tap("Done", scroll=True)

    def to_chats(self):
        """Back to the chats screen."""
        for _ in range(4):
            texts = self.texts()
            if any(t.startswith("You are ") for t in texts):
                return
            self.sh("input keyevent KEYCODE_BACK")
            time.sleep(0.7)
            # The app may have gone back by itself just before, e.g. after
            # removing a contact: then this closed it. A crash is no excuse.
            if APP not in self.sh("dumpsys window | grep mCurrentFocus", check=False):
                expect(not self.crashed(), f"{self.name}: firl crashed")
                self.open()
                break
        self.see("^You are ")

    def crashed(self):
        return f"Process: {APP}" in self.sh("logcat -d -b crash", check=False)

    def contacts(self, count):
        self.to_chats()
        self.see(rf"^You are .+ · {count} contacts$")

    def contact_count(self):
        self.to_chats()
        return int(self.see(r"^You are .+ · (\d+) contacts$")[1])

    def open_codes(self):
        """The Meet screen, showing codes: nothing can touch the phones together."""
        self.to_chats()
        self.tap("Meet someone")
        self.look(lambda ns: any(n[0] in ("Copy my code", "Use a code instead") for n in ns), "Meet screen", 20,
                  scroll=True)
        if "Copy my code" not in self.texts():  # it starts there without NFC
            self.tap("Use a code instead", scroll=True)
        self.see("^Copy my code$")

    def code(self):
        """Opens the Meet screen and reads the QR code it shows.

        From a screenshot, like a camera would: Android lets nobody read the
        clipboard over adb, and the code is nowhere on the screen as text.
        """
        self.open_codes()
        for _ in range(3):
            code = (self.picture("qr") or "").lower()  # in capitals, to be smaller
            if CODE.match(code):
                return code
            time.sleep(1)
        raise Failed(f"{self.name}: can't read its QR code")

    def picture(self, *what):
        """What scripts/read-screen.swift reads in a screenshot, or None."""
        with tempfile.NamedTemporaryFile(suffix=".png") as f:
            subprocess.run([self.adb, "-s", self.serial, "exec-out", "screencap", "-p"],
                           stdin=subprocess.DEVNULL, stdout=f, timeout=60)
            read = subprocess.run([self.reader, what[0], f.name, *what[1:]], capture_output=True, text=True)
        return read.stdout.strip() if read.returncode == 0 else None

    def type_code(self, code):
        self.type(code, scroll=True)

    def use_code(self):
        """Presses "Use code", found in a screenshot: its field has the focus
        (see `nodes`). Pressing it takes the focus away."""
        for _ in range(8):
            self.hide_keyboard()
            at = self.picture("find", "Use code")
            if at:
                return self.sh(f"input tap {at}")
            self.scroll_down()
        raise Failed(f"{self.name}: no “Use code” to tap")

    def scroll_down(self):
        # In the empty margin: over the field it can bring the keyboard up.
        w, h = self.size()
        self.sh(f"input swipe {w // 40} {h * 3 // 4} {w // 40} {h * 2 // 5} 300")
        time.sleep(0.5)

    def result(self, pattern, timeout=40):
        """The meeting's outcome: the screen goes back to its top to show it."""
        return self.see(pattern, timeout)

    def new_chat(self, people, name=None):
        self.to_chats()
        self.tap("New chat")
        for p in people:
            self.tap(p)
        start = self.button("Start chat")
        if name:
            self.type(name)
        self.tap_box(start)

    def open_chat(self, name, timeout=60):
        self.to_chats()
        self.tap(name, timeout)

    def say(self, text, chat="e2e", timeout=60):
        """Sends `text` in the open chat, and waits until it's in the list."""
        send = self.button("Send")
        self.type(text)
        self.tap_box(send)

        def sent(nodes):
            return any(n[0] == text and not n[1].endswith("EditText") for n in nodes)

        end = time.time() + timeout
        while time.time() < end:
            nodes = self.nodes(tries=1)
            if sent(nodes):
                break
            if not nodes:
                # Unreadable (see `nodes`): it has had 10 s to go. Opening
                # the chat again leaves the field without the focus.
                break
        self.reopen_chat(chat)
        self.look(sent, f"“{text}” sent", 10)

    def reopen_chat(self, name):
        self.sh("input keyevent KEYCODE_BACK")
        self.see("^You are ")
        self.tap(name)
        self.see("^Send$")

    def messages(self, pattern):
        """Messages on the screen that match, oldest first."""
        return [n[0] for n in self.nodes() if re.search(pattern, n[0]) and not n[1].endswith("EditText")]

    def wait_messages(self, pattern, count, timeout=90):
        """`count` messages that match, oldest first."""
        def enough(nodes):
            got = [n[0] for n in nodes if re.search(pattern, n[0]) and not n[1].endswith("EditText")]
            return got if len(got) >= count else None
        return self.look(enough, f"{count} messages like “{pattern}”", timeout)


# ---------- the test run ----------

def both(f, *phones):
    """Does the same on every phone at the same time."""
    with concurrent.futures.ThreadPoolExecutor(len(phones)) as pool:
        return list(pool.map(f, phones))


class Run:
    def __init__(self, a, b, relay, folder):
        self.a, self.b, self.relay, self.folder = a, b, relay, folder


# ---------- Bluetooth meeting (ADR 0068) ----------
# The two phones must lie back to back (within 10 cm) for the whole
# run: this is how they meet in every test. A phone with NFC is switched to
# Bluetooth on its Meet screen. Meeting by code (dev builds) is covered by
# the core's own tests (firl-node, firl-ffi), not here.

ASKED = r"^Is this (.+)\?$"
TOO_FAR = "^Hold the phones closer together"


def bluetooth_on(r, *phones):
    phones = phones or (r.a, r.b)
    for p in phones:
        if not p.can_scan_bluetooth():
            raise Skipped(f"{p.name}: switch Location on (Android 9 to 11 need it to find phones over Bluetooth)")
    both(lambda p: p.bluetooth(True), *phones)


def touched_over_bluetooth(r, timeout=60):
    """Both phones on Meet, held together: both ask "Is this …?". Returns
    (A's answer, B's answer, seconds)."""
    bluetooth_on(r)
    begun = time.time()
    # Held together, they may meet before the screen is even read: no wait
    # for "Hold the phones together" (2026-12-18 run).
    both(lambda p: p.open_touch(), r.a, r.b)

    def asked(p):
        hint = []

        def found(nodes):
            texts = [n[0] for n in nodes]
            hint[:] = [t for t in texts if re.search(TOO_FAR, t)]
            return next((m[1] for t in texts if (m := re.search(ASKED, t))), None)
        # The hint comes and goes as readings change (a hand in between, a
        # phone just put down): only still being too far at the end fails.
        try:
            return p.look(found, "“Is this …?” over Bluetooth", timeout)
        except Failed as e:
            raise Failed(f"{e}; lay the phones back to back" if hint else str(e)) from None

    who = both(asked, r.a, r.b)
    return who[0], who[1], time.time() - begun


def meet_over_bluetooth(r):
    """They meet: the same 4 emoji, Confirm on both. Returns (who A met, who B met, a note)."""
    try:
        b_is, a_is, took = touched_over_bluetooth(r)
        emoji_a, emoji_b = both(lambda p: p.emoji(), r.a, r.b)
        expect(len(emoji_a) == 4, f"{r.a.name} shows {emoji_a}, not 4 emoji")
        expect(emoji_a == emoji_b, f"different emoji: {r.a.name} {emoji_a}, {r.b.name} {emoji_b}")
        r.a.tap("Confirm")
        r.b.tap("Confirm")
        both(lambda x: x[0].result(f"^Met {re.escape(x[1])}$", 60), (r.a, b_is), (r.b, a_is))
        both(lambda p: p.tap("Done", scroll=True), r.a, r.b)
    finally:
        both(lambda p: p.bluetooth(False), r.a, r.b)
    return b_is, a_is, f"both asked after {took:.0f} s; emoji {' '.join(emoji_a)}"


# Scenarios: one function each, run in this order. The docstring is the name;
# (B…) is the manual case it automates (docs/manual-testing.md).

def start(r):
    """both phones start with the relay (B1)"""
    both(lambda p: p.start(r.relay), r.a, r.b)


def meet(r):
    """the phones meet over Bluetooth held together: same 4 emoji, Confirm on both (T20)"""
    r.b.contact, r.a.contact, note = meet_over_bluetooth(r)
    expect(r.a.contact != r.b.contact, "both phones have the same key")
    both(lambda p: p.contacts(1), r.a, r.b)
    return note


def chat(r):
    """a new chat and its first message arrive (B5)"""
    time.sleep(5)  # a message in the first seconds can stay locked (K40)
    r.a.new_chat([r.b.contact], "e2e")
    r.a.see("^Message$")
    r.a.say("hello")
    sent = time.time()
    r.b.open_chat("e2e")
    r.b.see("^hello$", 60)
    r.b.see(f"\\b{r.a.contact}\\b")  # who it's with, in the title bar
    return f"on the other phone's screen after {time.time() - sent:.0f} s"


def order(r):
    """both write at once: same messages, same order (B6)"""
    def write(p):
        for i in range(1, 4):
            p.say(f"{'A' if p is r.a else 'B'} says {i}")
    both(write, r.a, r.b)
    both(lambda p: p.wait_messages(r"^[AB] says \d$", 6), r.a, r.b)
    time.sleep(3)
    one, two = both(lambda p: p.messages(r"^[AB] says \d$"), r.a, r.b)
    expect(one == two, f"{r.a.name} shows {one}, {r.b.name} shows {two}")
    expect(len(one) == 6, f"repeated or missing: {one}")
    for who in "AB":
        expect([m for m in one if m[0] == who] == [f"{who} says {i}" for i in (1, 2, 3)], f"out of order: {one}")


def restart(r):
    """a closed app opens straight to its chats and catches up (B9)"""
    r.b.close()
    r.a.say("while you were closed")
    r.b.open()
    r.b.see("^You are me · 1 contacts$", 60)
    r.b.open_chat("e2e")
    r.b.see("^while you were closed$", 90)
    expect(len(r.b.messages(r"^[AB] says \d$")) >= 3, "the old messages are gone")


def offline(r):
    """a phone without network gets what it missed, in order (B8)"""
    away = next((p for p in (r.b, r.a) if p.on_usb), None)
    if not away:
        raise Skipped("needs one phone on a USB cable: switching Wi-Fi off cuts wireless adb")
    other = r.a if away is r.b else r.b
    data = away.sh("settings get global mobile_data") == "1"
    away.sh("svc data disable")
    away.sh("svc wifi disable")
    try:
        time.sleep(5)
        # Not its routes: with a VPN on, those stay while nothing gets through.
        answer = away.sh("ping -c 2 -W 3 1.1.1.1 2>&1", check=False)
        expect("bytes from" not in answer, f"{away.name} is still online")
        for i in (1, 2):
            other.say(f"missed {i}", timeout=120)
        time.sleep(5)
        expect(not away.messages("^missed"), "it wasn't offline")
    finally:
        away.sh("svc wifi enable")
        if data:
            away.sh("svc data enable")
    back = time.time()
    got = away.wait_messages("^missed", 2, 180)
    expect(got == ["missed 1", "missed 2"], f"got {got}")
    return f"caught up {time.time() - back:.0f} s after Wi-Fi was switched on"


def strangers(r):
    """🔒 no chat with two people who haven't met (B10)"""
    if not two_computers.FIRL.exists():
        raise Skipped("needs the third person: cd core && cargo build --release -p firl-cli")
    carol = two_computers.Phone("Carol", two_computers.firl_args(f"{r.folder}/carol", r.relay, True))
    try:
        carol.start()
        started = carol.wait(r"^firl \(dev\) — key (\w+)\.|^! (.*)")
        expect(started[1], f"Carol didn't start: {started[2]}")
        name = f"contact-{started[1]}"
        theirs = r.a.code()
        r.a.type_code(carol.ask("code", r"^([0-9a-f]{100,})$")[1])
        carol.ask(f"meet {theirs}", "^(Waiting|Met)")
        r.a.use_code()
        r.a.result(f"^Met {name}$")
        r.a.contacts(2)
        r.a.new_chat([r.b.contact, name])  # named after both
        r.a.see("^Not allowed: ", 60)
        time.sleep(10)  # time for it to arrive, if it had been made
        both(lambda p: p.to_chats(), r.a, r.b)
        for p in (r.a, r.b):
            expect(not any(", contact-" in t for t in p.texts()), f"{p.name} shows the chat")
        since = len(carol.lines)
        carol.type("groups")
        time.sleep(2)
        expect(not any("members)" in l for l in carol.lines[since:]), "Carol is in a chat")
    finally:
        carol.close()


def remove(r):
    """🔒 a removed contact is gone on both phones, until they meet again (B14, B16)"""
    had = [p.contact_count() for p in (r.a, r.b)]
    r.a.tap("People")
    r.a.tap(r.b.contact)
    r.a.tap("Remove contact")
    r.a.tap("Keep")
    r.a.contacts(had[0])
    r.a.tap("People")
    r.a.tap(r.b.contact)
    r.a.tap("Remove contact")
    r.a.tap("Remove")
    begun = time.time()
    r.a.contacts(had[0] - 1)
    r.a.open_chat("e2e")
    r.a.see("^You're no longer in this chat")
    r.b.to_chats()
    r.b.see(rf"^You are me · {had[1] - 1} contacts$", 60)
    heard = time.time() - begun
    expect(any(t.startswith("e2e") for t in r.b.texts()), "the other phone lost the chat")
    meet_over_bluetooth(r)
    for p, n in ((r.a, had[0]), (r.b, had[1])):
        p.contacts(n)
    return f"the other phone heard after {heard:.0f} s"


def recovery(r):
    """🔒 a phone restored from its 24 words is found by its friend and chats again (O3, O6)"""
    words = r.a.set_up_words()
    # B learns A's recovery key at a meeting: they meet again.
    meet_over_bluetooth(r)
    had = r.b.contact_count()
    # A loses the phone: firl starts again from nothing on it (the tests'
    # own data; the owner's is set aside).
    r.a.close()
    r.a.in_app_folder("rm -rf files shared_prefs")
    r.a.start(r.relay)
    r.a.recover(words)
    begun = time.time()
    # B's app starts again: A's old phone is out of reach, so B looks in the
    # directory (the Mainline DHT) about 10 s later.
    r.b.close()
    r.b.open()
    r.a.to_chats()
    r.a.see(r"^You are me · 1 contacts$", 600)
    found = time.time() - begun
    r.b.contacts(had)
    r.a.new_chat([r.b.contact], "back")
    r.a.see("^Message$")
    r.a.say("back again", chat="back")
    r.b.open_chat("back", 120)
    r.b.see("^back again$", 120)
    return f"found through the directory after {found:.0f} s"


# ---------- more of the Bluetooth meeting ----------

def bluetooth_off_and_on(r):
    """the Meet screen says when Bluetooth is off, and listens again when it's on (T24)"""
    # The newer phone: there adb switches Bluetooth without a dialog over firl.
    p = max((r.a, r.b), key=lambda q: int(q.sh("getprop ro.build.version.sdk") or 0))
    bluetooth_on(r, p)
    try:
        p.open_touch()
        p.see("^Hold the phones together$")
        p.see("^Bluetooth is on$")
        p.bluetooth(False)
        p.see("^Bluetooth is off$", 20)
        expect(not p.see_now("^NFC is off$"), f"{p.name} says NFC is off on a Bluetooth phone")
        p.bluetooth(True)
        p.see("^Hold the phones together$", 20)
        p.see("^Bluetooth is on$")
    finally:
        p.bluetooth(False)
        p.to_chats()


def bluetooth_not_them(r):
    """🔒 "Not them" on one phone ends a Bluetooth meeting on both; nothing is kept (T23)"""
    had = [p.contact_count() for p in (r.a, r.b)]
    try:
        touched_over_bluetooth(r)
        r.b.tap("Not them", scroll=True)  # below the fold on a small screen
        r.a.see("said it isn't you, or the emoji differed. Nothing was kept.$", 60)
        expect(not r.a.see_now("^Met contact-"), f"{r.a.name} says met")
        # Still lying together, with Bluetooth on: neither asks again until
        # Start touch (ADR 0068 point 14). They met anew within 10 s before.
        end = time.time() + 20
        while time.time() < end:
            for p in (r.a, r.b):
                expect(not p.see_now(ASKED), f"{p.name} asks again by itself")
        both(lambda p: p.see("^Meeting stopped$"), r.a, r.b)
    finally:
        both(lambda p: p.bluetooth(False), r.a, r.b)
    for p, n in ((r.a, had[0]), (r.b, had[1])):
        p.contacts(n)


def bluetooth_left(r):
    """🔒 a phone that left Meet someone stops Bluetooth: the other isn't asked (T26)"""
    bluetooth_on(r)
    try:
        r.a.open_touch()
        r.a.see("^Hold the phones together$")
        r.a.tap("Done", scroll=True)  # below the fold on a small screen
        r.a.see("^You are ")
        r.b.open_touch()
        r.b.see("^Hold the phones together$")
        # A phone that still advertised would show up here: asked about, or
        # several of its old adverts seen as a crowd, or dialled and gone
        # (found on phones 2026-12-18: adverts outlived the screen).
        end = time.time() + 20
        while time.time() < end:
            texts = r.b.texts()
            expect(not any(re.search(ASKED, t) for t in texts), f"{r.b.name} was asked about a phone not on Meet")
            expect(not any(t.startswith(("More than one phone is close", "Too quick")) for t in texts),
                   f"{r.b.name} still hears a phone that left Meet: {[t for t in texts if t[:4] in ('More', 'Too ')]}")
            time.sleep(1)
        r.b.tap("Done", scroll=True)
    finally:
        both(lambda p: p.bluetooth(False), r.a, r.b)


# ---------- what people send each other when they meet (ADR 0065) ----------

PHOTO = "firl-e2e-photo"


def test_photo(folder):
    """A solid green JPEG (a colour firl's theme never uses), made with sips."""
    import struct
    import zlib
    w = h = 240
    raw = b"".join(b"\x00" + b"\x00\xe6\x00" * w for _ in range(h))

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xffffffff)
    png = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
           + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
    with open(f"{folder}/{PHOTO}.png", "wb") as f:
        f.write(png)
    subprocess.run(["sips", "-s", "format", "jpeg", f"{folder}/{PHOTO}.png", "--out", f"{folder}/{PHOTO}.jpg"],
                   capture_output=True, check=True)
    return f"{folder}/{PHOTO}.jpg"


def contact_info(r):
    """the name and photo each person gave reach the other phone at a meeting (ADR 0065)"""
    names = {r.a: "Ana E2E", r.b: "Ben E2E"}
    photo = test_photo(r.folder)
    on_phone = f"/sdcard/Pictures/{PHOTO}.jpg"

    def give(p):
        subprocess.run([p.adb, "-s", p.serial, "push", photo, on_phone], capture_output=True, check=True)
        p.sh(f"am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file://{on_phone}", check=False)
        time.sleep(2)
        p.set_name(names[p])
        p.set_photo(PHOTO)
    try:
        for p in (r.a, r.b):  # one at a time: each picker is a different app
            give(p)
        # They meet again: a phone that still calls the other by the name from
        # their key takes the name they send now (firl-node names.rs).
        met = meet_over_bluetooth(r)
        expect(met[:2] == (names[r.b], names[r.a]), f"met {met[0]} and {met[1]}")
        r.a.contact, r.b.contact = names[r.a], names[r.b]
        kept = tempfile.mkdtemp(prefix="firl-contact-info-")
        shares = []
        for p, other in ((r.a, r.b), (r.b, r.a)):
            p.to_chats()
            p.tap("People")
            p.see(f"^{re.escape(names[other])}$", 30)
            with open(f"{kept}/{'a' if p is r.a else 'b'}-people.png", "wb") as f:
                subprocess.run([p.adb, "-s", p.serial, "exec-out", "screencap", "-p"],
                               stdin=subprocess.DEVNULL, stdout=f, timeout=60)
            shares.append(p.green_share())
        for p, share in zip((r.a, r.b), shares):
            # A 48 dp avatar is a few hundred dots in a thousand: ~0.1%.
            expect(share > 0.0005, f"{p.name}: no sign of the other's green photo on People ({share:.4%} green)")
        return f"names and photos arrived both ways; screenshots in {kept}"
    finally:
        for p in (r.a, r.b):
            p.sh(f"rm -f {on_phone}", check=False)
            p.sh(f"am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file://{on_phone}", check=False)


SCENARIOS = [start, meet, chat, order, restart, offline, strangers, remove,
             bluetooth_off_and_on, bluetooth_left, bluetooth_not_them, recovery, contact_info]
BLUETOOTH_SCENARIOS = [bluetooth_off_and_on, bluetooth_left, bluetooth_not_them]
NEEDED = [start, meet, chat]  # the quick run; the others build on these


def keep_screens(r, name):
    """What both phones show after a failure. Only the tests' own data: the
    owner's is set aside. The folder stays after the run."""
    folder = tempfile.mkdtemp(prefix=f"firl-failed-{name}-")
    for who, p in (("a", r.a), ("b", r.b)):
        try:
            with open(f"{folder}/{who}.png", "wb") as f:
                subprocess.run([p.adb, "-s", p.serial, "exec-out", "screencap", "-p"],
                               stdin=subprocess.DEVNULL, stdout=f, timeout=60)
            with open(f"{folder}/{who}.xml", "w", encoding="utf-8") as f:
                f.write(p.sh(f"uiautomator dump {DUMP} 2>&1; cat {DUMP}; rm -f {DUMP}", check=False))
        except (Failed, OSError, subprocess.TimeoutExpired):
            pass  # the failure itself matters more
    return folder


def run_all(r, only):
    failed, all_begun = 0, time.time()
    for s in SCENARIOS:
        if s.__name__ not in only and s not in NEEDED:
            continue
        begun = time.time()
        try:
            note, mark = s(r), "ok  "
        except Skipped as e:
            note, mark = str(e), "skip"
        except (Failed, OSError) as e:
            note, mark = str(e), "FAIL"
            failed += 1
            note += f"\n       the screens: {keep_screens(r, s.__name__)}"
        print(f"{mark} {s.__doc__}  ({time.time() - begun:.0f} s)" + (f"\n       {note}" if note else ""), flush=True)
        if mark == "FAIL" and s in NEEDED:
            print("     the rest needs this one: stopping here")
            break
    minutes = (time.time() - all_begun) / 60
    print(f"\n{'All passed' if not failed else f'{failed} failed'} in {minutes:.0f} minutes.")
    return failed


def connected(adb, wanted):
    out = subprocess.run([adb, "devices"], capture_output=True, text=True, check=True).stdout
    states = dict(l.split("\t") for l in out.splitlines() if "\t" in l)
    serials = wanted or [s for s, state in states.items() if state == "device"]
    if not wanted and len(serials) > 2:
        # The main test phone (scripts/main-phone.sh) is for the one-phone
        # tests: these take the others.
        main = subprocess.run([str(HERE / "main-phone.sh")], capture_output=True, text=True).stdout.strip()
        serials = [s for s in serials if s != main]
    if len(serials) != 2 or any(states.get(s) != "device" for s in serials):
        sys.exit(f"exactly two connected phones are needed (or choose with --phones); adb lists {states or 'none'}")
    phones = [Phone(adb, s) for s in serials]
    for p in phones:
        if not p.sh(f"pm path {APP}", check=False):
            sys.exit(f"{p.model}: install the dev build first (docs/running.md §5)")
    if phones[0].name == phones[1].name:
        phones[0].name, phones[1].name = (f"{p.model} ({p.serial[:12]})" for p in phones)
    return phones


def put_back(phones):
    """Every phone is tried, whatever happens to the others."""
    lost = []
    for p in phones:
        try:
            p.put_back()
        except Failed as e:
            lost.append(p)
            print(f"! {p.name}: its own firl data is still set aside: {e}", flush=True)
    if lost:
        print("! Reconnect and run: python3 scripts/phone-tests.py --restore", flush=True)
    return lost


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--phones", nargs=2, metavar="SERIAL", help="which two, as `adb devices` lists them")
    ap.add_argument("--relay", help="e.g. http://192.168.1.50:3340 (default: the one the first phone uses, else the public test relay)")
    which = ap.add_mutually_exclusive_group()
    which.add_argument("--all", action="store_true", help="everything, not just start, meet and chat")
    which.add_argument("--bluetooth", action="store_true",
                       help="more about meeting over Bluetooth (ADR 0068), after the quick ones")
    which.add_argument("--only", nargs="+", choices=[s.__name__ for s in SCENARIOS], default=[],
                       help="these, and the quick ones they build on")
    ap.add_argument("--restore", action="store_true", help="only put back what an interrupted run set aside")
    args = ap.parse_args()
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    phones = connected(find_adb(), args.phones)
    if args.restore:
        return put_back(phones) or print("Both phones have their own firl data.")
    relay = args.relay or phones[0].saved_relay() or PUBLIC_RELAY
    two_computers.check_relay(relay)
    a, b = phones
    print(f"A is {a.name}, B is {b.name}, through {relay}.\n", flush=True)
    with tempfile.TemporaryDirectory(prefix="firl-phones-") as folder:
        for p in phones:
            p.reader = build_reader(folder) if p is a else a.reader
        try:
            for p in phones:
                p.set_aside()
            only = ([s.__name__ for s in SCENARIOS] if args.all
                    else [s.__name__ for s in BLUETOOTH_SCENARIOS] if args.bluetooth else args.only)
            if any(s.__name__ in only for s in BLUETOOTH_SCENARIOS):
                print("Bluetooth scenarios: lay the two phones back to back (within 10 cm), "
                      "away from other phones with firl open.\n", flush=True)
            failed = run_all(Run(a, b, relay, folder), only)
        finally:
            lost = put_back(phones)
    return failed or lost


if __name__ == "__main__":
    try:
        sys.exit(1 if main() else 0)
    except Failed as e:
        sys.exit(f"Failed: {e}")
    except KeyboardInterrupt:
        sys.exit(130)

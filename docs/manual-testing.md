# Manual testing

Automated tests (unit, integration, e2e) are mandatory and come first; see
`docs/testing.md`. Manual testing covers what automation can't judge well:
does it feel right, does it work on *your* real phone, what breaks when you
do something unexpected.

How to run things: `docs/running.md`.

## How to do a session

1. Note the build: `git rev-parse --short HEAD`, phone model, Android version.
2. Run the cases for what changed (plus a quick smoke of the rest).
3. Mark each case ✅ pass / ❌ fail / ⚠️ odd, in the results log at the bottom.
4. Every ❌ becomes a bug report (template below), and then an **automated
   test that fails first** before it is fixed (`CLAUDE.md` step 3).

Security cases (🔒) must never be skipped when the area they cover changed.

---

## Prototype experiments (`core`, no phone)

Edit `core/crates/firl-prototype/examples/demo.rs`, run
`cd core && cargo run --example demo`, and check the outcome.

| # | Try | Expected |
|---|---|---|
| P1 | Run the demo unchanged | Matches the 5 steps in `docs/running.md` §2 |
| P2 🔒 | Before adding Eve, remove the line `sim.meet("Eve", "Bob")` near the end | Demo stops with ``called `Result::unwrap()` on an `Err` value: HaveNotMet(...)``: that is the refusal |
| P3 | Change Alice's `latency_ms = 180` to `10` | Replies become `["Alice", "Bob"]`; Alice's messages are fetched from Alice, Bob's still from Bob (only he has them) |
| P4 | Set Bob offline (`sim.phone("Bob").online = false;`) right after Carol comes back | Replies are just `["Alice"]`; Carol sees only Alice's two messages, no `yes!` |
| P5 🔒 | Create a group where two members never met (`create_group` with Eve and Bob before they meet) | Refused with `HaveNotMet` |
| P6 🔒 | Make a guardian for a child (`make_guardian`) and add an unapproved friend to the child's group (see `tests/parents.rs` for the calls) | Refused with `NotApprovedByParent` |
| P7 🔒 | Give Alice a lockable key before anyone meets (`let k = Arc::new(SoftwareSigner::generate()); sim.phone("Alice").identity = Identity::from_signer(k.clone());`, see `tests/signing.rs`), then `k.set_locked(true)` before `sim.send("Alice", …)` | Panics with `SigningFailed(NeedsAuth)`; nobody receives the message. With `set_locked(false)` it sends normally |
| P8 🔒 | In the demo, just before Carol's phone comes back, add `sim.phone("Bob").newer_protocol = true;` (Bob updated first and now sends protocol v2 frames) | Fetches from Bob fail, so Alice's messages are fetched again from Alice (`asked Alice for Alice's messages #2–#3`). Carol sees only Alice's two messages: Bob's `yes!` is only on Bob's phone, and she can't read his newer frames |
| P9 🔒 | Majority vote. At the end of the demo add `let carol = sim.id("Carol"); sim.vote("Alice", "Carol", g).unwrap(); sim.sync("Bob", g); println!("{:?}", sim.phone("Bob").groups[&g].status(carol));`, then the same three calls with `"Bob"` voting and `"Alice"` syncing | First `Some(Active)` (1 of the 3 others isn't a majority), then `Some(Removed)` (ADR 0010) |
| P10 🔒 | Unfriend inside a group. At the end of the demo add `let (bob, carol) = (sim.id("Bob"), sim.id("Carol")); sim.unfriend("Bob", "Carol"); sim.sync("Alice", g);` and print Alice's `status(bob)` and `status(carol)` | `Some(Left) Some(Active)`: the unfriender leaves (ADR 0005) |
| P11 🔒 | Lose a phone and recover. At the end of the demo add `let words = sim.recovery_words("Alice"); sim.lose_phone("Alice"); sim.recover_from_words("Alice", &words).unwrap(); sim.send("Alice", g, "new phone!"); sim.sync("Bob", g); println!("{:?}", sim.texts("Bob", g));` | Bob sees `Alice#2: new phone!` (#1 is her new key's `Seen`); her earlier messages now show under her old key's short code (e.g. `c1d0d148#2: pizza?`). Try a typo in the words: `recover_from_words` returns `Words(UnknownWord(..))` |
| P12 🔒 | Newcomers can't read history (encryption). At the end of the demo add `println!("{:?} {:?}", sim.texts("Eve", g), sim.locked("Eve", g));` | Eve reads only her own `Eve#2: hi everyone 👋`; the messages from before she joined are locked: `["Alice#2", "Alice#3", "Bob#1"]` |
| P13 | Kill and restart keeps everything. At the start of the demo (after `Sim::new`) add `sim.attach_store("Bob", Box::new(firl_ports::MemoryStore::new()));`; at the end add `sim.restart("Bob").unwrap(); println!("{:?}", sim.texts("Bob", g));` | Print `sim.texts("Bob", g)` before and after the restart: the same list both times (`Alice#2: pizza?`, `Alice#3: ordering now`, `Bob#1: yes!`) |
| P14 🔒 | A phone whose clock is behind (ADR 0027). At the end of the demo add `sim.now -= 3600; sim.send("Bob", g, "late clock"); sim.sync("Alice", g); println!("{:?}", sim.texts("Alice", g));` | Alice sees `Bob#2: late clock`: Bob's phone dates the message at the latest time it has seen, not an hour back, so it isn't void as `Backdated` |

If an experiment surprises you, turn it into a test in `tests/` before changing code.

---

## Two computers over the relay (`firl`, fast track A)

Setup: `docs/running.md` §4. Two terminals A and B (two computers, or two
`--dir`s on one), both with `--relay` pointing at the Pi.

| # | Try | Expected |
|---|---|---|
| N1 | Swap codes and `meet` on both | The second `meet` prints `Met contact-…`; `contacts` lists one contact on each |
| N2 🔒 | `meet` with a code older than 2 minutes | `! meeting failed: code expired` |
| N3 | `create pals 1` on A, then `groups` on B after a few seconds | B lists `pals (2 members)` |
| N4 | `say 1 hello` on A | B prints `[pals] contact-…: hello` within a few seconds |
| N5 | Quit B, `say 1 while you were out` on A, start B again | B prints the message shortly after starting |
| N6 | Quit and restart A | `contacts`, `groups` and `read 1` show everything as before |
| N7 🔒 | Add a third terminal C who met A but not B; on A `add 1 <C's number>` | `! the rules refuse it: HaveNotMet(…)` |
| N8 | Stop the relay on the Pi; `say 1 test` on A | No crash; B gets it once the relay is back (or directly, on the same network) |
| N9 | Start both with `--relay-only` too; repeat N1, N3, N4, then N8 | `id` shows `listening on []`; chat works as before; with the relay stopped B gets nothing; once it is back, B gets the missed message by itself within about a minute |
| N10 | `python3 scripts/relay-demo.py http://<pi>:3340`; send both ways, **Cut connection**, send as Alice, wait, **Restore connection** | While cut, the message says `waiting …` and Bob shows nothing; after restoring it turns to `delivered in …` within about a minute, with nothing typed |
| N11 🔒 | `python3 scripts/two-computers.py --linux <user@host> --relay http://<pi>:3340` (setup: `docs/running.md` §4) | Every scenario `ok`, ending with `All passed.`: 1-to-1 and a group of three between two computers, each side offline and catching up; a message can't run a program there |
| N12 | Two test builds (`docs/running.md` §4): `testcode` on both, wait 10 minutes, `meet` on both | They meet. Both say `TEST BUILD` when they start |
| N13 🔒 | `testcode` in a test build, `meet` with that code in the usual `firl` (after `code`) | `! meeting failed: not a meeting code` |

### Recovery with the 24 words (`firl`, roadmap 2.5, ADR 0047)

Setup: three terminals A, B, C as above, each with internet access for the
DHT. Before meeting, `recovery ~/<name>-words.txt` on each. Then meet all
pairs, `create pals 1 2` on A, and say something.

| # | Try | Expected |
|---|---|---|
| R1 🔒 | `recovery ~/a-words.txt`, then `recovery ~/a-words.txt` again | The first writes a file readable only by you (`ls -l`: `-rw-------`) and prints no words; the second says recovery is already set up and leaves the file alone |
| R2 | Quit A for good. Start A2 with a new empty `--dir`, `restore ~/a-words.txt`; on B and C type `find` | Within a minute `contacts` on A2 lists B and C, and on B and C the contact keeps its name; `groups` on A2 lists `pals (3 members)`; `read 1` on A2 shows only `<can't read yet>` for old messages |
| R3 | After R2: `say 1 I'm back` on A2, then `say 1 welcome` on B | B and C print `I'm back`; A2 prints `welcome` |
| R4 | After R2: quit and restart A2 (before B or C found it, or after) | Everything found so far stays; if a contact hadn't found it yet, `restore ~/a-words.txt` again resumes |
| R5 🔒 | `restore` with a file of 24 other valid words, or with A's words on a phone that already has contacts | Nobody finds it (no one knows that recovery key) / `! recovery: recover on a new, empty phone` |

## Spike S1: Rust inside Android

Setup: `docs/running.md` §3. Run on a real phone (and, optionally, an emulator).

| # | Steps | Expected |
|---|---|---|
| S1-1 | Open the app | Title "Spike S1: Rust inside Android" and "Hello phone, from Rust 🦀" |
| S1-2 | Tap **Async hello (2 s)** | Button disables, spinner spins smoothly for ~2 s, text becomes "Hello phone, after 2000 ms" |
| S1-3 | Tap **Async hello**, and while it spins, tap the counter button several times | Counter keeps going up during the wait: **the UI is not frozen** |
| S1-4 | Tap **Trigger Rust error** | Top line shows `Caught: …Empty…`; app does not crash |
| S1-5 | Tap the counter 5 times | Shows 1, 2, 3, 4, 5 |
| S1-6 | Tap **Async hello**, then immediately rotate the phone | No crash. (The text may reset; state survival is not part of this spike) |
| S1-7 | Tap **Async hello**, then press Home, wait 5 s, return | No crash |
| S1-8 | Close the app from recents, reopen | Starts cleanly; counter back to 0 |
| S1-9 | Build a release APK (**Build → Generate Signed App Bundle / APK → APK**) | Note APK size and `.so` size in `spikes/s1-uniffi/README.md` → Findings |
| S1-10 | Run `adb logcat` during S1-1…S1-5 | No crashes, no `UnsatisfiedLinkError`, no ANR ("app isn't responding") |

S1 passes when S1-1 to S1-5 and S1-10 are ✅. Write the answer in
`spikes/s1-uniffi/README.md` → Findings and tick the S1 gate in
`docs/ROADMAP.md`.

## Meeting by touch (ADR 0037, handshake ADR 0045)

Two phones A and B with Bluetooth on, both on **Meet someone**. "Touch" below means: hold
them back to back (Bluetooth, ADR 0068). NFC is in dev builds only (T7, T27, T28).
A touch can't be automated: these are always by hand. Cases on, if you use them.

| # | Steps | Expected |
|---|---|---|
| T1 🔒 | Touch them back to back until both ask. Compare the names and the emoji | "Is this contact-…?" on both, names matching crosswise; the **same 4 emoji in the same order** on both; 0 contacts until confirmed |
| T2 | After T1, **Confirm** on A, then on B | A: "Waiting for contact-…", with "They confirm" still turning; then both "Met contact-…" with every step ticked, 1 contact each |
| T3 🔒 | Touch again; **Confirm** on A, **Not them** on B | Both say "Meeting stopped" and wait for **Start touch**; A also says "… said it isn't you, or the emoji differed. Nothing was kept." within a few seconds; nobody is added on either phone |
| T4 | Pull the phones apart at once | "Too quick: touch again and hold still", or nothing; the next touch works |
| T5 🔒 | B on the chats screen, A on Meet someone; touch | A: "Open “Meet someone” on the other phone too", or nothing; B shows nothing |
| T6 🔒 | Three phones: A asks about B; touch A with C before tapping | A still asks about B |
| T7 | Dev build on phones with NFC, switched to NFC with the chip: switch NFC off on A, then on again, without closing firl | A says "NFC is off", then "Touch phones to meet"; a touch works |
| T8 | Meet by touch 10 times (**Not them** each time) | Note how many touches worked at once |
| T10 🔒 | Emoji differ (pretend they do): touch, then **Not them** on A before anyone confirms | Both phones say "Meeting stopped"; neither lists the other; after **Start touch** on both, touching again shows **different** emoji than before |
| T11 | Touch; **Confirm** on B first, then on A | Same as T2 with the roles swapped: both "Met contact-…", 1 contact each |
| T13 | Touch; when the emoji show on both, press Back on A | B says "… said it isn't you, or the emoji differed. Nothing was kept." within seconds, not after 5 minutes (K91) |
| T14 | Touch; turn on airplane mode on A, tap **Confirm** on A; turn it off | A shows the network problem and **Confirm** again (not "Waiting for …"); tapping it completes the meeting once B confirms (K91) |
| T12 🔒 | Touch, then wait 6 minutes without confirming; then **Confirm** | "Time ran out: start again on both phones"; nobody is added |
| T13 | After T2, A at once makes a chat with B and writes "hi" | B sees "hi" readable (not locked) at once (K40) |
| T14 🔒 | Touch with B's mobile data and Wi-Fi off | A says it couldn't reach the other phone ("touch again"); nothing is shown as met; with B back online the next touch works |
| T15 | Before meeting: A gives the name "Ana" and a photo (Welcome, or **You** > **Add a photo**), B the name "Bo" and no photo. Touch, compare, **Confirm** on both (ADR 0065) | A asks "Is this Bo?" with B's letter; B asks "Is this Ana?" with A's photo, large, above the emoji. After both confirm: People, chats and the person screen show "Ana" with her photo on B, "Bo" on A |
| T16 | After T15: B renames A to "Mum"; A changes her photo; meet again | B still calls her "Mum", with the **new** photo. A's new name only shows on B after a meeting (K147) |
| T17 🔒 | A picks a large photo (a panorama, or one from the camera with location on); then meet B | A sees a square cut from the middle; B shows the same square. The photo is made anew on A (256 × 256), so no place or camera details are sent |
| T9 | On A, touch and pull apart at once so it says "Too quick…"; tap **Start touch** on both; touch again | "Ready: hold the phones back to back now" replaces the problem; the next touch asks "Is this contact-…?" on both. **Start touch** isn't shown while Bluetooth is off |
| T20 | Two phones, with or without NFC, both on **Meet someone**; hold them 10 cm apart or closer and keep still | Both say "Hold the phones together" and "Bluetooth is on"; the next step asks "Is this contact-…?" on both; the same 4 emoji. Note how many seconds it took (ADR 0068) |
| T21 🔒 | Like T20, with the phones 30 cm apart, then across the room (about 3 m) | Neither asks; the screen says "Hold the phones closer together, back to back" (or nothing); nobody is added |
| T22 🔒 | Like T20, with three phones (A, B, C) held together | Nobody asks; A says "More than one phone is close…" (or nothing); nobody is added |
| T23 🔒 | Like T20; on B, when the emoji show, **Not them** (or leave A's screen first) | "… said it isn't you, or the emoji differed. Nothing was kept." on the other phone; nobody is added. Still held together, neither asks again until **Start touch** on both (ADR 0068 point 14) |
| T24 | Turn Bluetooth off on A, then on, without closing firl | A says "Bluetooth is off", then "Hold the phones together"; a touch works again |
| T25 | First run: refuse the Bluetooth permission, then tap **Start touch** and allow it | "Allow Bluetooth" first; after allowing, the phones can meet |
| T26 | Leave **Meet someone** on A during a Bluetooth meeting; open it again | Nothing is shown as met; A's Bluetooth stops (the phone doesn't stay advertising in the background) |
| T27 | Dev build: meet by Bluetooth (T20), then by NFC on a phone with NFC (T1), in the same session | Both meetings work; the second uses NFC and says so ("NFC is on") |
| T28 | Dev build on a phone with NFC, new install: open **Meet someone**; tap the chip; close firl and open Meet again; tap the chip again | It starts on Bluetooth ("Bluetooth is on", switch on, "Hold the phones together", ADR 0068 point 12); the tap turns to "NFC is on"; still NFC after the restart; the second tap goes back to Bluetooth. With Bluetooth off the switch is still there. A phone without NFC shows a plain chip, no switch |
| T29 🔒 | Install the release build (`app-hardware-release.apk`); open **Meet someone**; look in Android's app info → Permissions | No "Use a code instead", nothing to scan or paste; Android lists no Camera permission for firl (QR codes are dev only, ADR 0068 point 12; also checked by `scripts/check-release-apk.sh`) |
| T30 | Release build on a phone with NFC: open **Meet someone**; meet another phone (T20) | "Bluetooth is on" as a plain chip, with no switch and no word about NFC (ADR 0068 point 13); they meet |

Automated: T20, T23, T24 and T26 by `python3 scripts/phone-tests.py --bluetooth` (phones back to back); T25 by the Maestro flow `bluetooth-permission`.

## Hardware keys (roadmap 3.1, ADR 0060)
Only a real phone can show these: StrongBox or not, the unlock prompt, a
real attestation chain. Use a **fresh dev install** (clear the app's data
first if it was installed before hardware keys, H5). Note each phone's
model, Android version, and what **You → Security → Your key** says.

| # | Steps | Expected |
|---|---|---|
| H1 🔒 | Phone **with** StrongBox (e.g. Pixel 3 or later), screen lock set: fresh install, set up, open **You** | "Your key: In a separate security chip (StrongBox), checked" |
| H2 🔒 | Phone **without** StrongBox, screen lock set: same as H1 | "In the phone's secure area (TEE), checked" (StrongBox tried first, TEE used) |
| H3 🔒 | Any phone where H1/H2 showed "Not checked: …" | Write down the reason exactly (it's the release check's refusal: e.g. "the chain doesn't end in a trusted root", "the bootloader is unlocked or the OS isn't verified", "the phone's key hardware is too old (Keymaster 4 needed…)": a phone updated to Android 9 from 8 can still have Keymaster 3, `adb shell lshal | grep keymaster` shows it); a release build would refuse this phone. Report it with the phone model (K131) |
| H4 🔒 | Emulator (no screen lock): fresh dev install | Opens; "Not checked: the key isn't in secure hardware" or "… can be used without unlocking the phone" (software key allowed in dev only) |
| H5 | Phone with a dev install **from before** hardware keys: update the app | It opens as before (same contacts, chats); You says "Software key (dev build)". Clear the app's data and set up again: now H1/H2 apply |
| H6 🔒 | After H1/H2: Settings → Security → Screen lock → None, then open firl | The key stops working: signing fails ("unlock the phone…" never succeeds or "Couldn't start"); clearing data and setting up again is the way back (recovery, ADR 0008). Then set the lock again |
| H7 🔒 | Phone with a screen lock: unlock, open firl, wait 6 minutes without unlocking the phone (screen on), then touch and **Confirm** a meeting | The phone's unlock prompt (fingerprint/face/PIN) shows; after unlocking, the meeting goes on by itself, without tapping **Confirm** again (K134) |
| H8 🔒 | As H7 but write a message instead: wait 6 minutes, write "after the window" | The prompt shows; the message shows as queued until you unlock, then is sent within seconds (K134) |
| H9 | At the prompt in H7, tap away / cancel | "Meeting failed: unlock the phone, then confirm again" with **Confirm**; the prompt doesn't come back by itself for a minute; the next Confirm asks again |
| H10 🔒 | Two phones where H1/H2 said "checked": meet by touch (T1, T2) | Works as before (dev builds meet without checking; the check itself is the H1–H3 verdict) |
| H11 🔒 | `adb backup` / device transfer of the app (Android 12+: `adb shell bmgr backupnow dev.firl.dev`) | Nothing of firl is backed up (`no_backup`); the storage key file is in the no-backup files and useless without this phone's keystore |
| H12 🔒 | Phone with a screen lock: close firl (swipe it away), wait 6 minutes, open firl | The unlock prompt shows over the set-up screen; after unlocking, the chats screen (no "Couldn't start"). Again, but dismiss the prompt: "Couldn't start: unlock the phone, then tap Try again"; **Try again** at once: the prompt shows again (not kept quiet); unlock, the chats screen |

## Dev key check for words and friends (ADR 0069, dev builds only)

Run from **You → Key check (ADR 0069)**. It shows the unlock prompt about 7 times
per key: ECDH 3 (3 only where the phone's Android is API 37 or later), RSA 2,
HMAC 2. Each prompt is one unlock. Write the whole report down, with the model.
Do it on three phones, at least two models. Clearing the app's data resets it.

| # | Steps | Expected |
|---|---|---|
| K1 🔒 | Fresh install, screen lock set, run the check | Three blocks per key (ECDH, RSA, HMAC). A StrongBox missing says "not available (not a failure)". ECDH on API 36 or earlier says "not supported on this Android version" |
| K2 🔒 | After K1, restart the phone, open firl, run the check | "earlier run found" and "same output as the earlier run: true" for RSA and HMAC (and ECDH where it runs) |
| K3 🔒 | Before any unlock, each block | "before any unlock: failed" |
| K4 🔒 | Each block, prompt 1 | "use 1: ok" and "use 2 under the same unlock: failed". RSA also "round trip ok: true" |
| K5 🔒 | Each block, prompt 2 | "use 3 under a new unlock: ok" and "same output as prompt 1: true" |
| K6 🔒 | ECDH off-curve point (prompt 3) | "failed". An "ok" means the app must check the point before any use (open risk) |
| K7 🔒 | Dismiss a prompt | "unlock not confirmed" or "not run" for that step; the rest still runs |
| K8 🔒 | Phone with no StrongBox | TEE blocks only; StrongBox says not available |
| K9 🔒 | Remove the screen lock and set it again (clears the phone's keys), then run | "KEY LOST" for each key; a new setup is needed (point 5) |
| K10 | Note the time each "ok" takes (ms) for each block | Record it; the design needs it to be practical (a few hundred ms plus the prompt) |

## Recovery with words and friends: the friend's side (ADR 0069)

Dev builds: You, **Recovery with words and friends**, which has the setup, the
new phone's recovery and **Help a friend recover**. With three phones, use
**Test with 2 friends** at the setup (dev builds only).
A friend's phone must have a screen lock. Each row is one person's phone, unless
it says two phones.

| # | Steps | Expected |
| FD1 🔒 | Friend opens the help screen for an owner, then asks for help | One unlock prompt. After the unlock the request is answered. The owner's name is never on the new phone |
| FD2 🔒 | Friend dismisses the prompt | Screen says the answer was not given and nothing was shared. No piece leaves the phone |
| FD3 🔒 | Friend waits past the prompt's time out | Screen says "took too long, try again". The owner's phone shows "waiting" |
| FD4 | Friend's phone has no screen lock | Screen says a screen lock is needed to help a friend. The key is not used |
| FD5 🔒 | Friend adds a new fingerprint, then helps | Still answers; the friend's piece is not lost. If it says the key is gone, the owner must choose a new friend |
| FD6 | Friend's phone is Android 9 or 10, even with a strong fingerprint | Before the meeting, the friend's phone says it is too old to keep a recovery piece for a friend. The owner is told to choose another friend. Nothing is sent |
| FD6b | Owner on Android 9 with a strong fingerprint sets up their own recovery | Works. Setup and the owner's unlock per use run with the fingerprint |
| FD7 | Friend helps owner A, then owner B on the same screen | Each answer is for the owner picked; owner B's answer needs the help screen opened for B |
| FD8 | Three phones: the owner sets up with 2 friends, waits two minutes with every phone's firl open, clears firl's data and recovers with both friends | After the second friend: "Takes effect in 48 hours". The words were typed once |
| FD9 | FD8, but close firl on the new phone after the first friend, then **Recover my account** again | One unlock, then "1 of 2 friends met". The words aren't asked for |
| FD10 | After FD8: You, **Move the clock on** 4 times on every phone, wait two minutes; 4 times more, wait two minutes | Each friend's People shows the new phone in the old one's place, once |
| FD11 | Android 9 or 10 owner with a PIN and no fingerprint opens **Set up my recovery** | It says a fingerprint is needed; no words are made |

## Recovery on the real core (dev build, ADR 0069)

Dev build only. You → **Recovery (real core, dev)**. The banner says what is
wired. Two phones are enough for setup; dev builds allow 1 or 2 friends.

| # | Steps | Expected |
| R1 🔒 | Set up words on the owner's phone, with two friends | Shows "N of 3 friends found". "No recovery yet" until 3 are enrolled; never called an error |
| R2 🔒 | Friend's phone: You → recovery, open the help screen for the owner | The help screen opens for ten minutes. Nothing is answered until the person unlocks |
| R3 🔒 | Recovery on a fresh install: type the words once, then meet friends one at a time, on different days | Progress survives a restart; the friends' names never appear on the new phone |
| R4 🔒 | Finish recovery with enough friends | Shows the 48-hour wait with the time it takes effect |
| R5 | Old phone cancels during the wait | Cancelled state is shown on the new phone (not wired yet: the core's cancel state is in, the screen isn't) |
| R6 | Dev build, release build alongside | The real route is only in dev; release shows "not in this build" |
| P1 | Phone check: background open | Start the app, put it in the background during a prompt's answer; the prompt still answers and the phone still opens |
| P2 | Phone check: rotation during a prompt | Rotate the phone while the friend's unlock prompt is open; it is shown again and nothing crashes |

## Android app on two phones (dev build, fast track B.3)

Setup: `docs/running.md` §5. Phones A and B, on the public test relay or the Pi.

`python3 scripts/phone-tests.py` does B1, T20 and B5 on the two phones by
itself, and with `--all` also B6, B8–B10, B14 and B16 (B8 by switching Wi-Fi and mobile data off, B9 by stopping the app,
B10 with this computer as the third person), and O3 and O6 (`--only recovery`: it reads the words from the screen's
accessibility tree, which `FLAG_SECURE` doesn't hide). Left for people: meeting by code (B2–B4, dev only; the core tests the refusals of B4),
mobile data (B7), B11, and how it feels.

| # | Steps | Expected |
|---|---|---|
| B1 | Install on A and B, open firl; on the welcome **Skip**, then **Later** | Only "firl" and a turning circle while it starts, at no moment a relay field; **You** shows the public test relay. Chats screen: "You are me · 0 contacts" |
| B2 | A and B: **Meet someone**, **Use a code instead**; B **Scan their code** at A's QR; then A scans B's | B shows "Now let them take your code" and about how long is left, then both "Met contact-…"; the chats screen says 1 contact |
| B3 | Same as B2, but copy A's code and paste it on B (e.g. through a note app), and back | Same result |
| B4 🔒 | On B, take a code A showed more than 2 minutes ago (a screenshot) | "Meeting failed"; no contact |
| B5 | A: **New chat**, tick B, **Start chat**, write "hello" | The chat opens on A; within a few seconds it appears on B with "hello" |
| B6 | B answers; both write several messages quickly | Same messages, same order on both |
| B7 | Turn B's Wi-Fi off (mobile data on), A writes, B reads | Arrives over mobile data (the Pi reachable from outside) |
| B8 | B in airplane mode; A writes twice; B back online and opens the app | B gets both, in order |
| B9 | Close B from recents, reopen | Opens straight to the chats, never showing a relay field; old messages there, not shown as new |
| B10 🔒 | Three phones: A met B and C, B and C haven't met; A starts a chat with B and C | "Not allowed: …"; no chat appears anywhere |
| B11 | Like B2, but after B scanned A, wait until B says the time ran out, then scan both ways again | B keeps its QR code until then, and says "Time ran out: start again on both phones"; the second try meets |
| B12 | Open each screen in light, then dark mode (system setting) | Navy top bar with a gold line under it, serif titles; maroon buttons, my messages maroon and theirs on paper; light status-bar icons; all text readable in both modes |
| B13 | On the chats screen tap **People**, then **You**, then Android's Back; open a chat | A navy bar with three tabs, the current one gold. People lists everyone met, You shows the name the other phone knows you by and the relay. Back leads to Chats. No tab bar inside a chat or while meeting |
| B14 🔒 | Two contacts with a chat together, both phones open. A: **People**, tap B, **Remove contact**, read the question, **Keep**; then again and **Remove** | Nothing happens after Keep. After Remove: B is gone from A's People; the chat stays on A but can only be read. Within about 10 seconds A is gone from B's People and from the chat's names; B wasn't removed from the chat |
| B15 | Like B14, but with B in flight mode; close firl on A and open it again; then switch B's network back on | A removed B at once. B hears about it within about a minute of being back |
| B16 | After B14, meet again (T1, T2) and start a new chat | Both are contacts again and messages arrive; the old chat stays read-only on A |
| B17 | A: **You** > **Relay**, type `pi:3340`, **Save and restart**; then the Pi's full address; write B and back; then B the same. Later empty the field on A, then B | The first is refused ("starts with http://"). Then firl restarts, You shows the new relay, and messages still arrive both ways after each step |
| B18 | Fresh install in flight mode, open firl; then switch the network on | The chats screen opens anyway; meeting works once the network is back |
| B19 | Three phones that all met, A and B in a chat. A: **Details**, **Add someone**, pick C; everyone writes | C gets the chat and reads what's written from then on; earlier messages say they're locked |
| B20 🔒 | As B19, but B and C haven't met | "Not allowed: contact-… and contact-… haven't met"; C gets nothing |
| B21 | A: **Details**, **Leave chat**, **Stay**; then again and **Leave** | Nothing after Stay. After Leave the chat is read-only on A, B's details no longer list A, both are still contacts. B can add A again |
| B22 🔒 | A: **People**, tap B, **Give them a name**, type `Sam`; start a chat with B without a name; write | Sam everywhere on A, also in old chats. B's phone never shows "Sam": the chat there is called after A |
| B23 🔒 | After B22, touch to meet again | A asks "Is this Sam?" and says which `contact-…` the other phone must show; B's phone shows that name as its own. Sam is kept |
| B24 | B in the chats list, A writes twice; B opens the chat and goes back; then B turns the screen off in the chat and A writes | The chat moves to the top with the last message, its time and "2"; after opening it the number is gone; what came with the screen off is read once B looks again |
| B25 | A phone that met nobody | "Meet someone in person first" with a picture and a button that opens Meet someone |
| B26 | Open a chat with messages from today and earlier days | Each message has its time, each day one heading (Today, Yesterday, then dates); it opens at the newest message |
| B27 | Three phones in a chat, C in airplane mode. A writes; then C comes back | Under A's message: "Not delivered yet", then "Delivered to 1 of 2", and "Delivered" once C has it. B and C see nothing about it under A's message |
| B28 | B opens a chat and allows notifications, then goes to the home screen. A writes; B taps the notification | It names the chat and the message (in a group also who wrote it), and opens that chat. While B looks at the chat, A's messages bring no notification |
| B29 🔒 | B's phone hides private content on the lock screen. B locks it, A writes | The lock screen says "New message" and nothing about who or what |
| B30 | B swipes firl away. A writes and keeps firl open for 20 minutes | B gets a notification without opening firl, within about 15 minutes (longer if the phone was left untouched for hours) |
| B31 🔒 | After B19 to B21, look at the chat on every phone; then C removes B as a contact (B14) in a chat of three | All show the same notes at the same places: who started it, who added whom, who left. C "left": A can't see that it was because of B |
| B32 | Leave firl on the chats list with Home. On a computer: `adb shell am kill dev.firl.dev`. Open firl again, or tap a notification | It starts as usual; tapping a notification opens its chat. No crash |
| B33 | C is in airplane mode. A adds C to a chat with B, all three having met | "C's phone can't be reached right now. Try again when it's online", not that they haven't met. It works once C is back |
| B34 | **You** > **Look**: tap **Dark**, then **Light**, then **System**; with System, switch the phone between light and dark; close firl and open it again | Each tap changes every screen at once (bars stay navy with gold, light status-bar icons). System follows the phone. The last choice is still there after reopening |
| B35 | A in airplane mode writes two messages in a chat with B, then goes back to the chats list | Send answers at once and the field empties. Both show **gold** with "Waiting to send" or "Not delivered yet", in the order written. The chats list shows "You: " and the second one, with its time (K45) |
| B36 | Continue B35: swipe A's app away, open it again, then turn airplane mode off | The two messages are still there (gold), go out once A is online, and turn **maroon** with "Delivered" once B's phone has them. B gets each once, in order |
| B37 | Three phones in a chat, C in airplane mode. A writes, then taps the message | A's bubble is **maroon with a gold edge** ("Delivered to 1 of 2"). The sheet lists B under "Delivered to" and C under "Not delivered yet", and says delivered isn't read. Tapping B's or C's messages opens nothing |
| B38 | A, offline, writes a message, taps it and chooses **Remove** | It disappears and is never sent (B never gets it once A is back online) |
| B40 | A, B and C have all met. B and C swipe firl away (or turn on airplane mode). A starts a chat with B and C | A sees the chat at once, "Waiting for their phones…" in the list, and a page saying firl keeps trying. Once B or C opens firl (or within about 15 minutes of its background turn), the chat appears on A and on that phone, and A's open page moves on to it |
| B41 | Continue B40 before anyone comes back: swipe A's app away and open it again; then bring B back | The waiting chat is still listed and is made once B is back |
| B42 🔒 | A met B and C, but B and C never met. B and C are offline; A starts a chat with both, then B comes back | The chat waits, then says "Can't be made: B and C haven't met" with Remove. No chat appears on any phone |
| B43 | A starts a waiting chat (B40) and taps **Cancel** | It leaves the list; the chat is not made when B and C come back |
| B44 | Paste a very long text (more than 150 words) into a chat's message field; then paste one word of 2,000 letters; then start a chat named with 60 characters | The field stops after the 150th word, and at 1,500 characters for the long word, and each message is sent; the chat's name is cut to 40 characters |
| B45 | Three phones in a chat. On A turn off automatic date and time and set the clock 2 hours back. B and C each write a message; A goes to the People tab and back to Chats | A's chats list says the clock seems about 2 hours behind and to turn on automatic time; B's and C's messages don't show on A yet. Turn automatic time back on: the warning goes and the messages arrive |
| B39 | Look at firl on the home screen and in the app list; then turn on themed icons (Android 13+: Wallpaper & style) | A navy icon with a maroon and a cream phone leaning together, the corner where they cross gold, nothing cut off by the icon's shape. With themed icons it takes the theme's colours and the crossed corner stays the strongest part |
| B46 🔒 | Old phone O is still in use. Friends vouch for a new phone N of O's account (Three Amigos). Open the app on O and go to You | The card "Your friends are moving this account to a new phone" names the friends who signed it, with **Cancel the move** and **It's me**. Tap **Cancel the move**: the card goes, and a contact who opens the new move still refuses it. Restart O's app before choosing: the card is still there |
| B50 | A and B have the app open on a chat. B writes three messages a few seconds apart; then both leave the phones alone, screen on, for 10 minutes (K39, ADR 0090) | Each message shows on A within a second or two, not in a burst. While idle, Android's battery screen (or `adb shell dumpsys batterystats`) shows firl using next to no CPU; writing again still arrives at once |

## Mail with friends (ADR 0043, dev build)

Setup: phones A, B and C, all on the relay; A and B share a chat; C is a
contact of B and of A. A fourth phone D, a contact of A and C, is needed for
M7 only.

| # | Steps | Expected |
|---|---|---|
| M1 🔒 | B: **People**, tap C, **Ask them to hold your mail**. On C look at **People**, open B, **Read and answer**, then press Back; then again and **No** | C's list says "Asks you to hold their mail". The question says what C's phone keeps and what it can see. After Back it still waits; after No, B's page of C says they don't want to. C holds nothing at any point (**You**, **Mailbox monitor**) |
| M2 | B asks again (**Ask again**); C chooses **Hold their mail** | B's page of C says C holds B's mail; C's page of B and C's **You** say it holds mail for B |
| M3 | B in airplane mode. A writes "are you there" and waits up to 3 minutes with firl open | The bubble goes from gold to maroon with a gold edge, "Waiting with a friend". Tapping it lists B under "Waiting with a friend until they're back" |
| M4 | Continue M3: A in airplane mode too. B back online with firl open | B gets the message from C within about a minute, once. When A is back it says "Delivered" |
| M5 | Repeat M3, but with C's screen off and locked for 10 minutes before A writes | The same: a locked phone still holds mail (allow for Android's background limits: note how long it takes) |
| M6 🔒 | During M3 look around on C: chats, B's page, notifications, **You** | Nothing says that mail came, who wrote it or what it says (only the dev build's monitor lists it) |
| M7 🔒 | As M3 with D online; then open C's **Mailbox monitor** | It says the letter was handed over by D (or by A if D wasn't reachable), never what it says |
| M8 | C: **You**, **Hold mail for friends** off | It asks first and names B. After **Stop**: B's page of C says C doesn't hold the mail any more; what C had can still be picked up; the sizes disappear |
| M9 | C: turn it on, choose 1 MB and 4 KB; close firl and open it again | The choices are kept. B must ask again |
| M10 🔒 | C: **People**, B, **Stop holding their mail**; then A writes while B is away | A's message stays gold, "Not delivered yet"; C's monitor shows nothing new kept |
| M11 | On each phone after M4: **You**, **Mailbox monitor**, **Refresh** | A: sealed, given to a friend, kept. C: kept, picked up. B: picked up from C. The times are right |
| M12 🔒 | Install a release build and open **You** | No "Mailbox monitor" |

## Release build on a phone (roadmap 3.3, ADR 0070)

The release APK: **firl-release-apk** from CI, or `cd app && ./gradlew
installHardwareRelease` (`docs/running.md` §5). It installs next to the dev
build (app id `dev.firl`). It opens a phone only with a hardware key under
the release policy (ADR 0060): StrongBox or the TEE, and a screen lock. One
phone is enough for R1–R6; R7–R8 need a phone without StrongBox/TEE or without
a screen lock.

| # | Steps | Expected |
|---|---|---|
| R1 🔒 | On a phone with a screen lock: install the release APK with `adb install -r app-hardware-release.apk`; open **firl** (not **firl dev**); type a relay and start; then **You** | Both icons are there, named "firl" and "firl dev". firl opens on the set-up screen with no relay filled in. Starting may ask to unlock; then the chats screen. **You** → **Your key** says "separate security chip (StrongBox), checked" or "secure area (TEE), checked" (never "Software key"). Close and reopen firl: the same identity, no new set-up. No crash |
| R2 🔒 | In firl (release): take a screenshot (power + volume down); start the phone's screen recorder, then stop it; open Recents | Android refuses the screenshot (or saves a black image); the recording is black where firl is; firl's card in Recents is blank |
| R3 🔒 | With the phone on a cable: `adb shell dumpsys package dev.firl \| grep -E "flags=\|privateFlags="`, then `adb shell bmgr backupnow dev.firl` | `flags` has no `ALLOW_BACKUP`; `bmgr` says backup isn't allowed for `dev.firl` (or that it has no data to back up), never `Success`. The same for `dev.firl.dev` |
| R4 | In firl dev: take a screenshot of the meeting screen; then `python3 scripts/phone-tests.py` | The screenshot works (dev builds keep them for the phone tests); the phone tests pass (B1, T20, B5) |
| R5 🔒 | In firl dev, chat with a unique word (e.g. `zebrafish42`); then `adb logcat -d \| grep -c zebrafish42` | `0`: firl logs no message text |
| R6 | In firl dev: **Meet someone** | **Use a code instead** is there, and the codes work (B2, B3) |
| R7 🔒 | In firl (release) on a phone without a screen lock (Settings → Security → Screen lock: None; clear firl's data first) | Starting says "Couldn't start: Set a screen lock (PIN, pattern or password) first"; nothing opens |
| R8 🔒 | Install the release APK on an emulator (no StrongBox or TEE key attestation) and start | "Couldn't start" with "This phone can't keep keys in secure hardware" (or the core's attestation refusal); nothing opens |

---

## The debug log (ADR 0081)

On the dev or release build, with a contact and a chat.

| # | Try | Expected |
|---|---|---|
| D1 | **You** → **Help** → **Share debug log**, pick a notes or mail app | The share sheet opens; the text starts "firl debug log (no messages, names or contacts)", then the app id, version, Android version and phone model, then lines like `… APP_STARTED 1`, `… PHONE_OPENED` |
| D2 🔒 | Write a unique word (e.g. `zebrafish42`) in a chat, give a contact a name, change the relay to another address and back; then D1 | The log has `RELAY_CHANGED` lines but no `zebrafish42`, no contact's name or id, no relay address |
| D3 | Leave firl closed for 20 minutes (on Wi-Fi), then D1 | `CATCH_UP_DONE` (or `CATCH_UP_TIMED_OUT` / `CATCH_UP_FAILED` with a kind) lines while it was closed |
| D4 | Dev build only: `adb shell am crash dev.firl.dev`, reopen firl, then D1 | A `CRASH` line with an exception type and `at …` code locations (no message), then `APP_STARTED` |
| D5 🔒 | `adb logcat -d \| grep -ci firl` before and after D1–D3 | No more lines than before from firl itself (the log goes nowhere but its file) |
## The build for friends (ADR 0080)

The APK from the **friends-build** workflow (`docs/running.md` §5, "A build
for friends"), on your own phones before any friend gets it. Uninstall a
debug-signed **firl** first (`adb uninstall dev.firl`).

| # | Try | Expected |
|---|---|---|
| F1 🔒 | `apksigner verify --print-certs firl-*.apk` (Android SDK build-tools), and compare with `keytool -list -v -keystore ~/firl-release.jks -alias firl` | One signer; its SHA-256 is your key's; no "Android Debug" |
| F2 🔒 | With CI's debug-signed release APK installed, `adb install -r firl-*.apk` | Refused (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`): one can't update the other |
| F3 | Install on two phones; open **firl**; set up | The relay field already holds `https://euc1-1.relay.n0.iroh.link`; set-up finishes; **You** shows it as the public test relay |
| F4 | Meet by touch (B-case steps), start a chat, write both ways, one phone on mobile data | Everything works as in the dev build: no crash anywhere (R8 kept what JNA and UniFFI need) |
| F5 | Close firl on B for 20 minutes, write from A, then open B; also **Settings → Apps → firl → Force stop** on B and reopen | B gets the message (catching up, ADR 0041); no crash after the force stop |
| F6 | Build again (a new run, same version name), `adb install -r` the new APK over the old | Installs as an update; contacts and chats are still there |
| F7 | R1–R3 and R7 on this APK | As there |

## Welcome and recovery in the app (roadmap 3.2, ADR 0062)

Dev build on real phones (`docs/running.md` §5), A and B online. "Fresh" means
uninstalled and installed again (or **Settings > Apps > firl > Storage > Clear
storage**). The recovery cases use the public Mainline DHT, so the phones need
the internet (UDP); write down which network each case ran on.

| # | Steps | Expected |
|---|---|---|
| O1 | Fresh A: open firl. Type `Sam`, **Next**, then **Later**. Look at **You**; close firl from recents and open it again | Welcome, then "Recovery words" with **Show my words** and **Later**; then the chats. **You** shows "Sam", "On this phone only. Others see contact-… until they name you", and under **Recovery** "Set up recovery words: Not set up". Reopening goes straight to the chats |
| O2 🔒 | Fresh A: **Skip**, **Show my words**. Try a screenshot (power + volume down), a screen recording, and look at A in the recent apps | 24 numbered words. The screenshot is refused or black, the recording black, and the recent apps show a blank card |
| O3 | Continue O2: write the words down, **I wrote them down**; answer the first word wrongly; **See the words again**; **I wrote them down**; answer all three | "That isn't word N. Look at your paper again"; the same words again; the check starts over with the same three numbers; then "Recovery is set up", **Done** goes to the chats. **You**: "Recovery words: Set up today …" and **Make new words** (nobody met yet) |
| O4 | Fresh A: **Skip**, **Show my words**, then swipe firl away before **I wrote them down**; open it again | The welcome again; **Show my words** gives **other** words (the first ones were never checked, nobody has them) |
| O5 🔒 | After O3, meet B (T1, T2). Look at **You** > **Recovery** | No **Make new words** any more; "Lost phone? Recover: On a new phone: this one has friends or chats of its own", which opens nothing |
| O6 🔒 | A with words set up (O3) **before** meeting B, a chat with B with messages. Uninstall firl on A and install it again (or use a third phone). On the welcome tap **Recover with your 24 words**; type the 24 words; **Start recovering**, **Done**. Open firl on B | Each word goes into the numbered list as you type a space; "All 24 words add up"; "Recovering". Within about 2 minutes with both online: A's chats screen says 1 contact, B keeps A's name and still has 1 contact, the old chat comes back on A with the old messages locked, and new messages go both ways |
| O7 🔒 | On the Recover screen: type a word with a typo, then swap two words of a correct list | "Word N isn't a recovery word: check its spelling" and the word stays in the field; with all 24 typed "The words don't add up: …" and no **Start recovering**; tapping a word puts it back in the field to change it |
| O8 | As O6, but B in airplane mode. After **Done** on A, swipe firl away on A and open it again; then B back online | A opens on the Recover screen: "firl was closed before any friend found this phone. Type your 24 words again …"; after typing them, B finds A as in O6. **You** on A said "Recovering … Type your words again" before |
| O9 | As O6, but with firl swiped away on B the whole time (don't open it) | B finds A within about 15 minutes, in the background (catch-up, ADR 0041); B gets a notification once A writes |
| O10 🔒 | A fresh phone recovers with 24 valid words nobody uses (another fresh install's, from O2) | "Recovering", but nobody finds it, and B (who never met that identity) changes nothing |
| O11 🔒 | On a computer, `adb logcat` during O3 and O6; afterwards search it for two of the words | Neither word appears anywhere |
| O12 🔒 | On the words and Recover screens, look at the keyboard while typing; then in a notes app type the first letters of one of the words | No suggestions on firl's word fields; the notes app doesn't suggest the word (the keyboard didn't learn it) |
| O13 | **You**: tap the name card, change the name, **Save**; then empty it and **Save** | The new name at once and after a restart; empty shows "contact-…" and "What others see until people have names" again |
| O14 | Repeat O6 with both phones on mobile data only (Wi-Fi off) | Same as O6 (some mobile networks block UDP: then note it, it's K142) |
| O15 | A has met at least 3 people. **You** > **Recovery friends**: tick 2, then a third; **Save 3 friends** | The button says "Choose 1 more" until 3 are ticked; after saving, **You** lists their names: "… they vouch for you if you lose this phone" |
| O16 | Three Amigos with one phone (dev build): `scripts/three-amigos.sh --phone` (ADR 0063; the computer plays Carol, Dave and Erin) | The flow passes: the chat "amigos" comes back on the phone after it was "lost", all vouched, and every clock moved on 4 days |
| O17 🔒 | Three Amigos with two phones A and B plus terminal friends: A chooses B and two terminal phones as friends; reinstall A; A meets B; on B open A's new contact: **Vouch: this is the new phone of…**, choose A's old name. On the new A: **You** > **Your friends are vouching**, tick the three, meet the terminal friends and let them `vouch last 1`; **Ask again**; **Move the clock on** 4 times on both phones and `later 96` in each terminal | "Your friends vouched for you."; within a few minutes B shows A's chats again and A's contacts come back one by one. B can't vouch for a **second** new phone of A (another reinstall) within 30 days: "you vouched for another phone of theirs less than 30 days ago" |
| O18 🔒 | On B, open a contact who did **not** choose B as a recovery friend: **Vouch: this is the new phone of…** and pick them | "they didn't choose you as a recovery friend"; nothing changes on either phone |
| O19 🔒 | Release build: **You** | No "Move the clock on" and no "Friends needed to vouch" anywhere |
| O20 | Dev builds, two phones A and B (ADR 0066): on both, **You** > **Friends needed to vouch** until it says 1. A chooses B as its one recovery friend; reinstall A, set 1 again, meet B; B vouches (as O17); **Move the clock on** 4 times on both | "Your friends vouched for you." at once; B follows A's new phone and the chats come back. Or with one phone: `scripts/three-amigos.sh --phone --one` |
| O21 🔒 | As O20, but leave B at 3 | A can't choose B alone on B's side of the rules: the move never counts on B. Phones with different settings don't accept the move |

---

## Wake-up server (roadmap 2.4, ADR 0046)

On the Pi or any computer, from `core/`. W2 needs a ntfy (see
`docs/running.md` §4); the others need nothing else.

| # | Try | Expected |
|---|---|---|
| W1 | `cargo run -p firl-wake-server -- keygen /tmp/wk`, then run it with `FIRL_WAKE_KEY=/tmp/wk` and `curl localhost:8470/key` | The same public key that `keygen` printed; `/tmp/wk` is `-rw-------`; a second `keygen /tmp/wk` refuses to overwrite it |
| W2 | With a ntfy at `http://<pi>:8080` and the server started with `FIRL_WAKE_ALLOW_LOCAL=1`: watch `curl -s http://<pi>:8080/upTest/json`, seal `http://<pi>:8080/upTest?up=1` with `cargo run -p firl-wake-server -- seal <public key> up 'http://<pi>:8080/upTest?up=1' > token` and `curl -i --data-binary @token localhost:8470/wake` | `204`; the ntfy watcher shows one message, with no text from firl |
| W3 🔒 | Post the same token four times in a row | `204 204 204 429` |
| W4 🔒 | Post a token with one byte changed, a 10-byte file, and a 5000-byte file | `400`, `400`, `413`; nothing reaches ntfy |
| W5 🔒 | Run the server under `strace -f -e trace=openat,write` while doing W2 and W3 | No file opened for writing; nothing written to stdout or stderr |
| W6 🔒 | Start it without `FIRL_WAKE_ALLOW_LOCAL` and repeat W2 | `422`: an endpoint in a private network is refused |
| W7 | Stop the server (`Ctrl-C` or `kill -9`) and start it again; repeat W2 with the same token | `204` again: nothing was lost |

## Later phases (to be filled in when they land)

Each phase adds its own section here with the same table format. Planned
areas, so nothing is forgotten:

- **Hardware keys:** now "Hardware keys" above (H cases) and R1, R7, R8.
  Still to add: a modified (re-signed) app can't meet 🔒.
- **S3 iroh:** two phones chat over the devnet relay; Wi-Fi ↔ mobile data
  switch; airplane mode and back.
- **S4 Bluetooth:** two phones connect over BLE; out of range is refused 🔒.
- **Meeting (Phase 3+):** QR + BLE meet; screenshot of an old QR is refused 🔒;
  emoji codes match on both phones; meeting someone across the room fails 🔒.
- **Groups:** all-pairs rule 🔒; vote removal; unfriend leaves shared groups.
- **Guardian mode:** child cannot add unapproved contacts 🔒; revoked
  approval makes the child leave groups 🔒.
- **Offline & sync:** phone off for a day catches up; fastest phone answers.
- **Notifications:** wake-up arrives when the app is closed; shows no content 🔒.
- **Recovery:** recovery QR/words; 3-of-5 friends with the 48 h wait 🔒.
- **Accessibility:** TalkBack, large font, dark mode.

---

## Bug report template

```
Title: <what went wrong, in one line>
Build: <git short hash>   Phone: <model>, Android <version>
Case: <e.g. S1-3>
Steps:
1.
2.
Expected:
Actual:
Logs: <adb logcat excerpt; never paste keys, tokens or message content>
Screenshot/video:
```

## Results log

- **2026-12-18, Bluetooth meeting (ADR 0068), SM-A055F (Android 15, no NFC) and BV9800Pro (Android 9, Bluetooth chosen):** phones within 30 cm measured 18 dB path loss (limit 42). Found and fixed: the Blackview's dial stuck for good when Android gave no MTU answer (no dial after that; old connections leaked); a refused permission was never asked again; "NFC is off" shown on a phone without NFC; too far / crowded never shown. After the fixes both phones asked "Is this …?" with the same 4 emoji about 8 s after opening Meet. The first `phone-tests.py --bluetooth` run then found two more: the screen didn't follow Bluetooth being switched off (T24), and adverts were never stopped (stopped with a new callback), so a phone kept advertising after leaving Meet (T26 🔒) and each restart added a tag, making the other phone see a crowd (T20, T23 failed).

| Date | Build | Device | Cases | Result | Notes |
|---|---|---|---|---|---|
| | | | | | |

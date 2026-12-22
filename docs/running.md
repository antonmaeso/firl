# Running firl locally

How to build, run and check everything that exists **today**. Each phase in
`docs/ROADMAP.md` adds a section here when it adds something runnable.
For hands-on test cases, see `docs/manual-testing.md`.

Works on macOS and Linux. Commands start from the repo root unless they `cd`.

## 0. One-time setup

Install only what the section you want needs.

| Needed for | Install |
|---|---|
| Everything in Rust | `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \| sh` (then open a new terminal) |
| The encrypted database (`firl-store-sqlcipher`) | A C compiler, `perl` and `make` (already on macOS with the Xcode command-line tools, and on most Linux). The first build compiles OpenSSL and SQLCipher from source and takes a minute or two |
| Doc checks | Python 3.9+ (already on macOS and most Linux) |
| Fuzzing (roadmap 1.11) | `rustup toolchain install nightly --profile minimal` and `cargo install cargo-fuzz` (nightly is for fuzzing only) |
| Faster test runner (optional; CI uses it) | `cargo install cargo-nextest --locked` |
| Spike S1 on the desktop | A JDK 17+ and Gradle: `brew install gradle` (Mac) or `sdk install gradle` (Linux, via SDKMAN). The spike builds with Java 21: Gradle downloads it if it is missing (or `brew install --cask temurin@21`) |
| The Android app (`app/`) | Android Studio + NDK, Rust's Android targets, `cargo-ndk`, `adb` and Java on `PATH` (§5, One-time setup) |
| Maestro flows (`e2e/`, roadmap 3.4) | Java, and Maestro: `brew tap mobile-dev-inc/tap && brew install mobile-dev-inc/tap/maestro` (not the `maestro` cask, which is another product), or the release zip as CI does. Set `MAESTRO_CLI_NO_ANALYTICS=1` (`scripts/maestro-tests.sh` does) |
| Spike S1 on a phone | Android Studio + NDK, `rustup target add aarch64-linux-android`, `cargo install cargo-ndk` (see `spikes/s1-uniffi/README.md`) |

## 1. Automated checks (run before every change is "done")

```bash
cd core && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
```bash
python3 scripts/check-docs.py && python3 scripts/check-deps.py && python3 scripts/gen-deps.py --check && python3 scripts/check-flows.py
```

Expected: no clippy warnings, **all tests passed** (373 on 2026-12-13, in
12 crates; `cargo test` prints a `test result` line per test file), and four
lines starting with ✓. CI also runs `firl-node` with the `dev` and
`test-codes` features, and `cargo audit`. The slowest are the random
simulator runs (`firl-prototype`, `random_runs`) and the convergence property
test (`firl-rules`, ~10 s).

Run one crate (the `firl-ports` contract tests need the `dev` feature):
```bash
cd core && cargo test -p firl-crypto
```
```bash
cd core && cargo test -p firl-ports --features dev
```

The property tests at full size (roadmap 1.10): 10,000 random simulator runs
in the seeded release build, spread over every CPU (about 5 minutes on 4).
CI runs them nightly, on pushes to `main` and by hand (`properties` workflow):
```bash
scripts/property-runs.sh
```

The fuzz targets (roadmap 1.11; their own workspace in `core/fuzz`): on
stable, over their seeds and saved crashes (seconds); with nightly, fuzzing
each target for 60 s, or an hour each (`docs/testing.md`, "Fuzzing"):
```bash
cd core/fuzz && cargo test --release
```
```bash
scripts/fuzz.sh            # scripts/fuzz.sh 3600 for the 1-hour runs
```

If `gen-deps.py --check` fails, regenerate the graph and commit it:
```bash
python3 scripts/gen-deps.py
```

## 2. The prototype core (`core/crates/firl-prototype`)

Simulated phones in one process: no network, no real phones. It proves the
rules (meeting certificates, everyone-has-met groups, parent approval,
first-responder sync).

### Run the demo story
```bash
cd core && cargo run --example demo
```
You should see, in order:
1. Alice, Bob and Carol create "Pizza Friday" ✅
2. Adding Eve is **refused** with `HaveNotMet(...)` (Eve never met Bob)
3. While Carol is offline, Alice sees only her own two messages
4. Carol comes back; replies arrive fastest first `["Bob", "Alice"]`, and
   Carol ends with all three messages
5. Eve meets Bob, is added, and Alice sees `Eve#2: hi everyone 👋` (Eve's #1 is the
   content-free `Seen` her phone posts on joining; ADR 0022)

The `PublicKey(…)` hex values change every run (new random keys). That is
expected.

### List and run single tests
```bash
cd core && cargo test -p firl-prototype --test scenarios -- --list
```
```bash
cd core && cargo test -p firl-prototype --test parents only_the_real_parent_can_approve
```
Add `-- --nocapture` to see `println!` output from a test.

### Play with it
Edit `core/crates/firl-prototype/examples/demo.rs` and re-run the demo.
Ideas are in `docs/manual-testing.md` → "Prototype experiments".

## 3. Spike S1: Rust called from Kotlin

Full guide: `spikes/s1-uniffi/README.md`. Short version:

### On the desktop (no phone)
```bash
cd spikes/s1-uniffi/rust && cargo test && cargo build
```
macOS:
```bash
cargo run --bin uniffi-bindgen -- generate --library target/debug/libfirl_spike.dylib --language kotlin --no-format --out-dir ../generated-kotlin
```
Linux:
```bash
cargo run --bin uniffi-bindgen -- generate --library target/debug/libfirl_spike.so --language kotlin --no-format --out-dir ../generated-kotlin
```
Then:
```bash
cd ../jvm-check && gradle test
```
Expected: `BUILD SUCCESSFUL`; the report at
`spikes/s1-uniffi/jvm-check/build/reports/tests/test/index.html` shows 4 passed.

### On an Android phone
1. Create the Android Studio project and paste in the files (steps 1–3 of
   section 2 in `spikes/s1-uniffi/README.md`).
2. Build Rust for the phone and copy it in:
   ```bash
   ./spikes/s1-uniffi/android-files/build-rust.sh ~/AndroidStudioProjects/FirlSpike
   ```
3. Phone: **Settings → About phone →** tap **Build number** 7 times, then
   **Developer options → USB debugging** on. Plug in, accept the prompt.
4. Android Studio: pick the phone in the device menu, press **Run ▶**.
5. Do the S1 cases in `docs/manual-testing.md`.

Re-run step 2 every time you change the Rust code, then press Run again.

See logs while it runs (Android Studio **Logcat**, or):
```bash
adb logcat --pid=$(adb shell pidof dev.firl.spike)
```

## 4. Two computers chatting through the Raspberry Pi (fast track A)

Dev only: `firl` keeps its keys in a file and meets by pasted codes
(ADR 0033, K26). Never give it to anyone as an app.

### On the Pi: the relay
64-bit Raspberry Pi OS, on the same network as both computers to start with.
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # once
cargo install iroh-relay --version 1.7.0 --features server        # 20-40 min on a Pi 4
cat > ~/relay.toml <<'TOML'
http_bind_addr = "0.0.0.0:3340"
enable_metrics = false
TOML
iroh-relay --dev -c ~/relay.toml
```
`--dev` serves plain HTTP on port 3340 (what passes through is still
QUIC-encrypted end to end). Note the Pi's address, e.g. `192.168.1.50`.
To keep it running, put that last line in a systemd service.

### On each computer: the client
```bash
cd core && cargo build --release -p firl-cli
./target/release/firl --dir ~/.firl-a --relay http://192.168.1.50:3340
```
Use a different `--dir` per phone (two on one computer is fine too). Then:
1. Both type `code`; send each code to the other computer (chat, notes…).
2. Each types `meet <the other's code>` within 2 minutes. The second one
   prints `Met contact-…` on both sides.
3. `create pals 1` on one side (1 = the contact's number from `contacts`).
   The other side gets the group within a few seconds (`groups`).
4. `say 1 hello` sends; new messages print by themselves; `read 1` shows all.

**Codes that last an hour (test builds only, ADR 0034).** Build this on both
computers instead; it can't be built with `--release`:
```bash
cd core && cargo build --profile testing -p firl-cli --features test-codes
./target/testing/firl --dir ~/.firl-a --relay http://192.168.1.50:3340
```
Type `testcode` instead of `code`. The code starts with `test-`, works once,
and only while that `firl` stays open. The usual `firl` refuses it.

Phones on the same network (or computer) find each other through the relay
and then talk directly. To send everything through the relay, add
`--relay-only` on each phone.

**Recovery with the 24 words (roadmap 2.5, ADR 0047).** Set it up *before*
meeting, so contacts learn your recovery key: `recovery ~/alice-words.txt`
writes the words to a new file (never on screen); keep them off the computer
and delete the file. To try losing the phone: quit A, start a new phone with
an empty folder (`--dir ~/.firl-a2`), type `restore ~/alice-words.txt`, and
keep it open. B finds it through the Mainline DHT (the public BitTorrent DHT,
no company service; `find` on B looks at once, otherwise B looks once A has
been out of reach, at most every 6 hours). `--dht host:port,...` joins the
DHT through other nodes; `--no-directory` turns discovery off. The DHT needs
UDP to the internet.

In the app (roadmap 3.2, ADR 0062): the welcome screen offers **Show my words**
(shown once, then three are asked back), **You → Recovery** sets them up later,
and **Lost phone? Recover** on a new phone takes the 24 words. The app joins the
public Mainline DHT itself (plain UDP, covered by the `INTERNET` permission;
no setting yet, K142) and looks for moved contacts in the background. Cases
O1–O14 in `docs/manual-testing.md`; `python3 scripts/phone-tests.py --only recovery`.

### See it in the browser
Two throwaway phones on this computer, chatting only through the relay:
```bash
python3 scripts/relay-demo.py http://192.168.1.50:3340
```
**Cut connection** breaks their link to the relay (the relay itself keeps
running) and **Restore connection** brings it back. Ctrl-C stops it and
deletes the phones.

### Send test messages to another computer
`scripts/two-computers.py` runs Alice and Carol here and Bob on a Linux
computer. Alice sends Bob messages such as `echo hello`, and he answers
through the chat. SSH only copies and starts Bob, swaps the meeting codes and
takes him offline on purpose: it never carries a test message.

In the commands below, `192.168.1.50` is the Pi and `me@192.168.1.60` is your
user name and address on the Linux computer.

1. **On the Pi**, start the relay:
   ```bash
   iroh-relay --dev
   ```
2. **On the Linux computer** (Ubuntu/Debian), once:
   ```bash
   sudo apt install -y openssh-server build-essential perl python3 curl
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   hostname -I    # its address
   ```
3. **On this computer**, once: let it in with a key, build `firl`, then copy
   the last commit to `~/firl-test` there and build that (about 10 minutes
   the first time). Repeat the last two after code changes; uncommitted
   changes aren't copied.
   ```bash
   ssh-copy-id me@192.168.1.60
   (cd core && cargo build --release -p firl-cli)
   python3 scripts/two-computers.py --setup --linux me@192.168.1.60
   ```
4. **Run every scenario** (about 4 minutes). It should end with `All passed.`
   ```bash
   python3 scripts/two-computers.py --linux me@192.168.1.60 --relay http://192.168.1.50:3340
   ```

Options:

| Add | To |
|---|---|
| `--chat` | Type messages to Bob yourself; `offline` and `online` stop and restart his phone |
| `--only echo burst` | Run some scenarios: `echo`, `system`, `latency`, `special`, `no_shell`, `long_message`, `burst`, `three`, `far_offline`, `near_offline` |
| `--direct` | Allow direct connections (by default everything goes through the relay) |
| `--linux local` | Run Bob here, to try it without a second computer |

What Bob answers:

| Message | Answer |
|---|---|
| `echo <text>` | The text |
| `ping` | `pong` |
| `system` | His system, e.g. `Linux x86_64` |
| `sha <text>` | The text's SHA-256, to check that long messages arrive whole |
| `count <n>` | `n` messages (up to 100) |
| `big <n>` | One message of `n` characters (up to 100,000) |

Anything else gets `unknown command`: Bob never runs a shell. To add a
command, extend `answers` in the script; to add a scenario, write a function
and list it in `SCENARIOS`.

If it fails:

| It says | Do |
|---|---|
| `can't reach the relay … from <computer>` | Start the relay, and allow port 3340 through the Pi's firewall: `sudo ufw allow from 192.168.1.0/24 to any port 3340 proto tcp` |
| `Bob didn't start: … Permission denied` | Run `ssh-copy-id` again (step 3) |
| `Bob didn't start: … Connection refused` or `timed out` | Check the address, and on the Linux computer: `sudo systemctl enable --now ssh` |
| `Bob didn't start: firl isn't built here` | Run `--setup` (step 3) |

### From Kotlin, as the app will
Needs Gradle and Java 17+ (`brew install gradle`). Builds the Rust library,
writes its Kotlin files to `core/target/kotlin` and runs two phones from
Kotlin:
```bash
FIRL_TEST_RELAY=http://192.168.1.50:3340 scripts/test-ffi.sh
```
Without `FIRL_TEST_RELAY`, the relay test is skipped.

### Logs on the Pi
Who connects and disconnects (never content: the relay can't read it):
```bash
RUST_LOG=iroh_relay=debug iroh-relay --dev
```
Live traffic counters, in a second terminal on the Pi (needs metrics on,
so leave out `enable_metrics = false`):
```bash
watch -n1 "curl -s localhost:9090/metrics | grep -E '^relay.*(bytes_(sent|recv)|accepts|disconnects)_total'"
```

No relay at all (same network): start each with `--bind <its-ip>:47001`,
type `id` on each, and give the other `direct <endpoint> <ip>:47001`
before `meet`.

### Later: from anywhere (phones on mobile data)
The Pi must be reachable from the internet: a domain name pointing at your
home address, ports 80 and 443 forwarded to the Pi, and a TLS config
instead of `--dev` (`[tls] cert_mode = "LetsEncrypt"` with your hostname,
see `iroh-relay --help`). Then use `--relay https://<your-domain>`.

### On the Pi: the wake-up server (roadmap 2.4, ADR 0046)
Next to the relay. It stores nothing and prints nothing while it runs;
the only file is its key, which it only reads.
```bash
cd core && cargo build --release -p firl-wake-server   # on the Pi, or cross-build
sudo install -m 755 target/release/firl-wake-server /usr/local/bin/
sudo mkdir -m 700 /etc/firl-wake
sudo firl-wake-server keygen /etc/firl-wake/key   # prints the public key: phones need it
FIRL_WAKE_KEY=/etc/firl-wake/key FIRL_WAKE_LISTEN=0.0.0.0:8470 firl-wake-server
```
Check it: `curl http://192.168.1.50:8470/key` shows the public key again.
Phones post a contact's sealed token to `POST /wake`; the answer is only a
status (204 sent, 400 not a token, 410 gone, 422 not supported, 429
limited, 502 the push service failed).

Settings (environment, read once at start):

| Variable | Meaning |
|---|---|
| `FIRL_WAKE_KEY` | the key file (required) |
| `FIRL_WAKE_OLD_KEYS` | key files being retired, comma-separated: their tokens still open |
| `FIRL_WAKE_LISTEN` | address and port, default `127.0.0.1:8470` |
| `FIRL_WAKE_FCM_CREDENTIALS` | a Firebase service-account JSON file; without it FCM tokens get 422 |
| `FIRL_WAKE_UP_HOSTS` | only these UnifiedPush hosts, e.g. `ntfy.sh,ntfy.example.org` |
| `FIRL_WAKE_ALLOW_LOCAL=1` | test networks only: allow `http://` endpoints and private addresses (a ntfy on the Pi) |
| `FIRL_WAKE_TRUST_PROXY=1` | behind a reverse proxy: the sender is the last `X-Forwarded-For` entry |
| `FIRL_WAKE_SENDER_BURST`, `FIRL_WAKE_SENDER_PER_SEC` | per sender network: default 60 at once, then 10 a second |
| `FIRL_WAKE_RECIPIENT_BURST`, `FIRL_WAKE_RECIPIENT_EVERY_SECS` | per phone woken: default 3 at once, then one every 20 s |

**With ntfy** (UnifiedPush without Google): run ntfy on the Pi too
(`docker run -p 8080:80 binwiederhier/ntfy serve`, or its Debian package),
install the ntfy app on the phone as its UnifiedPush distributor and point
it at `http://192.168.1.50:8080`. Endpoints are then `http://192.168.1.50:8080/up…`,
on the local network, so start the wake-up server with
`FIRL_WAKE_ALLOW_LOCAL=1`. Try it without a phone:
```bash
curl -s http://192.168.1.50:8080/upTest/json &      # watch the topic
firl-wake-server seal "$(firl-wake-server public-key /etc/firl-wake/key)" \
  up 'http://192.168.1.50:8080/upTest?up=1' > /tmp/token
curl -i --data-binary @/tmp/token http://192.168.1.50:8470/wake   # 204; the watcher shows a message
```
A ntfy reached from the internet (`ntfy.sh` or your own with TLS) needs no
`FIRL_WAKE_ALLOW_LOCAL`.

To keep it running, a systemd service with `Environment=` lines for the
settings and nothing that captures output to a file. From the internet,
put it behind a TLS proxy (e.g. Caddy: `reverse_proxy 127.0.0.1:8470`) with
**its access log off**, and set `FIRL_WAKE_TRUST_PROXY=1` (K103).

**A new key:** make one, start with `FIRL_WAKE_KEY=<new>` and
`FIRL_WAKE_OLD_KEYS=<old>`, ship the new public key with an app update, and
drop the old file after the grace period (ADR 0046).

**Load test** (roadmap 2.4: 100 wake-ups a second, in-process, fake push
service), on the Pi itself:
```bash
cd core && cargo test --release -p firl-wake-server --test wake -- --ignored a_hundred_wake_ups_a_second_for_a_minute
```

## 5. The Android app on two phones (fast track B.3)

The dev build: software keys, meeting by QR or pasted code, chats through
the Pi. Not for real use (ADR 0036).

### One-time setup
1. Android Studio: **Settings → Languages & Frameworks → Android SDK → SDK
   Tools**, tick **NDK (Side by side)** and **Android SDK Platform-Tools**
   (that is `adb`), Apply.
2. Put `adb` and Java on the terminal's path. Android Studio installs `adb`
   but doesn't add it to `PATH`, and `./gradlew` needs a Java (17 or newer;
   CI uses 21). The Java that comes with Android Studio is enough. On a Mac,
   add to `~/.zshrc`, then open a new terminal:
   ```bash
   export ANDROID_HOME="$HOME/Library/Android/sdk"
   export PATH="$PATH:$ANDROID_HOME/platform-tools"
   export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
   ```
   On Linux the SDK is in `~/Android/Sdk` and Android Studio's Java in
   `<where you unpacked it>/jbr`. Check with `adb version` and
   `java -version`. Or install a Java 21 yourself:
   `brew install --cask temurin@21` (Mac; then
   `export JAVA_HOME="$(/usr/libexec/java_home -v 21)"`) or
   `sudo apt install openjdk-21-jdk` (Linux). `scripts/build-android.sh` finds
   the newest NDK by itself (or set `ANDROID_NDK_HOME`).
3. Rust for phones:
   ```bash
   rustup target add aarch64-linux-android x86_64-linux-android
   cargo install cargo-ndk
   ```
4. On each phone: **Settings → About phone →** tap **Build number** 7 times,
   then **Developer options → USB debugging** on. Plug it in with a cable
   and accept the prompt on the phone; `adb devices` lists it as `device`
   (`unauthorized` means the prompt is still waiting).

### Phones over Wi-Fi instead of a cable (Android 11+)
The phone and the computer must be on the same Wi-Fi.
1. On the phone: **Developer options → Wireless debugging** on, then tap
   **Pair device with pairing code**. It shows an address, e.g.
   `192.168.1.23:37099`, and a six-digit code.
2. On the computer, with that address and code:
   ```bash
   adb pair 192.168.1.23:37099
   ```
3. The **Wireless debugging** screen itself shows another address (a
   different port, e.g. `192.168.1.23:41235`); connect to that one:
   ```bash
   adb connect 192.168.1.23:41235
   adb devices
   ```
Pairing is kept; after the phone restarts or Wi-Fi changes, only step 3 is
needed again (the port changes each time). The offline case of
`scripts/phone-tests.py` (B8) needs one phone on a cable, because switching
its Wi-Fi off also cuts wireless adb. An emulator counts as one.

### An emulator as the second phone
For `scripts/phone-tests.py` with only one phone at hand. One at a time: two
overload a computer with 16 GB of memory and fill its disk. `-read-only`
leaves the saved emulator as it was.
```bash
~/Library/Android/sdk/emulator/emulator -list-avds
~/Library/Android/sdk/emulator/emulator -avd <name> -read-only -no-snapshot -no-audio -gpu host -cores 2 -memory 2048 -port 5580
```
Give it about 5 minutes to settle, install the app with
`adb -s emulator-5580 install -r <apk>`, then run
`python3 scripts/phone-tests.py --phones emulator-5580 <your phone>`. It has
no NFC, so it can't meet by touch. Stop it with `adb -s emulator-5580 emu kill`.

### Build and install
```bash
scripts/build-android.sh                    # the core for phones + the Kotlin bindings
FIRL_ANDROID_TARGETS=arm64-v8a scripts/build-android.sh   # phones only (faster)
```
It builds two cores: the dev one and the release one (`hardware` flavour,
ADR 0070). `FIRL_ANDROID_FLAVOURS=dev scripts/build-android.sh` builds only
the dev one for phones (faster).

The quickest way to put this checkout on every connected phone:
```bash
scripts/deploy-phones.sh             # builds the core and the dev app, installs on each phone
scripts/deploy-phones.sh --release   # the release build instead (--both: both)
scripts/deploy-phones.sh --no-build --phones <serial>
```
It keeps firl's data and says per phone what happened. It never uninstalls:
a phone whose copy is signed with another key (a CI build, K42) is left as
it is, with a note. It runs no tests (CI does), so it takes about a minute
and a half.

**One click, starting over:** double-click `scripts/reinstall-phones.command`
in Finder (or run it). It **deletes firl dev and its data** from every
connected phone and installs the latest code: on `main` with nothing
uncommitted it pulls `main` first; on another branch it builds that branch.
`scripts/deploy-phones.sh --fresh` does the same without the pull.

Then open the `app/` folder in Android Studio, pick the `devDebug` variant
(**Build → Select Build Variant**), plug in a phone and press **Run ▶**. Or
from a terminal:
```bash
cd app && ./gradlew installDevDebug          # every phone plugged in
```
Rebuild with `scripts/build-android.sh` after any change in `core/`.

The **release build** (`hardwareRelease`, app id `dev.firl`, called "firl")
installs next to the dev one. It opens a phone only with hardware keys
(StrongBox or the TEE, and a screen lock: ADR 0060), so not on an emulator;
it has no default relay, blocks screenshots, is shrunk by R8, and is signed
with the debug key unless the release key is given (K151, below):
```bash
cd app && ./gradlew installHardwareRelease
```
CI keeps it as **firl-release-apk** (`app-hardware-release.apk`), next to
the dev APK below.

### A build for friends (ADR 0080)
The release build, signed with your own release key, starting on n0's public
European relay, as dev builds do (ADR 0040, 0080; nothing to run at home). Built by GitHub, by hand; the key lives only in a GitHub
environment's secrets, never in the repository.

**Once: the release key** (on your Mac, which has `keytool` with Android
Studio's Java, §5 step 2):
```bash
keytool -genkeypair -v -keystore ~/firl-release.jks -alias firl \
  -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=firl"
keytool -list -v -keystore ~/firl-release.jks -alias firl | grep 'SHA256:'
```
It asks for one password (use a long one from a password manager). Keep
`firl-release.jks` and the password in two safe places (the password
manager, and a backup off the laptop): **if either is lost, friends can't
get updates** without uninstalling, which deletes their chats. Never commit
it or put it in project files.

**Once: GitHub** (the `gh` CLI, signed in; `brew install gh`, `gh auth login`):
```bash
R=antonmaeso/firl
gh api -X PUT repos/$R/environments/friends >/dev/null
base64 -i ~/firl-release.jks | gh secret set FIRL_RELEASE_KEYSTORE_BASE64 -e friends -R $R
gh secret set FIRL_RELEASE_STORE_PASSWORD -e friends -R $R     # paste the password
gh secret set FIRL_RELEASE_KEY_PASSWORD -e friends -R $R       # the same password
gh secret set FIRL_RELEASE_KEY_ALIAS -e friends -R $R --body firl
gh variable set FIRL_RELEASE_CERT_SHA256 -R $R --body '<the SHA256 line from keytool, colons and all>'
```
To use your own relay later instead of n0's (K161), add
`gh variable set FIRL_FRIENDS_RELAY -R $R --body 'https://<your relay>'`.
Optionally, in GitHub → **Settings → Environments → friends**: **Required
reviewers** (you) and **Deployment branches** "main" only.

**Each build:** GitHub → **Actions** → **friends-build** → **Run workflow**,
with a version (e.g. `0.1.1`); or `gh workflow run friends-build.yml -R $R -f
version_name=0.1.1`. About 25 minutes. It fails if the APK isn't signed by
that certificate only, or holds anything dev-only. Download
**firl-friends-apk** (`firl-<version>-<run>.apk` and `SHA256SUMS`):
```bash
RUN=$(gh run list -R $R -w friends-build -s success -L 1 --json databaseId -q '.[0].databaseId')
gh run download "$RUN" -R $R -n firl-friends-apk -D ~/firl-friends
```
Run the F cases in `docs/manual-testing.md` on your own phones first.

**Friends install it** by opening the APK on their phone (from a message or
a download), allowing "install unknown apps" for that app when asked. Their
phone needs Android 9 or newer and a screen lock (PIN, pattern or password).
A later APK installs over the earlier one and keeps their chats. A phone of
yours that has a debug-signed **firl** (CI's release APK) must uninstall it
first (`adb uninstall dev.firl`; deletes its chats).

**Without GitHub** (a local build): the same, with the key's settings in
the environment instead of secrets, after `scripts/build-android.sh`:
```bash
cd app && FIRL_REQUIRE_RELEASE_KEY=1 FIRL_RELEASE_KEYSTORE=~/firl-release.jks \
  FIRL_RELEASE_KEY_ALIAS=firl FIRL_RELEASE_STORE_PASSWORD=… FIRL_RELEASE_KEY_PASSWORD=… \
  FIRL_DEFAULT_RELAY=https://euc1-1.relay.n0.iroh.link FIRL_VERSION_CODE=2 ./gradlew assembleHardwareRelease
```
(Type the passwords with a leading space so the shell keeps them out of its
history, or `read -s` them into variables first.)

### Without building: the APK from CI
Every CI run (each push to any branch, `main` included, and each pull
request) keeps the dev APK for 14 days. Downloading needs a GitHub sign-in.
- **In the browser:** GitHub → **Actions** → the **ci** workflow → a green
  run (for the latest `main`, filter by branch `main`) → **Artifacts** at the
  bottom of its summary → **firl-dev-apk**. That downloads
  `firl-dev-apk.zip`; unzip it to get `app-dev-debug.apk`.
- **In a terminal** with the GitHub CLI (`brew install gh`, then
  `gh auth login`); this unzips by itself:
  ```bash
  RUN=$(gh run list -R antonmaeso/firl -w ci -b main -s success -L 1 --json databaseId -q '.[0].databaseId')
  gh run download "$RUN" -R antonmaeso/firl -n firl-dev-apk -D /tmp/firl-apk
  ```

Then, with each phone connected (`adb devices`; with two, pick one with
`-s <serial>`):
```bash
adb install -r /tmp/firl-apk/app-dev-debug.apk
```
If that says `INSTALL_FAILED_UPDATE_INCOMPATIBLE`, the installed one was built
on another computer or by another CI run (K42): `adb uninstall dev.firl.dev`
first, which deletes firl's contacts and chats on that phone.

**Keys (ADR 0060).** A new dev install keeps its identity key in the
phone's Keystore (StrongBox if it has one) and asks for the phone's unlock
when the key has been idle 5 minutes (only if the phone has a screen lock);
an emulator falls back to a software key. An install from before hardware
keys keeps its old software keys: to switch it, clear firl's data
(`adb shell pm clear dev.firl.dev`, or uninstall), which deletes its
contacts and chats. **You → Security → Your key** shows where the key lives
and whether a release build would accept it (manual cases H1–H12).

### Use it
1. Open firl. It starts by itself on a public test relay (ADR 0040), also on
   mobile data, without asking about it. To use the Pi instead: start its relay (§4), then **You** >
   **Relay**, type e.g. `http://192.168.1.50:3340`, **Save and restart**. Both
   phones can use different relays. Friends look for a phone at the relay it
   used last, so change one phone at a time.
2. **Meet someone** on both phones, with Bluetooth on. Hold them back to back and
   keep still until both ask "Is this contact-…?", then **Confirm** on both.
   Both show "Met …". Dev builds can switch to NFC with the chip, or **Use a code instead**; on one, **Scan their code** and point at
   the other's screen; then the other scans back.
3. **New chat**, tick the contact, **Start chat**, write.
4. Do the B cases in `docs/manual-testing.md`; `python3 scripts/phone-tests.py`
   does most of them by itself (`docs/testing.md`).

Logs: Android Studio **Logcat**, or `adb logcat --pid=$(adb shell pidof dev.firl.dev)`.
firl itself writes nothing there (ADR 0070). Its own debug log (no
messages, names or contacts, ADR 0081) is under **You** → **Help** → **Share
debug log**: friends can send it to you that way when something goes wrong.

## 6. Three Amigos recovery in one command (ADR 0063)

```bash
scripts/three-amigos.sh            # no phone: in-memory phones, then six phones over real connections and a local DHT
scripts/three-amigos.sh --phone    # the main test phone, with terminal phones as the three friends (DELETES firl dev's data on it)
```

```bash
scripts/three-amigos.sh --phone --one   # the same with ONE friend: "Friends needed to vouch" set to 1
```

Days pass in seconds: every phone's clock moves on together (dev builds: **You** > **Move the clock on**; the CLI's `later <hours>`); a move still counts only 48 hours after it is made. Dev builds can lower how many friends must vouch to 1 or 2 (**You** > **Friends needed to vouch**; the CLI's `needed <n>`; ADR 0066), every phone in a test the same; release builds always need a majority of the chosen friends, at least 3. Other friends can be terminal phones (`firl`: `friends`, `vouch`, `lost`, `vouchers`, `ask`, `later`, `needed`).

## Troubleshooting

| Symptom | Fix |
|---|---|
| `cargo: command not found` | Open a new terminal after installing rustup, or run `source ~/.cargo/env` |
| `UnsatisfiedLinkError` / `Unable to load library 'firl_spike'` (desktop) | Run `cargo build` in `spikes/s1-uniffi/rust` first; check the file is in `rust/target/debug` |
| `UnsatisfiedLinkError` on the phone | Re-run `build-rust.sh`; check `app/src/main/jniLibs/arm64-v8a/libfirl_spike.so` exists; an emulator on an Intel Mac needs `-t x86_64` added to the script |
| `cargo ndk`: "Could not find any NDK" | Install the NDK in Android Studio (SDK Tools tab) and set `ANDROID_NDK_HOME` (see `spikes/s1-uniffi/README.md`) |
| Kotlin: `Unresolved reference: uniffi` | The bindings weren't generated into `app/src/main/java/uniffi/`; re-run `build-rust.sh`, then **File → Sync Project with Gradle Files** |
| Checksum / "UniFFI API checksum mismatch" | The `.so` and the generated Kotlin are from different builds; re-run `build-rust.sh` (it does both) |
| `adb: command not found` | Put the platform tools on `PATH` (§5, One-time setup, step 2) |
| `Unable to locate a Java Runtime` / `JAVA_HOME is not set` from `./gradlew` | Set `JAVA_HOME` (§5, step 2), then open a new terminal |
| `/usr/libexec/java_home -v 17` finds nothing after `brew install openjdk@17` | Homebrew's `openjdk` isn't registered with macOS; use Android Studio's Java or `brew install --cask temurin@21` (§5, step 2) |
| `adb devices` shows `unauthorized` | Unlock the phone and accept the USB debugging prompt; if none appears, **Developer options → Revoke USB debugging authorizations** and plug in again |
| `adb pair` says `Failed: Wrong password` or times out | Use the address and code from the **Pair device with pairing code** popup, not the main Wireless debugging screen; same Wi-Fi on both |
| `check-docs.py` fails | Read the message: it names the file and the missing heading or doc |

# The relay and wake-up server on a Raspberry Pi

For the friends' test build: phones anywhere (mobile data too) reach each
other through your Pi. Two services, both storing nothing:

- **firl-relay** (`iroh-relay`): passes encrypted packets between phones that
  can't connect directly, and tells phones their public address so most chats
  then go directly (ADR 0033, PLAN §7). HTTPS on **443**, address discovery on
  **UDP 7842**. It gets its own certificate from Let's Encrypt.
- **firl-wake** (`firl-wake-server`, ADR 0046): wakes a closed app through
  its push service. Behind **Caddy** on **8443** for TLS (K103), with no
  access log. Phones can't use it yet (K100, K101); it's set up now so the
  address and key are ready.

Caddy also listens on **80**: Let's Encrypt checks there for the wake-up
server's certificate, and phones' captive-portal probe goes to the relay.

## What you do once (about an hour, most of it the first build)

1. **A domain name for your home.** Your home address changes now and then,
   so use a dynamic-DNS name, e.g. a free one from duckdns.org
   (`yourname.duckdns.org`), and its updater on the Pi (their "install" page,
   "pi" tab: a cron line). Or a name you own, with your router's DDNS.
2. **Give the Pi a fixed address on your network**: in the router, "DHCP
   reservation" (or "static lease") for the Pi, e.g. `192.168.1.50`.
3. **Forward these ports in the router** to that address:

   | Port | For |
   |---|---|
   | TCP 443 | the relay |
   | UDP 7842 | direct connections (address discovery) |
   | TCP 8443 | the wake-up server |
   | TCP 80 | certificates, and phones' captive-portal probe |

   If your provider puts you behind CGNAT (the router's WAN address starts
   with `100.64`–`100.127`, or differs from what whatismyip shows), forwarding
   can't work: ask them for a public IPv4 address.
4. **On the Pi** (64-bit Raspberry Pi OS), from a clone of the repository:
   ```bash
   git clone https://github.com/antonmaeso/firl && cd firl
   deploy/pi/install.sh --domain yourname.duckdns.org --email you@example.org
   ```
   The email only goes to Let's Encrypt (expiry warnings). It prints the
   relay address, the wake-up address and the wake-up public key at the end.
   **Keep a copy of `/etc/firl-wake/key`** somewhere safe (not in the repo):
   when phones carry its public key, a new key means an app update.
5. **Check from outside** (a laptop on a phone's hotspot, not your Wi-Fi):
   `deploy/pi/install.sh check yourname.duckdns.org`. All ✓, then put
   `https://yourname.duckdns.org` in the friends build (`docs/running.md` §5,
   "A build for friends").

## Later

- **Update:** `git pull && deploy/pi/install.sh --domain … --email …` again.
  It keeps the wake-up key and the certificates.
- **Is it up?** `systemctl status firl-relay firl-wake caddy`. Errors only:
  `journalctl -u firl-relay -u firl-wake -u caddy`. The relay logs warnings
  and errors only (never who connects); the wake-up server logs nothing.
- **Stop it:** `sudo systemctl disable --now firl-relay firl-wake caddy`.
- **A new wake-up key:** `docs/running.md` §4 ("A new key"); add a
  `LoadCredential=old:/etc/firl-wake/old-key` line and
  `Environment=FIRL_WAKE_OLD_KEYS=%d/old` with `sudo systemctl edit firl-wake`.
- **Anyone can use the relay** who knows its address (K160): it can't read
  anything, but it uses your upload. Fine for a few friends; watch your
  router's traffic.

## Files

| File | Goes to |
|---|---|
| `install.sh` | run it; `install.sh check DOMAIN` from anywhere |
| `relay.toml.in` | `/etc/firl-relay/relay.toml` |
| `Caddyfile.in` | `/etc/caddy/Caddyfile` (an old one is kept as `Caddyfile.before-firl`) |
| `firl-relay.service`, `firl-wake.service` | `/etc/systemd/system/` |

Manual cases P1–P7 in `docs/manual-testing.md`.

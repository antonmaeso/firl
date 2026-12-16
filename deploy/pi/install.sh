#!/usr/bin/env bash
# Sets up firl's relay and wake-up server on a Raspberry Pi (64-bit Raspberry
# Pi OS or Debian 12+), reachable from the internet with TLS, so phones on
# mobile data can use them. See deploy/pi/README.md first: the domain name and
# the router's port forwards are yours to do.
#
#   deploy/pi/install.sh --domain firl.example.org --email you@example.org
#   deploy/pi/install.sh check firl.example.org      # from any computer
#
# Safe to run again (after a `git pull`, to update): it rebuilds, rewrites the
# configs, keeps the wake-up key, and restarts the services.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
IROH_RELAY_VERSION=1.7.0   # the same iroh as core/ (firl-net-iroh)

say() { printf '\n== %s\n' "$*"; }
die() { printf '✗ %s\n' "$*" >&2; exit 1; }

check() {
  local domain=${1:?usage: $0 check DOMAIN}
  local ok=1
  if curl -fsS -m 10 -o /dev/null "https://$domain/ping"; then
    echo "✓ relay answers on https://$domain/"
  else
    echo "✗ relay: no answer on https://$domain/ping (port 443 forwarded? service running?)"; ok=0
  fi
  local key
  if key=$(curl -fsS -m 10 "https://$domain:8443/key"); then
    echo "✓ wake-up server answers on https://$domain:8443 (key $key)"
  else
    echo "✗ wake-up server: no answer on https://$domain:8443/key (port 8443 and 80 forwarded? Caddy has its certificate?)"; ok=0
  fi
  # A token that isn't one: the server must refuse it, with nothing else said.
  local status
  status=$(curl -s -m 10 -o /dev/null -w '%{http_code}' --data-binary 'not a token' "https://$domain:8443/wake" || true)
  if [ "$status" = 400 ]; then echo "✓ wake-up server refuses a bad token (400)"; else echo "✗ wake-up server answered $status to a bad token (want 400)"; ok=0; fi
  echo "  UDP 7842 (direct connections) can't be checked from here: the phones' Relay screen shows it."
  [ "$ok" = 1 ]
}

if [ "${1:-}" = check ]; then shift; check "$@"; exit; fi

domain= email=
while [ $# -gt 0 ]; do
  case $1 in
    --domain) domain=${2:?}; shift 2 ;;
    --email) email=${2:?}; shift 2 ;;
    *) die "unknown argument $1 (usage: $0 --domain DOMAIN --email EMAIL)" ;;
  esac
done
[ -n "$domain" ] && [ -n "$email" ] || die "usage: $0 --domain DOMAIN --email EMAIL"
[[ "$domain" =~ ^[A-Za-z0-9.-]+$ ]] || die "the domain is a host name only, like firl.example.org"
[[ "$email" =~ ^[^@[:space:]]+@[^@[:space:]]+$ ]] || die "the email doesn't look like one"
[ "$(id -u)" != 0 ] || die "run it as your normal user; it asks for sudo when it needs it"
command -v apt-get >/dev/null || die "needs Debian or Raspberry Pi OS (apt)"

say "Packages (Caddy for TLS, a C compiler for Rust's crypto)"
sudo apt-get update -qq
sudo apt-get install -y -qq caddy build-essential curl

if ! command -v cargo >/dev/null; then
  [ -x "$HOME/.cargo/bin/cargo" ] || {
    say "Rust (rustup, once)"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  }
  export PATH="$HOME/.cargo/bin:$PATH"
fi

say "iroh-relay $IROH_RELAY_VERSION (20-40 minutes the first time on a Pi 4)"
if [ "$(iroh-relay --version 2>/dev/null || true)" != "iroh-relay $IROH_RELAY_VERSION" ]; then
  cargo install --locked iroh-relay --version "$IROH_RELAY_VERSION" --features server
fi
sudo install -m 755 "$(command -v iroh-relay)" /usr/local/bin/iroh-relay

say "firl-wake-server (from this checkout)"
(cd "$repo/core" && cargo build --locked --release -p firl-wake-server)
sudo install -m 755 "$repo/core/target/release/firl-wake-server" /usr/local/bin/firl-wake-server

fill() { sed -e "s/@DOMAIN@/$domain/g" -e "s/@EMAIL@/$email/g" "$1"; }

say "Settings"
sudo install -d -m 755 /etc/firl-relay
fill "$here/relay.toml.in" | sudo tee /etc/firl-relay/relay.toml >/dev/null
sudo install -d -m 700 /etc/firl-wake
if ! sudo test -f /etc/firl-wake/env; then
  sudo tee /etc/firl-wake/env >/dev/null <<'ENV'
# Extra settings for firl-wake-server (docs/running.md §4, "the wake-up
# server"). The key, the address and the proxy are set in the service.
# FIRL_WAKE_UP_HOSTS=ntfy.sh
# FIRL_WAKE_FCM_CREDENTIALS=/etc/firl-wake/fcm.json
ENV
fi
if ! sudo test -f /etc/firl-wake/key; then
  echo "Making a new wake-up key: /etc/firl-wake/key, readable only by root. Keep a copy somewhere safe."
  sudo firl-wake-server keygen /etc/firl-wake/key >/dev/null
fi
if [ -f /etc/caddy/Caddyfile ] && ! grep -q 'deploy/pi/install.sh' /etc/caddy/Caddyfile; then
  sudo cp /etc/caddy/Caddyfile "/etc/caddy/Caddyfile.before-firl"
  echo "Your old Caddyfile is kept as /etc/caddy/Caddyfile.before-firl"
fi
fill "$here/Caddyfile.in" | sudo tee /etc/caddy/Caddyfile >/dev/null
sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null

say "Services"
sudo install -m 644 "$here/firl-relay.service" "$here/firl-wake.service" /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable -q firl-relay firl-wake caddy
sudo systemctl restart firl-relay firl-wake caddy

if command -v ufw >/dev/null && sudo ufw status | grep -q 'Status: active'; then
  say "Firewall (ufw)"
  sudo ufw allow 80/tcp; sudo ufw allow 443/tcp; sudo ufw allow 8443/tcp; sudo ufw allow 7842/udp
fi

sleep 3
for s in firl-relay firl-wake caddy; do
  systemctl is-active -q "$s" || { sudo journalctl -u "$s" -n 20 --no-pager; die "$s didn't start (above: its last lines)"; }
done

cat <<DONE

✓ Running. What to do with it:
  Relay address (the friends build, and You > Relay):  https://$domain
  Wake-up server:                                       https://$domain:8443
  Wake-up public key (phones will need it, K101):       $(sudo firl-wake-server public-key /etc/firl-wake/key)

The first start fetches two certificates; give it a minute, then check from
a computer that is NOT on your home Wi-Fi (or a phone on mobile data):
  deploy/pi/install.sh check $domain
DONE

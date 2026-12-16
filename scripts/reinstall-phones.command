#!/usr/bin/env bash
# One click (double-click in Finder, or run it): deletes firl dev from every
# connected phone, with its data, and installs the latest code on each.
# "Latest": on main with nothing uncommitted, it pulls main first; on another
# branch it builds that branch as it is. Quick: no tests run.
# More choices: scripts/deploy-phones.sh --help.
cd "$(dirname "$0")/.." || exit 1
if [ "$(git rev-parse --abbrev-ref HEAD)" = main ] && git diff --quiet HEAD; then
  git pull -q --ff-only || echo "(couldn't pull main; building what is here)"
fi
scripts/deploy-phones.sh --fresh "$@"
status=$?
# Keeps the window Finder opened until it's read (FIRL_NO_PAUSE=1: don't).
if [ -t 0 ] && [ -z "${FIRL_NO_PAUSE:-}" ]; then
  read -r -p "Done. Press Return to close."
fi
exit $status

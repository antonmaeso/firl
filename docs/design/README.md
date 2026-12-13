# Design

UI mockups for the Android app. They are pictures of where the app could go,
not a spec: the app's real look lives in `app/designsystem` (`FirlTheme`).

| File | What |
|---|---|
| `mockups/index.html` | 15 phone screens in two looks (navy, maroon and gold; teal). Open it in any browser, on a phone too. Links inside the screens jump between them. |

## What the screens show
- **First run:** name and photo, recovery words (PLAN.md §3.5), relay setup (dev build only).
- **Meet in person:** touch phones by NFC, "Is this them?" as the dev build asks it today and as release will (photo + 4 emoji), then finishing online (`docs/adr/0037-meet-by-touch.md`, on the `meet-by-touch` branch for now).
- **Chats:** empty home, chats list, 1-to-1 chat with a message still waiting for its key, group chat with a join and new keys, new chat with the all-pairs rule.
- **People and safety:** group details with a removal vote and how many phones new keys reached, a friend who moved to a new phone (with unfriend), and the You screen (recovery, dev relay, delete identity).

## Notes
- The relay address is a dev-only setting. Release builds use firl's own
  relays (PLAN.md §7) and never ask for one, so the mockups don't either.
- Names and messages are made up.
- Made on 2026-12-13 as a Claude design canvas, which can still be edited:
  https://claude.ai/artifact/YKTSHNaMueAovySwtwnrj7 (private to the owner).
  This folder is a static copy; update it from the canvas when the design changes.

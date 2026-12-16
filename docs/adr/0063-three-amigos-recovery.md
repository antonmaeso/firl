# ADR 0063: Three Amigos recovery: friends vouch in person and publish the move; words optional

- **Status:** accepted (the user approved it on 2026-12-16, with the
  numbers proposed in part 5, and asked for an easy way to test it: part 8)
- **Date:** 2026-12-16
- **Consensus-critical:** yes (part 6 changes which recovery cert counts in
  a group; the rest uses existing records)

## Context
At the phone test on 2026-12-15 (`docs/test-runs/2026-12-15-phase3.md`,
B7) the user found writing down 24 words at install too much: other apps
don't put that barrier up. An email to a trusted address was suggested and
dropped (whoever reads the email could take over the identity). The user
decided instead on **"Three Amigos recovery"**: friends you chose vouch for
you in person.

What exists:
- `RecoveryCert { key, recovery?, friends[] }` already lets a key name
  chosen friends (none, or 3 or more) with or without a recovery key `R`
  (ADR 0023). A `KeyRotation` with `Authority::Friends` signed by a majority
  of them (at least 3, ADR 0050) moves the key after **48 hours**, and the
  old key can cancel it (`KeyChangeCancel`). All of this is in
  `firl-rules` and the simulator, but not in `firl-node` or the app (K71).
- Contacts find a phone restored from the words through an encrypted
  "moved" card in the Mainline DHT at a slot derived from `R` (ADR 0047).
  Without words there is no `R`, so no slot.
- Old messages are never recovered (fresh start, ADR 0008): the user asked
  whether friends could give chats back; they can't, by design.

The user's requirements: it must be **"ultra secure"**; contacts who share
no chat with the vouching friends must find the new phone too; contacts
look **at app start and once a day**, but in the "middle way" the user
chose: only for contacts silent for some days, a few at a time, mixed with
lookups of random slots.

## Decision
1. **No words at install.** The welcome (ADR 0062) asks for a name only.
   The 24 words stay available in Settings for people who want them (they
   still give the fastest recovery: no wait, no friends). After the third
   contact, firl asks the person to choose friends who may vouch for them;
   until then, a lost phone means a new identity, and the app says so.
2. **Choosing friends.** In Settings → Recovery, the person picks at least
   3 contacts they met in person. firl signs a `RecoveryCert` with
   `friends` (and `recovery` if they also have words) and shares it with
   every contact and group as today (meeting card, `ProofsAsk` answers,
   ADR 0047 step 4). The screen shows "you need N of your M friends"
   (`recovery_friends_needed`, ADR 0050).
3. **Vouching happens in person, one friend at a time.**
   1. The new phone `N` (fresh install) chooses "I lost my phone" and meets
      the first friend `F1` by touch (attested, as any meeting). `F1`'s app
      asks "Is this <name>, in front of you? Only say yes if you see them
      and they lost their phone." On yes, `F1` hands `N` the old key `K`'s
      registered `RecoveryCert` (so `N` learns who the chosen friends are).
   2. The person picks which friends they will visit: exactly
      `recovery_friends_needed(chosen)` of them, including `F1`. That list
      is the `Authority::Friends` of the `RotationBody(K → N, created_at)`,
      fixed now, because every friend signs the same body.
   3. Each picked friend, met by touch and asked the same question, signs
      the body. A friend's app signs only if: it is among `K`'s chosen
      friends in the cert **it** registered; it has `K` as a contact; it has
      not signed another rotation of `K` in the last 30 days.
   4. With all signatures, `N` adds its own and has a complete
      `KeyRotation`. It sends it to each friend who signed.
   If a picked friend can't be reached, the person starts again with
   another list; signatures already given don't count for the new body
   (see Alternatives for the consensus change that would avoid this).
4. **Friends publish the move ("vouched" card).** Each friend who signed,
   and `N` itself, publishes a sealed card in the Mainline DHT (ADR 0047's
   `Directory` port, same sealing, values ≤ 990 bytes):
   - slot: `BLAKE3("firl/directory/vouched/v1" ‖ K ‖ F)`, one per vouching
     friend `F` (and `‖ N` for `N`'s own copy); seal key
     `BLAKE3("firl/directory/vouched-seal/v1" ‖ K)`. Only someone who knows
     `K` (contacts, fellow group members) can find or read it; strangers
     see random bytes under random ids.
   - contents: the friends-signed `KeyRotation(K → N)`, `N`'s
     `EndpointCert` and `DeviceKeys`. Nothing about contacts or groups.
   - republished daily for 30 days after the rotation takes effect.
   One slot per friend means someone who knows `K` and overwrites a slot
   (as K110 allows) must overwrite every friend's slot to hide the move.
5. **Contacts look for moves: the middle way.** At app start and once a
   day, `firl-node` picks contacts that have been **silent for 3 days or
   more** (no message, sync or poke from them), **at most 3 per round**,
   oldest silence first, each at most once a day (the time saved on disk,
   fixing K141 for this). For each it looks up the vouched slots of `K`'s
   chosen friends in random order until one card verifies, and for every
   real lookup it also looks up **one random slot**, so DHT nodes can't
   tell which lookups matter. The numbers (3 days, 3 contacts, 1 random)
   are the proposal; the user can set others.
6. **A contact accepts a vouched card only if all hold** ("ultra secure"):
   - the rotation verifies: every friend's signature, and `N`'s;
   - its friends are all in the chosen list of `K`'s `RecoveryCert` that
     **this contact registered**, and number at least
     `recovery_friends_needed` (ADR 0050); a card naming its own cert is
     ignored, so nobody can bring a friendlier list;
   - `now ≥ created_at + 48 h` (the wait), `created_at` not more than 5
     minutes ahead and not older than 30 days;
   - no valid `KeyChangeCancel` of `K` it has seen covers it;
   - `N` is a key it doesn't know yet, and `N`'s endpoint cert and device
     keys are signed by `N`; a later card can't undo an accepted move.
   During the 48 hours, a contact that finds the card shows "<name>'s
   friends say they have a new phone; it takes over on <date> unless the
   old phone cancels", so a person whose phone was not lost can hear of it.
   Once accepted, the contact moves `K` to `N` as after a word recovery
   (ADR 0047 step 5: same name, groups get `KeyChange::Rotation`, a new
   Olm session).
   **Consensus part:** today the *first* recovery cert a group sees for a
   key counts forever (ADR 0023). A person who chooses friends after
   joining groups, or who wants to change the list (a friend lost touch),
   needs a later cert to count. This ADR proposes that a newer
   `RecoveryCert` signed by the key replaces the old one in a group **48
   hours after** it is posted, cancellable like a friends' rotation, so a
   thief with the phone can't swap in their own friends at once. That
   changes `firl-rules` (needs a protocol version bump, property tests,
   and the user's approval) and also settles K145 for words.
7. **The old phone can cancel.** A phone that still has `K` looks up its
   own vouched slots at start and daily. If it finds a rotation it didn't
   want, it asks the person, signs `KeyChangeCancel(K)`, posts it in every
   group and publishes it next to the card in each slot; contacts that see
   it refuse the move. (A thief holding the phone can cancel too, K14:
   the words, which have no wait, are the answer to that.)

8. **Testing it must be easy** (the user's condition when approving).
   Three ways, from quickest:
   1. **Simulator tests** in `firl-node` (`tests/amigos.rs`): every step,
      the 48 hours, cancels, forged and early cards, run by `cargo nextest`.
   2. **One command on a computer:** `scripts/three-amigos.sh` starts six
      terminal phones (`firl`): the old phone, three friends, a contact who
      shares no chat with the friends, and the new phone, with a local DHT
      node. It chooses friends, "loses" the old phone, vouches, moves every
      clock 49 hours on (`firl` dev option `--clock-offset`), and checks that
      the contact finds the new phone and they can chat. Under a minute; no
      phone needed. Also in CI.
   3. **On a real phone:** the dev build has **You → Developer → Move the
      clock on** (dev variant only, never in release builds: CLAUDE.md
      security rules). The Samsung plays the new phone; the friends are
      terminal phones run by `scripts/maestro-peer.py`, or the Blackviews.
      A Maestro flow (`e2e/one-phone/three-amigos.yaml`) does it end to end.
   The 48-hour rule itself is never shortened: every phone in a test moves
   its clock together, so the rules see real 48 hours pass.

## Alternatives considered
- **Email to a trusted address** (the user's first idea): whoever reads the
  mailbox, or the mail provider, could take over the identity; and it puts
  a company in the middle (goal 7).
- **Words only, as today**: secure, but a barrier at install that the user
  rejected; kept as an option.
- **One vouched slot per old key** (as ADR 0047's moved slot): fewer
  lookups, but one person who knows `K` can keep the card out with a huge
  BEP 44 `seq` (K110).
- **Each friend signs its own body** (signatures don't depend on which
  other friends sign): no restart when a friend can't be reached, but it
  changes `KeyRotation`'s encoding and rules: a further consensus change.
  Can be added later if restarts turn out common.
- **Looking up every contact at every start**: finds a move fastest, but
  DHT nodes could map who knows whom; the user chose the middle way.
- **Friends give back old chats**: refused (ADR 0008): it would mean
  copies of messages leaving the chat they were sent to.

## Consequences
- Good: no barrier at install; recovery needs people who know you, in
  person, which a remote attacker can't fake; contacts find the new phone
  without sharing a chat with the friends; forged, replayed, early and
  cancelled moves are refused; strangers learn nothing from the DHT.
- Bad / costs:
  - Recovery takes at least 48 hours and visits to a majority of the
    chosen friends; someone with no friends chosen loses their identity
    with the phone.
  - A group of friends who are a majority of the list can take over the
    identity if they collude (as ADR 0050 accepts); the old phone's cancel
    and the 48-hour notice are the defence.
  - More DHT lookups (one decoy per real one) and DHT exposure of IP
    addresses (K111).
  - A move is found only after the contact has been silent for 3 days, so
    it can take up to 3 days plus a day after the 48 hours.
  - Restarting when a picked friend can't be reached.
- Follow-up work (after approval): the consensus change in part 6
  (protocol version, `firl-rules`, property tests); `firl-node` commands to
  choose friends, vouch, publish and look up vouched cards; FFI; the
  screens (choose friends, "I lost my phone", vouch); the welcome without
  words; manual and phone tests; updates to ADR 0008, 0047 and 0062, and
  PLAN.md §3.5 and §15.

## Affected modules, flows and docs
- Modules: `firl-protocol`, `firl-rules` (part 6 only), `firl-node`
  (`directory`, `recovery`), `firl-ffi`, `:domain`, `:feature-onboarding`,
  `:feature-recovery`, `:feature-settings`, `:app`.
- Flows: new `docs/architecture/flows/recovery-social.md`;
  `docs/architecture/flows/onboarding.md`.
- Protocol docs: `docs/protocol/records.md` (recovery cert replacement).

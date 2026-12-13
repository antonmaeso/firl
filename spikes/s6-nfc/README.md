# Spike S6: meeting by touching phones (NFC)

**Question:** can two Android phones swap what a meeting needs in one touch,
without anyone choosing which phone goes first?

**Status:** works on a BV9800 Pro (Android 9) and a BV8200 (Android 14), for a
small swap. 4 KB takes too long to hold still for.

Throwaway code, not part of `app/` or `core/`. It sends random bytes, no keys.
Nothing in firl's design changes until ADR 0037 is agreed.

## How it works
NFC has a reader, which speaks first, and a card, which answers. Android by
itself looks for cards and answers as one, by turns. Both phones run the same
app; whoever sees the other first reads. In the same touch they then swap 400
bytes each way (about today's meeting code) and 4 KB each way (with room for
key attestation), and compare hashes.

`Swap.kt` is the exchange without Android, `SwapTest.kt` its tests.

## Run
```bash
app/gradlew -p spikes/s6-nfc testDebugUnitTest assembleDebug
adb -s <phone> install -r spikes/s6-nfc/build/outputs/apk/debug/firl-spike-nfc-debug.apk
```
1. NFC on, **firl NFC test** open on both phones.
2. Touch them back to back and hold still until both buzz. Take them apart.
3. When both are white again, repeat: 20 times, also with a case on and at odd angles.
4. `python3 spikes/s6-nfc/results.py`

Note touches where nothing happened at all: the phones can't record those.

## Pass criteria
- [ ] 19 of 20 touches finish on both phones without moving them around: **16 of 20**
- [ ] All of it typically takes under 1.5 s once the phones see each other: **2.3 s** (0.25 s for the 400 bytes)
- [x] No touch finishes on one phone only
- [ ] Each phone gets to be the reader, and it feels like one touch: the BV9800 Pro read **every** time

## Findings

- **Don't switch reader mode on and off** to settle who reads. The first
  version did, every 300-700 ms. After a few minutes on the BV9800 Pro
  (Android 9) the NFC chip hung in `applyRouting` and Android's watchdog
  killed and restarted the NFC service (2026-12-13). It isn't needed: every
  touch seen in the logs was found by Android's own polling.
- **The app must register again when NFC comes back**
  (`ACTION_ADAPTER_STATE_CHANGED`): a restarted NFC service forgets it.
- First swap: 400 bytes each way 0.27 s, 4 KB each way 1.9 s (about 2 KB/s
  each way). So touch for the small part, and send attestation later.

- **20 touches (2026-12-13), after removing the switching:** 16 finished, 4
  links broke, none finished on one phone only, no NFC crash. The last 14 in
  a row worked.
  - Two of the 4 broke during the 4 KB, after the 400 bytes had arrived: with
    a small swap only, 18 of 20 would have finished. The other two broke
    before the first 400 bytes were across.
  - 400 bytes each way: 245 ms typically, 258 ms at worst. 4 KB: 1971 ms.
  - The BV9800 Pro also logged 9 tries that never reached the test app on the
    BV8200, before the first good touch. Probably the app wasn't in front
    there yet; not confirmed.
- **Not known:** two phones of the same model (could both look at the same
  moment, every time?), other brands, phones in thick cases.

**Answer:** yes, if the touch carries only about 400 bytes and the rest goes
over the network afterwards.

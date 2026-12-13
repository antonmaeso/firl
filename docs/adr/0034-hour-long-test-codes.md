# ADR 0034: Meeting codes that last an hour, in test builds only

- **Status:** accepted (asked for by the user, 2026-12-13)
- **Date:** 2026-12-13
- **Consensus-critical:** no (pasted-code meetings are dev-only, ADR 0033; the MetCert and its checks don't change)

## Context
A pasted meeting code lasts 2 minutes, which is short when swapping codes by
hand between two test computers. The short life is also a security property
(an old screenshot is useless), so a longer one must not reach users.

## Decision
1. A cargo feature `test-codes` on `firl-node` (forwarded by `firl-cli`) adds
   `Node::test_meet_code`: a code that lasts 1 hour. It is **off by default
   and not part of `dev`**, since ordinary dev builds don't need it.
2. `firl-node` **doesn't compile** with `test-codes` in a build without debug
   assertions, which is every release build. A `testing` cargo profile
   (release speed, debug assertions on) is the fast way to build it.
3. Test codes are labelled `test-…`. Other builds can't read them.
4. Normal codes still last 2 minutes in a test build. Each phone checks the
   age of its own code too, so putting the label on someone's normal code
   doesn't stretch it.
5. CI checks this (`scripts/check-test-codes.sh`): the release build with the
   feature fails, and the release `firl` doesn't contain the command.
   `scripts/check-deps.py` fails if anything turns the feature on by default,
   the app's build files name it, or the release profile gets debug
   assertions.

## Alternatives considered
- **A longer lifetime in every `dev` build:** one switch fewer, but the app's
  dev builds would get it too, and nothing would stop a release `firl`.
- **A setting or command-line flag:** the code would be in every build.

## Consequences
- Good: swapping codes by hand is easy in tests; a mistake breaks the build
  instead of reaching users.
- Bad / costs: both phones need the test build, and it's a second binary.
- Follow-up: remove it with the pasted codes at roadmap 2.3.

## Affected modules, flows and docs
- Modules: `firl-node` (`meet`), `firl-cli`.
- Docs: `docs/running.md` §4, `docs/manual-testing.md` (N12, N13), `docs/threat-model.md`.

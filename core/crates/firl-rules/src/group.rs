//! One phone's copy of one group: the signed log, and the state every phone
//! derives from it in the same way (ADR 0015, ADR 0022).
//!
//! 1. **Log.** A message is stored once its signature checks out and
//!    everything it depends on is stored (its author's earlier messages and
//!    its `deps`). Until then it waits in `pending`.
//! 2. **Order.** The stored messages are put in one deterministic order:
//!    causal order first, and among messages that don't depend on each other,
//!    the one with the smaller entry id (a hash) first.
//! 3. **State.** Membership is computed by replaying that order. Each message
//!    is either *applied* or *void* (kept, so every phone has the same log,
//!    but without effect). The same set of messages gives the same state on
//!    every phone, whatever order they arrived in.
//!
//!    A message that had seen everything already stored lands at the end of
//!    the order and can't change what came before it, so it is applied on top
//!    of the current state ([`Group::insert`] then costs one step, not a
//!    replay). Anything else (a message arriving out of order, a `Cancel`, a
//!    guardian link) replays the whole log from scratch. Both give exactly the
//!    same state (ADR 0026, checked by [`Group::matches_full_replay`]).
//!
//! Racing changes are settled like this:
//! - **Revocations win:** a `Create`/`Add` is checked against every
//!   unfriend and approval revocation in the log that was not posted *after*
//!   it (i.e. hadn't seen it). If they raced, the action is void.
//! - **Two adds that together break the all-pairs rule:** the one earlier in
//!   the order (the smaller id, when they're at the same causal depth) wins;
//!   the other is void.
//! - **Leaving / removal cut-off:** a removed member's messages count only if
//!   the removal had seen them. Later or racing ones are void, so a removed
//!   member can't keep writing by pretending not to know.
//!
//! Times never go back along causality (K2, ADR 0027): a message whose
//! `sent_at` is earlier than that of anything it had seen is void, and vote
//! liveness is judged at the completing vote's `sent_at`.

use crate::policy::{standard_policies, Context};
use crate::reject::Reject;
use firl_protocol::records::{
    recovery_friends_needed, Approval, ApprovalRevocation, Authority, Body, CarriedMove,
    ContactRevocation, EntryRef, Envelope, GroupId, GroupRevocation, GuardianCert, GuardianshipEnd,
    KeyChange, KeyChangeCancel, KeyRotation, MetCert, RecoveryCert, RemovalVote, Sealed,
    SOCIAL_RECOVERY_DELAY_SECS,
};
use firl_protocol::to_frame;
use firl_types::PublicKey;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

/// An entry's position key: (author, message number).
pub type Key = (PublicKey, u64);

/// A version vector: the highest message number known from each author.
pub type Clock = BTreeMap<PublicKey, u64>;

/// What a stored message did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It took effect.
    Applied,
    /// Stored, but it has no effect, for this reason.
    Void(Reject),
}

/// A words move waiting for its `WordsApply` (ADR 0069, K220).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordsAwaiting {
    /// The move's entry.
    pub of: EntryRef,
    /// The key it moves.
    pub old: PublicKey,
    /// The key it moves to.
    pub new: PublicKey,
    /// The `created_at` the move claims.
    pub created_at: u64,
}

/// A member's standing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// In the group.
    Active,
    /// Left on their own (also: unfriended someone in the group, or a parent
    /// revoked an approval).
    Left,
    /// Removed by a majority vote.
    Removed,
    /// Moved to a new key (recovery, new phone); the new key is a member
    /// with the same standing (ADR 0023).
    Moved,
    /// The key was revoked (lost or stolen phone).
    Revoked,
}

/// One phone's copy of one group.
#[derive(Clone)]
pub struct Group {
    group: GroupId,
    /// Stored messages: author → number → message. Always 1..=n, no gaps.
    log: BTreeMap<PublicKey, BTreeMap<u64, Envelope>>,
    /// Correctly signed, but waiting for what they depend on.
    pending: Vec<Envelope>,
    /// Each stored entry's embedded records, checked once on storing.
    checked: BTreeMap<Key, Checked>,
    /// The log's order and the facts the replay reads from anywhere in it.
    derived: Derived,
    state: State,
    /// How many times the whole log was replayed (for tests and audits).
    full_replays: u64,
    /// The most rounds any of those replays took (K7).
    most_rounds: usize,
}

/// What the replay reads from the whole log, independent of outcomes.
/// Rebuilt by [`replay`]; extended by [`Group::append`].
#[derive(Clone, Default, Debug)]
struct Derived {
    /// Every stored message in the deterministic order.
    order: Vec<Key>,
    /// Each stored message's causal clock.
    clocks: BTreeMap<Key, Clock>,
    /// Each stored message's time floor: the latest `sent_at` in its causal
    /// past, itself excluded (ADR 0027).
    floors: BTreeMap<Key, u64>,
    /// Revocations whose own signatures are valid, in order.
    revs: Vec<(Key, GroupRevocation)>,
    /// Valid cancels of delayed key changes, in order.
    cancels: Vec<KeyChangeCancel>,
    /// The same cancels, each with its entry's key (ADR 0069, K220: a words
    /// move's cancel counts when it is ordered before the applying entry).
    cancel_keys: Vec<(Key, KeyChangeCancel)>,
    /// Valid guardian links carried anywhere in the log, by entry key.
    all_guardians: Vec<GuardianCert>,
}

/// Everything derived from the log by [`replay`].
#[derive(Clone, Default, Debug)]
struct State {
    name: Option<String>,
    members: BTreeMap<PublicKey, Status>,
    outcomes: BTreeMap<Key, Outcome>,
    /// Old key → the key it moved to.
    succ: BTreeMap<PublicKey, PublicKey>,
    /// Rank of the authority that changed each moved / revoked key.
    change_rank: BTreeMap<PublicKey, u8>,
    /// Each key's recovery cert: the first one the group saw (ADR 0023).
    registry: BTreeMap<PublicKey, RecoveryCert>,
    /// Newer certs each key posted, in order, with when each counts from
    /// (ADR 0063): 48 h after its message, unless the key cancels.
    cert_updates: BTreeMap<PublicKey, Vec<(RecoveryCert, u64)>>,
    /// What the pass had accumulated at the end of the order.
    pools: Pools,
    /// The cut-offs the state was computed with.
    cutoffs: BTreeSet<Cutoff>,
    /// Revocations whose effect already ran right after an action that was
    /// final for them (ADR 0022). When the revocation's own turn comes it
    /// is applied without running again, never void by its own effect
    /// (K31, ADR 0049).
    excused: BTreeSet<Key>,
    /// The round at which the last full replay's cut-offs were stable, or
    /// `None` if it stopped at the bound (ADR 0022). Appending on top is
    /// exact only when a full replay would also have stabilised: within one
    /// more round (ADR 0026).
    rounds: Option<usize>,
}

impl State {
    /// The state without the bookkeeping that depends on how it was reached
    /// (incrementally or by one full replay).
    fn comparable(&self) -> String {
        let mut s = self.clone();
        s.cutoffs.clear();
        s.rounds = None;
        format!("{s:?}")
    }
}

/// Above this many rounds the replay stops looking for stable cut-offs and
/// keeps every cut-off found so far. Part of the rules: every phone stops at
/// the same round, so they agree either way (ADR 0022, K7, ADR 0053). Racing
/// removals whose cut-offs undo each other never become stable and stop
/// here; other histories need a few rounds. The simulator runs record the
/// most any run used ([`Group::most_replay_rounds`]).
pub const REPLAY_ROUNDS: usize = 8;
const ROUNDS: usize = REPLAY_ROUNDS;

impl Group {
    /// An empty copy of group `group`, filled by inserting its messages.
    pub fn new(group: GroupId) -> Self {
        Group {
            group,
            log: BTreeMap::new(),
            pending: Vec::new(),
            checked: BTreeMap::new(),
            derived: Derived::default(),
            // The empty log's replay: nothing to cut off, stable at once.
            state: State {
                rounds: Some(1),
                ..State::default()
            },
            full_replays: 0,
            most_rounds: 0,
        }
    }

    /// The group's id.
    pub fn id(&self) -> GroupId {
        self.group
    }

    /// Receives a message (from sync, Bluetooth, our own app…).
    ///
    /// - `Ok(())`: stored and applied, or waiting for what it depends on.
    /// - `Err(reason)`: refused and not stored (bad signature, equivocation,
    ///   …), **or** stored but void (`outcome` tells which).
    ///
    /// Duplicates are ignored.
    pub fn insert(&mut self, env: Envelope) -> Result<(), Reject> {
        if env.group != self.group {
            return Err(Reject::WrongGroup);
        }
        env.version.check().map_err(Reject::UnsupportedVersion)?;
        if !env.verify_sig() {
            return Err(Reject::BadSignature);
        }
        if env.deps.contains_key(&env.author) {
            return Err(Reject::BadDeps);
        }
        let existing = self
            .log
            .get(&env.author)
            .and_then(|m| m.get(&env.seq))
            .or_else(|| {
                self.pending
                    .iter()
                    .find(|p| p.author == env.author && p.seq == env.seq)
            });
        if let Some(existing) = existing {
            return if existing.sig == env.sig {
                Ok(())
            } else {
                Err(Reject::Equivocation {
                    author: env.author,
                    seq: env.seq,
                })
            };
        }
        let key = (env.author, env.seq);
        self.pending.push(env);
        if self.promote_ready() {
            self.replay_from_scratch();
        }
        match self.state.outcomes.get(&key) {
            Some(Outcome::Void(r)) => Err(r.clone()),
            _ => Ok(()),
        }
    }

    /// Moves every pending message whose dependencies are stored into the
    /// log, applying each on top of the state while that is exact. Returns
    /// whether the whole log must be replayed.
    fn promote_ready(&mut self) -> bool {
        let mut stale = false;
        loop {
            let ready = self.pending.iter().position(|e| self.is_ready(e));
            match ready {
                Some(i) => {
                    let e = self.pending.swap_remove(i);
                    let key = (e.author, e.seq);
                    self.checked.insert(key, check_embedded(&e));
                    self.log.entry(e.author).or_default().insert(e.seq, e);
                    stale = stale || !self.append(key);
                }
                None => return stale,
            }
        }
    }

    /// Applies the just-stored message `k` on top of the current state, if
    /// that gives exactly what a full replay would (ADR 0026):
    /// - `k` had seen every other stored message, so it is last in the
    ///   order, nothing is concurrent with it, and every revocation or
    ///   cut-off it brings is one the earlier messages can't be judged by;
    /// - it doesn't add to what the replay reads from anywhere in the log
    ///   (cancels of key changes, guardian links);
    /// - the last full replay found stable cut-offs with a round to spare.
    ///
    /// Returns `false` (and changes nothing) otherwise.
    fn append(&mut self, k: Key) -> bool {
        if !self.state.rounds.is_some_and(|r| r < ROUNDS) {
            return false;
        }
        let e = &self.log[&k.0][&k.1];
        match (&self.checked[&k], &e.body) {
            (Checked::Carries(c), _) if !c.guardians.is_empty() => return false,
            (_, Body::KeyChange(KeyChange::Cancel(_))) => return false,
            _ => {}
        }
        let clock = clock_of(&self.derived.clocks, e);
        let saw_everything = self.log.iter().all(|(a, m)| {
            let last = m.keys().next_back().copied().unwrap_or(0);
            clock.get(a).is_some_and(|n| *n >= last)
        });
        if !saw_everything {
            return false;
        }
        let floor = time_floor(&self.derived.floors, |p| &self.log[&p.0][&p.1], e);
        self.derived.order.push(k);
        self.derived.clocks.insert(k, clock);
        self.derived.floors.insert(k, floor);
        if let (Checked::Ok, Body::Revoke(r)) = (&self.checked[&k], &e.body) {
            self.derived.revs.push((k, r.clone()));
        }
        let mut st = std::mem::take(&mut self.state);
        let mut pools = std::mem::take(&mut st.pools);
        let cutoffs = std::mem::take(&mut st.cutoffs);
        let ctx = Replay::new(self.group, &self.log, &self.checked, &self.derived);
        let mut found = BTreeSet::new();
        ctx.step(&mut st, &mut pools, &cutoffs, &mut found, k);
        st.pools = pools;
        st.cutoffs = cutoffs;
        st.cutoffs.extend(found);
        self.state = st;
        true
    }

    /// Recomputes the state by replaying the whole log from scratch. `insert`
    /// does this by itself when a message arrives out of order; the result
    /// is always the same as building it message by message.
    pub fn replay_from_scratch(&mut self) {
        (self.derived, self.state) = replay(self.group, &self.log, &self.checked);
        self.full_replays += 1;
        let rounds = self.state.rounds.unwrap_or(ROUNDS + 1);
        self.most_rounds = self.most_rounds.max(rounds);
    }

    /// Does the current state equal a full replay of the log from scratch?
    /// Always true; for tests and audits of incremental application
    /// (ADR 0026). Costs a full replay.
    pub fn matches_full_replay(&self) -> bool {
        let (derived, state) = replay(self.group, &self.log, &self.checked);
        format!("{derived:?}") == format!("{:?}", self.derived)
            && state.comparable() == self.state.comparable()
    }

    /// How many times this copy replayed its whole log (for tests and
    /// benchmarks: in-order delivery should rarely need one).
    pub fn full_replays(&self) -> u64 {
        self.full_replays
    }

    /// The most rounds any full replay of this copy needed to find stable
    /// cut-offs (0 if it never replayed). [`REPLAY_ROUNDS`]` + 1` means one
    /// stopped at the bound (K7, ADR 0053).
    pub fn most_replay_rounds(&self) -> usize {
        self.most_rounds
    }

    fn is_ready(&self, e: &Envelope) -> bool {
        // Number 0 never follows anything: it waits for good (`checked_sub`,
        // so input from outside can't make this panic; roadmap 1.11).
        let prev_ok = e.seq == 1
            || e.seq
                .checked_sub(1)
                .is_some_and(|prev| self.last_seq(e.author) == prev);
        let deps_ok = e.deps.iter().all(|(a, n)| self.last_seq(*a) >= *n);
        prev_ok && deps_ok && self.author_known(e)
    }

    /// Only people named in the group (or its rightful founder) get into the
    /// log, so strangers can't fill everyone's log with junk.
    fn author_known(&self, e: &Envelope) -> bool {
        if let Body::Create { name, salt, .. } = &e.body {
            if e.seq == 1 && GroupId::derive(e.author, salt, name) == self.group {
                return true;
            }
        }
        let named = |who: PublicKey| {
            self.log
                .values()
                .flat_map(|m| m.values())
                .any(|x| match &x.body {
                    Body::Create { members, .. } => members.contains(&who),
                    Body::Add { member, .. } => *member == who,
                    Body::KeyChange(KeyChange::Rotation { rotation, .. }) => {
                        rotation.body.new == who
                    }
                    _ => false,
                })
        };
        if named(e.author) {
            return true;
        }
        // A new key may bring its own move into the group (ADR 0023).
        match &e.body {
            Body::KeyChange(KeyChange::Rotation { rotation, .. }) => {
                rotation.body.new == e.author
                    && named(rotation.body.old)
                    && rotation.verify().is_ok()
            }
            _ => false,
        }
    }

    // ───────────────────────── queries ─────────────────────────

    /// The group's name (once its `Create` is applied).
    pub fn name(&self) -> Option<&str> {
        self.state.name.as_deref()
    }

    /// Is `id` an active member?
    pub fn is_active(&self, id: PublicKey) -> bool {
        self.status(id) == Some(Status::Active)
    }

    /// `id`'s standing, if they were ever a member.
    pub fn status(&self, id: PublicKey) -> Option<Status> {
        self.state.members.get(&id).copied()
    }

    /// The key `id` uses now: `id` itself, or where it moved to (ADR 0023).
    pub fn current_key(&self, id: PublicKey) -> PublicKey {
        canon(&self.state.succ, id)
    }

    /// `id`'s recovery cert as registered in this group, if any: the first
    /// one it saw. See [`Group::recovery_cert_at`] for later ones.
    pub fn recovery_cert(&self, id: PublicKey) -> Option<&RecoveryCert> {
        self.state.registry.get(&id)
    }

    /// `id`'s recovery cert that counts at `t` (ADR 0063): a newer one the
    /// key posted counts 48 h after it was posted, unless the key cancelled
    /// in between.
    pub fn recovery_cert_at(&self, id: PublicKey, t: u64) -> Option<&RecoveryCert> {
        cert_at(&self.derived.cancels, &self.state, id, t)
    }

    /// Active members, sorted.
    pub fn active_members(&self) -> Vec<PublicKey> {
        self.state
            .members
            .iter()
            .filter(|(_, s)| **s == Status::Active)
            .map(|(k, _)| *k)
            .collect()
    }

    /// What a stored message did (`None` if not stored).
    pub fn outcome(&self, author: PublicKey, seq: u64) -> Option<&Outcome> {
        self.state.outcomes.get(&(author, seq))
    }

    /// Is this message stored (applied or void)?
    pub fn has(&self, author: PublicKey, seq: u64) -> bool {
        self.log.get(&author).is_some_and(|m| m.contains_key(&seq))
    }

    /// Highest stored message number from `author` (0 if none).
    pub fn last_seq(&self, author: PublicKey) -> u64 {
        self.log
            .get(&author)
            .and_then(|m| m.keys().next_back().copied())
            .unwrap_or(0)
    }

    /// "What I have": the highest stored number from each author. Also the
    /// `deps` of the next message this phone writes (minus its own entry).
    pub fn version_vector(&self) -> Clock {
        self.log.keys().map(|a| (*a, self.last_seq(*a))).collect()
    }

    /// Was `who` ever named in this group (in its `Create`, an `Add`, or as
    /// the new key of a move), whether or not that took effect?
    pub fn was_named(&self, who: PublicKey) -> bool {
        self.log
            .values()
            .flat_map(|m| m.values())
            .any(|x| match &x.body {
                Body::Create { members, .. } => members.contains(&who),
                Body::Add { member, .. } => *member == who,
                Body::KeyChange(KeyChange::Rotation { rotation, .. }) => rotation.body.new == who,
                _ => false,
            })
    }

    /// Why `member` isn't active, as the part of the log that shows it: a
    /// version vector naming, for each author, the messages `1..=n` that a
    /// phone needs to find for itself that `member` is out (K5, ADR 0029).
    ///
    /// It is the causal past of every stored message that concerns
    /// `member` (written by them, naming them, voting on them, revoking
    /// something of theirs, moving their key), checked by replaying just
    /// that part; if that doesn't show `member` out, the whole log. Empty if
    /// `member` is active or was never named here.
    pub fn exit_proof(&self, member: PublicKey) -> Clock {
        if self.is_active(member) || !self.was_named(member) {
            return Clock::new();
        }
        let mut proof = Clock::new();
        for e in self.log.values().flat_map(|m| m.values()) {
            if !concerns(e, member) {
                continue;
            }
            for (a, n) in &self.derived.clocks[&(e.author, e.seq)] {
                let c = proof.entry(*a).or_insert(0);
                *c = (*c).max(*n);
            }
        }
        let mut check = Group::new(self.group);
        for (a, n) in &proof {
            for e in self.range(*a, 1, *n) {
                let _ = check.insert(e);
            }
        }
        if check.is_active(member) {
            return self.version_vector();
        }
        proof
    }

    /// For each author, the number of their latest stored message that can
    /// change membership or keys (anything but `Chat` and `Seen`); authors
    /// with none are left out. Sync fetches up to these first, so changes
    /// such as removals arrive before chat (roadmap 1.8, ADR 0028).
    pub fn membership_heads(&self) -> Clock {
        self.log
            .iter()
            .filter_map(|(a, m)| {
                m.values()
                    .rev()
                    .find(|e| !matches!(e.body, Body::Chat(_) | Body::Seen))
                    .map(|e| (*a, e.seq))
            })
            .collect()
    }

    /// The latest `sent_at` among stored messages (0 if none). The next
    /// message this phone writes depends on all of them, so its `sent_at`
    /// must be at least this, or it is void (ADR 0027): an honest phone
    /// whose clock is behind uses this time instead of its own.
    pub fn latest_time(&self) -> u64 {
        self.log
            .values()
            .flat_map(|m| m.values())
            .map(|e| e.sent_at)
            .max()
            .unwrap_or(0)
    }

    /// Stored messages `from..=to` by `author` (none if `from > to`: the
    /// numbers come from other phones' sync requests, roadmap 1.11).
    pub fn range(&self, author: PublicKey, from: u64, to: u64) -> Vec<Envelope> {
        if from > to {
            return Vec::new();
        }
        self.log
            .get(&author)
            .map(|m| m.range(from..=to).map(|(_, e)| e.clone()).collect())
            .unwrap_or_default()
    }

    /// Applied chat messages as (author, seq, sealed content), by author then
    /// number. Void messages are left out. Decrypting is up to the caller.
    pub fn chats(&self) -> Vec<(PublicKey, u64, &Sealed)> {
        self.log
            .values()
            .flat_map(|m| m.values())
            .filter(|e| self.state.outcomes.get(&(e.author, e.seq)) == Some(&Outcome::Applied))
            .filter_map(|e| match &e.body {
                Body::Chat(s) => Some((e.author, e.seq, s)),
                _ => None,
            })
            .collect()
    }

    /// The words moves stored in this group that are waiting for a
    /// `WordsApply` (ADR 0069, K220): the move's entry, the old and new key,
    /// and the `created_at` it claims.
    pub fn words_awaiting(&self) -> Vec<WordsAwaiting> {
        self.log
            .values()
            .flat_map(|m| m.values())
            .filter_map(|e| match &e.body {
                Body::KeyChange(KeyChange::Rotation { rotation, .. })
                    if matches!(rotation.body.authority, Authority::Words(_))
                        && self.state.outcomes.get(&(e.author, e.seq))
                            == Some(&Outcome::Void(Reject::AwaitingApply)) =>
                {
                    Some(WordsAwaiting {
                        of: EntryRef {
                            author: e.author,
                            seq: e.seq,
                        },
                        old: rotation.body.old,
                        new: rotation.body.new,
                        created_at: rotation.body.created_at,
                    })
                }
                _ => None,
            })
            .collect()
    }

    /// When `who` posted its `WordsSeen` of the move `of`, if it did.
    pub fn words_seen_by(&self, who: PublicKey, of: EntryRef) -> Option<u64> {
        self.log.get(&who)?.values().find_map(|e| match &e.body {
            Body::KeyChange(KeyChange::WordsSeen(w)) if *w == of => Some(e.sent_at),
            _ => None,
        })
    }

    /// Has the old key `old` cancelled a change dated at `created_at` or
    /// later, in a stored, valid cancel?
    pub fn cancelled_since(&self, old: PublicKey, created_at: u64) -> bool {
        self.derived
            .cancels
            .iter()
            .any(|c| c.key == old && created_at <= c.created_at)
    }

    /// Does `me` need to acknowledge a membership change? True when the log
    /// holds a `Create` or `Add` that `me`'s latest message hadn't seen.
    /// Honest phones then post [`Body::Seen`], so the change can become
    /// final (ADR 0022).
    pub fn needs_ack(&self, me: PublicKey) -> bool {
        let mine = (me, self.last_seq(me));
        self.log.values().flat_map(|m| m.values()).any(|e| {
            matches!(e.body, Body::Create { .. } | Body::Add { .. })
                && (mine.1 == 0 || !saw(&self.derived.clocks, (e.author, e.seq), mine))
        })
    }

    /// Is this exact revocation already stored in the group's log?
    pub fn has_revocation(&self, r: &GroupRevocation) -> bool {
        self.log
            .values()
            .flat_map(|m| m.values())
            .any(|e| matches!(&e.body, Body::Revoke(x) if x == r))
    }

    /// Every message this copy holds, stored or still waiting, in no
    /// particular order: inserting them into a new [`Group`] rebuilds the
    /// same state (used to save and reload a group).
    pub fn envelopes(&self) -> impl Iterator<Item = &Envelope> {
        self.log
            .values()
            .flat_map(|m| m.values())
            .chain(self.pending.iter())
    }

    /// How many messages wait for something they depend on.
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// How many of the waiting messages are by `author`.
    pub fn pending_by(&self, author: PublicKey) -> usize {
        self.pending.iter().filter(|e| e.author == author).count()
    }

    /// Is `author`'s message number `seq` waiting for something it depends on?
    pub fn is_pending(&self, author: PublicKey, seq: u64) -> bool {
        self.pending
            .iter()
            .any(|e| e.author == author && e.seq == seq)
    }

    /// Would [`insert`](Self::insert) put `env` in the waiting list (its
    /// author's earlier messages or its `deps` aren't all stored, or its
    /// author isn't named in the group yet)? A query only: it changes
    /// nothing, and doesn't check the signature.
    pub fn would_wait(&self, env: &Envelope) -> bool {
        !self.has(env.author, env.seq) && !self.is_ready(env)
    }

    /// The deterministic order of all stored messages (for tests, debugging
    /// and audits).
    pub fn order(&self) -> Vec<Key> {
        self.derived.order.clone()
    }

    /// Every stored message's outcome, in order: two phones with the same
    /// log return identical lists.
    pub fn outcomes_in_order(&self) -> Vec<(Key, Outcome)> {
        self.order()
            .into_iter()
            .map(|k| (k, self.state.outcomes[&k].clone()))
            .collect()
    }
}

// ───────────────────────── order and causality ─────────────────────────

/// An entry's id: BLAKE3 of its canonical frame. Used only to break ties.
fn entry_id(e: &Envelope) -> [u8; 32] {
    firl_crypto::hash(&[b"firl/entry", &to_frame(e)])
}

/// Every stored message in deterministic order, with each one's causal
/// clock (everything it had seen, itself included).
fn linearize(
    log: &BTreeMap<PublicKey, BTreeMap<u64, Envelope>>,
) -> (Vec<Key>, BTreeMap<Key, Clock>) {
    let entries: BTreeMap<Key, &Envelope> = log
        .values()
        .flat_map(|m| m.values())
        .map(|e| ((e.author, e.seq), e))
        .collect();
    let mut waiting: BTreeMap<Key, usize> = BTreeMap::new();
    let mut children: BTreeMap<Key, Vec<Key>> = BTreeMap::new();
    for (k, e) in &entries {
        let ps = parents(e);
        waiting.insert(*k, ps.len());
        for p in ps {
            children.entry(p).or_default().push(*k);
        }
    }
    let mut ready: BinaryHeap<Reverse<([u8; 32], Key)>> = waiting
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(k, _)| Reverse((entry_id(entries[k]), *k)))
        .collect();
    let mut order = Vec::with_capacity(entries.len());
    let mut clocks: BTreeMap<Key, Clock> = BTreeMap::new();
    while let Some(Reverse((_, k))) = ready.pop() {
        let e = entries[&k];
        clocks.insert(k, clock_of(&clocks, e));
        order.push(k);
        for c in children.get(&k).into_iter().flatten() {
            let n = waiting.get_mut(c).expect("child is an entry");
            *n -= 1;
            if *n == 0 {
                ready.push(Reverse((entry_id(entries[c]), *c)));
            }
        }
    }
    (order, clocks)
}

/// The messages `e` directly depends on.
fn parents(e: &Envelope) -> Vec<Key> {
    let mut p: Vec<Key> = e
        .deps
        .iter()
        .filter(|(_, n)| **n > 0)
        .map(|(a, n)| (*a, *n))
        .collect();
    if e.seq > 1 {
        p.push((e.author, e.seq - 1));
    }
    p
}

/// `e`'s causal clock, from its parents' clocks (all must be in `clocks`).
/// Does `e` concern `member`: written by them, naming them, voting on
/// them, revoking something of theirs, or moving or revoking their key?
fn concerns(e: &Envelope, member: PublicKey) -> bool {
    if e.author == member {
        return true;
    }
    match &e.body {
        Body::Create { members, .. } => members.contains(&member),
        Body::Add { member: m, .. } => *m == member,
        Body::Vote(v) => v.target == member,
        Body::Revoke(GroupRevocation::Contact(c)) => c.by == member || c.other == member,
        Body::Revoke(GroupRevocation::Approval(r)) => r.child == member || r.contact == member,
        Body::Revoke(GroupRevocation::GuardianshipEnd(g)) => g.child == member,
        Body::KeyChange(KeyChange::Rotation { rotation, .. }) => {
            rotation.body.old == member || rotation.body.new == member
        }
        Body::KeyChange(KeyChange::Revocation(r)) => r.body.key == member,
        Body::KeyChange(KeyChange::RecoveryUpdate(c)) => c.body.key == member,
        Body::KeyChange(
            KeyChange::Cancel(_) | KeyChange::WordsSeen(_) | KeyChange::WordsApply(_),
        )
        | Body::Chat(_)
        | Body::Seen
        | Body::Leave => false,
    }
}

/// The key of the entry a reference names.
fn of_key(of: EntryRef) -> Key {
    (of.author, of.seq)
}

fn clock_of(clocks: &BTreeMap<Key, Clock>, e: &Envelope) -> Clock {
    let mut clock: Clock = BTreeMap::new();
    for p in parents(e) {
        for (a, n) in &clocks[&p] {
            let c = clock.entry(*a).or_insert(0);
            *c = (*c).max(*n);
        }
    }
    clock.insert(e.author, e.seq);
    clock
}

/// `e`'s time floor: the latest `sent_at` in its causal past (itself
/// excluded), whatever those messages' outcomes, from its parents' floors
/// (all must be in `floors`).
fn time_floor<'a>(
    floors: &BTreeMap<Key, u64>,
    entry: impl Fn(&Key) -> &'a Envelope,
    e: &Envelope,
) -> u64 {
    parents(e)
        .iter()
        .map(|p| floors[p].max(entry(p).sent_at))
        .max()
        .unwrap_or(0)
}

/// Had `later` seen `earlier` when it was written?
fn saw(clocks: &BTreeMap<Key, Clock>, earlier: Key, later: Key) -> bool {
    clocks[&later]
        .get(&earlier.0)
        .is_some_and(|n| *n >= earlier.1)
}

// ───────────────────────── replay ─────────────────────────

/// A removal cut-off: `author`'s messages numbered above `last` that the
/// removing entry `by` hadn't seen are void.
type Cutoff = (PublicKey, u64, Key);

/// Builds the order and the state from the log. Removals found during a
/// pass can void messages that came earlier in the order (a removed member's
/// racing messages), so the replay repeats until the set of cut-offs is
/// stable. To always finish, after a few rounds it keeps every cut-off ever
/// found.
fn replay(
    group: GroupId,
    log: &BTreeMap<PublicKey, BTreeMap<u64, Envelope>>,
    checked: &BTreeMap<Key, Checked>,
) -> (Derived, State) {
    let (order, clocks) = linearize(log);
    let mut floors: BTreeMap<Key, u64> = BTreeMap::new();
    for k in &order {
        let f = time_floor(&floors, |p| &log[&p.0][&p.1], &log[&k.0][&k.1]);
        floors.insert(*k, f);
    }
    // Embedded records were checked once, when each entry was stored; the
    // passes below and the policies only ever see valid ones.
    let mut revs = Vec::new();
    let mut cancels = Vec::new();
    let mut cancel_keys = Vec::new();
    for k in &order {
        match (&checked[k], &log[&k.0][&k.1].body) {
            (Checked::Ok, Body::Revoke(r)) => revs.push((*k, r.clone())),
            (Checked::Ok, Body::KeyChange(KeyChange::Cancel(c))) => {
                cancels.push(c.clone());
                cancel_keys.push((*k, c.clone()));
            }
            _ => {}
        }
    }
    let all_guardians = checked
        .values()
        .filter_map(|c| match c {
            Checked::Carries(e) => Some(e.guardians.iter().cloned()),
            _ => None,
        })
        .flatten()
        .collect();
    let derived = Derived {
        order,
        clocks,
        floors,
        revs,
        cancels,
        cancel_keys,
        all_guardians,
    };
    let ctx = Replay::new(group, log, checked, &derived);
    let mut cutoffs: BTreeSet<Cutoff> = BTreeSet::new();
    let mut seen: BTreeSet<Cutoff> = BTreeSet::new();
    for round in 1..=ROUNDS {
        let (state, found) = ctx.pass(&cutoffs);
        if found == cutoffs {
            let state = State {
                cutoffs,
                rounds: Some(round),
                ..state
            };
            return (derived, state);
        }
        seen.extend(found.iter().cloned());
        cutoffs = found;
    }
    let state = State {
        rounds: None,
        ..ctx.pass(&seen).0
    };
    let state = State {
        cutoffs: seen,
        ..state
    };
    (derived, state)
}

/// What a pass reads: the log and the facts derived from all of it.
struct Replay<'a> {
    group: GroupId,
    log: &'a BTreeMap<PublicKey, BTreeMap<u64, Envelope>>,
    /// The checked records of each entry.
    checked: &'a BTreeMap<Key, Checked>,
    order: &'a [Key],
    clocks: &'a BTreeMap<Key, Clock>,
    /// Each entry's time floor (ADR 0027).
    floors: &'a BTreeMap<Key, u64>,
    /// Revocations whose own signatures are valid, in order.
    revs: &'a [(Key, GroupRevocation)],
    /// Valid guardian links from anywhere in the log.
    all_guardians: &'a [GuardianCert],
    /// Highest stored `seq` per author.
    last_seqs: BTreeMap<PublicKey, u64>,
    /// Valid cancels of delayed key changes, anywhere in the log.
    cancels: &'a [KeyChangeCancel],
    /// The same cancels with their entry keys (ADR 0069, K220).
    cancel_keys: &'a [(Key, KeyChangeCancel)],
}

/// The result of checking the records an entry embeds, done once when the
/// entry is stored (signature checks are the expensive part of a replay).
#[derive(Clone)]
enum Checked {
    /// Nothing embedded, or a vote/revocation whose record is valid.
    Ok,
    /// A `Create` / `Add`: the valid records it carries (invalid ones dropped).
    Carries(Embedded),
    /// A vote or revocation whose record is invalid: the entry is void.
    Bad(Reject),
}

fn check_embedded(e: &Envelope) -> Checked {
    match &e.body {
        Body::Create {
            certs,
            guardians,
            approvals,
            recovery,
            moves,
            ..
        }
        | Body::Add {
            certs,
            guardians,
            approvals,
            recovery,
            moves,
            ..
        } => Checked::Carries(Embedded {
            moves: moves
                .iter()
                .filter_map(|m| carried_rank(m, e.sent_at).map(|r| (m.clone(), r)))
                .collect(),
            certs: certs.iter().filter(|c| c.verify()).cloned().collect(),
            guardians: guardians.iter().filter(|g| g.verify()).cloned().collect(),
            approvals: approvals.iter().filter(|a| a.verify()).cloned().collect(),
            recovery: recovery
                .iter()
                .filter(|r| r.verify().is_ok())
                .cloned()
                .collect(),
        }),
        Body::KeyChange(change) => {
            let result = match change {
                KeyChange::Rotation { rotation, recovery } => rotation
                    .verify()
                    .and_then(|()| recovery.as_ref().map_or(Ok(()), RecoveryCert::verify)),
                KeyChange::Revocation(r) => r.verify(),
                KeyChange::Cancel(c) => c.verify(),
                KeyChange::RecoveryUpdate(c) => c.verify(),
                // A reference only; its checks happen when it is applied.
                KeyChange::WordsSeen(_) | KeyChange::WordsApply(_) => Ok(()),
            };
            match result {
                Ok(()) => Checked::Ok,
                Err(e) => Checked::Bad(Reject::BadRecord(e)),
            }
        }
        Body::Vote(v) => match v.verify() {
            Ok(()) => Checked::Ok,
            Err(e) => Checked::Bad(Reject::BadRecord(e)),
        },
        Body::Revoke(r) => {
            let result = match r {
                GroupRevocation::Contact(c) => c.verify(),
                GroupRevocation::Approval(a) => a.verify(),
                GroupRevocation::GuardianshipEnd(g) => g.verify(),
            };
            match result {
                Ok(()) => Checked::Ok,
                Err(e) => Checked::Bad(Reject::BadRecord(e)),
            }
        }
        Body::Chat(_) | Body::Leave | Body::Seen => Checked::Ok,
    }
}

/// The valid records a `Create` or `Add` carries.
#[derive(Clone)]
struct Embedded {
    certs: Vec<MetCert>,
    guardians: Vec<GuardianCert>,
    approvals: Vec<Approval>,
    recovery: Vec<RecoveryCert>,
    /// Carried key changes that stand on their own, with their authority's
    /// rank (K15, ADR 0031).
    moves: Vec<(CarriedMove, u8)>,
}

/// Can `m` be carried into a group, and with which authority rank? Only a
/// move that proves itself without the group: by the old key itself
/// (`Device`, rank 0), or by the recovery key that `old_cert`, the old key's
/// own recovery cert, names (rank 2). It must be signed correctly and dated
/// no later than the message carrying it (ADR 0027).
fn carried_rank(m: &CarriedMove, sent_at: u64) -> Option<u8> {
    let b = &m.rotation.body;
    if m.rotation.verify().is_err() || b.created_at > sent_at {
        return None;
    }
    match &b.authority {
        Authority::Device => Some(0),
        Authority::RecoveryKey(r) => m
            .old_cert
            .as_ref()
            .filter(|c| c.body.key == b.old && c.body.recovery == Some(*r))
            .filter(|c| c.verify().is_ok())
            .map(|_| 2),
        Authority::Friends(_) | Authority::Words(_) | Authority::Parent(_) => None,
    }
}

/// The carried moves that apply to a `Create`/`Add` admitting `newcomers`:
/// each old key new to the group (not a member, not moved here), the first
/// move of each key, and only chains that end at a newcomer.
fn applicable_moves<'a>(
    st: &State,
    carried: &'a Embedded,
    newcomers: &[PublicKey],
) -> Vec<&'a (CarriedMove, u8)> {
    let mut first: BTreeMap<PublicKey, &(CarriedMove, u8)> = BTreeMap::new();
    for m in &carried.moves {
        let old = m.0.rotation.body.old;
        if !st.members.contains_key(&old) && !st.succ.contains_key(&old) {
            first.entry(old).or_insert(m);
        }
    }
    let next: BTreeMap<PublicKey, PublicKey> = first
        .iter()
        .map(|(old, m)| (*old, m.0.rotation.body.new))
        .collect();
    first
        .into_values()
        .filter(|m| newcomers.contains(&canon(&next, m.0.rotation.body.new)))
        .collect()
}

/// The group's moves with `moves` added, for checking a `Create`/`Add`.
fn with_moves(
    succ: &BTreeMap<PublicKey, PublicKey>,
    moves: &[&(CarriedMove, u8)],
) -> BTreeMap<PublicKey, PublicKey> {
    let mut out = succ.clone();
    for (m, _) in moves {
        out.insert(m.rotation.body.old, m.rotation.body.new);
    }
    out
}

/// Records carried moves once their `Create`/`Add` took effect: each old
/// key is moved in this group, with the move's rank (so a weaker change of
/// it can't overrule the move later; ADR 0023), and its recovery cert.
fn apply_moves(st: &mut State, moves: &[&(CarriedMove, u8)]) {
    for (m, rank) in moves {
        let b = &m.rotation.body;
        st.succ.insert(b.old, b.new);
        st.members.insert(b.old, Status::Moved);
        st.change_rank.insert(b.old, *rank);
        if let Some(c) = &m.old_cert {
            st.registry.entry(b.old).or_insert_with(|| c.clone());
        }
    }
}

/// What a pass accumulates while walking the order.
#[derive(Clone, Default, Debug)]
struct Pools {
    certs: Vec<MetCert>,
    guardians: Vec<GuardianCert>,
    approvals: Vec<Approval>,
    votes: Vec<RemovalVote>,
}

impl<'a> Replay<'a> {
    fn new(
        group: GroupId,
        log: &'a BTreeMap<PublicKey, BTreeMap<u64, Envelope>>,
        checked: &'a BTreeMap<Key, Checked>,
        d: &'a Derived,
    ) -> Self {
        Replay {
            group,
            log,
            checked,
            order: &d.order,
            clocks: &d.clocks,
            floors: &d.floors,
            revs: &d.revs,
            all_guardians: &d.all_guardians,
            last_seqs: log
                .iter()
                .map(|(a, m)| (*a, m.keys().next_back().copied().unwrap_or(0)))
                .collect(),
            cancels: &d.cancels,
            cancel_keys: &d.cancel_keys,
        }
    }

    fn entry(&self, k: Key) -> &'a Envelope {
        &self.log[&k.0][&k.1]
    }

    /// The valid records carried by a `Create` / `Add`.
    fn embedded(&self, k: Key) -> &'a Embedded {
        match &self.checked[&k] {
            Checked::Carries(c) => c,
            _ => unreachable!("every Create / Add is checked as Carries"),
        }
    }

    /// Why a vote's or revocation's embedded record is invalid, if it is.
    fn record_error(&self, k: Key) -> Option<&'a Reject> {
        match &self.checked[&k] {
            Checked::Bad(r) => Some(r),
            _ => None,
        }
    }

    fn pass(&self, cutoffs: &BTreeSet<Cutoff>) -> (State, BTreeSet<Cutoff>) {
        let mut st = State::default();
        let mut pools = Pools::default();
        let mut found: BTreeSet<Cutoff> = BTreeSet::new();
        for k in self.order {
            self.step(&mut st, &mut pools, cutoffs, &mut found, *k);
        }
        st.pools = pools;
        (st, found)
    }

    /// Applies (or voids) entry `k`, the next one in the order.
    fn step(
        &self,
        st: &mut State,
        pools: &mut Pools,
        cutoffs: &BTreeSet<Cutoff>,
        found: &mut BTreeSet<Cutoff>,
        k: Key,
    ) {
        let e = self.entry(k);
        let outcome = match self.cut_off(cutoffs, e, k) {
            Some(r) => Outcome::Void(r),
            None => match self.apply(st, pools, found, e, k) {
                Ok(()) => Outcome::Applied,
                Err(r) => Outcome::Void(r),
            },
        };
        st.outcomes.insert(k, outcome);
    }

    fn cut_off(&self, cutoffs: &BTreeSet<Cutoff>, e: &Envelope, k: Key) -> Option<Reject> {
        cutoffs
            .iter()
            .any(|(who, last, by)| *who == e.author && e.seq > *last && !saw(self.clocks, *by, k))
            .then_some(Reject::Removed {
                author: e.author,
                seq: e.seq,
            })
    }

    /// Revocations that count against action `k`, which makes `members`
    /// the group: every one in the log that wasn't posted after seeing `k`
    /// (ADR 0022: revocations win), unless `k` was already final for it.
    ///
    /// Also returns the concurrent revocations that `k` was final for: they
    /// don't void `k`, but their effect still applies right after it.
    fn revocations_against(
        &self,
        k: Key,
        members: &[PublicKey],
    ) -> (Vec<ContactRevocation>, Vec<ApprovalRevocation>, Vec<Key>) {
        let mut unfriends = Vec::new();
        let mut approval_revs = Vec::new();
        let mut excused = Vec::new();
        for (rk, r) in self.revs {
            if saw(self.clocks, k, *rk) {
                continue;
            }
            if self.final_before(k, *rk, members) {
                if !saw(self.clocks, *rk, k) {
                    excused.push(*rk);
                }
                continue;
            }
            match r {
                GroupRevocation::Contact(c) => unfriends.push(c.clone()),
                GroupRevocation::Approval(a) => approval_revs.push(a.clone()),
                GroupRevocation::GuardianshipEnd(_) => {}
            }
        }
        (unfriends, approval_revs, excused)
    }

    /// Was action `k` final before revocation `r`? Yes when every member
    /// (other than `r`'s author, who by definition hadn't seen `k`) had
    /// acknowledged `k` without having seen `r`: their first message that
    /// saw `k` hadn't seen `r`. So a revocation posted with stale `deps`
    /// long after everyone accepted `k` can't undo it (ADR 0022); it only
    /// has its forward effect (the unfriender / the child leaves).
    fn final_before(&self, k: Key, r: Key, members: &[PublicKey]) -> bool {
        members.iter().filter(|m| **m != r.0).all(|m| {
            let last = self.last_seqs.get(m).copied().unwrap_or(0);
            (1..=last)
                .map(|s| (*m, s))
                .find(|e| saw(self.clocks, k, *e))
                .is_some_and(|e| !saw(self.clocks, r, e))
        })
    }

    /// Guardianship ends posted before action `k` (they loosen the rules,
    /// so a racing one doesn't count).
    fn ends_before(&self, k: Key) -> Vec<GuardianshipEnd> {
        self.revs
            .iter()
            .filter(|(rk, _)| *rk != k && saw(self.clocks, *rk, k))
            .filter_map(|(_, r)| match r {
                GroupRevocation::GuardianshipEnd(g) => Some(g.clone()),
                _ => None,
            })
            .collect()
    }

    /// Runs the policies for a membership change at `k`.
    #[allow(clippy::too_many_arguments)]
    fn check_policies(
        &self,
        succ: &BTreeMap<PublicKey, PublicKey>,
        pools: &Pools,
        extra: &Embedded,
        existing: &[PublicKey],
        newcomers: &[PublicKey],
        k: Key,
        now: u64,
    ) -> Result<Vec<Key>, Reject> {
        let certs: Vec<MetCert> = pools.certs.iter().chain(&extra.certs).cloned().collect();
        let guardians: Vec<GuardianCert> = pools
            .guardians
            .iter()
            .chain(&extra.guardians)
            .cloned()
            .collect();
        let approvals: Vec<Approval> = pools
            .approvals
            .iter()
            .chain(&extra.approvals)
            .cloned()
            .collect();
        let members: Vec<PublicKey> = existing.iter().chain(newcomers).copied().collect();
        let (unfriends, approval_revocations, excused) = self.revocations_against(k, &members);
        let guardianship_ends = self.ends_before(k);
        // Records made with a key that has since moved count for the new
        // key: compare everyone by their current key (ADR 0023).
        let c = |key: PublicKey| canon(succ, key);
        let certs: Vec<MetCert> = certs.iter().map(|x| rekey_cert(x, c)).collect();
        let guardians: Vec<GuardianCert> = guardians.iter().map(|x| rekey_link(x, c)).collect();
        let approvals: Vec<Approval> = approvals.iter().map(|x| rekey_approval(x, c)).collect();
        let unfriends: Vec<ContactRevocation> =
            unfriends.iter().map(|x| rekey_unfriend(x, c)).collect();
        let approval_revocations: Vec<ApprovalRevocation> = approval_revocations
            .iter()
            .map(|x| rekey_approval_revocation(x, c))
            .collect();
        let guardianship_ends: Vec<GuardianshipEnd> =
            guardianship_ends.iter().map(|x| rekey_end(x, c)).collect();
        let all_guardians: Vec<GuardianCert> = self
            .all_guardians
            .iter()
            .map(|x| rekey_link(x, c))
            .collect();
        let ctx = Context {
            certs: &certs,
            guardians: &guardians,
            approvals: &approvals,
            unfriends: &unfriends,
            approval_revocations: &approval_revocations,
            guardianship_ends: &guardianship_ends,
            all_guardians: &all_guardians,
            now,
        };
        for p in standard_policies() {
            p.check(&ctx, existing, newcomers)?;
        }
        Ok(excused)
    }

    /// Applies the effects of concurrent revocations that an action was
    /// final for (the unfriender / the child leaves), so that finality never
    /// lets two people be together that a revocation separates.
    fn apply_excused(&self, st: &mut State, found: &mut BTreeSet<Cutoff>, excused: &[Key]) {
        for rk in excused {
            if let Some((_, r)) = self.revs.iter().find(|(k, _)| k == rk) {
                // Only effects; a non-guardian's record has none. Its own
                // turn is skipped only if the effect took someone out here
                // (K156): if the two weren't both active members yet at this
                // action, nothing ran, and the revocation still has its
                // effect at its own turn.
                let before = st.members.clone();
                if self.revoke(st, found, *rk, r).is_ok() && st.members != before {
                    st.excused.insert(*rk);
                }
            }
        }
    }

    /// Makes `who` leave (or be removed), cutting off their messages that
    /// entry `k` hadn't seen.
    fn take_out(
        &self,
        st: &mut State,
        found: &mut BTreeSet<Cutoff>,
        who: PublicKey,
        status: Status,
        k: Key,
    ) {
        st.members.insert(who, status);
        let last = self.clocks[&k].get(&who).copied().unwrap_or(0);
        found.insert((who, last, k));
    }

    fn apply(
        &self,
        st: &mut State,
        pools: &mut Pools,
        found: &mut BTreeSet<Cutoff>,
        e: &Envelope,
        k: Key,
    ) -> Result<(), Reject> {
        // Nothing counts before the group's Create.
        if st.name.is_none() {
            let Body::Create {
                name,
                salt,
                members,
                ..
            } = &e.body
            else {
                return Err(Reject::NotMember(e.author));
            };
            let mut sorted = members.clone();
            sorted.sort();
            sorted.dedup();
            if e.seq != 1
                || GroupId::derive(e.author, salt, name) != self.group
                || !members.contains(&e.author)
                || sorted != *members
            {
                return Err(Reject::BadCreate);
            }
            let carried = self.embedded(k);
            let moves = applicable_moves(st, carried, members);
            let succ = with_moves(&st.succ, &moves);
            let excused = self.check_policies(&succ, pools, carried, &[], members, k, e.sent_at)?;
            st.name = Some(name.clone());
            for m in members {
                st.members.insert(*m, Status::Active);
            }
            apply_moves(st, &moves);
            register(st, carried, members);
            self.apply_excused(st, found, &excused);
            extend_pools(pools, carried);
            return Ok(());
        }
        if matches!(e.body, Body::Create { .. }) {
            return Err(Reject::BadCreate);
        }
        if let Some(r) = self.record_error(k) {
            return Err(r.clone());
        }
        // Its effect already ran at the action it raced (K31, ADR 0049):
        // its author may have left by that very effect, which mustn't make
        // the revocation itself void.
        if st.excused.contains(&k) {
            return Ok(());
        }
        let own_move = matches!(
            &e.body,
            Body::KeyChange(KeyChange::Rotation { rotation, .. }) if rotation.body.new == e.author
        );
        match st.members.get(&e.author) {
            Some(Status::Active) => {}
            None if own_move => {}
            Some(_) => {
                return Err(Reject::Removed {
                    author: e.author,
                    seq: e.seq,
                })
            }
            None => return Err(Reject::NotMember(e.author)),
        }
        // Times never go back along causality (K2, ADR 0027).
        if e.sent_at < self.floors[&k] {
            return Err(Reject::Backdated);
        }

        match &e.body {
            Body::Create { .. } => unreachable!("handled above"),
            Body::Chat(_) | Body::Seen => Ok(()),
            Body::Add { member, .. } => {
                if st.members.get(member) == Some(&Status::Active) {
                    return Err(Reject::AlreadyMember(*member));
                }
                let existing = active(st);
                let carried = self.embedded(k);
                if matches!(
                    st.members.get(member),
                    Some(Status::Moved | Status::Revoked)
                ) {
                    // A key that moved or was revoked can't come back
                    // (someone who left or was voted out can).
                    return Err(Reject::KeyChanged(*member));
                }
                let moves = applicable_moves(st, carried, &[*member]);
                let succ = with_moves(&st.succ, &moves);
                let excused = self.check_policies(
                    &succ,
                    pools,
                    carried,
                    &existing,
                    &[*member],
                    k,
                    e.sent_at,
                )?;
                st.members.insert(*member, Status::Active);
                apply_moves(st, &moves);
                register(st, carried, &[*member]);
                extend_pools(pools, carried);
                self.apply_excused(st, found, &excused);
                Ok(())
            }
            Body::Leave => {
                self.take_out(st, found, e.author, Status::Left, k);
                Ok(())
            }
            Body::Vote(v) => self.vote(st, pools, found, e, k, v),
            Body::Revoke(r) => self.revoke(st, found, k, r),
            Body::KeyChange(change) => self.key_change(st, found, e, k, change),
        }
    }

    /// May `authority` change `key` in a message sent at `sent_at`? Returns
    /// the authority's rank: when two changes of one key conflict, the higher
    /// rank wins (ADR 0023).
    fn authority_rank(
        &self,
        st: &State,
        key: PublicKey,
        authority: &Authority,
        sent_at: u64,
        created_at: u64,
        effective_at: u64,
    ) -> Result<u8, Reject> {
        // The cert that counted when the change was signed (ADR 0063).
        let cert = cert_at(self.cancels, st, key, created_at).map(|c| &c.body);
        match authority {
            Authority::Device => Ok(0),
            Authority::Friends(ks) => {
                let chosen = cert.map(|c| &c.friends);
                if !chosen.is_some_and(|f| ks.iter().all(|k| f.contains(k))) {
                    return Err(Reject::NoAuthority);
                }
                // A majority of the chosen friends, at least 3 (K70,
                // ADR 0050). `ks` is sorted and distinct (the record's shape).
                if chosen.is_some_and(|f| ks.len() < recovery_friends_needed(f.len())) {
                    return Err(Reject::NoAuthority);
                }
                if sent_at < effective_at {
                    return Err(Reject::NotYetEffective);
                }
                if self
                    .cancels
                    .iter()
                    .any(|c| c.cancels(key, created_at, effective_at))
                {
                    return Err(Reject::Cancelled);
                }
                Ok(1)
            }
            Authority::RecoveryKey(r) => {
                if cert.and_then(|c| c.recovery) == Some(*r) {
                    Ok(2)
                } else {
                    Err(Reject::NoAuthority)
                }
            }
            // A words move in a group is applied only by `WordsApply`, after a
            // `WordsSeen` from another member (ADR 0069, K220). A words
            // revocation has no such path, so it has no authority here.
            Authority::Words(_) => Err(Reject::NoAuthority),
            Authority::Parent(p) => {
                let is_parent = self.all_guardians.iter().any(|g| {
                    canon(&st.succ, g.body.parent) == canon(&st.succ, *p)
                        && canon(&st.succ, g.body.child) == key
                });
                if is_parent {
                    Ok(2)
                } else {
                    Err(Reject::NoAuthority)
                }
            }
        }
    }

    /// Makes room for a change of `key` with `rank`: fine if `key` is
    /// active; if an earlier change of lower rank moved or revoked it, that
    /// change is overruled and the key it moved to is revoked.
    fn overrule(
        &self,
        st: &mut State,
        found: &mut BTreeSet<Cutoff>,
        key: PublicKey,
        rank: u8,
        k: Key,
    ) -> Result<(), Reject> {
        match st.members.get(&key) {
            Some(Status::Active) => Ok(()),
            Some(Status::Moved | Status::Revoked)
                if st.change_rank.get(&key).is_some_and(|r| *r < rank) =>
            {
                if let Some(next) = st.succ.remove(&key) {
                    if st.members.get(&next) == Some(&Status::Active) {
                        self.take_out(st, found, next, Status::Revoked, k);
                    }
                }
                Ok(())
            }
            Some(Status::Moved | Status::Revoked) => Err(Reject::KeyChanged(key)),
            _ => Err(Reject::NotMember(key)),
        }
    }

    fn key_change(
        &self,
        st: &mut State,
        found: &mut BTreeSet<Cutoff>,
        e: &Envelope,
        k: Key,
        change: &KeyChange,
    ) -> Result<(), Reject> {
        match change {
            KeyChange::Rotation { rotation, .. }
                if matches!(rotation.body.authority, Authority::Words(_)) =>
            {
                // Kept, with no effect: `WordsApply` takes it effect later.
                Err(Reject::AwaitingApply)
            }
            KeyChange::WordsSeen(of) => self.words_seen(st, e, k, *of),
            KeyChange::WordsApply(of) => self.words_apply(st, found, e, k, *of),
            KeyChange::Rotation { rotation, recovery } => {
                let b = &rotation.body;
                let rank = self.authority_rank(
                    st,
                    b.old,
                    &b.authority,
                    e.sent_at,
                    b.created_at,
                    rotation.effective_at(),
                )?;
                if st.members.contains_key(&b.new) {
                    return Err(Reject::AlreadyMember(b.new));
                }
                self.overrule(st, found, b.old, rank, k)?;
                self.take_out(st, found, b.old, Status::Moved, k);
                st.succ.insert(b.old, b.new);
                st.change_rank.insert(b.old, rank);
                st.members.insert(b.new, Status::Active);
                if let Some(c) = recovery.as_ref().filter(|c| c.body.key == b.new) {
                    st.registry.entry(b.new).or_insert_with(|| c.clone());
                }
                Ok(())
            }
            KeyChange::Revocation(r) => {
                let b = &r.body;
                let rank = self.authority_rank(
                    st,
                    b.key,
                    &b.authority,
                    e.sent_at,
                    b.created_at,
                    r.effective_at(),
                )?;
                self.overrule(st, found, b.key, rank, k)?;
                self.take_out(st, found, b.key, Status::Revoked, k);
                st.change_rank.insert(b.key, rank);
                Ok(())
            }
            // Counted wherever it is in the log (see `authority_rank`).
            KeyChange::Cancel(_) => Ok(()),
            KeyChange::RecoveryUpdate(c) => {
                let b = &c.body;
                if b.key != e.author {
                    return Err(Reject::WrongRecord);
                }
                // Dated after its message, it would start its wait late.
                if b.created_at > e.sent_at {
                    return Err(Reject::Backdated);
                }
                let newest = st
                    .cert_updates
                    .get(&b.key)
                    .and_then(|u| u.last())
                    .map(|(c, _)| c)
                    .or_else(|| st.registry.get(&b.key));
                if newest.is_some_and(|n| n.body.created_at >= b.created_at) {
                    return Err(Reject::StaleRecoveryCert);
                }
                let from = e.sent_at.saturating_add(SOCIAL_RECOVERY_DELAY_SECS);
                st.cert_updates
                    .entry(b.key)
                    .or_default()
                    .push((c.clone(), from));
                Ok(())
            }
        }
    }

    /// The stored words move `of` names, if it is one, is in `from`'s causal
    /// past, and it is waiting for a `WordsApply` (ADR 0069, K220). Returns
    /// it with its recovery cert.
    fn words_move(
        &self,
        st: &State,
        from: Key,
        of: EntryRef,
    ) -> Option<(&'a KeyRotation, Option<&'a RecoveryCert>)> {
        let mk: Key = (of.author, of.seq);
        if !saw(self.clocks, mk, from)
            || st.outcomes.get(&mk) != Some(&Outcome::Void(Reject::AwaitingApply))
        {
            return None;
        }
        match &self.entry(mk).body {
            Body::KeyChange(KeyChange::Rotation { rotation, recovery })
                if matches!(rotation.body.authority, Authority::Words(_)) =>
            {
                Some((rotation, recovery.as_ref()))
            }
            _ => None,
        }
    }

    /// `WordsSeen`: a member says it has seen a words move. It changes
    /// nothing else (ADR 0069, K220).
    fn words_seen(&self, st: &State, e: &Envelope, k: Key, of: EntryRef) -> Result<(), Reject> {
        let Some((rotation, _)) = self.words_move(st, k, of) else {
            return Err(Reject::WordsMoveMissing);
        };
        let b = &rotation.body;
        if e.author == b.old || e.author == b.new {
            return Err(Reject::NoWitness);
        }
        Ok(())
    }

    /// `WordsApply`: moves the key once another member's `WordsSeen` of the
    /// same move is in its causal past and was sent at least 48 hours before
    /// this entry. The old key's cancel stops it if ordered before this entry
    /// (ADR 0069, K220).
    fn words_apply(
        &self,
        st: &mut State,
        found: &mut BTreeSet<Cutoff>,
        e: &Envelope,
        k: Key,
        of: EntryRef,
    ) -> Result<(), Reject> {
        let Some((rotation, recovery)) = self.words_move(st, k, of) else {
            return Err(Reject::WordsMoveMissing);
        };
        let b = &rotation.body;
        let Authority::Words(r) = b.authority else {
            return Err(Reject::WordsMoveMissing);
        };
        if e.author == b.old || e.author == b.new {
            return Err(Reject::NoWitness);
        }
        // The cert that counted when the move was signed still names R.
        let cert = cert_at(self.cancels, st, b.old, b.created_at);
        if cert.and_then(|c| c.body.recovery) != Some(r) {
            return Err(Reject::NoAuthority);
        }
        // K220: an apply needs more than half of the other members (not
        // counting the old key) to have sighted the move, each at least 48
        // hours before this apply. Only sightings in this entry's causal past
        // count.
        let mut sighted: BTreeSet<PublicKey> = BTreeSet::new();
        for s in self.order.iter().take_while(|s| **s != k) {
            let counts = saw(self.clocks, *s, k)
                && st.outcomes.get(s) == Some(&Outcome::Applied)
                && matches!(
                    &self.entry(*s).body,
                    Body::KeyChange(KeyChange::WordsSeen(w)) if (w.author, w.seq) == of_key(of)
                )
                && self
                    .entry(*s)
                    .sent_at
                    .saturating_add(SOCIAL_RECOVERY_DELAY_SECS)
                    <= e.sent_at;
            if counts {
                sighted.insert(s.0);
            }
        }
        // K220 leavers: a member who had left or been removed before the move
        // was posted (their exit is in the move's causal past) does not count.
        // Replay just the move's causal past to see who had gone by then.
        let mut past = Group::new(self.group);
        if let Some(mc) = self.clocks.get(&of_key(of)).cloned() {
            for (a, n) in &mc {
                if let Some(m) = self.log.get(a) {
                    for (_, env) in m.range(1..=*n) {
                        let _ = past.insert(env.clone());
                    }
                }
            }
        }
        let gone_before_move: BTreeSet<PublicKey> = st
            .members
            .keys()
            .filter(|m| matches!(past.status(**m), Some(Status::Left) | Some(Status::Removed)))
            .copied()
            .collect();
        let others = st
            .members
            .keys()
            .filter(|m| **m != b.old && !gone_before_move.contains(*m))
            .count();
        if sighted.len() * 2 <= others {
            return Err(Reject::NoWitness);
        }
        // K220: an old-key cancel dated inside the wait stops the apply, even
        // when the apply doesn't cite it.
        if self.cancel_keys.iter().any(|(_, c)| {
            c.key == b.old && b.created_at <= c.created_at && c.created_at < e.sent_at
        }) {
            return Err(Reject::Cancelled);
        }
        if self.words_cancelled(b.old, b.created_at, k) {
            return Err(Reject::Cancelled);
        }
        if st.members.contains_key(&b.new) {
            return Err(Reject::AlreadyMember(b.new));
        }
        self.overrule(st, found, b.old, 2, k)?;
        self.take_out(st, found, b.old, Status::Moved, k);
        st.succ.insert(b.old, b.new);
        st.change_rank.insert(b.old, 2);
        st.members.insert(b.new, Status::Active);
        if let Some(c) = recovery.filter(|c| c.body.key == b.new) {
            st.registry.entry(b.new).or_insert_with(|| c.clone());
        }
        Ok(())
    }

    /// Did the old key cancel a words move created at `created_at`, with the
    /// cancel ordered before `before` (ADR 0069, K220)?
    fn words_cancelled(&self, old: PublicKey, created_at: u64, before: Key) -> bool {
        let Some(end) = self.order.iter().position(|x| *x == before) else {
            return false;
        };
        self.cancel_keys.iter().any(|(ck, c)| {
            c.key == old && created_at <= c.created_at && self.order[..end].contains(ck)
        })
    }

    fn vote(
        &self,
        st: &mut State,
        pools: &mut Pools,
        found: &mut BTreeSet<Cutoff>,
        e: &Envelope,
        k: Key,
        v: &RemovalVote,
    ) -> Result<(), Reject> {
        if v.voter != e.author || v.group != self.group {
            return Err(Reject::WrongRecord);
        }
        // A vote dated after its message would stay live for longer.
        if v.created_at > e.sent_at {
            return Err(Reject::Backdated);
        }
        if st.members.get(&v.target) != Some(&Status::Active) {
            return Err(Reject::NotMember(v.target));
        }
        pools.votes.push(v.clone());
        // More than half of the *other* active members, with votes still
        // live when this vote was posted: its message's `sent_at`, which
        // can't be earlier than anything it had seen (K2, ADR 0027).
        let others: Vec<PublicKey> = active(st).into_iter().filter(|m| *m != v.target).collect();
        let voters: BTreeSet<PublicKey> = pools
            .votes
            .iter()
            .filter(|x| {
                x.target == v.target && others.contains(&x.voter) && x.is_live_at(e.sent_at)
            })
            .map(|x| x.voter)
            .collect();
        if voters.len() * 2 > others.len() {
            self.take_out(st, found, v.target, Status::Removed, k);
            pools.votes.retain(|x| x.target != v.target);
        }
        Ok(())
    }

    fn revoke(
        &self,
        st: &mut State,
        found: &mut BTreeSet<Cutoff>,
        k: Key,
        r: &GroupRevocation,
    ) -> Result<(), Reject> {
        let c = |st: &State, p: PublicKey| canon(&st.succ, p);
        let is_active =
            |st: &State, p: &PublicKey| st.members.get(&c(st, *p)) == Some(&Status::Active);
        let guardian = |st: &State, parent: PublicKey, child: PublicKey| {
            self.all_guardians.iter().any(|g| {
                c(st, g.body.parent) == c(st, parent) && c(st, g.body.child) == c(st, child)
            })
        };
        match r {
            GroupRevocation::Contact(u) => {
                // ADR 0005: the unfriender leaves groups they share.
                if is_active(st, &u.by) && is_active(st, &u.other) {
                    let by = c(st, u.by);
                    self.take_out(st, found, by, Status::Left, k);
                }
                Ok(())
            }
            GroupRevocation::Approval(a) => {
                if !guardian(st, a.parent, a.child) {
                    return Err(Reject::NotGuardian);
                }
                // ADR 0009: the child leaves groups containing that contact.
                if is_active(st, &a.child) && is_active(st, &a.contact) {
                    let child = c(st, a.child);
                    self.take_out(st, found, child, Status::Left, k);
                }
                Ok(())
            }
            GroupRevocation::GuardianshipEnd(g) => {
                if !guardian(st, g.parent, g.child) {
                    return Err(Reject::NotGuardian);
                }
                Ok(())
            }
        }
    }
}

fn active(st: &State) -> Vec<PublicKey> {
    st.members
        .iter()
        .filter(|(_, s)| **s == Status::Active)
        .map(|(k, _)| *k)
        .collect()
}

fn extend_pools(pools: &mut Pools, carried: &Embedded) {
    pools.certs.extend(carried.certs.iter().cloned());
    pools.guardians.extend(carried.guardians.iter().cloned());
    pools.approvals.extend(carried.approvals.iter().cloned());
}

/// The key `k` uses now: follows moves to the latest key.
fn canon(succ: &BTreeMap<PublicKey, PublicKey>, mut k: PublicKey) -> PublicKey {
    // Moves never form cycles (a moved key can't be a new key again), but
    // stay bounded anyway.
    for _ in 0..=succ.len() {
        match succ.get(&k) {
            Some(next) => k = *next,
            None => break,
        }
    }
    k
}

/// `key`'s recovery cert that counts at `t` (ADR 0063): the newest posted
/// cert whose 48 hours had passed by `t` and that the key didn't cancel
/// during them, else the first cert the group saw. `cancels` come from
/// anywhere in the log, so the answer doesn't depend on delivery order.
fn cert_at<'s>(
    cancels: &[KeyChangeCancel],
    st: &'s State,
    key: PublicKey,
    t: u64,
) -> Option<&'s RecoveryCert> {
    let updates = st.cert_updates.get(&key).into_iter().flatten();
    let counting = updates.filter(|(c, from)| {
        *from <= t
            && !cancels
                .iter()
                .any(|x| x.cancels(key, c.body.created_at, *from))
    });
    counting
        .map(|(c, _)| c)
        .next_back()
        .or_else(|| st.registry.get(&key))
}

/// Registers the first recovery cert of each of `who` the group sees.
fn register(st: &mut State, carried: &Embedded, who: &[PublicKey]) {
    for c in &carried.recovery {
        if who.contains(&c.body.key) {
            st.registry.entry(c.body.key).or_insert_with(|| c.clone());
        }
    }
}

// Copies of already-verified records with every key replaced by its current
// key. Only for comparisons: their signatures are never checked again.

fn rekey_cert(x: &MetCert, c: impl Fn(PublicKey) -> PublicKey) -> MetCert {
    let mut x = x.clone();
    x.body.a = c(x.body.a);
    x.body.b = c(x.body.b);
    x
}

fn rekey_link(x: &GuardianCert, c: impl Fn(PublicKey) -> PublicKey) -> GuardianCert {
    let mut x = x.clone();
    x.body.parent = c(x.body.parent);
    x.body.child = c(x.body.child);
    x
}

fn rekey_approval(x: &Approval, c: impl Fn(PublicKey) -> PublicKey) -> Approval {
    let mut x = x.clone();
    x.parent = c(x.parent);
    x.child = c(x.child);
    x.contact = c(x.contact);
    x
}

fn rekey_unfriend(x: &ContactRevocation, c: impl Fn(PublicKey) -> PublicKey) -> ContactRevocation {
    let mut x = x.clone();
    x.by = c(x.by);
    x.other = c(x.other);
    x
}

fn rekey_approval_revocation(
    x: &ApprovalRevocation,
    c: impl Fn(PublicKey) -> PublicKey,
) -> ApprovalRevocation {
    let mut x = x.clone();
    x.parent = c(x.parent);
    x.child = c(x.child);
    x.contact = c(x.contact);
    x
}

fn rekey_end(x: &GuardianshipEnd, c: impl Fn(PublicKey) -> PublicKey) -> GuardianshipEnd {
    let mut x = x.clone();
    x.parent = c(x.parent);
    x.child = c(x.child);
    x
}

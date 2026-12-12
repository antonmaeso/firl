//! One phone's copy of one group: the signed log, and the state every phone
//! derives from it in the same way (ADR 0015, ADR 0022).
//!
//! 1. **Log.** A message is stored once its signature checks out and
//!    everything it depends on is stored (its author's earlier messages and
//!    its `deps`). Until then it waits in `pending`.
//! 2. **Order.** The stored messages are put in one deterministic order:
//!    causal order first, and among messages that don't depend on each other,
//!    the one with the smaller entry id (a hash) first.
//! 3. **State.** Membership is computed by replaying that order from scratch.
//!    Each message is either *applied* or *void* (kept, so every phone has the
//!    same log, but without effect). The same set of messages gives the same
//!    state on every phone, whatever order they arrived in.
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

use crate::policy::{standard_policies, Context};
use crate::reject::Reject;
use firl_protocol::records::{
    Approval, ApprovalRevocation, Body, ContactRevocation, Envelope, GroupId, GroupRevocation,
    GuardianCert, GuardianshipEnd, MetCert, RemovalVote,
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
    state: State,
}

/// Everything derived from the log by [`replay`].
#[derive(Clone, Default)]
struct State {
    name: Option<String>,
    members: BTreeMap<PublicKey, Status>,
    outcomes: BTreeMap<Key, Outcome>,
    /// Each stored message's causal clock (filled after the replay).
    clocks: BTreeMap<Key, Clock>,
}

impl Group {
    /// An empty copy of group `group`, filled by inserting its messages.
    pub fn new(group: GroupId) -> Self {
        Group {
            group,
            log: BTreeMap::new(),
            pending: Vec::new(),
            checked: BTreeMap::new(),
            state: State::default(),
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
            self.state = replay(self.group, &self.log, &self.checked);
        }
        match self.state.outcomes.get(&key) {
            Some(Outcome::Void(r)) => Err(r.clone()),
            _ => Ok(()),
        }
    }

    /// Moves every pending message whose dependencies are stored into the
    /// log. Returns whether anything moved.
    fn promote_ready(&mut self) -> bool {
        let mut moved = false;
        loop {
            let ready = self.pending.iter().position(|e| self.is_ready(e));
            match ready {
                Some(i) => {
                    let e = self.pending.swap_remove(i);
                    self.checked.insert((e.author, e.seq), check_embedded(&e));
                    self.log.entry(e.author).or_default().insert(e.seq, e);
                    moved = true;
                }
                None => return moved,
            }
        }
    }

    fn is_ready(&self, e: &Envelope) -> bool {
        let prev_ok = e.seq == 1 || self.last_seq(e.author) == e.seq - 1;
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
        self.log
            .values()
            .flat_map(|m| m.values())
            .any(|x| match &x.body {
                Body::Create { members, .. } => members.contains(&e.author),
                Body::Add { member, .. } => *member == e.author,
                _ => false,
            })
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

    /// Stored messages `from..=to` by `author`.
    pub fn range(&self, author: PublicKey, from: u64, to: u64) -> Vec<Envelope> {
        self.log
            .get(&author)
            .map(|m| m.range(from..=to).map(|(_, e)| e.clone()).collect())
            .unwrap_or_default()
    }

    /// Applied chat texts as (author, seq, text), by author then number.
    pub fn texts(&self) -> Vec<(PublicKey, u64, String)> {
        self.log
            .values()
            .flat_map(|m| m.values())
            .filter(|e| self.state.outcomes.get(&(e.author, e.seq)) == Some(&Outcome::Applied))
            .filter_map(|e| match &e.body {
                Body::Text(t) => Some((e.author, e.seq, t.clone())),
                _ => None,
            })
            .collect()
    }

    /// Does `me` need to acknowledge a membership change? True when the log
    /// holds a `Create` or `Add` that `me`'s latest message hadn't seen.
    /// Honest phones then post [`Body::Seen`], so the change can become
    /// final (ADR 0022).
    pub fn needs_ack(&self, me: PublicKey) -> bool {
        let mine = (me, self.last_seq(me));
        self.log.values().flat_map(|m| m.values()).any(|e| {
            matches!(e.body, Body::Create { .. } | Body::Add { .. })
                && (mine.1 == 0 || !saw(&self.state.clocks, (e.author, e.seq), mine))
        })
    }

    /// Is this exact revocation already stored in the group's log?
    pub fn has_revocation(&self, r: &GroupRevocation) -> bool {
        self.log
            .values()
            .flat_map(|m| m.values())
            .any(|e| matches!(&e.body, Body::Revoke(x) if x == r))
    }

    /// How many messages wait for something they depend on.
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// The deterministic order of all stored messages (for tests, debugging
    /// and audits).
    pub fn order(&self) -> Vec<Key> {
        linearize(&self.log).0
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
    let parents = |e: &Envelope| -> Vec<Key> {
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
    };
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
        let mut clock: Clock = BTreeMap::new();
        for p in parents(e) {
            for (a, n) in &clocks[&p] {
                let c = clock.entry(*a).or_insert(0);
                *c = (*c).max(*n);
            }
        }
        clock.insert(e.author, e.seq);
        clocks.insert(k, clock);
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

/// Builds the state from the log. Removals found during a pass can void
/// messages that came earlier in the order (a removed member's racing
/// messages), so the replay repeats until the set of cut-offs is stable. To
/// always finish, after a few rounds it keeps every cut-off ever found.
fn replay(
    group: GroupId,
    log: &BTreeMap<PublicKey, BTreeMap<u64, Envelope>>,
    checked: &BTreeMap<Key, Checked>,
) -> State {
    const ROUNDS: usize = 8;
    let (order, clocks) = linearize(log);
    let entry = |k: &Key| &log[&k.0][&k.1];
    // Embedded records were checked once, when each entry was stored; the
    // passes below and the policies only ever see valid ones.
    let mut embedded: BTreeMap<Key, &Embedded> = BTreeMap::new();
    let mut record_error: BTreeMap<Key, Reject> = BTreeMap::new();
    let mut revs: Vec<(Key, &GroupRevocation)> = Vec::new();
    for k in &order {
        match (&checked[k], &entry(k).body) {
            (Checked::Carries(c), _) => {
                embedded.insert(*k, c);
            }
            (Checked::Bad(r), _) => {
                record_error.insert(*k, r.clone());
            }
            (Checked::Ok, Body::Revoke(r)) => revs.push((*k, r)),
            (Checked::Ok, _) => {}
        }
    }
    let last_seqs: BTreeMap<PublicKey, u64> = log
        .iter()
        .map(|(a, m)| (*a, m.keys().next_back().copied().unwrap_or(0)))
        .collect();
    let all_guardians: Vec<GuardianCert> = embedded
        .values()
        .flat_map(|e| e.guardians.iter().cloned())
        .collect();
    let ctx = Replay {
        group,
        order: &order,
        clocks: &clocks,
        entry: &entry,
        revs: &revs,
        all_guardians: &all_guardians,
        embedded: &embedded,
        record_error: &record_error,
        last_seqs: &last_seqs,
    };
    let mut cutoffs: BTreeSet<Cutoff> = BTreeSet::new();
    let mut seen: BTreeSet<Cutoff> = BTreeSet::new();
    for _ in 0..ROUNDS {
        let (state, found) = ctx.pass(&cutoffs);
        if found == cutoffs {
            return State {
                clocks: clocks.clone(),
                ..state
            };
        }
        seen.extend(found.iter().cloned());
        cutoffs = found;
    }
    State {
        clocks: clocks.clone(),
        ..ctx.pass(&seen).0
    }
}

struct Replay<'a, F: Fn(&Key) -> &'a Envelope> {
    group: GroupId,
    order: &'a [Key],
    clocks: &'a BTreeMap<Key, Clock>,
    entry: &'a F,
    /// Revocations whose own signatures are valid, in order.
    revs: &'a [(Key, &'a GroupRevocation)],
    /// Valid guardian links from anywhere in the log.
    all_guardians: &'a [GuardianCert],
    /// The valid records carried by each `Create` / `Add`.
    embedded: &'a BTreeMap<Key, &'a Embedded>,
    /// Votes and revocations whose embedded record is invalid.
    record_error: &'a BTreeMap<Key, Reject>,
    /// Highest stored `seq` per author.
    last_seqs: &'a BTreeMap<PublicKey, u64>,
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
            ..
        }
        | Body::Add {
            certs,
            guardians,
            approvals,
            ..
        } => Checked::Carries(Embedded {
            certs: certs.iter().filter(|c| c.verify()).cloned().collect(),
            guardians: guardians.iter().filter(|g| g.verify()).cloned().collect(),
            approvals: approvals.iter().filter(|a| a.verify()).cloned().collect(),
        }),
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
        Body::Text(_) | Body::Leave | Body::Seen => Checked::Ok,
    }
}

/// The valid records a `Create` or `Add` carries.
#[derive(Clone)]
struct Embedded {
    certs: Vec<MetCert>,
    guardians: Vec<GuardianCert>,
    approvals: Vec<Approval>,
}

/// What a pass accumulates while walking the order.
#[derive(Default)]
struct Pools {
    certs: Vec<MetCert>,
    guardians: Vec<GuardianCert>,
    approvals: Vec<Approval>,
    votes: Vec<RemovalVote>,
}

impl<'a, F: Fn(&Key) -> &'a Envelope> Replay<'a, F> {
    fn pass(&self, cutoffs: &BTreeSet<Cutoff>) -> (State, BTreeSet<Cutoff>) {
        let mut st = State::default();
        let mut pools = Pools::default();
        let mut found: BTreeSet<Cutoff> = BTreeSet::new();
        for k in self.order {
            let e = (self.entry)(k);
            let outcome = match self.cut_off(cutoffs, e, *k) {
                Some(r) => Outcome::Void(r),
                None => match self.apply(&mut st, &mut pools, &mut found, e, *k) {
                    Ok(()) => Outcome::Applied,
                    Err(r) => Outcome::Void(r),
                },
            };
            st.outcomes.insert(*k, outcome);
        }
        (st, found)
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
    fn check_policies(
        &self,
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
        let ctx = Context {
            certs: &certs,
            guardians: &guardians,
            approvals: &approvals,
            unfriends: &unfriends,
            approval_revocations: &approval_revocations,
            guardianship_ends: &guardianship_ends,
            all_guardians: self.all_guardians,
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
                // Only effects; a non-guardian's record has none.
                let _ = self.revoke(st, found, *rk, r);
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
            let carried = self.embedded[&k];
            let excused = self.check_policies(pools, carried, &[], members, k, e.sent_at)?;
            st.name = Some(name.clone());
            for m in members {
                st.members.insert(*m, Status::Active);
            }
            self.apply_excused(st, found, &excused);
            extend_pools(pools, carried);
            return Ok(());
        }
        if matches!(e.body, Body::Create { .. }) {
            return Err(Reject::BadCreate);
        }
        if let Some(r) = self.record_error.get(&k) {
            return Err(r.clone());
        }
        match st.members.get(&e.author) {
            Some(Status::Active) => {}
            Some(_) => {
                return Err(Reject::Removed {
                    author: e.author,
                    seq: e.seq,
                })
            }
            None => return Err(Reject::NotMember(e.author)),
        }

        match &e.body {
            Body::Create { .. } => unreachable!("handled above"),
            Body::Text(_) | Body::Seen => Ok(()),
            Body::Add { member, .. } => {
                if st.members.get(member) == Some(&Status::Active) {
                    return Err(Reject::AlreadyMember(*member));
                }
                let existing = active(st);
                let carried = self.embedded[&k];
                let excused =
                    self.check_policies(pools, carried, &existing, &[*member], k, e.sent_at)?;
                st.members.insert(*member, Status::Active);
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
        }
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
        if st.members.get(&v.target) != Some(&Status::Active) {
            return Err(Reject::NotMember(v.target));
        }
        pools.votes.push(v.clone());
        // More than half of the *other* active members, with votes still
        // live at the time of this vote.
        let others: Vec<PublicKey> = active(st).into_iter().filter(|m| *m != v.target).collect();
        let voters: BTreeSet<PublicKey> = pools
            .votes
            .iter()
            .filter(|x| {
                x.target == v.target && others.contains(&x.voter) && x.is_live_at(v.created_at)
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
        let is_active = |st: &State, p: &PublicKey| st.members.get(p) == Some(&Status::Active);
        let guardian = |parent: PublicKey, child: PublicKey| {
            self.all_guardians
                .iter()
                .any(|g| g.body.parent == parent && g.body.child == child)
        };
        match r {
            GroupRevocation::Contact(c) => {
                // ADR 0005: the unfriender leaves groups they share.
                if is_active(st, &c.by) && is_active(st, &c.other) {
                    self.take_out(st, found, c.by, Status::Left, k);
                }
                Ok(())
            }
            GroupRevocation::Approval(a) => {
                if !guardian(a.parent, a.child) {
                    return Err(Reject::NotGuardian);
                }
                // ADR 0009: the child leaves groups containing that contact.
                if is_active(st, &a.child) && is_active(st, &a.contact) {
                    self.take_out(st, found, a.child, Status::Left, k);
                }
                Ok(())
            }
            GroupRevocation::GuardianshipEnd(g) => {
                if !guardian(g.parent, g.child) {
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

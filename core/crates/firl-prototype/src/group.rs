//! One phone's copy of one group chat (a "replica").
//!
//! The rules live in `firl-rules` ([`firl_rules::Group`]): every phone checks
//! every message for itself and derives the same membership from the same
//! log (ADR 0022). This wrapper adds what an app does on top: building and
//! signing new messages, and checking them locally first, so a rule-breaking
//! message is never sent.

use crate::guardian::{Approval, GuardianCert};
use crate::identity::{Identity, PublicId};
use crate::message::{Body, Envelope, GroupId};
use crate::metcert::MetCert;
use crate::sync::VersionVector;
use firl_ports::SignError;
use firl_protocol::records::{CarriedMove, RecordError, RecoveryCert};
use firl_protocol::{FrameError, VersionError};
pub use firl_rules::{Outcome, Status};

/// Why a message was refused, or why it has no effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reject {
    WrongGroup,
    BadSignature,
    /// The author signed two different messages with the same number.
    Equivocation {
        author: PublicId,
        seq: u64,
    },
    /// The "everyone has met everyone" rule is broken by this pair.
    HaveNotMet(PublicId, PublicId),
    /// `child` is supervised and no parent has approved `contact`.
    NotApprovedByParent {
        child: PublicId,
        contact: PublicId,
    },
    /// `Create` doesn't match the group id, or is malformed.
    BadCreate,
    AlreadyMember(PublicId),
    NotMember(PublicId),
    /// Message from a member who left or was removed, after their cut-off.
    Removed {
        author: PublicId,
        seq: u64,
    },
    /// `deps` names the author.
    BadDeps,
    /// An embedded vote or revocation failed its own check.
    BadRecord(RecordError),
    /// An embedded record signed by someone other than the poster, or for
    /// another group.
    WrongRecord,
    /// A parent-only record from someone who isn't the child's guardian.
    NotGuardian,
    /// The key already moved or was revoked.
    KeyChanged(PublicId),
    /// The key change's authority has no power over that key here.
    NoAuthority,
    /// A friends-signed change posted before its 48-hour wait ended.
    NotYetEffective,
    /// The old key cancelled this friends-signed change.
    Cancelled,
    /// Dated before something it had seen, or carries a vote dated after
    /// itself (ADR 0027).
    Backdated,
    /// A recovery cert no newer than the group's (ADR 0063).
    StaleRecoveryCert,
    /// A words move waits for its `WordsApply` (ADR 0069, K220).
    AwaitingApply,
    /// A `WordsApply` has no qualifying sighting from another member.
    NoWitness,
    /// A words entry names no stored words move in its causal past.
    WordsMoveMissing,
    /// Our own device refused to sign the message (nothing was sent).
    SigningFailed(SignError),
    /// Written under a protocol version this phone can't handle.
    UnsupportedVersion(VersionError),
    /// The bytes received weren't a valid record (`firl_protocol::from_frame`).
    Malformed(FrameError),
}

impl From<firl_rules::Reject> for Reject {
    fn from(r: firl_rules::Reject) -> Self {
        use firl_rules::Reject as R;
        match r {
            R::WrongGroup => Reject::WrongGroup,
            R::BadSignature => Reject::BadSignature,
            R::UnsupportedVersion(v) => Reject::UnsupportedVersion(v),
            R::Equivocation { author, seq } => Reject::Equivocation { author, seq },
            R::BadDeps => Reject::BadDeps,
            R::HaveNotMet(a, b) => Reject::HaveNotMet(a, b),
            R::NotApprovedByParent { child, contact } => {
                Reject::NotApprovedByParent { child, contact }
            }
            R::BadCreate => Reject::BadCreate,
            R::AlreadyMember(m) => Reject::AlreadyMember(m),
            R::NotMember(m) => Reject::NotMember(m),
            R::Removed { author, seq } => Reject::Removed { author, seq },
            R::BadRecord(e) => Reject::BadRecord(e),
            R::WrongRecord => Reject::WrongRecord,
            R::NotGuardian => Reject::NotGuardian,
            R::KeyChanged(k) => Reject::KeyChanged(k),
            R::NoAuthority => Reject::NoAuthority,
            R::NotYetEffective => Reject::NotYetEffective,
            R::Cancelled => Reject::Cancelled,
            R::Backdated => Reject::Backdated,
            R::StaleRecoveryCert => Reject::StaleRecoveryCert,
            R::AwaitingApply => Reject::AwaitingApply,
            R::NoWitness => Reject::NoWitness,
            R::WordsMoveMissing => Reject::WordsMoveMissing,
        }
    }
}

/// What a phone hands over so others can check a group's rules: MetCerts,
/// guardian links, parent approvals and recovery certs.
#[derive(Clone, Debug, Default)]
pub struct Proofs {
    pub certs: Vec<MetCert>,
    pub guardians: Vec<GuardianCert>,
    pub approvals: Vec<Approval>,
    pub recovery: Vec<RecoveryCert>,
    /// Members' earlier key changes, carried so their old MetCerts count
    /// (K15, ADR 0031).
    pub moves: Vec<CarriedMove>,
}

/// Where each key moved to according to `moves` (followed to the end).
fn moved(moves: &[CarriedMove], mut k: PublicId) -> PublicId {
    for _ in 0..=moves.len() {
        match moves.iter().find(|m| m.rotation.body.old == k) {
            Some(m) => k = m.rotation.body.new,
            None => break,
        }
    }
    k
}

/// One phone's copy of a group.
#[derive(Clone)]
pub struct Replica {
    pub group: GroupId,
    inner: firl_rules::Group,
}

impl Replica {
    /// An empty copy of a group, filled by receiving its messages.
    pub fn new(group: GroupId) -> Self {
        Replica {
            group,
            inner: firl_rules::Group::new(group),
        }
    }

    /// The rules engine underneath (for queries such as outcomes and order).
    pub fn rules(&self) -> &firl_rules::Group {
        &self.inner
    }

    /// The rules engine underneath, to insert received messages through
    /// the engine's sync helpers (e.g. a refusal's proof, K5).
    pub fn rules_mut(&mut self) -> &mut firl_rules::Group {
        &mut self.inner
    }

    /// Starts a new group. Fails unless every pair of `members` has met (and
    /// supervised children's parents approved everyone).
    /// `members` should include the founder.
    pub fn create(
        founder: &Identity,
        name: &str,
        mut members: Vec<PublicId>,
        proofs: Proofs,
        now: u64,
    ) -> Result<Replica, Reject> {
        if !members.contains(&founder.id()) {
            members.push(founder.id());
        }
        members.sort();
        members.dedup();
        // Records made with a key that moved count for the new key, if the
        // move is carried (K15).
        let moves: Vec<CarriedMove> = proofs
            .moves
            .into_iter()
            .filter(|m| members.contains(&m.rotation.body.new))
            .collect();
        let same = |k: PublicId| moved(&moves, k);
        let certs = relevant_certs(&members, proofs.certs, same);
        let (guardians, approvals) =
            relevant_supervision(&members, proofs.guardians, proofs.approvals, same);
        let recovery = relevant_recovery(&members, proofs.recovery);
        let salt: [u8; 16] = crate::identity::random_bytes();
        let group = GroupId::derive(founder.id(), &salt, name);
        let env = founder
            .envelope(
                group,
                1,
                Default::default(),
                now,
                Body::Create {
                    name: name.to_string(),
                    salt,
                    members,
                    certs,
                    guardians,
                    approvals,
                    recovery,
                    moves,
                },
            )
            .map_err(Reject::SigningFailed)?;
        let mut replica = Replica::new(group);
        replica.insert(env)?;
        Ok(replica)
    }

    pub fn name(&self) -> Option<&str> {
        self.inner.name()
    }

    /// Signs `body` as `me`'s next message with the right number and
    /// dependencies, **without** checking the rules: what a modified app
    /// would send. Honest code uses [`compose`](Self::compose).
    pub fn forge(&self, me: &Identity, now: u64, body: Body) -> Result<Envelope, SignError> {
        let seq = self.last_seq(me.id()) + 1;
        let mut deps = self.inner.version_vector();
        deps.remove(&me.id());
        me.envelope(self.group, seq, deps, now, body)
    }

    /// Writes a new message as `me`, checks it against the rules on a copy
    /// first (so a message that would be void is never sent), applies it and
    /// returns it so it can be sent to others.
    pub fn compose(&mut self, me: &Identity, now: u64, body: Body) -> Result<Envelope, Reject> {
        if !self.is_active(me.id()) {
            return Err(Reject::NotMember(me.id()));
        }
        // A phone whose clock is behind what it has seen uses the latest
        // time seen instead, so its message isn't void (ADR 0027).
        let now = now.max(self.inner.latest_time());
        let env = self.forge(me, now, body).map_err(Reject::SigningFailed)?;
        let mut trial = self.inner.clone();
        // A words move is kept with no effect until its `WordsApply` (ADR
        // 0069, K220): posting it is fine, so only other refusals stop it.
        match trial.insert(env.clone()) {
            Ok(()) | Err(firl_rules::Reject::AwaitingApply) => {}
            Err(e) => return Err(e.into()),
        }
        self.inner = trial;
        Ok(env)
    }

    /// Proposes adding `member`, who supplies their MetCerts (and, if
    /// relevant, guardian links and parent approvals). Checked locally first,
    /// so you find out right away if a rule would be broken.
    pub fn add(
        &mut self,
        me: &Identity,
        now: u64,
        member: PublicId,
        proofs: Proofs,
    ) -> Result<Envelope, Reject> {
        if self.is_active(member) {
            return Err(Reject::AlreadyMember(member));
        }
        let mut everyone = self.active_members();
        everyone.push(member);
        // Records made with a key that has since moved count for the new
        // key: moves the group knows, and the newcomer's carried ones (K15).
        let moves: Vec<CarriedMove> = proofs
            .moves
            .into_iter()
            .filter(|m| m.rotation.body.new == member)
            .collect();
        let cur = |k: PublicId| self.inner.current_key(moved(&moves, k));
        let certs = relevant_certs(&everyone, proofs.certs, cur)
            .into_iter()
            .filter(|c| cur(c.body.a) == member || cur(c.body.b) == member)
            .collect();
        let (guardians, approvals) =
            relevant_supervision(&everyone, proofs.guardians, proofs.approvals, cur);
        let recovery = relevant_recovery(&[member], proofs.recovery);
        self.compose(
            me,
            now,
            Body::Add {
                member,
                certs,
                guardians,
                approvals,
                recovery,
                moves,
            },
        )
    }

    /// Receives a message (from sync, Bluetooth, anywhere).
    ///
    /// `Ok(())`: applied, or waiting for something it depends on.
    /// `Err(reason)`: refused (not stored), or stored but void; use
    /// [`has`](Self::has) to tell which.
    pub fn insert(&mut self, env: Envelope) -> Result<(), Reject> {
        self.inner.insert(env).map_err(Reject::from)
    }

    // ---------- queries ----------

    pub fn is_active(&self, id: PublicId) -> bool {
        self.inner.is_active(id)
    }

    pub fn status(&self, id: PublicId) -> Option<Status> {
        self.inner.status(id)
    }

    pub fn active_members(&self) -> Vec<PublicId> {
        self.inner.active_members()
    }

    /// Is this message stored (applied or void)?
    pub fn has(&self, author: PublicId, seq: u64) -> bool {
        self.inner.has(author, seq)
    }

    pub fn outcome(&self, author: PublicId, seq: u64) -> Option<&Outcome> {
        self.inner.outcome(author, seq)
    }

    /// Highest message number stored from `author` (0 if none).
    pub fn last_seq(&self, author: PublicId) -> u64 {
        self.inner.last_seq(author)
    }

    /// "What I have": the highest number from each author.
    pub fn version_vector(&self) -> VersionVector {
        VersionVector(self.inner.version_vector())
    }

    /// Messages `from..=to` by `author` (stored ones).
    pub fn range(&self, author: PublicId, from: u64, to: u64) -> Vec<Envelope> {
        self.inner.range(author, from, to)
    }

    /// Applied chat texts as (author, seq, text), sorted by author then number.
    pub fn chats(&self) -> Vec<(PublicId, u64, &firl_protocol::records::Sealed)> {
        self.inner.chats()
    }

    /// Should `me` post a `Seen` to acknowledge a membership change?
    pub fn needs_ack(&self, me: PublicId) -> bool {
        self.is_active(me) && self.inner.needs_ack(me)
    }

    /// The key `id` uses now in this group (after any moves).
    pub fn current_key(&self, id: PublicId) -> PublicId {
        self.inner.current_key(id)
    }

    /// Is this revocation already in the group's log?
    pub fn has_revocation(&self, r: &firl_protocol::records::GroupRevocation) -> bool {
        self.inner.has_revocation(r)
    }

    pub fn pending_count(&self) -> usize {
        self.inner.pending_count()
    }
}

/// Keeps only valid guardian links and approvals that concern `members`.
fn relevant_supervision(
    members: &[PublicId],
    guardians: Vec<GuardianCert>,
    approvals: Vec<Approval>,
    cur: impl Fn(PublicId) -> PublicId,
) -> (Vec<GuardianCert>, Vec<Approval>) {
    let mut g: Vec<GuardianCert> = Vec::new();
    for x in guardians {
        let inside = members.contains(&cur(x.body.child));
        if inside && x.verify() && !g.iter().any(|o| o.body == x.body) {
            g.push(x);
        }
    }
    let mut a: Vec<Approval> = Vec::new();
    for x in approvals {
        let inside = members.contains(&cur(x.child)) && members.contains(&cur(x.contact));
        let dup = a.iter().any(|o| o.sig == x.sig);
        if inside && !dup && x.verify() {
            a.push(x);
        }
    }
    (g, a)
}

/// Keeps only valid certs between pairs of `members` (by current key).
fn relevant_certs(
    members: &[PublicId],
    certs: Vec<MetCert>,
    cur: impl Fn(PublicId) -> PublicId,
) -> Vec<MetCert> {
    let mut out: Vec<MetCert> = Vec::new();
    for c in certs {
        let inside = members.contains(&cur(c.body.a)) && members.contains(&cur(c.body.b));
        let dup = out.iter().any(|o| o.body == c.body);
        if inside && !dup && c.verify() {
            out.push(c);
        }
    }
    out
}

/// One valid recovery cert per member (the first given), only for `members`.
fn relevant_recovery(members: &[PublicId], certs: Vec<RecoveryCert>) -> Vec<RecoveryCert> {
    let mut out: Vec<RecoveryCert> = Vec::new();
    for c in certs {
        let inside = members.contains(&c.body.key);
        let dup = out.iter().any(|o| o.body.key == c.body.key);
        if inside && !dup && c.verify().is_ok() {
            out.push(c);
        }
    }
    out
}

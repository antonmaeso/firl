//! One phone's copy of one group (ported from `firl-prototype`'s `Replica`,
//! K10): building and signing new messages, checked against the rules on a
//! copy first so a rule-breaking message is never sent.

use crate::identity::{random_bytes, Identity};
use firl_protocol::records::{
    Approval, Body, CarriedMove, Envelope, GroupId, GuardianCert, MetCert, ProofSet, RecoveryCert,
};
use firl_rules::{Group, Reject};
use firl_types::PublicKey;

/// Where each key moved to according to `moves` (followed to the end).
fn moved(moves: &[CarriedMove], mut k: PublicKey) -> PublicKey {
    for _ in 0..=moves.len() {
        match moves.iter().find(|m| m.rotation.body.old == k) {
            Some(m) => k = m.rotation.body.new,
            None => break,
        }
    }
    k
}

/// Why a command on a group failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposeError {
    /// The rules refuse it (nothing was sent).
    Rules(Reject),
    /// The device key refused to sign.
    Signing,
}

impl From<Reject> for ComposeError {
    fn from(r: Reject) -> Self {
        ComposeError::Rules(r)
    }
}

/// A new group's first message, checked by the rules. `members` should not
/// include the founder (it is added).
pub fn create(
    founder: &Identity,
    name: &str,
    mut members: Vec<PublicKey>,
    proofs: ProofSet,
    now: u64,
) -> Result<(Group, Envelope), ComposeError> {
    members.push(founder.id());
    members.sort();
    members.dedup();
    let moves: Vec<CarriedMove> = proofs
        .moves
        .into_iter()
        .filter(|m| members.contains(&m.rotation.body.new))
        .collect();
    let same = |k: PublicKey| moved(&moves, k);
    let certs = relevant_certs(&members, proofs.certs, same);
    let (guardians, approvals) =
        relevant_supervision(&members, proofs.guardians, proofs.approvals, same);
    let recovery = relevant_recovery(&members, proofs.recovery);
    let salt: [u8; 16] = random_bytes();
    let id = GroupId::derive(founder.id(), &salt, name);
    let env = founder
        .envelope(
            id,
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
        .map_err(|_| ComposeError::Signing)?;
    let mut group = Group::new(id);
    group.insert(env.clone())?;
    Ok((group, env))
}

/// Writes `body` as `me`'s next message in `group`, numbered after both
/// what the log holds and `own_last` (this phone's durable record of its
/// own last number, K33), checks it on a copy and applies it.
pub fn compose(
    group: &mut Group,
    me: &Identity,
    own_last: u64,
    now: u64,
    body: Body,
) -> Result<Envelope, ComposeError> {
    if !group.is_active(me.id()) {
        return Err(Reject::NotMember(me.id()).into());
    }
    // A clock behind what was seen uses the latest time seen (ADR 0027).
    let now = now.max(group.latest_time());
    let seq = group.last_seq(me.id()).max(own_last) + 1;
    let mut deps = group.version_vector();
    deps.remove(&me.id());
    let env = me
        .envelope(group.id(), seq, deps, now, body)
        .map_err(|_| ComposeError::Signing)?;
    let mut trial = group.clone();
    // A words move is kept with no effect until its `WordsApply` (ADR 0069,
    // K220): posting it is fine, so only other refusals stop it.
    match trial.insert(env.clone()) {
        Ok(()) | Err(Reject::AwaitingApply) => {}
        Err(e) => return Err(e.into()),
    }
    *group = trial;
    Ok(env)
}

/// The `Add` body for `member`, from the proofs they handed over.
pub fn add_body(group: &Group, member: PublicKey, proofs: ProofSet) -> Result<Body, Reject> {
    if group.is_active(member) {
        return Err(Reject::AlreadyMember(member));
    }
    let mut everyone = group.active_members();
    everyone.push(member);
    let moves: Vec<CarriedMove> = proofs
        .moves
        .into_iter()
        .filter(|m| m.rotation.body.new == member)
        .collect();
    let cur = |k: PublicKey| group.current_key(moved(&moves, k));
    let certs = relevant_certs(&everyone, proofs.certs, cur)
        .into_iter()
        .filter(|c| cur(c.body.a) == member || cur(c.body.b) == member)
        .collect();
    let (guardians, approvals) =
        relevant_supervision(&everyone, proofs.guardians, proofs.approvals, cur);
    let recovery = relevant_recovery(&[member], proofs.recovery);
    Ok(Body::Add {
        member,
        certs,
        guardians,
        approvals,
        recovery,
        moves,
    })
}

fn relevant_supervision(
    members: &[PublicKey],
    guardians: Vec<GuardianCert>,
    approvals: Vec<Approval>,
    cur: impl Fn(PublicKey) -> PublicKey,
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
        if inside && !a.iter().any(|o| o.sig == x.sig) && x.verify() {
            a.push(x);
        }
    }
    (g, a)
}

fn relevant_certs(
    members: &[PublicKey],
    certs: Vec<MetCert>,
    cur: impl Fn(PublicKey) -> PublicKey,
) -> Vec<MetCert> {
    let mut out: Vec<MetCert> = Vec::new();
    for c in certs {
        let inside = members.contains(&cur(c.body.a)) && members.contains(&cur(c.body.b));
        if inside && !out.iter().any(|o| o.body == c.body) && c.verify() {
            out.push(c);
        }
    }
    out
}

fn relevant_recovery(members: &[PublicKey], certs: Vec<RecoveryCert>) -> Vec<RecoveryCert> {
    let mut out: Vec<RecoveryCert> = Vec::new();
    for c in certs {
        let inside = members.contains(&c.body.key);
        if inside && !out.iter().any(|o| o.body.key == c.body.key) && c.verify().is_ok() {
            out.push(c);
        }
    }
    out
}

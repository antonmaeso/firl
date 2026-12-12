//! A pretend world of phones, for tests and demos.
//!
//! Each phone has a name, a speed (how fast it answers, in ms), can be
//! switched on/off, and can be set to drop out mid-sync or to tamper with
//! messages it passes on. `links` can restrict who can reach whom, e.g. to
//! model "only Alice and Bob are in Bluetooth range, no internet".

use crate::group::{Reject, Replica};
use crate::guardian::{Approval, GuardianCert};
use crate::identity::{Identity, PublicId};
use crate::message::{Body, Envelope, GroupId};
use crate::metcert::{Exchange, ExchangeError, MetCert};
use crate::sync::{respond, Fetch, Planner, Request, Response};
use firl_protocol::records::{
    ApprovalRevocation, ContactRevocation, GroupRevocation, GuardianshipEnd, RemovalVote,
};
use firl_protocol::{from_frame, to_frame, ProtocolVersion};
use std::collections::{BTreeSet, HashMap, VecDeque};

pub struct Phone {
    pub name: String,
    pub identity: Identity,
    /// MetCerts from people this phone has met.
    pub contacts: Vec<MetCert>,
    /// Parent/child links this phone is part of.
    pub guardians: Vec<GuardianCert>,
    /// Parent approvals involving this phone (as parent, child or contact).
    pub approvals: Vec<Approval>,
    pub groups: HashMap<GroupId, Replica>,
    pub online: bool,
    /// How long this phone takes to answer, in ms.
    pub latency_ms: u32,
    /// If set, answers this many fetches, then drops out (e.g. walks away).
    pub fetches_before_dropping: Option<usize>,
    /// A malicious phone that edits the text of messages it passes on.
    pub tamper: bool,
    /// When this phone answers a sync, its frames carry a newer protocol
    /// version than everyone else's (a phone that updated first).
    pub newer_protocol: bool,
    /// Revocations this phone holds and posts into its groups wherever they
    /// apply (again after every sync, e.g. when someone is added later).
    pub held: Vec<GroupRevocation>,
}

/// What happened during one sync, in a readable form.
#[derive(Debug, Default)]
pub struct SyncReport {
    /// Phones that answered the ping, fastest first.
    pub responders: Vec<String>,
    /// (phone asked, author, from, to)
    pub fetches: Vec<(String, String, u64, u64)>,
    /// Phones that dropped out mid-sync.
    pub dropped: Vec<String>,
    /// Phones that refused to talk to us (we're not a member).
    pub denied_by: Vec<String>,
    /// Messages refused: (from phone, author, seq, reason)
    pub rejected: Vec<(String, String, u64, Reject)>,
    pub received: usize,
}

pub struct Sim {
    pub phones: Vec<Phone>,
    /// Current time in seconds.
    pub now: u64,
    /// `None`: every online phone can reach every other (internet).
    /// `Some(pairs)`: only these pairs can reach each other (e.g. Bluetooth).
    pub links: Option<BTreeSet<(usize, usize)>>,
}

impl Sim {
    /// Phones named `names`, all online, with latencies 50, 100, 150... ms.
    pub fn new(names: &[&str]) -> Self {
        let phones = names
            .iter()
            .enumerate()
            .map(|(i, n)| Phone {
                name: n.to_string(),
                identity: Identity::generate(),
                contacts: Vec::new(),
                guardians: Vec::new(),
                approvals: Vec::new(),
                groups: HashMap::new(),
                online: true,
                latency_ms: 50 * (i as u32 + 1),
                fetches_before_dropping: None,
                tamper: false,
                newer_protocol: false,
                held: Vec::new(),
            })
            .collect();
        Sim {
            phones,
            now: 1_000_000,
            links: None,
        }
    }

    pub fn idx(&self, name: &str) -> usize {
        self.phones
            .iter()
            .position(|p| p.name == name)
            .unwrap_or_else(|| panic!("no phone {name}"))
    }

    pub fn phone(&mut self, name: &str) -> &mut Phone {
        let i = self.idx(name);
        &mut self.phones[i]
    }

    pub fn id(&self, name: &str) -> PublicId {
        self.phones[self.idx(name)].identity.id()
    }

    pub fn name_of(&self, id: PublicId) -> String {
        self.phones
            .iter()
            .find(|p| p.identity.id() == id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| id.short())
    }

    /// Only these pairs can reach each other from now on.
    pub fn only_links(&mut self, pairs: &[(&str, &str)]) {
        let set = pairs
            .iter()
            .flat_map(|(a, b)| {
                let (a, b) = (self.idx(a), self.idx(b));
                [(a, b), (b, a)]
            })
            .collect();
        self.links = Some(set);
    }

    fn can_reach(&self, a: usize, b: usize) -> bool {
        a != b
            && self.phones[a].online
            && self.phones[b].online
            && self.links.as_ref().is_none_or(|l| l.contains(&(a, b)))
    }

    /// Two people meet: mutual QR scan, then signatures over Bluetooth.
    /// `delay_secs` is the time between showing the codes and signing.
    pub fn meet_with(
        &mut self,
        a: &str,
        b: &str,
        delay_secs: u64,
        ble_rssi: i16,
    ) -> Result<MetCert, ExchangeError> {
        let (ia, ib) = (self.idx(a), self.idx(b));
        let (pa, pb) = (&self.phones[ia].identity, &self.phones[ib].identity);
        let mut ex_a = Exchange::start(pa, self.now);
        let mut ex_b = Exchange::start(pb, self.now);
        let later = self.now + delay_secs;
        ex_a.scan(ex_b.qr().clone(), later)?;
        ex_b.scan(ex_a.qr().clone(), later)?;
        let sig_a = ex_a.sign(pa, later, ble_rssi)?;
        let sig_b = ex_b.sign(pb, later, ble_rssi)?;
        let cert = ex_a.finish(sig_a, sig_b)?;
        let cert_b = ex_b.finish(sig_b, sig_a)?;
        assert_eq!(cert.body, cert_b.body);
        self.phones[ia].contacts.push(cert.clone());
        self.phones[ib].contacts.push(cert_b);
        Ok(cert)
    }

    /// Meet normally: scanned within a few seconds, phones close together.
    pub fn meet(&mut self, a: &str, b: &str) -> MetCert {
        self.meet_with(a, b, 3, -50).expect("meeting works")
    }

    /// Everyone in `names` meets everyone else.
    pub fn all_meet(&mut self, names: &[&str]) {
        for (i, a) in names.iter().enumerate() {
            for b in &names[i + 1..] {
                self.meet(a, b);
            }
        }
    }

    /// `parent` and `child` link their phones in person: the child is now
    /// supervised by the parent.
    pub fn make_guardian(&mut self, parent: &str, child: &str) {
        let (pi, ci) = (self.idx(parent), self.idx(child));
        let cert = crate::guardian::link(
            &self.phones[pi].identity,
            &self.phones[ci].identity,
            self.now,
        )
        .expect("software keys always sign");
        self.phones[pi].guardians.push(cert.clone());
        self.phones[ci].guardians.push(cert);
    }

    /// `parent` approves `contact` for `child`. The approval is shared with
    /// the child and the contact so either can show it later.
    pub fn approve(&mut self, parent: &str, child: &str, contact: &str) {
        let (pi, ci, oi) = (self.idx(parent), self.idx(child), self.idx(contact));
        let a = self.phones[pi]
            .identity
            .approve(self.id(child), self.id(contact), self.now)
            .expect("software keys always sign");
        for i in [pi, ci, oi] {
            self.phones[i].approvals.push(a.clone());
        }
    }

    /// `founder` creates a group with `members`. The members hand over their
    /// MetCerts so the founder can prove everyone has met everyone.
    pub fn create_group(
        &mut self,
        founder: &str,
        name: &str,
        members: &[&str],
    ) -> Result<GroupId, Reject> {
        let ids: Vec<PublicId> = members.iter().map(|m| self.id(m)).collect();
        let certs: Vec<MetCert> = members
            .iter()
            .chain([&founder])
            .flat_map(|m| self.phones[self.idx(m)].contacts.clone())
            .collect();
        let everyone: Vec<usize> = members
            .iter()
            .chain([&founder])
            .map(|m| self.idx(m))
            .collect();
        let guardians = everyone
            .iter()
            .flat_map(|&i| self.phones[i].guardians.clone())
            .collect();
        let approvals = everyone
            .iter()
            .flat_map(|&i| self.phones[i].approvals.clone())
            .collect();
        let fi = self.idx(founder);
        let replica = Replica::create(
            &self.phones[fi].identity,
            name,
            ids,
            certs,
            guardians,
            approvals,
            self.now,
        )?;
        let group = replica.group;
        let create = replica.range(self.id(founder), 1, 1);
        self.phones[fi].groups.insert(group, replica);
        // Members get the Create message (e.g. over Bluetooth, in person).
        for m in members {
            let mi = self.idx(m);
            let mut r = Replica::new(group);
            for env in &create {
                r.insert(env.clone())?;
            }
            self.phones[mi].groups.insert(group, r);
        }
        Ok(group)
    }

    /// `adder` adds `new` to the group. `new` hands over their MetCerts and
    /// receives a copy of the adder's group history.
    pub fn add_member(&mut self, adder: &str, new: &str, group: GroupId) -> Result<(), Reject> {
        let (ai, ni) = (self.idx(adder), self.idx(new));
        let now = self.now;
        let new_id = self.phones[ni].identity.id();
        let certs = self.phones[ni].contacts.clone();
        let guardians = self.phones[ni].guardians.clone();
        // Approvals held by the newcomer and the adder (e.g. a child's parent
        // approved the newcomer, or approved the adder).
        let mut approvals = self.phones[ni].approvals.clone();
        approvals.extend(self.phones[ai].approvals.clone());
        let identity = self.phones[ai].identity.clone();
        let replica = self.phones[ai]
            .groups
            .get_mut(&group)
            .expect("adder in group");
        replica.add(&identity, now, new_id, certs, guardians, approvals)?;
        let history: Vec<_> = replica
            .version_vector()
            .0
            .iter()
            .flat_map(|(a, n)| replica.range(*a, 1, *n))
            .collect();
        let mut r = Replica::new(group);
        for env in history {
            // Void messages are part of the history too; only their effect is nil.
            let _ = r.insert(env);
        }
        self.phones[ni].groups.insert(group, r);
        self.ack(new, group);
        Ok(())
    }

    /// `who` posts a message. It only exists on their phone until others sync.
    pub fn send(&mut self, who: &str, group: GroupId, text: &str) {
        self.compose(who, group, Body::Text(text.to_string()))
            .expect("send works");
    }

    pub fn compose(&mut self, who: &str, group: GroupId, body: Body) -> Result<(), Reject> {
        let i = self.idx(who);
        let identity = self.phones[i].identity.clone();
        let now = self.now;
        self.phones[i]
            .groups
            .get_mut(&group)
            .expect("in group")
            .compose(&identity, now, body)?;
        Ok(())
    }

    /// What an honest phone does after receiving a membership change it
    /// hadn't acknowledged: posts a content-free `Seen`, so the change can
    /// become final (ADR 0022).
    pub fn ack(&mut self, who: &str, group: GroupId) {
        let me = self.id(who);
        let wi = self.idx(who);
        if self.phones[wi]
            .groups
            .get(&group)
            .is_some_and(|r| r.needs_ack(me))
        {
            let _ = self.compose(who, group, Body::Seen);
        }
    }

    /// `who` leaves `group`.
    pub fn leave(&mut self, who: &str, group: GroupId) -> Result<(), Reject> {
        self.compose(who, group, Body::Leave)
    }

    /// `voter` votes to remove `target` from `group` (ADR 0010).
    pub fn vote(&mut self, voter: &str, target: &str, group: GroupId) -> Result<(), Reject> {
        let (vi, target) = (self.idx(voter), self.id(target));
        let now = self.now;
        let vote = RemovalVote::sign(group, self.id(voter), target, now, |b| {
            self.phones[vi].identity.sign(b)
        })
        .map_err(Reject::SigningFailed)?;
        self.compose(voter, group, Body::Vote(vote))
    }

    /// `by` unfriends `other` (ADR 0005). `by`'s phone posts the unfriend
    /// into every group they share, where it takes effect (`by` leaves). It
    /// isn't posted anywhere else: other groups don't need to know.
    pub fn unfriend(&mut self, by: &str, other: &str) -> ContactRevocation {
        let bi = self.idx(by);
        let r = self.phones[bi]
            .identity
            .unfriend(self.id(other), self.now)
            .expect("software keys always sign");
        self.phones[bi]
            .held
            .push(GroupRevocation::Contact(r.clone()));
        self.post_held(by);
        r
    }

    /// `parent` withdraws approval of `contact` for `child` (ADR 0009). The
    /// record reaches the child and the contact, whose phones post it into
    /// the groups they're in.
    pub fn revoke_approval(
        &mut self,
        parent: &str,
        child: &str,
        contact: &str,
    ) -> ApprovalRevocation {
        let pi = self.idx(parent);
        let (c, k, now) = (self.id(child), self.id(contact), self.now);
        let r = ApprovalRevocation::sign(self.id(parent), c, k, now, |b| {
            self.phones[pi].identity.sign(b)
        })
        .expect("software keys always sign");
        for who in [child, contact] {
            let wi = self.idx(who);
            self.phones[wi]
                .held
                .push(GroupRevocation::Approval(r.clone()));
            self.post_held(who);
        }
        r
    }

    /// `parent` ends supervision of `child`; the child's phone posts it.
    pub fn end_guardianship(&mut self, parent: &str, child: &str) -> GuardianshipEnd {
        let pi = self.idx(parent);
        let (c, now) = (self.id(child), self.now);
        let r = GuardianshipEnd::sign(self.id(parent), c, now, |b| {
            self.phones[pi].identity.sign(b)
        })
        .expect("software keys always sign");
        let ci = self.idx(child);
        self.phones[ci]
            .held
            .push(GroupRevocation::GuardianshipEnd(r.clone()));
        self.post_held(child);
        r
    }

    /// Posts each revocation `who` holds into each of their groups where it
    /// applies and isn't stored yet:
    /// - an unfriend only where both people are active (it's private;
    ///   anywhere else it would tell people who aren't involved);
    /// - an approval revocation in every group the child is in, so that a
    ///   racing add of that contact is void ("revocations win");
    /// - a guardianship end in every group the child is in.
    pub fn post_held(&mut self, who: &str) {
        let wi = self.idx(who);
        let me = self.id(who);
        let held = self.phones[wi].held.clone();
        let mut groups: Vec<GroupId> = self.phones[wi].groups.keys().copied().collect();
        groups.sort();
        for r in held {
            let needs: Vec<PublicId> = match &r {
                GroupRevocation::Contact(c) => vec![c.by, c.other],
                GroupRevocation::Approval(a) => vec![a.child],
                GroupRevocation::GuardianshipEnd(e) => vec![e.child],
            };
            for g in &groups {
                let rep = &self.phones[wi].groups[g];
                let applies = rep.is_active(me) && needs.iter().all(|p| rep.is_active(*p));
                if applies && !rep.has_revocation(&r) {
                    // Can fail only if `who` just left this group; then skip.
                    let _ = self.compose(who, *g, Body::Revoke(r.clone()));
                }
            }
        }
    }

    /// `who` syncs `group` with every phone it can reach.
    pub fn sync(&mut self, who: &str, group: GroupId) -> SyncReport {
        let me = self.idx(who);
        let my_id = self.phones[me].identity.id();
        let mut report = SyncReport::default();

        // 1. Ping everyone reachable who has this group. Replies come back
        //    fastest first.
        let mut peers: Vec<usize> = (0..self.phones.len())
            .filter(|&p| self.can_reach(me, p) && self.phones[p].groups.contains_key(&group))
            .collect();
        peers.sort_by_key(|&p| (self.phones[p].latency_ms, p));

        let mut planner = Planner::new(self.phones[me].groups[&group].version_vector());
        let mut queue: VecDeque<Fetch> = VecDeque::new();
        let mut dropped: BTreeSet<usize> = BTreeSet::new();

        for &p in &peers {
            let resp = respond(&self.phones[p].groups[&group], my_id, &Request::Summary);
            let name = self.phones[p].name.clone();
            match resp {
                Response::Summary(vv) => {
                    report.responders.push(name);
                    // 2. Start fetching from this phone right away.
                    queue.extend(planner.on_summary(self.phones[p].identity.id(), vv));
                    self.run_fetches(
                        me,
                        group,
                        &mut planner,
                        &mut queue,
                        &mut dropped,
                        &mut report,
                    );
                }
                Response::Denied => report.denied_by.push(name),
                Response::Messages(_) => unreachable!(),
            }
        }
        report.dropped = dropped
            .iter()
            .map(|&p| self.phones[p].name.clone())
            .collect();
        // What arrived may make a held revocation apply (e.g. someone this
        // phone unfriended was just added).
        self.post_held(who);
        self.ack(who, group);
        report
    }

    fn run_fetches(
        &mut self,
        me: usize,
        group: GroupId,
        planner: &mut Planner,
        queue: &mut VecDeque<Fetch>,
        dropped: &mut BTreeSet<usize>,
        report: &mut SyncReport,
    ) {
        let my_id = self.phones[me].identity.id();
        while let Some(f) = queue.pop_front() {
            let p = self
                .phones
                .iter()
                .position(|ph| ph.identity.id() == f.peer)
                .unwrap();
            let peer_name = self.phones[p].name.clone();
            report
                .fetches
                .push((peer_name.clone(), self.name_of(f.author), f.from, f.to));

            // Does this phone drop out now?
            let gone = match &mut self.phones[p].fetches_before_dropping {
                Some(0) => true,
                Some(n) => {
                    *n -= 1;
                    false
                }
                None => false,
            };
            if gone {
                self.phones[p].online = false;
                dropped.insert(p);
                queue.extend(planner.on_peer_failed(f.peer));
                continue;
            }

            let req = Request::Fetch {
                author: f.author,
                from: f.from,
                to: f.to,
            };
            let Response::Messages(mut msgs) = respond(&self.phones[p].groups[&group], my_id, &req)
            else {
                queue.extend(planner.on_peer_failed(f.peer));
                continue;
            };
            if self.phones[p].tamper {
                for m in &mut msgs {
                    if let Body::Text(t) = &mut m.body {
                        *t = format!("{t} (edited by {peer_name})");
                    }
                }
            }
            let mut got_all = msgs.len() as u64 == f.to - f.from + 1;
            // Every message crosses the "network" as a protocol frame.
            let mut frames: Vec<Vec<u8>> = msgs.iter().map(to_frame).collect();
            if self.phones[p].newer_protocol {
                // Header version CURRENT + 1 (one varint byte while < 128).
                for fr in &mut frames {
                    fr[0] = ProtocolVersion::CURRENT.0 as u8 + 1;
                }
            }
            for frame in frames {
                let m = match from_frame::<Envelope>(&frame) {
                    Ok(m) => m,
                    Err(e) => {
                        got_all = false;
                        let author = self.name_of(f.author);
                        report
                            .rejected
                            .push((peer_name.clone(), author, 0, Reject::Malformed(e)));
                        continue;
                    }
                };
                let (author, seq) = (m.author, m.seq);
                let replica = self.phones[me].groups.get_mut(&group).unwrap();
                let result = replica.insert(m);
                // Stored (applied, void, or waiting for its dependencies):
                // void messages are part of everyone's log too.
                let stored = result.is_ok() || replica.has(author, seq);
                match result {
                    _ if stored => {
                        planner.on_received(author, seq);
                        report.received += 1;
                    }
                    Ok(()) => unreachable!("Ok means stored or pending"),
                    Err(reason) => {
                        got_all = false;
                        report.rejected.push((
                            peer_name.clone(),
                            self.name_of(author),
                            seq,
                            reason,
                        ));
                    }
                }
            }
            if !got_all {
                // Sent less than asked, or sent bad data: ask someone else.
                queue.extend(planner.on_peer_failed(f.peer));
            }
        }
    }

    /// Chat texts on `who`'s phone as "Author#seq: text", sorted.
    pub fn texts(&self, who: &str, group: GroupId) -> Vec<String> {
        let replica = &self.phones[self.idx(who)].groups[&group];
        let mut out: Vec<String> = replica
            .texts()
            .into_iter()
            .map(|(a, s, t)| format!("{}#{}: {}", self.name_of(a), s, t))
            .collect();
        out.sort();
        out
    }
}

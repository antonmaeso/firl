//! A pretend world of phones, for tests and demos.
//!
//! Each phone has a name, a speed (how fast it answers, in ms), can be
//! switched on/off, and can be set to drop out mid-sync or to tamper with
//! messages it passes on. `links` can restrict who can reach whom, e.g. to
//! model "only Alice and Bob are in Bluetooth range, no internet".

use crate::group::{Proofs, Reject, Replica, Status};
use crate::guardian::{Approval, GuardianCert};
use crate::identity::{Identity, PublicId};
use crate::message::{Body, Envelope, GroupId};
use crate::metcert::{Exchange, ExchangeError, MetCert};
use crate::seed::{random_bytes, Stream};
use crate::sync::{
    admit, learn_exit, open_reply, respond, seal_reply, Fetch, Planner, Refused, ReplyError,
    Request, Response,
};
use firl_crypto::recovery::{RecoveryError, RecoverySecret};
use firl_engine::sessions::{Received, Sessions};
use firl_ports::Store;
use firl_protocol::records::{
    ApprovalRevocation, Authority, CarriedMove, ContactRevocation, DeviceKeys, Direct,
    GroupRevocation, GuardianshipEnd, KeyChange, KeyChangeCancel, KeyRevocation, KeyRotation,
    RecoveryBody, RecoveryCert, RemovalVote, RevocationBody, RotationBody, Sealed,
    SOCIAL_RECOVERY_DELAY_SECS,
};
use firl_protocol::{from_frame, to_frame, ProtocolVersion};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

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
    /// If set, this phone's app is killed after receiving this many
    /// fetches of its own sync, and restarts from its store (roadmap 1.9).
    pub reboot_after_fetches: Option<usize>,
    /// A malicious phone that edits the text of messages it passes on.
    pub tamper: bool,
    /// When this phone answers a sync, its frames carry a newer protocol
    /// version than everyone else's (a phone that updated first).
    pub newer_protocol: bool,
    /// Revocations this phone holds and posts into its groups wherever they
    /// apply (again after every sync, e.g. when someone is added later).
    pub held: Vec<GroupRevocation>,
    /// This phone's own recovery cert (its recovery key; ADR 0023).
    pub recovery_cert: Option<RecoveryCert>,
    /// Recovery certs of the people this phone has met.
    pub contact_recovery: Vec<RecoveryCert>,
    /// Key changes this phone holds and posts into groups where they apply.
    pub moves: Vec<KeyChange>,
    /// This phone's own earlier key changes (its old keys' moves to it),
    /// carried into new groups it joins so its old MetCerts count (K15).
    pub own_moves: Vec<CarriedMove>,
    /// Encryption state: Olm and Megolm sessions (ADR 0024).
    pub crypto: Sessions,
    /// This phone's signed encryption keys, handed over at meetings.
    pub device_keys: DeviceKeys,
    /// Where the phone keeps its state across restarts (roadmap 1.7). The
    /// simulator saves after every change.
    pub store: Option<Box<dyn Store>>,
    /// How far this phone's clock is from the world's (`Sim::now`), in
    /// seconds: negative when it's behind. Used for what it writes and to
    /// judge how far ahead received messages are dated (K29).
    pub clock_offset: i64,
    /// Groups where this phone owes an acknowledgement of a membership
    /// change, and since when (its clock). Cleared by any message it posts
    /// there; a `Seen` goes out once it is owed for `Sim::ack_delay_secs`
    /// (K9). Not saved: a restart starts the wait again.
    pub ack_owed: BTreeMap<GroupId, u64>,
    /// Key for the encryption sessions' saved form (on a real phone, kept
    /// with the database key, wrapped by secure hardware).
    pub pickle_key: [u8; 32],
}

impl Phone {
    fn fresh(name: &str, identity: Identity, latency_ms: u32, now: u64) -> Phone {
        let crypto = Sessions::new(identity.id());
        let device_keys = crypto
            .device_keys(now, |b| identity.sign(b))
            .expect("software keys always sign");
        Phone {
            name: name.to_string(),
            identity,
            contacts: Vec::new(),
            guardians: Vec::new(),
            approvals: Vec::new(),
            groups: HashMap::new(),
            online: true,
            latency_ms,
            fetches_before_dropping: None,
            reboot_after_fetches: None,
            tamper: false,
            newer_protocol: false,
            held: Vec::new(),
            recovery_cert: None,
            contact_recovery: Vec::new(),
            moves: Vec::new(),
            own_moves: Vec::new(),
            crypto,
            device_keys,
            store: None,
            clock_offset: 0,
            ack_owed: BTreeMap::new(),
            pickle_key: random_bytes(),
        }
    }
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
    /// Messages left for a later sync because too many were already
    /// waiting for their dependencies (K4, `firl_engine::sync::admit`).
    pub turned_away: usize,
    /// Messages left for later because they are dated more than
    /// `firl_engine::sync::MAX_AHEAD_SECS` ahead of this phone's clock (K29).
    pub too_early: usize,
    /// A refusal's proof showed this phone it is no longer a member (K5):
    /// the app tells the user.
    pub out: bool,
    /// Phones skipped because there was no pairwise session to seal their
    /// reply with (ADR 0030).
    pub unsealed: Vec<String>,
    /// Requests or replies lost on the way (`Faults::loss_percent`), by the
    /// phone that was asked.
    pub lost: Vec<String>,
    /// This phone's app was killed mid-sync and restarted from its store;
    /// the sync ended there (roadmap 1.9).
    pub rebooted: bool,
    /// Phones that were asked and rebooted mid-sync (they restart from
    /// their store, and this sync asks someone else).
    pub peers_rebooted: Vec<String>,
}

/// Network and device faults the simulator injects, drawn from
/// [`Sim::world`] so a seeded run replays them exactly (roadmap 1.9).
/// Pairwise (Olm) messages aren't lost: the transport retries them (QUIC,
/// Bluetooth acknowledgements), and a sync just fails over to another phone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Faults {
    /// Chance (in %) that a sync request or its reply is lost.
    pub loss_percent: u8,
    /// Up to this many ms added at random to a phone's answer time, so
    /// "fastest first" changes from sync to sync.
    pub jitter_ms: u32,
    /// Chance (in %), per fetch, that the asking phone or the phone asked
    /// is killed and restarts from its store. Only phones with a store
    /// reboot (one without would lose everything, see `Sim::restart`).
    pub reboot_percent: u8,
}

pub struct Sim {
    pub phones: Vec<Phone>,
    /// Current time in seconds.
    pub now: u64,
    /// `None`: every online phone can reach every other (internet).
    /// `Some(pairs)`: only these pairs can reach each other (e.g. Bluetooth).
    pub links: Option<BTreeSet<(usize, usize)>>,
    /// The recovery words each person wrote down at setup (kept off the
    /// phone, so losing the phone doesn't lose them).
    pub paper: HashMap<String, String>,
    /// Pairwise (Olm) messages waiting for their receiver to be reachable,
    /// e.g. session keys for someone who is offline.
    pub mail: Vec<Direct>,
    /// How long an honest phone waits for a chat message to carry its
    /// acknowledgement before posting a separate `Seen` (K9). Default
    /// [`ACK_DELAY_SECS`].
    pub ack_delay_secs: u64,
    /// Every sealed sync reply that crossed the network, as a passing phone
    /// or relay would see it (ADR 0030).
    pub wire: Vec<Direct>,
    /// The seed this world was made from ([`Sim::seeded`]), if any.
    pub seed: Option<u64>,
    /// The simulator's own random choices (which phone, which fault), kept
    /// apart from the stream that makes keys so that the two don't shift
    /// each other.
    pub world: Stream,
    /// Faults to inject (none by default).
    pub faults: Faults,
    /// `Some(part)`: the network is split; phone `i` reaches only phones
    /// with the same `part[i]` ([`Sim::partition`], [`Sim::heal`]).
    pub partition: Option<Vec<usize>>,
    /// Phones that were lost, as a thief now holds them ([`Sim::lose_phone`]):
    /// anything still sent to their keys reaches them, wherever they are.
    pub lost: Vec<Phone>,
    /// Every chat message sent, with who it was sealed for
    /// ([`SealAudit`]), for the property tests (roadmap 1.10).
    pub sealed_log: Vec<SealAudit>,
}

/// A chat message as its sender sealed it, for checking afterwards who can
/// read it (roadmap 1.10: removed or revoked keys never get new keys).
#[derive(Debug, Clone)]
pub struct SealAudit {
    pub group: GroupId,
    pub author: PublicId,
    pub sealed: Sealed,
    /// The other members the sender sealed it for (the active members in its
    /// copy of the group, without itself).
    pub readers: BTreeSet<PublicId>,
    /// Keys the sender's copy knew were no longer members (left, removed,
    /// moved or revoked) when it sealed the message.
    pub barred: BTreeSet<PublicId>,
}

/// How long a phone waits, after receiving a membership change, for one
/// of its own messages to acknowledge it before posting a `Seen` (K9).
pub const ACK_DELAY_SECS: u64 = 60;

impl Sim {
    /// Phones named `names`, all online, with latencies 50, 100, 150... ms.
    pub fn new(names: &[&str]) -> Self {
        let phones = names
            .iter()
            .enumerate()
            .map(|(i, n)| Phone::fresh(n, Identity::generate(), 50 * (i as u32 + 1), 1_000_000))
            .collect();
        let mut sim = Sim {
            phones,
            now: 1_000_000,
            links: None,
            paper: HashMap::new(),
            mail: Vec::new(),
            ack_delay_secs: ACK_DELAY_SECS,
            wire: Vec::new(),
            seed: None,
            world: Stream::new("firl-sim/world", u64::from_le_bytes(random_bytes())),
            faults: Faults::default(),
            partition: None,
            lost: Vec::new(),
            sealed_log: Vec::new(),
        };
        // Everyone sets up a recovery key and writes down the words.
        for i in 0..sim.phones.len() {
            let (cert, words) = setup_recovery(&sim.phones[i].identity, sim.now);
            sim.phones[i].recovery_cert = Some(cert);
            sim.paper.insert(sim.phones[i].name.clone(), words);
        }
        sim
    }

    /// Like [`Sim::new`], but every random value in the run (identity keys,
    /// recovery words, nonces, salts, pickle keys and the simulator's own
    /// choices) comes from `seed`, so the run can be replayed from that one
    /// number. Seeds this thread ([`crate::seed::seed`]).
    pub fn seeded(seed: u64, names: &[&str]) -> Self {
        crate::seed::seed(seed);
        let mut sim = Self::new(names);
        sim.seed = Some(seed);
        sim.world = Stream::new("firl-sim/world", seed);
        sim
    }

    /// Gives `name`'s (still empty) phone another identity, e.g. one whose
    /// signer a test can lock; its encryption keys and recovery are set up
    /// again for that identity.
    pub fn set_identity(&mut self, name: &str, identity: Identity) {
        let i = self.idx(name);
        let p = &self.phones[i];
        self.phones[i] = Phone::fresh(name, identity, p.latency_ms, self.now);
        let (cert, words) = setup_recovery(&self.phones[i].identity, self.now);
        self.phones[i].recovery_cert = Some(cert);
        self.paper.insert(name.to_string(), words);
    }

    /// What phone `i`'s clock says now.
    pub fn clock(&self, i: usize) -> u64 {
        self.now.saturating_add_signed(self.phones[i].clock_offset)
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
            && self
                .partition
                .as_ref()
                .is_none_or(|part| part[a] == part[b])
    }

    /// The network splits into `parts`: phones in different parts can't
    /// reach each other until [`Sim::heal`]. Phones not named form one
    /// more part of their own.
    pub fn partition(&mut self, parts: &[&[&str]]) {
        let mut part = vec![parts.len(); self.phones.len()];
        for (k, names) in parts.iter().enumerate() {
            for n in *names {
                part[self.idx(n)] = k;
            }
        }
        self.partition = Some(part);
    }

    /// The network is whole again.
    pub fn heal(&mut self) {
        self.partition = None;
    }

    /// Draws whether a fault with this chance happens now. Draws nothing
    /// when the chance is 0, so turning one fault on doesn't shift the
    /// others' draws in runs that don't use it.
    fn fault(&mut self, percent: u8) -> bool {
        percent > 0 && self.world.chance(percent)
    }

    /// `i`'s app is killed and restarts from its store, if it has one.
    fn reboot(&mut self, i: usize) -> bool {
        if self.phones[i].store.is_none() {
            return false;
        }
        let name = self.phones[i].name.clone();
        self.restart(&name).expect("own store loads");
        true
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
        // Recovery public keys are exchanged at meetings too (PLAN.md §3.5).
        let (ra, rb) = (
            self.phones[ia].recovery_cert.clone(),
            self.phones[ib].recovery_cert.clone(),
        );
        self.phones[ia].contact_recovery.extend(rb);
        self.phones[ib].contact_recovery.extend(ra);
        // And encryption keys: a pairwise Olm session starts right there.
        self.pair(ia, ib);
        self.persist_all();
        Ok(cert)
    }

    /// `a` and `b` swap signed encryption keys and set up an Olm session
    /// (a's Hello, b's reply).
    fn pair(&mut self, a: usize, b: usize) {
        let (ka, kb) = (
            self.phones[a].device_keys.clone(),
            self.phones[b].device_keys.clone(),
        );
        self.phones[a].crypto.add_peer(kb).expect("signed keys");
        self.phones[b].crypto.add_peer(ka).expect("signed keys");
        let to = self.phones[b].identity.id();
        let hello = self.phones[a].crypto.start(to).expect("keys added");
        self.post_direct(hello);
        // Session keys `a` owed `b` (sessions started without one; K22).
        for share in self.phones[a].crypto.reshare(to) {
            self.post_direct(share);
        }
    }

    /// Sends a pairwise message: delivered now if the receiver is
    /// reachable, otherwise kept in `mail` until it is. Replies (a Hello
    /// back) go the same way.
    fn post_direct(&mut self, d: Direct) {
        let to = self.phones.iter().position(|p| p.identity.id() == d.to);
        let from = self.phones.iter().position(|p| p.identity.id() == d.from);
        match (from, to) {
            (Some(f), Some(t)) if self.can_reach(f, t) => {
                if let Ok(Received::Hello { reply: Some(r) }) = self.phones[t].crypto.receive(&d) {
                    self.post_direct(r);
                    // A new session: keys it was owed go out now (K22).
                    for share in self.phones[t].crypto.reshare(d.from) {
                        self.post_direct(share);
                    }
                }
            }
            (_, Some(_)) => self.mail.push(d),
            // A lost phone's key: the thief holding it gets it (it sends
            // nothing back). Otherwise nobody holds that key: dropped.
            (_, None) => {
                if let Some(thief) = self.lost.iter_mut().find(|p| p.identity.id() == d.to) {
                    let _ = thief.crypto.receive(&d);
                }
            }
        }
    }

    /// Delivers waiting pairwise messages to everyone now reachable.
    pub fn deliver_mail(&mut self) {
        for d in std::mem::take(&mut self.mail) {
            self.post_direct(d);
        }
        self.persist_all();
    }

    /// Gives `who`'s phone a store and saves its state there; from now on
    /// it is saved after every change.
    pub fn attach_store(&mut self, who: &str, store: Box<dyn Store>) {
        let i = self.idx(who);
        self.phones[i].store = Some(store);
        crate::persist::save(&mut self.phones[i]).expect("store works");
    }

    /// Saves every phone that has a store.
    fn persist_all(&mut self) {
        for p in &mut self.phones {
            crate::persist::save(p).expect("store works");
        }
    }

    /// `who`'s app is killed and started again: everything in memory is
    /// gone and the phone loads what its store holds. The identity key
    /// survives (it's in secure hardware), and so do the simulator's knobs.
    pub fn restart(&mut self, who: &str) -> Result<(), crate::persist::LoadError> {
        let i = self.idx(who);
        let old = &mut self.phones[i];
        let mut fresh = Phone::fresh(&old.name, old.identity.clone(), old.latency_ms, self.now);
        fresh.store = old.store.take();
        fresh.pickle_key = old.pickle_key;
        fresh.online = old.online;
        fresh.tamper = old.tamper;
        fresh.newer_protocol = old.newer_protocol;
        fresh.fetches_before_dropping = old.fetches_before_dropping;
        fresh.reboot_after_fetches = old.reboot_after_fetches;
        fresh.clock_offset = old.clock_offset;
        let result = crate::persist::load(&mut fresh);
        self.phones[i] = fresh;
        result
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
        self.persist_all();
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
        self.persist_all();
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
        let recovery = everyone
            .iter()
            .filter_map(|&i| self.phones[i].recovery_cert.clone())
            .collect();
        let moves = everyone
            .iter()
            .flat_map(|&i| self.phones[i].own_moves.clone())
            .collect();
        let fi = self.idx(founder);
        let proofs = Proofs {
            certs,
            guardians,
            approvals,
            recovery,
            moves,
        };
        let replica = Replica::create(&self.phones[fi].identity, name, ids, proofs, self.now)?;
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
        self.persist_all();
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
        let recovery = self.phones[ni].recovery_cert.clone();
        let moves = self.phones[ni].own_moves.clone();
        let identity = self.phones[ai].identity.clone();
        let replica = self.phones[ai]
            .groups
            .get_mut(&group)
            .expect("adder in group");
        let proofs = Proofs {
            certs,
            guardians,
            approvals,
            recovery: recovery.into_iter().collect(),
            moves,
        };
        replica.add(&identity, now, new_id, proofs)?;
        let history: Vec<_> = replica
            .version_vector()
            .0
            .iter()
            .flat_map(|(a, n)| replica.range(*a, 1, *n))
            .collect();
        // A phone that was in the group before (it left, or was removed)
        // keeps its copy and merges the history in: replacing it would
        // forget its own messages, and its next one would reuse a number
        // (found by a random run, roadmap 1.9).
        let r = self.phones[ni]
            .groups
            .entry(group)
            .or_insert_with(|| Replica::new(group));
        for env in history {
            // Void messages are part of the history too; only their effect is nil.
            let _ = r.insert(env);
        }
        self.ack(new, group);
        self.persist_all();
        Ok(())
    }

    /// `who` posts a chat message, encrypted for the group's other active
    /// members (a new Megolm session, with keys sent over Olm, whenever they
    /// changed). It only exists on their phone until others sync. Panics if
    /// the phone can't send (see [`Sim::try_send`]).
    pub fn send(&mut self, who: &str, group: GroupId, text: &str) {
        self.try_send(who, group, text).expect("send works");
    }

    /// Like [`Sim::send`], but returns why the message wasn't sent, e.g.
    /// the sync before sending showed `who` was removed.
    pub fn try_send(&mut self, who: &str, group: GroupId, text: &str) -> Result<(), Reject> {
        // Catch up first, so a removal this phone hasn't heard of yet
        // doesn't get the new key (K21).
        self.sync(who, group);
        let i = self.idx(who);
        let readers = self.phones[i].groups[&group]
            .active_members()
            .into_iter()
            .collect();
        let now = self.clock(i);
        let sealing = self.phones[i]
            .crypto
            .seal(group, &readers, now, text.as_bytes());
        let me = self.phones[i].identity.id();
        let rep = &self.phones[i].groups[&group];
        let barred: BTreeSet<PublicId> = self
            .phones
            .iter()
            .chain(&self.lost)
            .map(|p| p.identity.id())
            .filter(|k| rep.status(*k).is_some_and(|s| s != Status::Active))
            .collect();
        let audit = SealAudit {
            group,
            author: me,
            sealed: sealing.sealed.clone(),
            readers: readers.iter().copied().filter(|k| *k != me).collect(),
            barred,
        };
        self.compose(who, group, Body::Chat(sealing.sealed))?;
        self.sealed_log.push(audit);
        for d in sealing.shares {
            self.post_direct(d);
        }
        self.persist_all();
        Ok(())
    }

    pub fn compose(&mut self, who: &str, group: GroupId, body: Body) -> Result<(), Reject> {
        let i = self.idx(who);
        let identity = self.phones[i].identity.clone();
        let now = self.clock(i);
        self.phones[i]
            .groups
            .get_mut(&group)
            .expect("in group")
            .compose(&identity, now, body)?;
        // It saw everything, so it acknowledges every change too (K9).
        self.phones[i].ack_owed.remove(&group);
        self.persist_all();
        Ok(())
    }

    /// What an honest phone does after receiving a membership change it
    /// hadn't acknowledged: it owes an acknowledgement, so the change can
    /// become final (ADR 0022). Any message it posts after seeing the
    /// change is one, so it waits [`Sim::ack_delay_secs`] for a chat
    /// message to carry it, and only then posts a content-free `Seen` (K9).
    pub fn ack(&mut self, who: &str, group: GroupId) {
        let me = self.id(who);
        let wi = self.idx(who);
        let owed = self.phones[wi]
            .groups
            .get(&group)
            .is_some_and(|r| r.needs_ack(me));
        if !owed {
            self.phones[wi].ack_owed.remove(&group);
            return;
        }
        let clock = self.clock(wi);
        let since = *self.phones[wi].ack_owed.entry(group).or_insert(clock);
        if clock >= since.saturating_add(self.ack_delay_secs) {
            self.phones[wi].ack_owed.remove(&group);
            let _ = self.compose(who, group, Body::Seen);
        }
    }

    /// Time passes: `secs` later, every online phone posts the `Seen`s
    /// that have come due (on a real phone, a timer).
    pub fn tick(&mut self, secs: u64) {
        self.now += secs;
        for wi in 0..self.phones.len() {
            if !self.phones[wi].online {
                continue;
            }
            let name = self.phones[wi].name.clone();
            let mut groups: Vec<GroupId> = self.phones[wi].ack_owed.keys().copied().collect();
            groups.sort();
            for g in groups {
                self.ack(&name, g);
            }
            // Words moves (ADR 0069, K220): sight each, then apply 48 hours
            // after this phone's own sighting.
            let mut all: Vec<GroupId> = self.phones[wi].groups.keys().copied().collect();
            all.sort();
            for g in all {
                for change in self.words_actions(wi, g) {
                    let _ = self.compose(&name, g, Body::KeyChange(change));
                }
            }
        }
    }

    /// The words moves `wi` still owes in `group` (ADR 0069, K220). The same
    /// rule as `firl-node`'s `words_actions`.
    fn words_actions(&self, wi: usize, group: GroupId) -> Vec<KeyChange> {
        let me = self.phones[wi].identity.id();
        let now = self.clock(wi);
        let Some(g) = self.phones[wi]
            .groups
            .get(&group)
            .filter(|g| g.is_active(me))
        else {
            return Vec::new();
        };
        g.rules()
            .words_awaiting()
            .into_iter()
            .filter(|w| w.old != me && w.new != me)
            .filter(|w| g.is_active(w.old) && g.rules().status(w.new).is_none())
            .filter_map(|w| match g.rules().words_seen_by(me, w.of) {
                None => Some(KeyChange::WordsSeen(w.of)),
                Some(seen)
                    if now >= seen.saturating_add(SOCIAL_RECOVERY_DELAY_SECS)
                        && !g.rules().cancelled_since(w.old, w.created_at) =>
                {
                    Some(KeyChange::WordsApply(w.of))
                }
                Some(_) => None,
            })
            .collect()
    }

    /// Takes a phone offline or back online (it posts and receives nothing
    /// while offline).
    pub fn set_online(&mut self, who: &str, online: bool) {
        let i = self.idx(who);
        self.phones[i].online = online;
    }

    /// The words move of `who`'s key to `new_key`, signed with the recovery
    /// key that `words` restore, claiming `created_at` (the thief may
    /// backdate it). A member of the group posts it with [`Sim::compose`].
    pub fn words_move(
        &self,
        who: &str,
        words: &str,
        new_key: &Identity,
        created_at: u64,
    ) -> Result<KeyChange, RecoverError> {
        let secret = RecoverySecret::from_words(words).map_err(RecoverError::Words)?;
        let r = secret.public_key();
        let body = RotationBody {
            version: ProtocolVersion::CURRENT,
            old: self.id(who),
            new: new_key.id(),
            created_at,
            authority: Authority::Words(r),
        };
        let rotation = KeyRotation::sign(body, |key, bytes| {
            if key == r {
                Ok(secret.sign(bytes).expect("infallible"))
            } else {
                new_key.sign(bytes)
            }
        })
        .map_err(|_| RecoverError::SigningFailed)?;
        Ok(KeyChange::Rotation {
            rotation,
            recovery: None,
        })
    }

    /// `who`'s old key cancels a pending change of its key (ADR 0069, K220),
    /// posted into `group`.
    pub fn cancel_key_change(&mut self, who: &str, group: GroupId) -> Result<(), Reject> {
        let i = self.idx(who);
        let at = self.clock(i);
        let cancel = KeyChangeCancel::sign(self.phones[i].identity.id(), at, |b| {
            self.phones[i].identity.sign(b)
        })
        .map_err(Reject::SigningFailed)?;
        self.compose(who, group, Body::KeyChange(KeyChange::Cancel(cancel)))
    }

    /// `who` leaves `group`.
    pub fn leave(&mut self, who: &str, group: GroupId) -> Result<(), Reject> {
        self.compose(who, group, Body::Leave)
    }

    /// `voter` votes to remove `target` from `group` (ADR 0010).
    pub fn vote(&mut self, voter: &str, target: &str, group: GroupId) -> Result<(), Reject> {
        let (vi, target) = (self.idx(voter), self.id(target));
        // The same time `compose` will give the message, so the vote is
        // live when posted even if this phone's clock is behind (ADR 0027).
        let seen = self.phones[vi]
            .groups
            .get(&group)
            .map_or(0, |r| r.rules().latest_time());
        let now = self.clock(vi).max(seen);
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
        self.persist_all();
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
        self.persist_all();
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
        self.persist_all();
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
                // Follow moved keys: an unfriend of someone who has since
                // recovered to a new key still applies to them (found by a
                // random run, roadmap 1.10; the rules follow moves too).
                let applies =
                    rep.is_active(me) && needs.iter().all(|p| rep.is_active(rep.current_key(*p)));
                if applies && !rep.has_revocation(&r) {
                    // Can fail only if `who` just left this group; then skip.
                    let _ = self.compose(who, *g, Body::Revoke(r.clone()));
                }
            }
        }
        // Key changes go into every group where the changed key is still
        // active (ADR 0023).
        for change in self.phones[wi].moves.clone() {
            let key = match &change {
                KeyChange::Rotation { rotation, .. } => rotation.body.old,
                KeyChange::Revocation(r) => r.body.key,
                KeyChange::Cancel(_)
                | KeyChange::RecoveryUpdate(_)
                | KeyChange::WordsSeen(_)
                | KeyChange::WordsApply(_) => continue,
            };
            for g in &groups {
                let rep = &self.phones[wi].groups[g];
                if rep.is_active(me) && rep.is_active(key) {
                    let _ = self.compose(who, *g, Body::KeyChange(change.clone()));
                }
            }
        }
    }

    /// `who` loses their phone: a new, empty phone with a new key replaces
    /// it. The old phone goes to [`Sim::lost`] (a thief holds it, and gets
    /// whatever is still sent to its key). Returns the old phone's identity
    /// (e.g. for a thief to use).
    pub fn lose_phone(&mut self, who: &str) -> Identity {
        let i = self.idx(who);
        let p = &mut self.phones[i];
        let fresh = Phone::fresh(&p.name, Identity::generate(), p.latency_ms, self.now);
        let old = std::mem::replace(p, fresh);
        let identity = old.identity.clone();
        self.lost.push(old);
        identity
    }

    /// The words `who` wrote down at setup.
    pub fn recovery_words(&self, who: &str) -> String {
        self.paper[who].clone()
    }

    /// `who`'s new phone restores from the recovery words (PLAN.md §3.5):
    /// 1. it finds the old key: a reachable contact who holds a recovery
    ///    cert for this recovery key hands it over (checked);
    /// 2. it signs "old key → this phone's key" with the recovery key and
    ///    its own key, and makes a fresh recovery cert for the new key;
    /// 3. each reachable contact who knew the old key takes the move, posts
    ///    it into the groups they share, and hands back their MetCert,
    ///    their recovery cert and those groups' histories.
    ///
    /// Message history from before is not recovered (fresh start).
    pub fn recover_from_words(&mut self, who: &str, words: &str) -> Result<(), RecoverError> {
        let (secret, old_cert, reachable) = self.find_old_key(who, words)?;
        let r = secret.public_key();
        let wi = self.idx(who);
        let old = old_cert.body.key;
        let identity = self.phones[wi].identity.clone();
        let new = identity.id();
        // The 24-word path ended in version 3 (ADR 0069, part 7): this
        // record is a version 2 one, as the old simulator always wrote.
        let body = RotationBody {
            version: ProtocolVersion(2),
            old,
            new,
            created_at: self.now,
            authority: Authority::RecoveryKey(r),
        };
        let rotation = KeyRotation::sign(body, |key, bytes| {
            if key == r {
                Ok(secret.sign(bytes).expect("infallible"))
            } else {
                identity.sign(bytes)
            }
        })
        .map_err(|_| RecoverError::SigningFailed)?;
        let rbody = RecoveryBody {
            version: ProtocolVersion::CURRENT,
            key: new,
            recovery: Some(r),
            friends: Vec::new(),
            created_at: self.now,
        };
        let new_cert = RecoveryCert::sign(
            rbody,
            |b| identity.sign(b),
            |b| Ok(secret.sign(b).expect("infallible")),
        )
        .map_err(|_| RecoverError::SigningFailed)?;
        self.phones[wi].recovery_cert = Some(new_cert.clone());
        // Kept to carry into new groups, so MetCerts made with the old key
        // still count there (K15, ADR 0031).
        self.phones[wi].own_moves = vec![CarriedMove {
            rotation: rotation.clone(),
            old_cert: Some(old_cert.clone()),
        }];
        let change = KeyChange::Rotation {
            rotation,
            recovery: Some(new_cert),
        };
        for p in reachable {
            let knew = self.phones[p]
                .contacts
                .iter()
                .find(|c| c.body.a == old || c.body.b == old);
            let Some(cert) = knew.cloned() else { continue };
            // A new pairwise session with the new phone (its keys are signed
            // by the new key, which the move vouches for).
            self.pair(wi, p);
            self.phones[p].moves.push(change.clone());
            let name = self.phones[p].name.clone();
            self.post_held(&name);
            // Hand-over to the new phone.
            let their_recovery = self.phones[p].recovery_cert.clone();
            // Guardian links and parent approvals that name the old key
            // (the parent's phone holds the child's link and approvals; the
            // child's holds a parent's), so a recovered child stays
            // supervised in new groups (K72, ADR 0051). Made with the old
            // key, they count for the new one through the carried move.
            let links: Vec<GuardianCert> = self.phones[p]
                .guardians
                .iter()
                .filter(|g| g.body.parent == old || g.body.child == old)
                .cloned()
                .collect();
            let approvals: Vec<Approval> = self.phones[p]
                .approvals
                .iter()
                .filter(|a| a.parent == old || a.child == old || a.contact == old)
                .cloned()
                .collect();
            let histories: Vec<(GroupId, Vec<Envelope>)> = self.phones[p]
                .groups
                .iter()
                .filter(|(_, rep)| rep.is_active(new))
                .map(|(g, rep)| {
                    let all = rep
                        .version_vector()
                        .0
                        .iter()
                        .flat_map(|(a, n)| rep.range(*a, 1, *n))
                        .collect();
                    (*g, all)
                })
                .collect();
            let phone = &mut self.phones[wi];
            phone.contacts.push(cert);
            phone.contact_recovery.extend(their_recovery);
            // Several contacts hold the same record: keep one copy.
            for g in links {
                let bytes = firl_protocol::encode(&g);
                if !phone
                    .guardians
                    .iter()
                    .any(|x| firl_protocol::encode(x) == bytes)
                {
                    phone.guardians.push(g);
                }
            }
            for a in approvals {
                let bytes = firl_protocol::encode(&a);
                if !phone
                    .approvals
                    .iter()
                    .any(|x| firl_protocol::encode(x) == bytes)
                {
                    phone.approvals.push(a);
                }
            }
            for (g, history) in histories {
                let rep = phone.groups.entry(g).or_insert_with(|| Replica::new(g));
                for env in history {
                    let _ = rep.insert(env);
                }
            }
        }
        let groups: Vec<GroupId> = self.phones[wi].groups.keys().copied().collect();
        for g in groups {
            self.ack(who, g);
        }
        self.persist_all();
        Ok(())
    }

    /// The recovery secret in `words`, the old key's recovery cert (from a
    /// contact `who`'s phone can reach), and the phones it can reach.
    fn find_old_key(
        &self,
        who: &str,
        words: &str,
    ) -> Result<(RecoverySecret, RecoveryCert, Vec<usize>), RecoverError> {
        let secret = RecoverySecret::from_words(words).map_err(RecoverError::Words)?;
        let r = secret.public_key();
        let wi = self.idx(who);
        let reachable: Vec<usize> = (0..self.phones.len())
            .filter(|&p| self.can_reach(wi, p))
            .collect();
        // The newest cert for this recovery key: after an earlier recovery,
        // contacts hold one for each key it moved.
        let old_cert = reachable
            .iter()
            .flat_map(|&p| self.phones[p].contact_recovery.iter())
            .filter(|c| c.body.recovery == Some(r) && c.verify().is_ok())
            .max_by_key(|c| c.body.created_at)
            .cloned()
            .ok_or(RecoverError::NobodyKnowsThisKey)?;
        Ok((secret, old_cert, reachable))
    }

    /// `who` lost their phone and, from their (new, empty) phone, revokes
    /// the old key with the recovery words, without moving to a new key:
    /// each reachable contact who knew the old key takes the revocation and
    /// posts it into the groups they share (ADR 0023). The old key is cut
    /// off; `who` keeps nothing of it.
    pub fn revoke_lost_key(&mut self, who: &str, words: &str) -> Result<(), RecoverError> {
        let (secret, old_cert, reachable) = self.find_old_key(who, words)?;
        let r = secret.public_key();
        let old = old_cert.body.key;
        let body = RevocationBody {
            version: ProtocolVersion(2),
            key: old,
            created_at: self.now,
            authority: Authority::RecoveryKey(r),
        };
        let revocation = KeyRevocation::sign(body, |key, bytes| {
            debug_assert_eq!(key, r);
            Ok::<_, ()>(secret.sign(bytes).expect("infallible"))
        })
        .map_err(|_| RecoverError::SigningFailed)?;
        let change = KeyChange::Revocation(revocation);
        for p in reachable {
            let knew = self.phones[p]
                .contacts
                .iter()
                .any(|c| c.body.a == old || c.body.b == old);
            if knew {
                self.phones[p].moves.push(change.clone());
                let name = self.phones[p].name.clone();
                self.post_held(&name);
            }
        }
        self.persist_all();
        Ok(())
    }

    /// `who`'s phone makes and holds a key change (e.g. the device revoking
    /// itself), posting it into its groups.
    pub fn hold_key_change(&mut self, who: &str, change: KeyChange) {
        let wi = self.idx(who);
        self.phones[wi].moves.push(change);
        self.post_held(who);
        self.persist_all();
    }

    /// `who` syncs `group` with every phone it can reach.
    pub fn sync(&mut self, who: &str, group: GroupId) -> SyncReport {
        self.deliver_mail();
        let me = self.idx(who);
        let my_id = self.phones[me].identity.id();
        let mut report = SyncReport::default();

        // 1. Ping everyone reachable who has this group. Replies come back
        //    fastest first.
        let mut peers: Vec<usize> = (0..self.phones.len())
            .filter(|&p| self.can_reach(me, p) && self.phones[p].groups.contains_key(&group))
            .collect();
        let jitter = self.faults.jitter_ms;
        let answer_ms: Vec<u32> = (0..self.phones.len())
            .map(|p| {
                let extra = if jitter > 0 {
                    self.world.below(u64::from(jitter) + 1) as u32
                } else {
                    0
                };
                self.phones[p].latency_ms + extra
            })
            .collect();
        peers.sort_by_key(|&p| (answer_ms[p], p));

        let mut planner = Planner::new(self.phones[me].groups[&group].version_vector());
        let mut queue: VecDeque<Fetch> = VecDeque::new();
        let mut dropped: BTreeSet<usize> = BTreeSet::new();

        for &p in &peers {
            if report.rebooted {
                break;
            }
            let name = self.phones[p].name.clone();
            let loss = self.faults.loss_percent;
            if self.fault(loss) {
                report.lost.push(name);
                continue;
            }
            let Ok(resp) = self.ask(p, me, group, &Request::Summary) else {
                // No pairwise session to seal the reply with: skip it.
                report.unsealed.push(name);
                continue;
            };
            match resp {
                Response::Summary(summary) => {
                    report.responders.push(name);
                    // 2. Start fetching from this phone right away.
                    queue.extend(planner.on_summary(self.phones[p].identity.id(), summary));
                    self.run_fetches(
                        me,
                        group,
                        &mut planner,
                        &mut queue,
                        &mut dropped,
                        &mut report,
                    );
                }
                Response::Denied { proof } => {
                    report.denied_by.push(name);
                    // The proof is checked like any message: only signed
                    // records can show this phone it is out (K5).
                    let clock = self.clock(me);
                    let mine = self.phones[me].groups.get_mut(&group).unwrap();
                    if learn_exit(mine.rules_mut(), my_id, proof, clock) {
                        report.out = true;
                    }
                }
                Response::Messages(_) => unreachable!(),
            }
        }
        report.dropped = dropped
            .iter()
            .map(|&p| self.phones[p].name.clone())
            .collect();
        if report.rebooted {
            // The app starts again; what it fetched and hadn't saved is
            // gone, and a later sync fetches it again.
            return report;
        }
        // What arrived may make a held revocation apply (e.g. someone this
        // phone unfriended was just added).
        self.post_held(who);
        self.welcome(who, group);
        self.ack(who, group);
        self.persist_all();
        report
    }

    /// `who` hands its copy of `group` to each active member it can reach
    /// whose phone has no copy: a recovered phone whose move into the group
    /// was posted after its recovery hand-over (found by a random run,
    /// roadmap 1.10). Without it, that phone never learns the group exists
    /// and can't sync it.
    fn welcome(&mut self, who: &str, group: GroupId) {
        let wi = self.idx(who);
        let Some(rep) = self.phones[wi].groups.get(&group) else {
            return;
        };
        if !rep.is_active(self.phones[wi].identity.id()) {
            return;
        }
        let active = rep.active_members();
        let missing: Vec<usize> = (0..self.phones.len())
            .filter(|&p| {
                p != wi
                    && !self.phones[p].groups.contains_key(&group)
                    && active.contains(&self.phones[p].identity.id())
                    && self.can_reach(wi, p)
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        let history: Vec<Envelope> = rep
            .version_vector()
            .0
            .iter()
            .flat_map(|(a, n)| rep.range(*a, 1, *n))
            .collect();
        for p in missing {
            let mut r = Replica::new(group);
            for env in &history {
                let _ = r.insert(env.clone());
            }
            self.phones[p].groups.insert(group, r);
            let name = self.phones[p].name.clone();
            self.ack(&name, group);
        }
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
        let clock = self.clock(me);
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

            // Is either app killed now (roadmap 1.9)?
            let reboots = self.faults.reboot_percent;
            let me_now = match &mut self.phones[me].reboot_after_fetches {
                Some(0) => true,
                Some(n) => {
                    *n -= 1;
                    false
                }
                None => self.phones[me].store.is_some() && self.fault(reboots),
            };
            if me_now && self.reboot(me) {
                self.phones[me].reboot_after_fetches = None;
                report.rebooted = true;
                return;
            }
            if self.phones[p].store.is_some() && self.fault(reboots) && self.reboot(p) {
                report.peers_rebooted.push(peer_name);
                queue.extend(planner.on_peer_failed(f.peer));
                continue;
            }
            let loss = self.faults.loss_percent;
            if self.fault(loss) {
                report.lost.push(peer_name);
                queue.extend(planner.on_peer_failed(f.peer));
                continue;
            }

            let req = Request::Fetch {
                author: f.author,
                from: f.from,
                to: f.to,
            };
            let Ok(Response::Messages(mut msgs)) = self.ask(p, me, group, &req) else {
                queue.extend(planner.on_peer_failed(f.peer));
                continue;
            };
            if self.phones[p].tamper {
                for m in &mut msgs {
                    if let Body::Chat(sealed) = &mut m.body {
                        sealed.ciphertext[0] ^= 1;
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
                // Dated too far ahead of this phone's clock (K29), or too
                // many already waiting (K4): leave it missing; a later sync
                // fetches it again. The peer did nothing wrong.
                match admit(replica.rules(), &m, clock) {
                    Ok(()) => {}
                    Err(Refused::FromTheFuture) => {
                        report.too_early += 1;
                        continue;
                    }
                    Err(Refused::PendingFull) => {
                        report.turned_away += 1;
                        continue;
                    }
                }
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

    /// Phone `p` answers phone `me`'s sync request about `group`, sealed to
    /// `me` over their Olm session (K23, ADR 0030); the sealed reply is
    /// what crosses the network (kept in `wire`).
    fn ask(
        &mut self,
        p: usize,
        me: usize,
        group: GroupId,
        req: &Request,
    ) -> Result<Response, ReplyError> {
        let (peer_id, my_id) = (self.phones[p].identity.id(), self.phones[me].identity.id());
        let reply = respond(self.phones[p].groups[&group].rules(), my_id, req);
        let sealed = seal_reply(&mut self.phones[p].crypto, my_id, group, &reply)?;
        // Sealing moved `p`'s Olm ratchet on: it is saved before the reply
        // leaves, or a crash would roll the ratchet back and break the
        // session (found by a random run, roadmap 1.9).
        Self::save(&mut self.phones[p]);
        self.wire.push(sealed.clone());
        let opened = open_reply(&mut self.phones[me].crypto, peer_id, group, &sealed);
        Self::save(&mut self.phones[me]);
        opened
    }

    /// Saves one phone, if it has a store.
    fn save(phone: &mut Phone) {
        crate::persist::save(phone).expect("store works");
    }

    /// Chat texts `who` can read, as "Author#seq: text", sorted. Messages
    /// this phone has no key for are left out (see [`Sim::locked`]).
    pub fn texts(&mut self, who: &str, group: GroupId) -> Vec<String> {
        let mut out: Vec<String> = self
            .open_all(who, group)
            .into_iter()
            .filter_map(|(a, s, t)| t.map(|t| format!("{}#{}: {}", self.name_of(a), s, t)))
            .collect();
        out.sort();
        out
    }

    /// Chat messages in `who`'s copy of the group that it can't read (sent
    /// before it joined, or never shared with it), as "Author#seq", sorted.
    pub fn locked(&mut self, who: &str, group: GroupId) -> Vec<String> {
        let mut out: Vec<String> = self
            .open_all(who, group)
            .into_iter()
            .filter(|(_, _, t)| t.is_none())
            .map(|(a, s, _)| format!("{}#{}", self.name_of(a), s))
            .collect();
        out.sort();
        out
    }

    /// Every applied chat message, decrypted where `who` has the key.
    fn open_all(&mut self, who: &str, group: GroupId) -> Vec<(PublicId, u64, Option<String>)> {
        self.deliver_mail();
        let i = self.idx(who);
        let phone = &mut self.phones[i];
        let chats: Vec<_> = phone.groups[&group]
            .chats()
            .into_iter()
            .map(|(a, s, sealed)| (a, s, sealed.clone()))
            .collect();
        chats
            .into_iter()
            .map(|(a, s, sealed)| {
                let text = phone
                    .crypto
                    .open(group, a, &sealed)
                    .ok()
                    .map(|b| String::from_utf8_lossy(&b).into_owned());
                (a, s, text)
            })
            .collect()
    }
}

/// Why recovering from words failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoverError {
    /// The words are wrong (typo, wrong count, checksum).
    Words(RecoveryError),
    /// No reachable contact knows which key this recovery key belongs to.
    NobodyKnowsThisKey,
    /// The new phone refused to sign.
    SigningFailed,
}

/// Sets up a recovery key for `identity`: returns its recovery cert and the
/// 24 words to write down.
pub fn setup_recovery(identity: &Identity, now: u64) -> (RecoveryCert, String) {
    let secret = RecoverySecret::from_entropy(random_bytes());
    let body = RecoveryBody {
        version: ProtocolVersion::CURRENT,
        key: identity.id(),
        recovery: Some(secret.public_key()),
        friends: Vec::new(),
        created_at: now,
    };
    let cert = RecoveryCert::sign(
        body,
        |b| identity.sign(b),
        |b| Ok(secret.sign(b).expect("infallible")),
    )
    .expect("software keys always sign");
    (cert, secret.words().to_string())
}

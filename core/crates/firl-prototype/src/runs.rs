//! Random runs: from one seed, a world of phones meets, chats, adds,
//! leaves, votes, unfriends, goes offline, splits, reboots and loses
//! packets; then the network heals, everyone syncs until nothing changes,
//! and the run checks that the group rules held (roadmap 1.9).
//!
//! A failing run reports its seed; [`run`] with that seed replays it.
//! Property tests (roadmap 1.10) run many seeds through this.

use crate::group::Outcome;
use crate::identity::PublicId;
use crate::message::{Body, Envelope, GroupId};
use crate::sim::{Faults, Sim};
use firl_ports::MemoryStore;
use firl_protocol::records::{ContactRevocation, GroupRevocation};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// How big a random run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunConfig {
    /// Fewest and most phones (picked from the seed).
    pub phones: (usize, usize),
    /// Random actions before the network heals.
    pub steps: usize,
    /// Most sync rounds after healing before giving up on convergence.
    pub max_rounds: usize,
}

impl Default for RunConfig {
    fn default() -> Self {
        RunConfig {
            phones: (3, 6),
            steps: 40,
            max_rounds: 8,
        }
    }
}

/// What a passing run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    pub seed: u64,
    /// Every action, in order, as text.
    pub trace: Vec<String>,
    /// The members everyone agreed on at the end.
    pub members: Vec<String>,
    /// Known issues the run ran into, each naming its K-number in
    /// `docs/known-issues.md` (not failures; counted by the property tests).
    pub excused: Vec<String>,
    /// Sync rounds it took to settle after healing.
    pub rounds: usize,
    /// The most rounds any phone's full replay of any group needed to find
    /// stable cut-offs (K7, ADR 0053; `firl_rules::Group::most_replay_rounds`).
    /// `firl_rules::REPLAY_ROUNDS + 1` means one stopped at the bound, which
    /// is excused as K7; a phone that restarted counts from its reload.
    pub replay_rounds: usize,
}

/// Why a run failed, with the seed that replays it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFailure {
    pub seed: u64,
    /// What went wrong.
    pub what: String,
    /// Every action up to the failure.
    pub trace: Vec<String>,
}

impl fmt::Display for RunFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "random run with seed {} failed: {}",
            self.seed, self.what
        )?;
        writeln!(
            f,
            "replay: FIRL_SIM_SEED={} cargo test -p firl-prototype --test random_runs replay",
            self.seed
        )?;
        for (i, step) in self.trace.iter().enumerate() {
            writeln!(f, "  {i:>3}. {step}")?;
        }
        Ok(())
    }
}

/// Plays one random run from `seed` and checks it. A panic anywhere in the
/// simulator counts as a failure too.
pub fn run(seed: u64, config: &RunConfig) -> Result<RunSummary, RunFailure> {
    let mut trace = Vec::new();
    let outcome = catch_unwind(AssertUnwindSafe(|| play(seed, config, &mut trace)));
    match outcome {
        Ok(Ok((members, excused, rounds, replay_rounds))) => Ok(RunSummary {
            seed,
            trace,
            members,
            excused,
            rounds,
            replay_rounds,
        }),
        Ok(Err(what)) => Err(RunFailure { seed, what, trace }),
        Err(panic) => {
            let what = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "unknown panic".into());
            Err(RunFailure {
                seed,
                what: format!("panic: {what}"),
                trace,
            })
        }
    }
}

/// One unfriend in a run.
#[derive(Debug, Clone)]
pub struct Unfriend {
    /// The pair, by person index, smaller first.
    pub pair: (usize, usize),
    /// Who unfriended whom (person index).
    pub by: usize,
    /// The record.
    pub record: ContactRevocation,
    /// The step it happened at.
    pub step: usize,
}

/// One phone's agreed view of the group, for comparing phones.
type View = (String, String, Vec<String>);

/// A settled random world, for checks and for debugging a failing seed.
pub struct World {
    pub sim: Sim,
    pub group: GroupId,
    /// The phones' names, `P0`, `P1`, ...
    pub names: Vec<String>,
    /// Pairs (by index, smaller first) where one unfriended the other.
    pub unfriended: BTreeSet<(usize, usize)>,
    /// Every unfriend, in order.
    pub unfriends: Vec<Unfriend>,
    /// Every lost phone: (person index, step).
    pub losses: Vec<(usize, usize)>,
    /// Pairs of people (by index, smaller first) who met in person.
    pub met: BTreeSet<(usize, usize)>,
    /// Every key each person ever held, by person index.
    pub owner: BTreeMap<PublicId, usize>,
    /// Sync rounds it took to settle after healing.
    pub rounds: usize,
}

fn play(
    seed: u64,
    config: &RunConfig,
    trace: &mut Vec<String>,
) -> Result<(Vec<String>, Vec<String>, usize, usize), String> {
    let mut w = world(seed, config, trace)?;
    let names = w.names.clone();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let rounds = w.rounds;
    let replay_rounds = most_replay_rounds(&w.sim);
    check(&mut w)
        .map(|(members, mut excused)| {
            // Racing removals whose cut-offs undo each other have no stable
            // set: the replay stops at the bound, deterministically (K7,
            // ADR 0053, `racing_removals_that_undo_each_other_stop_at_the_round_bound_k7`).
            if replay_rounds > firl_rules::REPLAY_ROUNDS {
                excused.push(format!(
                    "K7: a replay reached the {}-round bound (cut-offs that undo each other)",
                    firl_rules::REPLAY_ROUNDS
                ));
            }
            (members, excused, rounds, replay_rounds)
        })
        .map_err(|e| {
            let mut out = format!("{e} (after {rounds} rounds)\nfinal views:");
            for (name, view) in refs.iter().zip(views(&w.sim, w.group, &refs)) {
                out += &format!("\n  {name}: {view:?}");
            }
            readable(&w.sim, &out)
        })
}

/// Plays the random actions of `seed`, heals the network and syncs until
/// nothing changes, without checking anything. Every action goes into
/// `trace`.
pub fn world(seed: u64, config: &RunConfig, trace: &mut Vec<String>) -> Result<World, String> {
    // The phone count comes from the seed's own stream so that the world
    // below is fully determined by the seed.
    let mut pick = crate::seed::Stream::new("firl-sim/runs", seed);
    let (lo, hi) = config.phones;
    let n = lo + pick.below((hi - lo + 1) as u64) as usize;
    let names: Vec<String> = (0..n).map(|i| format!("P{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut sim = Sim::seeded(seed, &refs);
    for name in &names {
        sim.attach_store(name, Box::new(MemoryStore::new()));
    }

    // Most pairs have met; the founder invites most of those who met
    // everyone already invited (the rest can be added later).
    let mut met: BTreeSet<(usize, usize)> = BTreeSet::new();
    for a in 0..n {
        for b in a + 1..n {
            if sim.world.chance(70) {
                sim.meet(&names[a], &names[b]);
                met.insert((a, b));
                trace.push(format!("meet {} {}", names[a], names[b]));
            }
        }
    }
    let mut members: Vec<usize> = vec![0];
    for c in 1..n {
        let fits = members.iter().all(|&m| met.contains(&(m.min(c), m.max(c))));
        if fits && sim.world.chance(75) {
            members.push(c);
        }
    }
    let invited: Vec<&str> = members[1..].iter().map(|&i| refs[i]).collect();
    let g = sim
        .create_group("P0", "Random", &invited)
        .map_err(|e| format!("create failed: {e:?}"))?;
    trace.push(format!("create P0 with {invited:?}"));

    // Every key each person ever held, so a phone's view can be checked
    // against who really met (people meet, not keys).
    let mut owner: BTreeMap<PublicId, usize> = (0..n).map(|i| (sim.id(&names[i]), i)).collect();
    // People whose phone is lost and who haven't recovered or revoked it yet.
    let mut pending: BTreeSet<usize> = BTreeSet::new();
    all_pairs_met(&sim, g, &refs, &owner, &met).map_err(|e| format!("after create: {e}"))?;

    let mut unfriended: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut unfriends = Vec::new();
    let mut losses = Vec::new();
    for step in 0..config.steps {
        let mut facts = Facts {
            met: &mut met,
            unfriended: &mut unfriended,
            unfriends: &mut unfriends,
            losses: &mut losses,
            owner: &mut owner,
            pending: &mut pending,
        };
        let action = act(&mut sim, g, &refs, &mut facts, step);
        trace.push(action);
        // Property 1 (roadmap 1.10): no phone's copy of the group ever has
        // two members who never met, at any step, not only at the end.
        all_pairs_met(&sim, g, &refs, &owner, &met)
            .map_err(|e| readable(&sim, &format!("after step {step}: {e}")))?;
    }

    // The network heals, everyone comes back and syncs until nothing
    // changes.
    sim.heal();
    sim.faults = Faults::default();
    for p in &mut sim.phones {
        p.online = true;
    }
    trace.push("heal; everyone online; no faults".into());
    // Whoever lost a phone gets round to recovering it.
    for i in pending {
        let words = sim.recovery_words(&names[i]);
        let r = sim.recover_from_words(&names[i], &words);
        trace.push(format!("{} recovers: {r:?}", names[i]));
    }
    let mut last = None;
    let mut rounds = 0;
    while rounds < config.max_rounds {
        rounds += 1;
        sim.tick(sim.ack_delay_secs + 1);
        for name in &refs {
            if sim.phone(name).groups.contains_key(&g) {
                let r = sim.sync(name, g);
                trace.push(format!(
                    "round {rounds}: {name} syncs: got {}, from {:?}, denied by {:?}, unsealed {:?}, rejected {}, out {}",
                    r.received, r.responders, r.denied_by, r.unsealed, r.rejected.len(), r.out
                ));
            }
        }
        let now = views(&sim, g, &refs);
        if last.as_ref() == Some(&now) {
            break;
        }
        last = Some(now);
    }
    trace.push(format!("settled after {rounds} rounds"));
    all_pairs_met(&sim, g, &refs, &owner, &met)
        .map_err(|e| readable(&sim, &format!("after healing: {e}")))?;
    Ok(World {
        sim,
        group: g,
        names: names.clone(),
        unfriended,
        unfriends,
        losses,
        met,
        owner,
        rounds,
    })
}

/// Checks every phone's own copy of group `g`: each pair of its active
/// members belongs to two people who met in person (`met`, by person index,
/// smaller first). `owner` maps every key to its person; an active key
/// nobody holds is a failure too.
pub fn all_pairs_met(
    sim: &Sim,
    g: GroupId,
    names: &[&str],
    owner: &BTreeMap<PublicId, usize>,
    met: &BTreeSet<(usize, usize)>,
) -> Result<(), String> {
    for (i, phone) in sim.phones.iter().enumerate() {
        let Some(r) = phone.groups.get(&g) else {
            continue;
        };
        let mut people = BTreeSet::new();
        for key in r.active_members() {
            let who = owner.get(&key).ok_or_else(|| {
                format!("{}'s copy has a member key nobody holds: {key:?}", names[i])
            })?;
            people.insert(*who);
        }
        let people: Vec<usize> = people.into_iter().collect();
        for (k, a) in people.iter().enumerate() {
            for b in &people[k + 1..] {
                if !met.contains(&(*a, *b)) {
                    return Err(format!(
                        "all-pairs rule broken in {}'s copy: {} and {} are members but never met",
                        names[i], names[*a], names[*b]
                    ));
                }
            }
        }
    }
    Ok(())
}

/// `text` with every phone's key shown as its name.
pub fn readable(sim: &Sim, text: &str) -> String {
    let mut out = text.to_string();
    for p in &sim.phones {
        out = out.replace(&format!("{:?}", p.identity.id()), &p.name);
    }
    for p in &sim.lost {
        out = out.replace(
            &format!("{:?}", p.identity.id()),
            &format!("{}'s lost phone", p.name),
        );
    }
    out
}

/// What happened in the world so far, by person index.
struct Facts<'a> {
    /// Pairs who met in person (smaller index first).
    met: &'a mut BTreeSet<(usize, usize)>,
    /// Pairs where one unfriended the other.
    unfriended: &'a mut BTreeSet<(usize, usize)>,
    /// Every unfriend.
    unfriends: &'a mut Vec<Unfriend>,
    /// Every lost phone: (person, step).
    losses: &'a mut Vec<(usize, usize)>,
    /// Every key each person ever held.
    owner: &'a mut BTreeMap<PublicId, usize>,
    /// People whose phone is lost and not yet recovered or revoked.
    pending: &'a mut BTreeSet<usize>,
}

/// Picks and performs one random action; returns what it did.
fn act(sim: &mut Sim, g: GroupId, names: &[&str], facts: &mut Facts<'_>, step: usize) -> String {
    let Facts {
        met,
        unfriended,
        unfriends,
        losses,
        owner,
        pending,
    } = facts;
    let n = names.len();
    let holders: Vec<usize> = (0..n)
        .filter(|&i| sim.phones[i].groups.contains_key(&g))
        .collect();
    // Active in their own view, and online (an offline phone does nothing).
    let active: Vec<usize> = holders
        .iter()
        .copied()
        .filter(|&i| sim.phones[i].online && sim.phones[i].groups[&g].is_active(sim.id(names[i])))
        .collect();
    let roll = sim.world.below(100);
    let any = |sim: &mut Sim, from: &[usize]| -> Option<usize> {
        (!from.is_empty()).then(|| from[sim.world.below(from.len() as u64) as usize])
    };
    match roll {
        0..=26 => match any(sim, &active) {
            Some(w) => {
                let r = sim.try_send(names[w], g, &format!("step {step}"));
                format!("{} sends 'step {step}': {r:?}", names[w])
            }
            None => "nobody can send".into(),
        },
        27..=29 => {
            // A phone is lost (a thief keeps it), or its owner recovers or
            // revokes it with the recovery words.
            let w = sim.world.below(n as u64) as usize;
            let words = sim.recovery_words(names[w]);
            if pending.contains(&w) {
                let (what, r) = if sim.world.chance(70) {
                    ("recovers", sim.recover_from_words(names[w], &words))
                } else {
                    (
                        "revokes the lost key",
                        sim.revoke_lost_key(names[w], &words),
                    )
                };
                if r.is_ok() {
                    pending.remove(&w);
                }
                format!("{} {what}: {r:?}", names[w])
            } else {
                sim.lose_phone(names[w]);
                sim.attach_store(names[w], Box::new(MemoryStore::new()));
                owner.insert(sim.id(names[w]), w);
                pending.insert(w);
                losses.push((w, step));
                format!("{} loses their phone", names[w])
            }
        }
        30..=54 => {
            let online: Vec<usize> = holders
                .iter()
                .copied()
                .filter(|&i| sim.phones[i].online)
                .collect();
            match any(sim, &online) {
                Some(w) => {
                    let r = sim.sync(names[w], g);
                    format!(
                        "{} syncs: got {}, lost {:?}, rebooted {}, out {}",
                        names[w], r.received, r.lost, r.rebooted, r.out
                    )
                }
                None => "nobody online to sync".into(),
            }
        }
        55..=62 => {
            let outside: Vec<usize> = (0..n).filter(|i| !active.contains(i)).collect();
            match (any(sim, &active), any(sim, &outside)) {
                (Some(a), Some(b)) => {
                    let r = sim.add_member(names[a], names[b], g);
                    format!("{} adds {}: {r:?}", names[a], names[b])
                }
                _ => "nobody to add".into(),
            }
        }
        63..=66 => match any(sim, &active) {
            Some(w) => {
                let r = sim.leave(names[w], g);
                format!("{} leaves: {r:?}", names[w])
            }
            None => "nobody to leave".into(),
        },
        67..=71 => match (any(sim, &active), any(sim, &active)) {
            (Some(a), Some(b)) if a != b => {
                let r = sim.vote(names[a], names[b], g);
                format!("{} votes to remove {}: {r:?}", names[a], names[b])
            }
            _ => "no vote".into(),
        },
        72..=75 => {
            // Someone between phones (lost, not yet recovered) can't.
            let pairs: Vec<(usize, usize)> = met
                .difference(unfriended)
                .filter(|(a, b)| !pending.contains(a) && !pending.contains(b))
                .copied()
                .collect();
            if pairs.is_empty() {
                return "nobody to unfriend".into();
            }
            let (a, b) = pairs[sim.world.below(pairs.len() as u64) as usize];
            let (by, other) = if sim.world.chance(50) { (a, b) } else { (b, a) };
            let r = sim.unfriend(names[by], names[other]);
            unfriended.insert((a, b));
            unfriends.push(Unfriend {
                pair: (a, b),
                by,
                record: r,
                step,
            });
            format!("{} unfriends {}", names[by], names[other])
        }
        76..=80 => {
            let (a, b) = (
                sim.world.below(n as u64) as usize,
                sim.world.below(n as u64) as usize,
            );
            let key = (a.min(b), a.max(b));
            if a == b
                || met.contains(&key)
                || unfriended.contains(&key)
                || pending.contains(&a)
                || pending.contains(&b)
            {
                return "no new meeting".into();
            }
            sim.meet(names[a], names[b]);
            met.insert(key);
            format!("meet {} {}", names[a], names[b])
        }
        81..=85 => {
            let secs = 1 + sim.world.below(600);
            sim.tick(secs);
            format!("{secs} s pass")
        }
        86..=89 => {
            if sim.partition.is_some() && sim.world.chance(50) {
                sim.heal();
                return "network heals".into();
            }
            let left: Vec<&str> = (0..n)
                .filter(|_| sim.world.chance(50))
                .map(|i| names[i])
                .collect();
            sim.partition(&[&left]);
            format!("network splits: {left:?} | the rest")
        }
        90..=93 => {
            let w = sim.world.below(n as u64) as usize;
            let p = &mut sim.phones[w];
            p.online = !p.online;
            format!(
                "{} goes {}",
                names[w],
                if p.online { "online" } else { "offline" }
            )
        }
        94..=96 => {
            let w = sim.world.below(n as u64) as usize;
            let r = sim.restart(names[w]);
            format!("{} restarts: {r:?}", names[w])
        }
        _ => {
            sim.faults = Faults {
                loss_percent: sim.world.below(40) as u8,
                jitter_ms: sim.world.below(300) as u32,
                reboot_percent: sim.world.below(15) as u8,
            };
            format!("faults now {:?}", sim.faults)
        }
    }
}

/// Every phone's (version vector, outcomes, active members) for `g`.
fn views(sim: &Sim, g: GroupId, names: &[&str]) -> Vec<Option<View>> {
    names
        .iter()
        .map(|name| {
            let r = sim.phones[sim.idx(name)].groups.get(&g)?;
            let mut active: Vec<String> = r
                .active_members()
                .into_iter()
                .map(|id| sim.name_of(id))
                .collect();
            active.sort();
            Some((
                format!("{:?}", r.version_vector()),
                format!("{:?}", r.rules().outcomes_in_order()),
                active,
            ))
        })
        .collect()
}

/// The invariants a settled run must meet. Returns the agreed members and
/// the known issues the run ran into (excused, each naming its K-number).
/// The most rounds any phone's copy of any group needed in a full replay.
pub fn most_replay_rounds(sim: &Sim) -> usize {
    sim.phones
        .iter()
        .flat_map(|p| p.groups.values())
        .map(|r| r.rules().most_replay_rounds())
        .max()
        .unwrap_or(0)
}

fn check(w: &mut World) -> Result<(Vec<String>, Vec<String>), String> {
    let names: Vec<&str> = w.names.iter().map(String::as_str).collect();
    let (g, names) = (w.group, &names[..]);
    let views = views(&w.sim, g, names);
    let mut excused = Vec::new();
    // Property 3 (all phones end in the same state): the phones that see
    // themselves as members agree on everything, and they are exactly the
    // members they agree on.
    let insiders: Vec<usize> = (0..names.len())
        .filter(|&i| {
            views[i]
                .as_ref()
                .is_some_and(|v| v.2.contains(&names[i].to_string()))
        })
        .collect();
    let Some(&first) = insiders.first() else {
        // Everyone left or was removed.
        keys_reach_only_readers(&mut w.sim)?;
        return Ok((Vec::new(), excused));
    };
    let agreed = views[first].clone().expect("insider has the group");
    if let Some(&i) = insiders
        .iter()
        .find(|&&i| views[i].as_ref() != Some(&agreed))
    {
        let split = session_split(&w.sim, &insiders);
        if split.is_empty() {
            return Err(format!(
                "{} and {} disagree: {:?} vs {:?}",
                names[first], names[i], agreed, views[i]
            ));
        }
        // K30: members without a pairwise session can't sync with each
        // other, and nobody else is left to carry their messages.
        excused.push(format!(
            "K30: members {split:?} have no pairwise session with the others, so they disagree"
        ));
        keys_reach_only_readers(&mut w.sim)?;
        return Ok((agreed.2, excused));
    }
    let insider_names: Vec<String> = insiders.iter().map(|&i| names[i].to_string()).collect();
    // A lost phone's key stays a member until its owner's move or
    // revocation reaches the group (through a contact in it); the thief
    // holding it does nothing.
    let lost: BTreeSet<String> = w
        .sim
        .lost
        .iter()
        .map(|p| w.sim.name_of(p.identity.id()))
        .collect();
    let agreed_people: Vec<String> = agreed
        .2
        .iter()
        .filter(|m| !lost.contains(*m))
        .cloned()
        .collect();
    if insider_names != agreed_people {
        return Err(format!(
            "members {:?}, but phones that think they're in: {insider_names:?}",
            agreed.2
        ));
    }
    // Everyone in the group met everyone else: `all_pairs_met`, by person,
    // after every step and after healing (in `world`).
    //
    // Unfriending makes the unfriender leave shared groups.
    let rep = &w.sim.phones[first].groups[&g];
    let log: Vec<Envelope> = rep
        .version_vector()
        .0
        .iter()
        .flat_map(|(a, n)| rep.range(*a, 1, *n))
        .collect();
    for u in &w.unfriends {
        let (a, b) = u.pair;
        if !(insiders.contains(&a) && insiders.contains(&b)) {
            continue;
        }
        let record = GroupRevocation::Contact(u.record.clone());
        let posted = log
            .iter()
            .find(|e| matches!(&e.body, Body::Revoke(r) if *r == record));
        let both = format!("{} and {} are both still in the group", names[a], names[b]);
        match posted.map(|e| (e.author, rep.outcome(e.author, e.seq))) {
            Some((_, Some(Outcome::Applied))) => {
                return Err(format!("{both}, though {}'s unfriend applied", names[u.by]))
            }
            Some((author, Some(Outcome::Void(why))))
                if w.owner.get(&author) == Some(&u.by) && author != w.sim.id(names[u.by]) =>
            {
                // K16: the old key's last messages that the move's poster
                // hadn't seen are void, this unfriend among them.
                excused.push(format!(
                    "K16: {}'s unfriend of {} came from the lost phone and is void ({why:?})",
                    names[u.by],
                    names[if u.by == a { b } else { a }]
                ));
            }
            Some((_, outcome)) => {
                return Err(format!("{both}: {}'s unfriend is {outcome:?}", names[u.by]))
            }
            None if w.losses.iter().any(|&(p, at)| p == u.by && at > u.step) => {
                // K34: never posted before the phone was lost, so it's gone.
                excused.push(format!(
                    "K34: {}'s unfriend never left the lost phone",
                    names[u.by]
                ));
            }
            None => {
                return Err(format!(
                    "{both}: {}'s unfriend was never posted",
                    names[u.by]
                ))
            }
        }
    }
    // Property 2: removed or revoked keys never get new keys.
    keys_reach_only_readers(&mut w.sim)?;
    Ok((agreed.2, excused))
}

/// If `insiders` split into parts with no pairwise (Olm) session between
/// them, the smaller part's names (K30); empty if they're all connected.
fn session_split(sim: &Sim, insiders: &[usize]) -> Vec<String> {
    let linked = |a: usize, b: usize| {
        let (ka, kb) = (sim.phones[a].identity.id(), sim.phones[b].identity.id());
        sim.phones[a].crypto.has_session(kb) && sim.phones[b].crypto.has_session(ka)
    };
    let mut reached = vec![insiders[0]];
    let mut k = 0;
    while k < reached.len() {
        let a = reached[k];
        for &b in insiders {
            if !reached.contains(&b) && linked(a, b) {
                reached.push(b);
            }
        }
        k += 1;
    }
    let rest: Vec<usize> = insiders
        .iter()
        .copied()
        .filter(|i| !reached.contains(i))
        .collect();
    let smaller = if rest.len() <= reached.len() {
        rest
    } else {
        reached
    };
    let mut out: Vec<String> = smaller
        .iter()
        .map(|&i| sim.phones[i].name.clone())
        .collect();
    out.sort();
    out
}

/// Property (roadmap 1.10): removed or revoked keys never get new keys.
/// For every chat message sent in the run:
/// - its sender never sealed it for a key its own copy of the group knew
///   had left, was removed, moved or was revoked;
/// - no phone (a lost phone in a thief's hands included) can read it unless
///   it was sealed for that phone's key (or the phone wrote it).
///
/// The second half checks the keys themselves, by trying to decrypt, so a
/// sending session reused after the members changed, or a key re-shared
/// to the wrong phone, fails it.
pub fn keys_reach_only_readers(sim: &mut Sim) -> Result<(), String> {
    sim.deliver_mail();
    let log = sim.sealed_log.clone();
    for m in &log {
        if let Some(k) = m.readers.intersection(&m.barred).next() {
            return Err(readable(
                sim,
                &format!(
                    "{:?} sealed a message for {k:?}, whom its copy knew was no longer a member",
                    m.author
                ),
            ));
        }
        let mut phones: Vec<&mut crate::sim::Phone> =
            sim.phones.iter_mut().chain(sim.lost.iter_mut()).collect();
        for p in phones.iter_mut() {
            let id = p.identity.id();
            if id == m.author || m.readers.contains(&id) {
                continue;
            }
            if p.crypto.open(m.group, m.author, &m.sealed).is_ok() {
                let what = format!(
                    "{id:?} can read a message by {:?} that wasn't sealed for it (readers {:?}, barred {:?})",
                    m.author, m.readers, m.barred
                );
                drop(phones);
                return Err(readable(sim, &what));
            }
        }
    }
    Ok(())
}

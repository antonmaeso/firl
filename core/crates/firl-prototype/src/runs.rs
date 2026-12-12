//! Random runs: from one seed, a world of phones meets, chats, adds,
//! leaves, votes, unfriends, goes offline, splits, reboots and loses
//! packets; then the network heals, everyone syncs until nothing changes,
//! and the run checks that the group rules held (roadmap 1.9).
//!
//! A failing run reports its seed; [`run`] with that seed replays it.
//! Property tests (roadmap 1.10) run many seeds through this.

use crate::identity::PublicId;
use crate::message::GroupId;
use crate::sim::{Faults, Sim};
use firl_ports::MemoryStore;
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
    /// Sync rounds it took to settle after healing.
    pub rounds: usize,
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
        Ok(Ok((members, rounds))) => Ok(RunSummary {
            seed,
            trace,
            members,
            rounds,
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
) -> Result<(Vec<String>, usize), String> {
    let mut w = world(seed, config, trace)?;
    let refs: Vec<&str> = w.names.iter().map(String::as_str).collect();
    let rounds = w.rounds;
    check(&mut w.sim, w.group, &refs, &w.unfriended)
        .map(|members| (members, rounds))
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
    let owner: BTreeMap<PublicId, usize> = (0..n).map(|i| (sim.id(&names[i]), i)).collect();
    all_pairs_met(&sim, g, &refs, &owner, &met).map_err(|e| format!("after create: {e}"))?;

    let mut unfriended: BTreeSet<(usize, usize)> = BTreeSet::new();
    for step in 0..config.steps {
        let action = act(&mut sim, g, &refs, &mut met, &mut unfriended, step);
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
    out
}

/// Picks and performs one random action; returns what it did.
fn act(
    sim: &mut Sim,
    g: GroupId,
    names: &[&str],
    met: &mut BTreeSet<(usize, usize)>,
    unfriended: &mut BTreeSet<(usize, usize)>,
    step: usize,
) -> String {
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
        0..=29 => match any(sim, &active) {
            Some(w) => {
                let r = sim.try_send(names[w], g, &format!("step {step}"));
                format!("{} sends 'step {step}': {r:?}", names[w])
            }
            None => "nobody can send".into(),
        },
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
            let pairs: Vec<(usize, usize)> = met.difference(unfriended).copied().collect();
            if pairs.is_empty() {
                return "nobody to unfriend".into();
            }
            let (a, b) = pairs[sim.world.below(pairs.len() as u64) as usize];
            let (by, other) = if sim.world.chance(50) { (a, b) } else { (b, a) };
            sim.unfriend(names[by], names[other]);
            unfriended.insert((a, b));
            format!("{} unfriends {}", names[by], names[other])
        }
        76..=80 => {
            let (a, b) = (
                sim.world.below(n as u64) as usize,
                sim.world.below(n as u64) as usize,
            );
            let key = (a.min(b), a.max(b));
            if a == b || met.contains(&key) || unfriended.contains(&key) {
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

/// The invariants a settled run must meet. Returns the agreed members.
fn check(
    sim: &mut Sim,
    g: GroupId,
    names: &[&str],
    unfriended: &BTreeSet<(usize, usize)>,
) -> Result<Vec<String>, String> {
    let views = views(sim, g, names);
    // 1. The phones that see themselves as members agree on everything,
    //    and they are exactly the members they agree on.
    let insiders: Vec<usize> = (0..names.len())
        .filter(|&i| {
            views[i]
                .as_ref()
                .is_some_and(|v| v.2.contains(&names[i].to_string()))
        })
        .collect();
    let Some(&first) = insiders.first() else {
        return Ok(Vec::new()); // everyone left or was removed
    };
    let agreed = views[first].clone().expect("insider has the group");
    for &i in &insiders {
        if views[i].as_ref() != Some(&agreed) {
            return Err(format!(
                "{} and {} disagree: {:?} vs {:?}",
                names[first], names[i], agreed, views[i]
            ));
        }
    }
    let insider_names: Vec<String> = insiders.iter().map(|&i| names[i].to_string()).collect();
    if insider_names != agreed.2 {
        return Err(format!(
            "members {:?}, but phones that think they're in: {insider_names:?}",
            agreed.2
        ));
    }
    // 2. Everyone in the group has met everyone else (all-pairs rule).
    for (k, a) in insiders.iter().enumerate() {
        for b in &insiders[k + 1..] {
            let (ia, ib) = (sim.id(names[*a]), sim.id(names[*b]));
            let met = sim.phones[*a]
                .contacts
                .iter()
                .any(|c| (c.body.a == ia && c.body.b == ib) || (c.body.a == ib && c.body.b == ia));
            if !met {
                return Err(format!(
                    "{} and {} are in the group but never met",
                    names[*a], names[*b]
                ));
            }
            // 3. Unfriending makes the unfriender leave shared groups.
            if unfriended.contains(&((*a).min(*b), (*a).max(*b))) {
                return Err(format!(
                    "{} and {} are both still in the group after an unfriend",
                    names[*a], names[*b]
                ));
            }
        }
    }
    Ok(agreed.2)
}

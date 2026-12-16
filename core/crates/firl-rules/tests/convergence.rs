//! Property: phones that hold the same messages agree, whatever order they
//! arrived in (ADR 0015, ADR 0022), and whether the state was built
//! incrementally or by a full replay (ADR 0026). Messages race: random authors write
//! having seen random prefixes of each other's messages, mixing texts,
//! adds, leaves, votes and unfriends.

mod common;

use common::{chat, create, met, msg, Key};
use firl_protocol::records::{Body, ContactRevocation, Envelope, GroupRevocation, RemovalVote};
use firl_rules::{Group, REPLAY_ROUNDS};
use proptest::prelude::*;

/// One random action: (author index, what, target index, how much of each
/// other author's messages the author had seen, in tenths).
type Step = (usize, u8, usize, u8);

fn history(steps: &[Step]) -> Vec<Envelope> {
    let keys: Vec<Key> = (1..=5).map(Key::new).collect();
    // 0, 1, 2 found the group; 3 and 4 can be added. Everyone met everyone
    // except 3 and 4 (so adding both is impossible).
    let (g, c) = create(&keys[0], &[&keys[0], &keys[1], &keys[2]], "P");
    let mut by_author: Vec<Vec<Envelope>> = vec![vec![c.clone()], vec![], vec![], vec![], vec![]];
    let mut all = vec![c];
    for (i, &(who, what, target, seen)) in steps.iter().enumerate() {
        let author = &keys[who];
        let mut deps = Vec::new();
        for (o, msgs) in by_author.iter().enumerate() {
            if o != who && !msgs.is_empty() {
                // Everyone writing has seen the Create; beyond that, a random
                // prefix of each other author's messages.
                let n = ((msgs.len() * seen as usize) / 10).max(usize::from(o == 0));
                if n > 0 {
                    deps.push((&keys[o], n as u64));
                }
            }
        }
        let t = &keys[target];
        let at = 10 + i as u64;
        let body = match what % 6 {
            5 => Body::Seen,
            0 => chat(&format!("m{i}")),
            1 => Body::Add {
                member: t.pk,
                certs: keys
                    .iter()
                    .filter(|k| {
                        k.pk != t.pk
                            && !(t.pk == keys[3].pk && k.pk == keys[4].pk)
                            && !(t.pk == keys[4].pk && k.pk == keys[3].pk)
                    })
                    .map(|k| met(t, k, 1))
                    .collect(),
                guardians: vec![],
                approvals: vec![],
                recovery: vec![],
                moves: Vec::new(),
            },
            2 => Body::Leave,
            3 => Body::Vote(RemovalVote::sign(g, author.pk, t.pk, at, author.signer()).unwrap()),
            _ => Body::Revoke(GroupRevocation::Contact(
                ContactRevocation::sign(author.pk, t.pk, at, author.signer()).unwrap(),
            )),
        };
        let seq = by_author[who].len() as u64 + 1;
        let deps: Vec<(&Key, u64)> = deps;
        let env = msg(author, g, seq, &deps, at, body);
        by_author[who].push(env.clone());
        all.push(env);
    }
    all
}

/// Inserts `msgs` in this order. After every insert, the state (built
/// incrementally where possible) must equal a full replay (ADR 0026).
fn run(msgs: &[Envelope]) -> Group {
    let mut g = Group::new(msgs[0].group);
    for m in msgs {
        let _ = g.insert(m.clone());
        assert!(g.matches_full_replay(), "incremental state != full replay");
    }
    g
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn same_messages_same_state_in_any_order(
        steps in proptest::collection::vec((0usize..5, any::<u8>(), 0usize..5, 0u8..=10), 1..14),
        seed in any::<u64>(),
    ) {
        let msgs = history(&steps);
        let mut shuffled = msgs.clone();
        // Deterministic shuffle from `seed`.
        let mut s = seed;
        for i in (1..shuffled.len()).rev() {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            shuffled.swap(i, (s >> 33) as usize % (i + 1));
        }
        let mut reversed = msgs.clone();
        reversed.reverse();
        let (a, b, c) = (run(&msgs), run(&shuffled), run(&reversed));
        // The 8-round bound on cut-off replay is part of the rules (K7,
        // ADR 0053): whether or not a history reaches it, every delivery
        // order gives the same outcomes (checked above) and never more
        // rounds than the bound allows.
        for g in [&a, &b, &c] {
            prop_assert!(g.most_replay_rounds() <= REPLAY_ROUNDS + 1);
        }
        prop_assert_eq!(a.outcomes_in_order(), b.outcomes_in_order());
        prop_assert_eq!(a.outcomes_in_order(), c.outcomes_in_order());
        prop_assert_eq!(a.active_members(), b.active_members());
        prop_assert_eq!(a.pending_count(), b.pending_count());
        // Never two members who haven't met (3 and 4).
        let active = a.active_members();
        prop_assert!(!(active.contains(&Key::new(4).pk) && active.contains(&Key::new(5).pk)));
        // Never two active members with an unfriend between them in the log
        // (nobody meets again in these histories).
        for m in &msgs {
            if let Body::Revoke(GroupRevocation::Contact(c)) = &m.body {
                if a.has(m.author, m.seq) && c.verify().is_ok() {
                    prop_assert!(
                        !(active.contains(&c.by) && active.contains(&c.other)),
                        "unfriended pair both active"
                    );
                }
            }
        }
    }
}

#[test]
fn a_history_with_a_cut_off_records_its_replay_rounds() {
    // K7 (ADR 0053): a history whose removals void earlier messages needs
    // more than one round, and the group records it
    // (`racing_removals_that_undo_each_other_stop_at_the_round_bound_k7`
    // shows one that reaches the bound).
    let steps: Vec<Step> = vec![
        (1, 1, 3, 10),
        (3, 0, 0, 10),
        (0, 3, 3, 0),
        (2, 3, 3, 0),
        (3, 0, 0, 10),
        (1, 2, 0, 3),
        (2, 4, 1, 5),
    ];
    let msgs = history(&steps);
    let mut reversed = msgs.clone();
    reversed.reverse();
    let g = run(&reversed);
    let most = g.most_replay_rounds();
    assert!((2..REPLAY_ROUNDS).contains(&most), "{most}");
}

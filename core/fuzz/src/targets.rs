//! The fuzz targets. Each takes any bytes and must not panic, hang or run
//! out of memory; the asserts are properties the decoders promise.
//!
//! The first byte(s) of an input often choose what to decode, so one target
//! covers several decoders of the same kind.

use crate::fixture::{World, NOW, PICKLE};
use firl_crypto::recovery::RecoverySecret;
use firl_engine::sessions::Sessions;
use firl_engine::sync::{
    admit, learn_exit, open_reply, respond, Planner, Request, Response, Summary, VersionVector,
};
use firl_node::meet::MeetCode;
use firl_node::Node;
use firl_protocol::records::{
    Approval, ApprovalRevocation, Authority, ContactRevocation, DeviceKeys, Direct, DirectPlain,
    EndpointCert, Envelope, GuardianCert, GuardianshipEnd, KeyChangeCancel, KeyRevocation,
    KeyRotation, MetCert, Packet, PacketFrame, ProofSet, RecoveryCert, RemovalVote, Sealed,
};
use firl_protocol::{
    decode_canonical, encode, from_frame, read_header, to_frame, ProtocolVersion, Record,
};
use firl_rules::Group;
use firl_types::{PublicKey, Signature};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::sync::{Mutex, OnceLock};

/// Decodes a framed record; accepted bytes must be the canonical frame.
fn framed<R: Record>(bytes: &[u8]) -> Option<R> {
    let r = from_frame::<R>(bytes).ok()?;
    assert_eq!(
        to_frame(&r),
        bytes,
        "from_frame accepted non-canonical bytes"
    );
    Some(r)
}

/// Decodes an unframed value; accepted bytes must be canonical.
fn canonical<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let v = decode_canonical::<T>(bytes).ok()?;
    assert_eq!(
        encode(&v),
        bytes,
        "decode_canonical accepted non-canonical bytes"
    );
    Some(v)
}

/// The decoders [`frame`] chooses from with its first byte.
pub const FRAME_DECODERS: usize = 19;

/// Every signed record, as a frame (`firl_protocol::from_frame`), then its
/// own self-check; plus `DirectPlain` and `ProofSet` (unframed), and the
/// header alone. A decoded `Envelope` also goes into an empty group copy
/// (`firl_rules::Group::insert`). First byte: which decoder.
pub fn frame(data: &[u8]) {
    let Some((&which, bytes)) = data.split_first() else {
        return;
    };
    let _ = read_header(bytes);
    match which as usize % FRAME_DECODERS {
        0 => drop(framed::<MetCert>(bytes).map(|r| r.verify())),
        1 => drop(framed::<GuardianCert>(bytes).map(|r| r.verify())),
        2 => drop(framed::<Approval>(bytes).map(|r| r.verify())),
        3 => {
            if let Some(env) = framed::<Envelope>(bytes) {
                let _ = env.verify_sig();
                let _ = Group::new(env.group).insert(env);
            }
        }
        4 => drop(framed::<KeyRotation>(bytes).map(|r| r.verify())),
        5 => drop(framed::<KeyRevocation>(bytes).map(|r| r.verify())),
        6 => drop(framed::<ContactRevocation>(bytes).map(|r| r.verify())),
        7 => drop(framed::<ApprovalRevocation>(bytes).map(|r| r.verify())),
        8 => drop(framed::<GuardianshipEnd>(bytes).map(|r| r.verify())),
        9 => drop(framed::<RemovalVote>(bytes).map(|r| r.verify())),
        10 => drop(framed::<RecoveryCert>(bytes).map(|r| r.verify())),
        11 => drop(framed::<KeyChangeCancel>(bytes).map(|r| r.verify())),
        12 => drop(framed::<DeviceKeys>(bytes).map(|r| r.verify())),
        13 => drop(framed::<Direct>(bytes)),
        14 => drop(framed::<EndpointCert>(bytes).map(|r| r.verify())),
        15 => drop(framed::<PacketFrame>(bytes)),
        16 => drop(canonical::<DirectPlain>(bytes)),
        17 => drop(canonical::<ProofSet>(bytes).map(|p| check_proofs(&p))),
        _ => {}
    }
}

fn check_proofs(p: &ProofSet) {
    for c in &p.certs {
        let _ = c.verify();
    }
    for g in &p.guardians {
        let _ = g.verify();
    }
    for a in &p.approvals {
        let _ = a.verify();
    }
    for r in &p.recovery {
        let _ = r.verify();
    }
    for m in &p.moves {
        let _ = m.rotation.verify();
    }
}

/// A packet from the network, as the driver reads it
/// (`from_frame::<PacketFrame>`), then what is inside: certs and proofs
/// checked, the sync request in an `Ask` decoded.
pub fn packet(data: &[u8]) {
    let Some(frame) = framed::<PacketFrame>(data) else {
        return;
    };
    match frame.packet {
        Packet::Cert(c) => drop(c.verify()),
        Packet::Ask { request, .. } => drop(canonical::<Request>(&request)),
        Packet::Proofs(p) => check_proofs(&p),
        Packet::Meet {
            device_keys, cert, ..
        } => {
            let _ = device_keys.verify();
            let _ = cert.verify();
        }
        Packet::LostCert(c) => drop(c.verify()),
        Packet::VouchAsk(body) => drop(body.signing_bytes()),
        Packet::Vouch { body, sig } => {
            // As `firl-node`'s `on_vouch`: the signer must be one of the
            // friends named in the body.
            let bytes = body.signing_bytes();
            if let Authority::Friends(ks) = &body.authority {
                for k in ks {
                    let _ = firl_crypto::verify(k, &bytes, &sig);
                }
            }
        }
        Packet::Vouched(r) => drop(r.verify()),
        Packet::Direct(_)
        | Packet::Reply { .. }
        | Packet::Poke { .. }
        | Packet::ProofsAsk { .. }
        | Packet::Ack
        | Packet::Refused
        | Packet::MailboxDeposit { .. }
        | Packet::MailboxFetch { .. }
        | Packet::MailboxBlobs(_)
        | Packet::MailboxAck { .. }
        | Packet::MailboxKept { .. }
        | Packet::MailboxPass { .. }
        | Packet::MailboxPassed { .. } => {}
        // The words packets are fuzzed by `words` below.
        _ => {}
    }
}

/// Sync requests and replies (`firl_engine::sync`). First byte: 0, a
/// `Request`, answered by Alice's copy of the group for Bob (a member) and
/// for a stranger; 1, a `Response` (what an opened reply holds), applied to
/// a copy of Alice's group as `firl-node` does (`admit`, `insert`,
/// `learn_exit`, the planner); 2, a `Summary`, given to the planner.
pub fn sync(data: &[u8]) {
    let Some((&which, bytes)) = data.split_first() else {
        return;
    };
    let w = World::get();
    match which % 3 {
        0 => {
            if let Some(req) = canonical::<Request>(bytes) {
                let _ = respond(&w.alice_group, w.bob, &req);
                let _ = respond(&w.alice_group, PublicKey([2; 33]), &req);
            }
        }
        1 => match canonical::<Response>(bytes) {
            Some(Response::Messages(envs)) => {
                let mut g = w.alice_group.clone();
                for env in envs {
                    if admit(&g, &env, NOW).is_ok() {
                        let _ = g.insert(env);
                    }
                }
            }
            Some(Response::Denied { proof }) => {
                let mut g = w.alice_group.clone();
                let _ = learn_exit(&mut g, w.alice.id(), proof, NOW);
            }
            Some(Response::Summary(s)) => plan(&w.alice_group, w.bob, s),
            None => {}
        },
        _ => {
            if let Some(s) = canonical::<Summary>(bytes) {
                plan(&w.alice_group, w.bob, s);
            }
        }
    }
}

/// Plans from any summary, however large its claims: planning is bounded
/// per summary and per window since K47 (ADR 0052), so no limit is needed
/// here.
fn plan(group: &Group, peer: PublicKey, theirs: Summary) {
    let mine = VersionVector(group.version_vector());
    let mut planner = Planner::new(mine);
    let fetches = planner.on_summary(peer, theirs.clone());
    for f in fetches.iter().take(3) {
        planner.on_received(f.author, f.from);
    }
    let _ = planner.on_summary(PublicKey([2; 33]), theirs);
    let _ = planner.next_window();
    let _ = planner.on_peer_failed(peer);
    let _ = planner.next_window();
    let _ = planner.outstanding();
}

fn alice_node() -> &'static Mutex<Node> {
    static NODE: OnceLock<Mutex<Node>> = OnceLock::new();
    NODE.get_or_init(|| Mutex::new(World::get().open_alice()))
}

/// A pasted meeting code (`MeetCode::from_text`, then `Node::whose_code`,
/// which checks the keys and signatures inside). A decoded code re-encodes
/// to a code that decodes to the same bytes.
pub fn meet_code(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Some(code) = MeetCode::from_text(text) {
        let again = MeetCode::from_text(&code.to_text()).expect("own code reads back");
        assert_eq!(encode(&again), encode(&code));
    }
    let node = alice_node().lock().unwrap_or_else(|e| e.into_inner());
    let _ = node.whose_code(text, NOW);
}

/// The meeting by touch (ADR 0045). The first byte chooses: 0, a touch
/// (`Touch::from_bytes`; an accepted one re-encodes to the same bytes);
/// 1, a meeting frame (`firl_meet::from_frame`, the same); 2, a frame to a
/// phone that just gave a touch (`Node::answer_meeting`, which always
/// answers with a meeting frame); 3, a touch handed to that phone
/// (`Node::touched`).
pub fn meeting(data: &[u8]) {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    match mode % 4 {
        0 => {
            if let Ok(t) = firl_meet::Touch::from_bytes(rest) {
                assert_eq!(
                    t.to_bytes(),
                    rest,
                    "from_bytes accepted non-canonical bytes"
                );
            }
        }
        1 => {
            if let Some(m) = firl_meet::from_frame(rest) {
                assert_eq!(
                    firl_meet::to_frame(&m),
                    rest,
                    "from_frame accepted non-canonical bytes"
                );
            }
        }
        2 => {
            let mut node = alice_node().lock().unwrap_or_else(|e| e.into_inner());
            node.touch_offer(NOW).expect("alice has an endpoint");
            let (answer, _) = node.answer_meeting([9; 32], rest, NOW);
            assert!(
                firl_meet::from_frame(&answer).is_some(),
                "always a meeting frame"
            );
        }
        _ => {
            let mut node = alice_node().lock().unwrap_or_else(|e| e.into_inner());
            node.touch_offer(NOW).expect("alice has an endpoint");
            let _ = node.touched(rest, NOW);
        }
    }
}

/// The recovery secret's 24 words (`RecoverySecret::from_words`) and its
/// QR payload (`from_qr_payload`). A decoded secret writes back the same
/// QR bytes and words that give the same key.
pub fn recovery(data: &[u8]) {
    if let Ok(s) = RecoverySecret::from_qr_payload(data) {
        assert_eq!(s.qr_payload().as_slice(), data);
    }
    if let Ok(text) = std::str::from_utf8(data) {
        if let Ok(s) = RecoverySecret::from_words(text) {
            let again = RecoverySecret::from_words(&s.words()).expect("own words read back");
            assert_eq!(again.public_key(), s.public_key());
        }
    }
}

/// Keys and signatures from outside (`firl_crypto`): `parse_public_key`,
/// `signature_from_der`, `signature_from_raw` (results are fixed points),
/// and `verify` on `key (33) ‖ signature (64) ‖ message`.
pub fn crypto(data: &[u8]) {
    if let Ok(k) = firl_crypto::parse_public_key(data) {
        assert_eq!(firl_crypto::parse_public_key(&k.0), Ok(k));
    }
    for sig in [
        firl_crypto::signature_from_der(data),
        firl_crypto::signature_from_raw(data),
    ]
    .into_iter()
    .flatten()
    {
        assert_eq!(firl_crypto::signature_from_raw(&sig.0), Ok(sig));
    }
    if data.len() >= 97 {
        let key = PublicKey(data[..33].try_into().expect("33 bytes"));
        let sig = Signature(data[33..97].try_into().expect("64 bytes"));
        let _ = firl_crypto::verify(&key, &data[97..], &sig);
    }
}

/// The modes [`direct`] chooses from with its first byte.
pub const DIRECT_MODES: u8 = 5;

/// Olm and Megolm input to Alice's sessions (`firl_engine::sessions`).
/// Bytes: mode, flags, payload. Modes: 0, a pairwise message from Bob with
/// this ciphertext (`Sessions::receive`, which also decodes the
/// `DirectPlain` inside); 1, a framed `Direct` from anyone; 2, a chat
/// ciphertext in Bob's Megolm session (`Sessions::open`; flag 1: the first
/// 32 bytes name the session); 3, saved sessions (`Sessions::restore`);
/// 4, a sealed sync reply from Bob (`open_reply`). Flag 1 in modes 0 and
/// 4: a pre-key message.
pub fn direct(data: &[u8]) {
    let [mode, flags, payload @ ..] = data else {
        return;
    };
    let w = World::get();
    let me = w.alice.id();
    let from_bob = |ciphertext: &[u8]| Direct {
        version: ProtocolVersion::CURRENT,
        from: w.bob,
        to: me,
        prekey: flags & 1 == 1,
        ciphertext: ciphertext.to_vec(),
    };
    match mode % DIRECT_MODES {
        0 => drop(w.restore_alice_sessions().receive(&from_bob(payload))),
        1 => {
            if let Some(d) = framed::<Direct>(payload) {
                let _ = w.restore_alice_sessions().receive(&d);
            }
        }
        2 => {
            let (session, ciphertext) = match (flags & 1, payload.split_first_chunk::<32>()) {
                (1, Some((s, rest))) => (*s, rest),
                _ => (w.bob_session, payload),
            };
            let sealed = Sealed {
                session,
                ciphertext: ciphertext.to_vec(),
            };
            let _ = w.restore_alice_sessions().open(w.group, w.bob, &sealed);
        }
        3 => drop(Sessions::restore(me, payload, &PICKLE)),
        _ => {
            let mut s = w.restore_alice_sessions();
            let _ = open_reply(&mut s, w.bob, w.group, &from_bob(payload));
        }
    }
}

/// The modes [`node_packet`] chooses from with its first byte.
pub const NODE_MODES: u8 = 6;

/// A packet reaching Alice's phone (`firl_node::Node`), from Bob (a
/// contact and member) or, with flag 2, a stranger. Bytes: mode, flags,
/// payload. Modes: 0, a packet frame (`Cert` goes to `accept_cert`, the
/// rest to `handle`); 1, a packet decoded leniently (any postcard, to reach
/// `handle` more often); 2, an `Ask` with this sync request; 3, a `Direct`
/// with this ciphertext; 4, the answer to Alice's sync request, a `Reply`
/// sealed with this ciphertext (`on_sync_reply`); 5, a leniently decoded
/// packet as that answer. Flag 1: a pre-key message.
pub fn node_packet(data: &[u8]) {
    let [mode, flags, payload @ ..] = data else {
        return;
    };
    let w = World::get();
    let mut node = w.open_alice();
    let me = node.id();
    let from = if flags & 2 == 2 {
        PublicKey([2; 33])
    } else {
        w.bob
    };
    let sealed = || Direct {
        version: ProtocolVersion::CURRENT,
        from,
        to: me,
        prekey: flags & 1 == 1,
        ciphertext: payload.to_vec(),
    };
    let lenient = || postcard::from_bytes::<Packet>(payload).ok();
    let incoming = match mode % NODE_MODES {
        0 => framed::<PacketFrame>(payload).map(|f| f.packet),
        1 => lenient(),
        2 => Some(Packet::Ask {
            group: w.group,
            request: payload.to_vec(),
        }),
        3 => Some(Packet::Direct(sealed())),
        4 => {
            let answer = Packet::Reply {
                group: w.group,
                sealed: sealed(),
            };
            return sync_answer(&mut node, w, Some(answer));
        }
        _ => return sync_answer(&mut node, w, lenient()),
    };
    let Some(packet) = incoming else {
        return;
    };
    if let Packet::Cert(cert) = &packet {
        let _ = node.accept_cert(&w.bob_cert.endpoint, cert);
        return;
    }
    let mut to_sync = Vec::new();
    let _ = node.handle(from, packet, NOW, &mut to_sync);
    let _ = node.messages(w.group);
}

/// Alice asks Bob about the group and gets `answer` (if it decoded).
fn sync_answer(node: &mut Node, w: &World, answer: Option<Packet>) {
    let Some(answer) = answer else {
        return;
    };
    let mut run = node.begin_sync_from(w.group, w.bob);
    if run.next_request().is_none() {
        return;
    }
    let _ = node.on_sync_reply(&mut run, Some(answer), NOW);
    // Whatever it led to: every further request goes unanswered.
    while run.next_request().is_some() {
        let _ = node.on_sync_reply(&mut run, None, NOW);
    }
    let _ = node.finish_sync(run, NOW);
    let _ = node.messages(w.group);
}

/// Tables the phone may hold, beyond those in the fixture's store.
const MORE_TABLES: [&str; 6] = ["removed", "farewells", "unsent", "holds", "read", "outbox"];

/// The table names [`store_load`] chooses from, in order.
pub fn store_tables() -> Vec<String> {
    let mut names: Vec<String> = World::get().alice_store.keys().cloned().collect();
    names.extend(MORE_TABLES.iter().map(|t| t.to_string()));
    names.sort();
    names.dedup();
    names
}

/// A damaged or tampered store (`Node::open`: every saved record, the
/// encryption sessions, the numbers and keys in table keys). Bytes: table,
/// entry, op, payload. Ops: 0, the entry's value becomes the payload; 1,
/// the payload is a new key with the entry's value; 2, the entry is
/// removed; 3, payload = key length ‖ key ‖ value, a new entry.
pub fn store_load(data: &[u8]) {
    let [table, entry, op, payload @ ..] = data else {
        return;
    };
    let w = World::get();
    let names = store_tables();
    let name = &names[*table as usize % names.len()];
    let mut tables = w.alice_store.clone();
    let t = tables.entry(name.clone()).or_default();
    let chosen = (!t.is_empty())
        .then(|| t.keys().nth(*entry as usize % t.len()).cloned())
        .flatten();
    match (op % 4, chosen) {
        (0, Some(k)) => drop(t.insert(k, payload.to_vec())),
        (1, Some(k)) => {
            let v = t[&k].clone();
            t.insert(payload.to_vec(), v);
        }
        (2, Some(k)) => drop(t.remove(&k)),
        (3, _) | (_, None) => {
            let (n, rest) = payload.split_first().map_or((0, payload), |(n, r)| (*n, r));
            let (k, v) = rest.split_at((n as usize).min(rest.len()));
            t.insert(k.to_vec(), v.to_vec());
        }
        _ => unreachable!(),
    }
    let store = crate::snap::SnapStore::from_tables(&tables);
    if let Ok(mut node) = Node::open(w.alice.clone(), Box::new(store), PICKLE) {
        let groups: Vec<_> = node.groups().map(|(g, _)| *g).collect();
        for g in groups {
            let _ = node.messages(g);
        }
        let _ = node.contacts().count();
    }
}

/// A key attestation proof (ADR 0060): any bytes are read without panicking,
/// under Google's roots; nothing made up is ever accepted.
pub fn attestation(data: &[u8]) {
    let key = firl_types::PublicKey([2; 33]);
    let policy = firl_attest::Policy::google();
    assert!(
        firl_attest::verify(&policy, &key, data, NOW).is_err(),
        "a made-up key passed attestation"
    );
}

/// Words and friends (ADR 0069), from outside: a friend's point is checked
/// without panicking; a packet that decodes re-encodes to the same bytes (the
/// encoding is canonical); and any text of words either reads or refuses.
pub fn words(data: &[u8]) {
    let _ = firl_crypto::words_protocol::check_point(data);
    if let Ok(p) = firl_protocol::decode_canonical::<firl_protocol::records::Packet>(data) {
        assert_eq!(firl_protocol::encode(&p), data, "packets have one encoding");
    }
    if let Ok(text) = std::str::from_utf8(data) {
        let list: Vec<String> = text.split(' ').map(String::from).collect();
        let _ = firl_crypto::words::canonical_words(&list);
    }
}

/// Group logs with the words path (ADR 0069, K220). A group of three people
/// and a recovery cert, then up to 64 entries chosen by `data` (8 bytes each):
/// words moves signed by the recovery key, sightings, applies, cancels and
/// leaves, in any order and with any times. Refused entries are fine; what
/// must hold: nothing panics, and the incremental state equals a full replay.
pub fn group_log(data: &[u8]) {
    use crate::rules_common::{create_with_recovery, msg, recovery_cert, rotation, Key};
    use firl_protocol::records::{Authority, Body, EntryRef, KeyChange, KeyChangeCancel};
    let members: Vec<Key> = (1..=3).map(Key::new).collect();
    let r = Key::new(10);
    let friends: Vec<Key> = (11..=13).map(Key::new).collect();
    let fr: Vec<&Key> = friends.iter().collect();
    let cert = recovery_cert(&members[0], Some(&r), &fr);
    let refs: Vec<&Key> = members.iter().collect();
    let (g, create) = create_with_recovery(&members[0], &refs, vec![cert]);
    let mut group = Group::new(g);
    let _ = group.insert(create);
    let mut seqs = [1u64; 3];
    for chunk in data.chunks(8).filter(|c| c.len() == 8).take(64) {
        let who = (chunk[1] % 3) as usize;
        let other = (chunk[2] % 3) as usize;
        let seq_of = (chunk[3] % 4) as u64 + 1;
        let at = 1_000
            + u64::from(u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]])) % 400_000;
        seqs[who] += 1;
        let body = match chunk[0] % 4 {
            0 => {
                // A words move of `other` to a fresh key, dated `at`.
                let new = Key::new(20 + (chunk[2] >> 2) % 3);
                let mv = rotation(
                    &members[other],
                    &new,
                    at,
                    Authority::Words(r.pk),
                    &[&r],
                    None,
                );
                Body::KeyChange(mv)
            }
            1 => Body::KeyChange(KeyChange::WordsSeen(EntryRef {
                author: members[other].pk,
                seq: seq_of,
            })),
            2 => Body::KeyChange(KeyChange::WordsApply(EntryRef {
                author: members[other].pk,
                seq: seq_of,
            })),
            _ => {
                let c = KeyChangeCancel::sign(members[who].pk, at, members[who].signer())
                    .expect("infallible");
                Body::KeyChange(KeyChange::Cancel(c))
            }
        };
        let env = msg(&members[who], g, seqs[who], &[], at, body);
        let _ = group.insert(env);
    }
    assert!(
        group.matches_full_replay(),
        "incremental state != full replay"
    );
}

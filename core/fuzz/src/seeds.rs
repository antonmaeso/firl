//! Starting inputs for each target, from the fixture's real traffic and
//! storage, so fuzzing starts from bytes that decode. `examples/write_seeds.rs` saves
//! them as cargo-fuzz corpora; `tests/seeds.rs` runs them on stable.

use crate::fixture::World;
use crate::targets;
use firl_crypto::recovery::RecoverySecret;
use firl_engine::sync::{Request, Response, Summary};
use firl_protocol::records::{
    DirectBody, DirectPlain, EndpointCert, Envelope, Packet, PacketFrame, RelayNote,
};
use firl_protocol::{encode, to_frame, ProtocolVersion};

/// A target: its name and function.
pub type Target = (&'static str, fn(&[u8]));

/// Every target, by name (the names of the `fuzz_targets/` binaries).
pub const TARGETS: [Target; 13] = [
    ("frame", targets::frame),
    ("packet", targets::packet),
    ("sync", targets::sync),
    ("meet_code", targets::meet_code),
    ("recovery", targets::recovery),
    ("crypto", targets::crypto),
    ("direct", targets::direct),
    ("node_packet", targets::node_packet),
    ("store_load", targets::store_load),
    ("meeting", targets::meeting),
    ("attestation", targets::attestation),
    ("group_log", targets::group_log),
    ("words", targets::words),
];

fn with(prefix: &[u8], bytes: &[u8]) -> Vec<u8> {
    [prefix, bytes].concat()
}

fn envelopes(w: &World) -> Vec<Envelope> {
    w.alice_group.envelopes().cloned().collect()
}

fn packet_frames(w: &World) -> Vec<Vec<u8>> {
    w.packets
        .iter()
        .map(|p| to_frame(&PacketFrame::new(p.clone())))
        .collect()
}

/// The seeds for target `name` (empty for an unknown name).
pub fn seeds(name: &str) -> Vec<Vec<u8>> {
    let w = World::get();
    match name {
        "frame" => frame(w),
        "packet" => packet_frames(w),
        "group_log" => vec![vec![0; 8], (0..64u8).collect()],
        "sync" => sync(w),
        "meet_code" => vec![
            w.bob_code.clone().into_bytes(),
            format!("  {}\n", w.bob_code.to_uppercase()).into_bytes(),
        ],
        "recovery" => {
            let s = RecoverySecret::from_entropy([3; 32]);
            vec![s.qr_payload().to_vec(), s.words().as_bytes().to_vec()]
        }
        "crypto" => crypto(&w.bob_cert),
        "direct" => direct(w),
        "node_packet" => node_packet(w),
        "store_load" => store_load(w),
        "meeting" => meeting(),
        "attestation" => attestation(),
        "words" => vec![
            b"abandon ability able about above absent".to_vec(),
            firl_protocol::encode(&firl_protocol::records::Packet::WordsHoldAsk { salt: None }),
        ],
        _ => Vec::new(),
    }
}

fn frame(w: &World) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for env in envelopes(w) {
        out.push(with(&[3], &to_frame(&env)));
    }
    for d in &w.directs {
        out.push(with(&[13], &to_frame(d)));
    }
    out.push(with(&[14], &to_frame(&w.bob_cert)));
    out.push(with(&[12], &w.alice_store["me"][b"device".as_slice()]));
    for p in &w.packets {
        if let Packet::Proofs(ps) = p {
            for c in &ps.certs {
                out.push(with(&[0], &to_frame(c)));
            }
            out.push(with(&[17], &encode(ps)));
        }
        if let Packet::Meet { device_keys, .. } = p {
            out.push(with(&[12], &to_frame(device_keys)));
        }
    }
    for f in packet_frames(w) {
        out.push(with(&[15], &f));
    }
    let plain = DirectPlain {
        version: ProtocolVersion::CURRENT,
        body: DirectBody::Hello,
    };
    out.push(with(&[16], &encode(&plain)));
    let plain = DirectPlain {
        version: ProtocolVersion::CURRENT,
        body: DirectBody::Relay(RelayNote::Answer { key: Some([7; 32]) }),
    };
    out.push(with(&[16], &encode(&plain)));
    out
}

fn sync(w: &World) -> Vec<Vec<u8>> {
    let summary = Summary::of(&w.alice_group);
    vec![
        with(&[0], &encode(&Request::Summary)),
        with(
            &[0],
            &encode(&Request::Fetch {
                author: w.bob,
                from: 1,
                to: 5,
            }),
        ),
        with(&[1], &encode(&Response::Messages(envelopes(w)))),
        with(
            &[1],
            &encode(&Response::Denied {
                proof: envelopes(w),
            }),
        ),
        with(&[1], &encode(&Response::Summary(summary.clone()))),
        with(&[2], &encode(&summary)),
    ]
}

fn crypto(cert: &EndpointCert) -> Vec<Vec<u8>> {
    vec![
        cert.identity.0.to_vec(),
        cert.sig.0.to_vec(),
        [&cert.identity.0[..], &cert.sig.0[..], &cert.signing_bytes()].concat(),
    ]
}

fn direct(w: &World) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for d in &w.directs {
        out.push(with(&[0, u8::from(d.prekey)], &d.ciphertext));
        out.push(with(&[1, 0], &to_frame(d)));
    }
    for (_, _, sealed) in w.alice_group.chats() {
        out.push(with(&[2, 0], &sealed.ciphertext));
        out.push(with(
            &[2, 1],
            &[&sealed.session[..], &sealed.ciphertext].concat(),
        ));
    }
    out.push(with(&[3, 0], &w.alice_sessions()));
    for p in &w.packets {
        if let Packet::Reply { sealed, .. } = p {
            out.push(with(&[4, u8::from(sealed.prekey)], &sealed.ciphertext));
        }
    }
    out
}

fn node_packet(w: &World) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for (p, f) in w.packets.iter().zip(packet_frames(w)) {
        out.push(with(&[0, 0], &f));
        out.push(with(&[1, 0], &encode(p)));
        match p {
            Packet::Ask { request, .. } => out.push(with(&[2, 0], request)),
            Packet::Direct(d) => out.push(with(&[3, u8::from(d.prekey)], &d.ciphertext)),
            Packet::Reply { sealed, .. } => {
                out.push(with(&[4, u8::from(sealed.prekey)], &sealed.ciphertext));
                out.push(with(&[5, 0], &encode(p)));
            }
            _ => {}
        }
    }
    out
}

fn store_load(w: &World) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for (ti, name) in targets::store_tables().iter().enumerate() {
        let Some(t) = w.alice_store.get(name) else {
            continue;
        };
        for (ei, (k, v)) in t.iter().enumerate() {
            let (ti, ei) = (ti as u8, ei as u8);
            out.push(with(&[ti, ei, 0], v));
            out.push(with(&[ti, ei, 1], k));
        }
    }
    out
}

/// A real touch, and the Hello and Noise frames of a real handshake.
fn meeting() -> Vec<Vec<u8>> {
    use firl_meet::{to_frame, Initiator, Msg, Offer, Responder};
    let a = Offer::new(
        [1; 32],
        Some("https://relay.test".into()),
        crate::fixture::NOW,
        [1; 64],
    );
    let b = Offer::new([2; 32], None, crate::fixture::NOW, [2; 64]);
    let touch = a.touch().to_bytes();
    let (mut init, hello) = Initiator::start(a, b.touch().clone(), crate::fixture::NOW).unwrap();
    let mut resp = Responder::new(b, None);
    let commit = resp
        .on_hello(&hello, &[1; 32], crate::fixture::NOW)
        .unwrap();
    let noise1 = init.on_commit(&commit, crate::fixture::NOW).unwrap();
    let mut out = vec![with(&[0], &touch), with(&[3], &touch)];
    for m in [&hello, &commit, &noise1, &Msg::Shown] {
        out.push(with(&[1], &to_frame(m)));
        out.push(with(&[2], &to_frame(m)));
    }
    out
}

/// Google's two roots as one-certificate chains (RSA and P-384): read,
/// signature-checked and anchored, then refused for having no attestation.
fn attestation() -> Vec<Vec<u8>> {
    let rsa = include_bytes!("../../crates/firl-attest/src/roots/google-rsa-f92009e853b6b045.der");
    let ec = include_bytes!("../../crates/firl-attest/src/roots/google-key-attestation-ca1.der");
    vec![
        firl_attest::encode_android(&[rsa.to_vec()]).unwrap(),
        firl_attest::encode_android(&[ec.to_vec()]).unwrap(),
        firl_attest::encode_android(&[ec.to_vec(), rsa.to_vec()]).unwrap(),
    ]
}

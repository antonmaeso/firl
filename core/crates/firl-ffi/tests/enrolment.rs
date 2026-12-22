//! Words-and-friends setup through the app's calls (ADR 0069): the owner
//! makes the words, enrols three friends one at a time, and finishes. Each
//! friend's phone makes its RSA key for the setup and answers the owner's
//! blinded asks. The stand-ins are software keys (dev build: attestation is
//! skipped), so this tests the calls and their order, not the hardware.

use firl_ffi::{
    Event, EventListener, FirlNode, FriendKey, KeyError, KeyOp, KeyOpResult, WordsShape, WordsState,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TEST_RSA_N: &str = "b6fa7dca6943750df6e7ac8827d224b04bd825f9e09a6cd2141c55852ec03ea999680c0a83add10bae7148125bf871b5bdd50fd1dcbe099f5691b2edb5414d4a957d6e97f42a22f3ccdcafe32c87400b31d92f1251be267c5e3ab8bd480275ab3a5f978196e2942465bb9925ca9010eb4640e9ba11d3f4259fb0f6cf5a81968a5a36179f099f93d4f23cb76c6756dde4bf1af47a60370c42564590a265369f3bb2786e72f2dad74cbc801c9b41a254ad23338a5cc1e20a9e2773dc13500c0049ab2fc22263cf79984df0f79585f28d4de2eddf6dcd41ac755b3b8127d7df18721917586acaa3ca10cd85bcfa5797343aefbb670e25b64c13a7596c0b1e3c15e3";
const TEST_RSA_D: &str = "b12f633bec2ebc5ce7687433ec8b9ba773ea3cebf948d073a5b1c246937ce9b105b23166c5183dc3d80a2e4648f50df77579aa360851a5b3bbfa9e8f7ce35d5b09e34a82ae9756fd4ab5b14484cbfb825ba4f9e5fd6dea8aa81ca8e3f1a52018cd0fe0004701e57e515d15f1f873054f2eda90f9f3659198154921d6acc7abe36e058638a8af5f70103accb639fd55b7bfbd2b288ad39149feb4404e7c9f28dc757d912740e35c7907bfd3d7dcaa2e19ade9f6cd81487e532d68f5c964a0c7be7c7e82ab3f8ed881be47fd2546a50d610658a2429323dead05796222116b7d25b053708004beaa9de3cd01280c2c76a82813bb639a2cf3e31bb17660cfb174b1";

fn hex_bytes(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[derive(Default)]
struct Log(Mutex<Vec<Event>>);

impl EventListener for Log {
    fn on_event(&self, event: Event) {
        self.0.lock().unwrap().push(event);
    }
}

/// A software stand-in for the phone's hardware key: it queues each operation
/// and the pump answers it.
#[derive(Default)]
struct SoftKey {
    ops: Mutex<Vec<(String, KeyOp)>>,
}

impl FriendKey for SoftKey {
    fn create_keys(&self) -> Result<(), KeyError> {
        Ok(())
    }
    fn public_key(&self) -> Result<Vec<u8>, KeyError> {
        Ok(vec![2; 33])
    }
    fn start_op(&self, request_id: String, op: KeyOp) {
        self.ops.lock().unwrap().push((request_id, op));
    }
}

/// The software answer to one operation.
fn answer(op: &KeyOp) -> Vec<u8> {
    match op {
        KeyOp::Hmac { input } => blake3::keyed_hash(&[7; 32], input).as_bytes().to_vec(),
        KeyOp::MakeRsa { .. } => {
            // The modulus, then the attestation (not checked in dev builds).
            let mut out = hex_bytes(TEST_RSA_N);
            out.extend([5u8; 40]);
            out
        }
        KeyOp::RsaDecrypt { message } => {
            let key = firl_crypto::rsa_exchange::friend_key(
                &hex_bytes(TEST_RSA_N),
                firl_crypto::rsa_exchange::RSA_E,
            )
            .unwrap();
            firl_crypto::rsa_exchange::software_chip(&key, &hex_bytes(TEST_RSA_D), message)
                .unwrap()
                .to_vec()
        }
        KeyOp::Agree { .. } => Vec::new(),
    }
}

/// Plays the phone's app: answers the key operations, starts the key makings
/// and the share answers as they wait.
async fn pump(node: Arc<FirlNode>, key: Arc<SoftKey>) {
    loop {
        let _ = node.start_friend_key_makes();
        for request in node.share_requests() {
            let _ = node.answer_share_request(request.id);
        }
        let ops = std::mem::take(&mut *key.ops.lock().unwrap());
        for (request_id, op) in ops {
            let output = answer(&op);
            node.finish_key_op(KeyOpResult {
                request_id,
                output,
                error: None,
            });
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn open(dir: &tempfile::TempDir) -> (Arc<FirlNode>, Arc<Log>) {
    let folder = dir.path().to_str().unwrap().to_string();
    let node = FirlNode::open_dev(folder, None, false).await.unwrap();
    let key = Arc::new(SoftKey::default());
    node.attach_friend_key(key.clone());
    let log = Arc::new(Log::default());
    node.start(log.clone());
    tokio::spawn(pump(node.clone(), key));
    (node, log)
}

fn connect(a: &FirlNode, b: &FirlNode) {
    a.reach_directly(b.local_address().unwrap()).unwrap();
    b.reach_directly(a.local_address().unwrap()).unwrap();
}

/// Meets `b`, and waits until `a` has `contacts` contacts.
async fn meet(a: &FirlNode, b: &FirlNode, contacts: usize) {
    connect(a, b);
    let (ca, cb) = (a.meet_code().unwrap(), b.meet_code().unwrap());
    assert_eq!(a.meet(cb).await.unwrap(), None);
    b.meet(ca).await.unwrap().expect("met");
    let end = Instant::now() + Duration::from_secs(120);
    while a.contacts().len() < contacts {
        assert!(Instant::now() < end, "no meeting");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_enrols_three_friends_and_finishes() {
    let dirs: Vec<_> = (0..4).map(|_| tempfile::tempdir().unwrap()).collect();
    let mut phones = Vec::new();
    for dir in &dirs {
        phones.push(open(dir).await);
    }
    let owner = phones[0].0.clone();
    // Shape: friends and words are checked before anything is made.
    assert!(owner
        .set_words_shape(WordsShape {
            friends_chosen: 2,
            word_count: 6
        })
        .is_err());
    assert!(owner
        .set_words_shape(WordsShape {
            friends_chosen: 3,
            word_count: 11
        })
        .is_err());
    owner
        .set_words_shape(WordsShape {
            friends_chosen: 3,
            word_count: 6,
        })
        .unwrap();
    assert_eq!(owner.words_status().state, WordsState::NotSetUp);
    let words = owner.begin_words_setup().unwrap();
    assert_eq!(words.len(), 6);

    let owner_id = owner.me().id;
    for (i, (friend, _)) in phones.iter().enumerate().skip(1) {
        meet(&owner, friend, i).await;
        let friend_id = friend.me().id;
        // The friend's challenge is fixed by the owner and the setup's salt.
        assert!(friend
            .words_key_challenge(owner_id.clone(), vec![1; 15])
            .is_err());
        owner.enrol_friend(friend_id, words.clone()).await.unwrap();
        assert_eq!(owner.words_status().friends_enrolled as usize, i);
    }
    // Three of three chosen: enrolment ends by itself (ADR 0069).
    let status = owner.words_status();
    assert_eq!(status.friends_enrolled, 3);
    assert_eq!(status.state, WordsState::Ready);

    // Finishing again is harmless.
    owner.finish_enrolment().await.unwrap();
    assert_eq!(owner.words_status().state, WordsState::Ready);
}

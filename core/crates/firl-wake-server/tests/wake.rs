//! The server in-process, over real HTTP on localhost, with fake push
//! services (ADR 0046).

mod common;

use common::{http, post_wake, FakeService, Recorder};
use firl_wake::{seal, PushAddress, ServerSecretKey};
use firl_wake_server::fcm::Fcm;
use firl_wake_server::limit::{Rule, Rules};
use firl_wake_server::push::{PushError, Reach, Senders, UnifiedPush};
use firl_wake_server::{serve, Wake};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

async fn start(wake: Wake) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(serve(listener, Arc::new(wake)));
    (addr, task)
}

fn up(n: usize) -> PushAddress {
    PushAddress::UnifiedPush(format!("https://push.example/up{n}?up=1"))
}

fn recording(key: &ServerSecretKey, rules: Rules) -> (Wake, Recorder) {
    let rec = Recorder::default();
    (
        Wake::new(vec![key.clone()], Box::new(rec.clone()), rules),
        rec,
    )
}

#[tokio::test]
async fn a_sealed_token_wakes_its_phone_and_nothing_else_does() {
    let key = ServerSecretKey::generate();
    let (wake, rec) = recording(&key, Rules::default());
    let (addr, _task) = start(wake).await;
    let http = http();

    let token = seal(&up(1), key.public()).unwrap();
    assert_eq!(post_wake(&http, addr, &token).await, 204);
    assert_eq!(*rec.sent.lock().unwrap(), vec![up(1)]);

    // Forged and garbled tokens are refused and wake nobody.
    let mut changed = token.clone();
    changed[100] ^= 1;
    let other = seal(&up(2), ServerSecretKey::generate().public()).unwrap();
    for bad in [changed, other, b"hello".to_vec(), Vec::new(), vec![0; 567]] {
        assert_eq!(post_wake(&http, addr, &bad).await, 400);
    }
    assert_eq!(post_wake(&http, addr, &vec![0; 5000]).await, 413);
    assert_eq!(rec.sent.lock().unwrap().len(), 1);

    let got = http.get(format!("http://{addr}/key")).send().await.unwrap();
    assert_eq!(
        got.headers()
            .get("cache-control")
            .unwrap()
            .to_str()
            .unwrap(),
        "no-store"
    );
    assert_eq!(got.text().await.unwrap().trim(), key.public().to_hex());
    let other = http
        .get(format!("http://{addr}/wake"))
        .send()
        .await
        .unwrap();
    assert_eq!(other.status().as_u16(), 404);
}

#[tokio::test]
async fn one_phone_is_woken_a_few_times_then_limited_whoever_asks() {
    let key = ServerSecretKey::generate();
    let (wake, rec) = recording(&key, Rules::default());
    let (addr, _task) = start(wake).await;
    let http = http();
    // Three contacts, each with their own sealing of the same address.
    let tokens: Vec<Vec<u8>> = (0..4)
        .map(|_| seal(&up(7), key.public()).unwrap())
        .collect();
    let codes = [
        post_wake(&http, addr, &tokens[0]).await,
        post_wake(&http, addr, &tokens[1]).await,
        post_wake(&http, addr, &tokens[2]).await,
        post_wake(&http, addr, &tokens[3]).await,
    ];
    assert_eq!(codes, [204, 204, 204, 429]);
    // Someone else is still woken.
    let other = seal(&up(8), key.public()).unwrap();
    assert_eq!(post_wake(&http, addr, &other).await, 204);
    assert_eq!(rec.sent.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn one_sender_is_limited_however_many_phones_it_wakes() {
    let key = ServerSecretKey::generate();
    let rules = Rules {
        sender: Rule {
            burst: 5.0,
            per_sec: 0.001,
        },
        ..Rules::default()
    };
    let (wake, rec) = recording(&key, rules);
    let (addr, _task) = start(wake).await;
    let http = http();
    let mut codes = Vec::new();
    for n in 0..7 {
        let t = seal(&up(n), key.public()).unwrap();
        codes.push(post_wake(&http, addr, &t).await);
    }
    assert_eq!(codes, [204, 204, 204, 204, 204, 429, 429]);
    // Garbage costs from the same allowance: a flood isn't decrypted.
    assert_eq!(post_wake(&http, addr, b"junk").await, 429);
    assert_eq!(rec.sent.lock().unwrap().len(), 5);
}

#[tokio::test]
async fn behind_a_proxy_the_forwarded_address_is_the_sender() {
    let key = ServerSecretKey::generate();
    let rules = Rules {
        sender: Rule {
            burst: 1.0,
            per_sec: 0.001,
        },
        ..Rules::default()
    };
    let (wake, _rec) = recording(&key, rules);
    let (addr, _task) = start(wake.trusting_proxy(true)).await;
    let http = http();
    let mut codes = Vec::new();
    for (n, from) in ["192.0.2.1", "192.0.2.2", "192.0.2.1"].iter().enumerate() {
        let t = seal(&up(n), key.public()).unwrap();
        let r = http
            .post(format!("http://{addr}/wake"))
            .header("x-forwarded-for", format!("10.9.9.9, {from}"))
            .body(t)
            .send()
            .await
            .unwrap();
        codes.push(r.status().as_u16());
    }
    assert_eq!(codes, [204, 204, 429]);
}

#[tokio::test]
async fn a_gone_address_and_a_failed_push_are_told_apart() {
    let key = ServerSecretKey::generate();
    let (wake, rec) = recording(&key, Rules::default());
    let (addr, _task) = start(wake).await;
    let http = http();
    *rec.result.lock().unwrap() = Some(PushError::Gone);
    assert_eq!(
        post_wake(&http, addr, &seal(&up(1), key.public()).unwrap()).await,
        410
    );
    *rec.result.lock().unwrap() = Some(PushError::Failed);
    assert_eq!(
        post_wake(&http, addr, &seal(&up(2), key.public()).unwrap()).await,
        502
    );
    *rec.result.lock().unwrap() = Some(PushError::NotSupported);
    assert_eq!(
        post_wake(&http, addr, &seal(&up(3), key.public()).unwrap()).await,
        422
    );
}

#[tokio::test]
async fn a_restarted_server_wakes_with_the_tokens_it_had_never_seen() {
    let key = ServerSecretKey::generate();
    let token = seal(&up(1), key.public()).unwrap();
    let http = http();
    let (wake, first) = recording(&key, Rules::default());
    let (addr, task) = start(wake).await;
    assert_eq!(post_wake(&http, addr, &token).await, 204);
    task.abort();
    let _ = task.await;
    // A new process: same key file, nothing else.
    let (wake, second) = recording(&key, Rules::default());
    let (addr, _task) = start(wake).await;
    assert_eq!(post_wake(&http, addr, &token).await, 204);
    assert_eq!(*first.sent.lock().unwrap(), vec![up(1)]);
    assert_eq!(*second.sent.lock().unwrap(), vec![up(1)]);
}

#[tokio::test]
async fn tokens_sealed_to_a_retired_key_work_while_it_is_kept() {
    let old = ServerSecretKey::generate();
    let new = ServerSecretKey::generate();
    let rec = Recorder::default();
    let wake = Wake::new(
        vec![new.clone(), old.clone()],
        Box::new(rec.clone()),
        Rules::default(),
    );
    assert_eq!(wake.public_key(), new.public());
    let (addr, _task) = start(wake).await;
    let http = http();
    assert_eq!(
        post_wake(&http, addr, &seal(&up(1), old.public()).unwrap()).await,
        204
    );
    assert_eq!(
        post_wake(&http, addr, &seal(&up(2), new.public()).unwrap()).await,
        204
    );
}

#[tokio::test]
async fn unified_push_posts_an_empty_message_to_the_endpoint() {
    let ntfy = FakeService::start().await;
    let key = ServerSecretKey::generate();
    let senders = Senders {
        unified_push: Some(Box::new(UnifiedPush::new(Reach {
            allow_local: true,
            hosts: Vec::new(),
        }))),
        fcm: None,
    };
    let (addr, _task) = start(Wake::new(
        vec![key.clone()],
        Box::new(senders),
        Rules::default(),
    ))
    .await;
    let http = http();
    let endpoint = PushAddress::UnifiedPush(ntfy.url("/upTopic1?up=1"));
    assert_eq!(
        post_wake(&http, addr, &seal(&endpoint, key.public()).unwrap()).await,
        204
    );
    let got = ntfy.got();
    assert_eq!(got.len(), 1);
    assert_eq!(
        (got[0].method.as_str(), got[0].path.as_str()),
        ("POST", "/upTopic1?up=1")
    );
    assert!(got[0].body.is_empty(), "content-free");
    assert!(got[0]
        .headers
        .iter()
        .any(|(k, v)| k == "urgency" && v == "high"));

    // The distributor says the endpoint is gone.
    ntfy.answer("/upGone", 404, "");
    let gone = PushAddress::UnifiedPush(ntfy.url("/upGone"));
    assert_eq!(
        post_wake(&http, addr, &seal(&gone, key.public()).unwrap()).await,
        410
    );
    // FCM isn't set up on this server.
    let fcm = PushAddress::Fcm("abc:def".into());
    assert_eq!(
        post_wake(&http, addr, &seal(&fcm, key.public()).unwrap()).await,
        422
    );
}

#[tokio::test]
async fn a_server_on_the_internet_refuses_to_call_into_its_own_network() {
    let ntfy = FakeService::start().await;
    let key = ServerSecretKey::generate();
    let senders = Senders {
        unified_push: Some(Box::new(UnifiedPush::new(Reach::default()))),
        fcm: None,
    };
    let (addr, _task) = start(Wake::new(
        vec![key.clone()],
        Box::new(senders),
        Rules::default(),
    ))
    .await;
    let http = http();
    for url in [
        ntfy.url("/up1"),
        format!("https://{}/up1", ntfy.addr),
        format!("https://localhost:{}/up1", ntfy.addr.port()),
    ] {
        let t = seal(&PushAddress::UnifiedPush(url.clone()), key.public()).unwrap();
        let code = post_wake(&http, addr, &t).await;
        assert!(code == 422 || code == 502, "{url}: {code}");
    }
    assert!(ntfy.got().is_empty(), "nothing reached the local service");
}

fn service_account(token_uri: &str) -> String {
    let pem = include_str!("data/test-only-rsa-key.pem");
    serde_json::json!({
        "type": "service_account",
        "project_id": "firl-test",
        "client_email": "wake@firl-test.iam.gserviceaccount.com",
        "private_key": pem,
        "token_uri": token_uri,
    })
    .to_string()
}

#[tokio::test]
async fn fcm_gets_a_signed_access_token_once_and_a_content_free_message() {
    let google = FakeService::start().await;
    google.answer(
        "/token",
        200,
        r#"{"access_token":"at-123","expires_in":3600,"token_type":"Bearer"}"#,
    );
    google.answer("/v1/projects/firl-test/messages:send", 200, "{}");
    let fcm = Fcm::new(http(), &service_account(&google.url("/token")))
        .unwrap()
        .with_fcm_url(&google.url(""));
    let key = ServerSecretKey::generate();
    let senders = Senders {
        unified_push: None,
        fcm: Some(Box::new(fcm)),
    };
    let (addr, _task) = start(Wake::new(
        vec![key.clone()],
        Box::new(senders),
        Rules::default(),
    ))
    .await;
    let http = http();
    for n in 0..2 {
        let a = PushAddress::Fcm(format!("phone{n}:APA91b"));
        assert_eq!(
            post_wake(&http, addr, &seal(&a, key.public()).unwrap()).await,
            204
        );
    }
    let got = google.got();
    let tokens: Vec<_> = got.iter().filter(|g| g.path == "/token").collect();
    assert_eq!(tokens.len(), 1, "the access token is kept in memory");
    let form = String::from_utf8(tokens[0].body.clone()).unwrap();
    let jwt = form.split("assertion=").nth(1).unwrap();
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    use base64::Engine;
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(parts[1])
        .unwrap();
    let claims: serde_json::Value = serde_json::from_slice(&claims).unwrap();
    assert_eq!(claims["iss"], "wake@firl-test.iam.gserviceaccount.com");
    assert_eq!(
        claims["scope"],
        "https://www.googleapis.com/auth/firebase.messaging"
    );
    let sends: Vec<_> = got.iter().filter(|g| g.path.ends_with(":send")).collect();
    assert_eq!(sends.len(), 2);
    assert!(sends[0]
        .headers
        .iter()
        .any(|(k, v)| k == "authorization" && v == "Bearer at-123"));
    let msg: serde_json::Value = serde_json::from_slice(&sends[1].body).unwrap();
    assert_eq!(msg["message"]["token"], "phone1:APA91b");
    assert_eq!(msg["message"]["data"], serde_json::json!({"firl": "wake"}));
    assert_eq!(msg["message"]["android"]["priority"], "HIGH");

    google.answer("/v1/projects/firl-test/messages:send", 404, "{}");
    let a = PushAddress::Fcm("old:token".into());
    assert_eq!(
        post_wake(&http, addr, &seal(&a, key.public()).unwrap()).await,
        410
    );
}

#[test]
fn bad_fcm_credentials_are_refused_without_showing_them() {
    let e = Fcm::new(http(), "not json").err().unwrap();
    assert!(!e.to_string().contains("not json"));
    let broken = service_account("https://oauth2.example/token").replace("MII", "XXX");
    assert!(Fcm::new(http(), &broken).is_err());
}

/// The load the roadmap asks for (2.4): 100 wake-ups a second, each to a
/// different phone, all answered, none slow. `seconds` long.
async fn load(seconds: u64) {
    let key = ServerSecretKey::generate();
    // A busy network behind one address: the operator raised the sender
    // limit (FIRL_WAKE_SENDER_PER_SEC), as for a test network.
    let rules = Rules {
        sender: Rule {
            burst: 1000.0,
            per_sec: 1000.0,
        },
        ..Rules::default()
    };
    let (wake, rec) = recording(&key, rules);
    let (addr, _task) = start(wake).await;
    let http = http();
    let total = (100 * seconds) as usize;
    let tokens: Vec<Vec<u8>> = (0..total)
        .map(|n| seal(&up(n), key.public()).unwrap())
        .collect();
    let started = Instant::now();
    let mut ticker = tokio::time::interval(Duration::from_millis(10));
    let mut tasks = Vec::new();
    for t in tokens {
        ticker.tick().await;
        let http = http.clone();
        tasks.push(tokio::spawn(async move {
            let sent = Instant::now();
            let code = post_wake(&http, addr, &t).await;
            (code, sent.elapsed())
        }));
    }
    let mut slowest = Duration::ZERO;
    let mut times = Vec::new();
    for t in tasks {
        let (code, took) = t.await.unwrap();
        assert_eq!(code, 204);
        slowest = slowest.max(took);
        times.push(took);
    }
    let elapsed = started.elapsed();
    times.sort();
    let p99 = times[times.len() * 99 / 100];
    assert_eq!(rec.sent.lock().unwrap().len(), total);
    assert!(
        elapsed < Duration::from_secs(seconds) + Duration::from_secs(2),
        "kept up: {elapsed:?}"
    );
    assert!(
        p99 < Duration::from_millis(500),
        "99% within 500 ms: {p99:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hundred_wake_ups_a_second_for_three_seconds() {
    load(3).await;
}

/// The longer run, for a small machine (a Raspberry Pi): `cargo test
/// --release -p firl-wake-server --test wake -- --ignored`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "a minute long; run by hand on the target machine"]
async fn a_hundred_wake_ups_a_second_for_a_minute() {
    load(60).await;
}

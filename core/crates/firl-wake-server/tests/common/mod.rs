//! Test helpers: a fake push service (stands in for ntfy, Google's token
//! endpoint and FCM), a recording sender, and an HTTP client.

#![allow(dead_code)]

use firl_wake::PushAddress;
use firl_wake_server::push::{client, BoxFuture, PushError, PushSender, Reach};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

/// One request the fake push service received.
#[derive(Debug, Clone)]
pub struct Got {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// A local HTTP server that records every request and answers with
/// `status` (and `body`), or per path with `answers`.
#[derive(Clone)]
pub struct FakeService {
    pub addr: SocketAddr,
    pub got: Arc<Mutex<Vec<Got>>>,
    pub answers: Arc<Mutex<Vec<(String, u16, String)>>>,
}

impl FakeService {
    pub async fn start() -> FakeService {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let fake = FakeService {
            addr,
            got: Arc::default(),
            answers: Arc::default(),
        };
        let f = fake.clone();
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let f = f.clone();
                tokio::spawn(async move {
                    let service = hyper::service::service_fn(
                        move |req: hyper::Request<hyper::body::Incoming>| {
                            let f = f.clone();
                            async move {
                                let method = req.method().to_string();
                                let path = req.uri().to_string();
                                let headers = req
                                    .headers()
                                    .iter()
                                    .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").into()))
                                    .collect();
                                let body = req.into_body().collect().await.unwrap().to_bytes();
                                f.got.lock().unwrap().push(Got {
                                    method,
                                    path: path.clone(),
                                    headers,
                                    body: body.to_vec(),
                                });
                                let (status, text) = f
                                    .answers
                                    .lock()
                                    .unwrap()
                                    .iter()
                                    .find(|(p, _, _)| path.starts_with(p.as_str()))
                                    .map(|(_, s, t)| (*s, t.clone()))
                                    .unwrap_or((201, String::new()));
                                let mut r = Response::new(Full::new(Bytes::from(text)));
                                *r.status_mut() = StatusCode::from_u16(status).unwrap();
                                Ok::<_, std::convert::Infallible>(r)
                            }
                        },
                    );
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        fake
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }

    /// Answer requests to paths starting with `prefix` with `status`.
    pub fn answer(&self, prefix: &str, status: u16, body: &str) {
        self.answers
            .lock()
            .unwrap()
            .insert(0, (prefix.into(), status, body.into()));
    }

    pub fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
}

/// A sender that only counts and remembers what it was asked.
#[derive(Default, Clone)]
pub struct Recorder {
    pub sent: Arc<Mutex<Vec<PushAddress>>>,
    pub result: Arc<Mutex<Option<PushError>>>,
}

impl PushSender for Recorder {
    fn send<'a>(&'a self, to: &'a PushAddress) -> BoxFuture<'a, Result<(), PushError>> {
        self.sent.lock().unwrap().push(to.clone());
        let r = *self.result.lock().unwrap();
        Box::pin(async move { r.map_or(Ok(()), Err) })
    }
}

/// An HTTP client for local servers.
pub fn http() -> reqwest::Client {
    client(&Reach {
        allow_local: true,
        hosts: Vec::new(),
    })
}

/// Posts `token` to a wake-up server; the HTTP status.
pub async fn post_wake(http: &reqwest::Client, server: SocketAddr, token: &[u8]) -> u16 {
    http.post(format!("http://{server}/wake"))
        .body(token.to_vec())
        .send()
        .await
        .map(|r| r.status().as_u16())
        .unwrap_or(0)
}

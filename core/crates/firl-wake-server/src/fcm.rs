//! Firebase Cloud Messaging, HTTP v1 (optional: only with credentials).
//!
//! The server signs a short JWT with the service account's RSA key
//! (RS256), trades it for an access token at Google's token endpoint, keeps
//! that token **in memory** until shortly before it expires, and sends one
//! high-priority data message per wake-up with a constant body. The
//! credentials are read once at start, from a file; they are never printed.

use crate::push::{BoxFuture, PushError, PushSender};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use firl_wake::PushAddress;
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use serde::Deserialize;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
const FCM_URL: &str = "https://fcm.googleapis.com";

/// Why the credentials couldn't be used. Says what, never the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialsError {
    /// Not a service-account JSON file.
    NotJson,
    /// The private key isn't a PKCS#8 RSA key in PEM.
    BadKey,
}

impl std::fmt::Display for CredentialsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            CredentialsError::NotJson => "not a Firebase service-account JSON file",
            CredentialsError::BadKey => "the service account's private key can't be used",
        })
    }
}

#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    client_email: String,
    private_key: String,
    token_uri: String,
}

/// An FCM sender for one Firebase project.
pub struct Fcm {
    http: reqwest::Client,
    project: String,
    email: String,
    key: RsaKeyPair,
    token_uri: String,
    fcm_url: String,
    access: Mutex<Option<(String, Instant)>>,
}

impl Fcm {
    /// From a service-account JSON file's content.
    pub fn new(http: reqwest::Client, json: &str) -> Result<Fcm, CredentialsError> {
        let sa: ServiceAccount =
            serde_json::from_str(json).map_err(|_| CredentialsError::NotJson)?;
        let body: String = sa
            .private_key
            .lines()
            .filter(|l| !l.starts_with("-----"))
            .collect();
        let der = STANDARD
            .decode(body.trim())
            .map_err(|_| CredentialsError::BadKey)?;
        let key = RsaKeyPair::from_pkcs8(&der).map_err(|_| CredentialsError::BadKey)?;
        Ok(Fcm {
            http,
            project: sa.project_id,
            email: sa.client_email,
            key,
            token_uri: sa.token_uri,
            fcm_url: FCM_URL.into(),
            access: Mutex::new(None),
        })
    }

    /// Sends to another FCM address (tests: a fake service).
    pub fn with_fcm_url(mut self, url: &str) -> Self {
        self.fcm_url = url.trim_end_matches('/').to_owned();
        self
    }

    fn jwt(&self) -> Result<String, PushError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| PushError::Failed)?
            .as_secs();
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        let claims = serde_json::json!({
            "iss": self.email,
            "scope": SCOPE,
            "aud": self.token_uri,
            "iat": now,
            "exp": now + 3600,
        });
        let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
        let signing = format!("{header}.{claims}");
        let mut sig = vec![0u8; self.key.public().modulus_len()];
        self.key
            .sign(
                &RSA_PKCS1_SHA256,
                &ring::rand::SystemRandom::new(),
                signing.as_bytes(),
                &mut sig,
            )
            .map_err(|_| PushError::Failed)?;
        Ok(format!("{signing}.{}", URL_SAFE_NO_PAD.encode(sig)))
    }

    /// A valid access token: the one in memory, or a new one.
    async fn access_token(&self) -> Result<String, PushError> {
        if let Some((token, until)) = &*self.access.lock().unwrap_or_else(|e| e.into_inner()) {
            if Instant::now() < *until {
                return Ok(token.clone());
            }
        }
        #[derive(Deserialize)]
        struct Answer {
            access_token: String,
            expires_in: u64,
        }
        let body = format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={}",
            self.jwt()?
        );
        let answer = self
            .http
            .post(&self.token_uri)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(|_| PushError::Failed)?;
        if !answer.status().is_success() {
            return Err(PushError::Failed);
        }
        let body = answer.bytes().await.map_err(|_| PushError::Failed)?;
        let a: Answer = serde_json::from_slice(&body).map_err(|_| PushError::Failed)?;
        // A minute early, so it never expires on the way.
        let until = Instant::now() + Duration::from_secs(a.expires_in.saturating_sub(60));
        *self.access.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((a.access_token.clone(), until));
        Ok(a.access_token)
    }
}

impl PushSender for Fcm {
    fn send<'a>(&'a self, to: &'a PushAddress) -> BoxFuture<'a, Result<(), PushError>> {
        Box::pin(async move {
            let PushAddress::Fcm(token) = to else {
                return Err(PushError::NotSupported);
            };
            let access = self.access_token().await?;
            // Content-free: a constant data message the app recognises.
            let message = serde_json::json!({
                "message": {
                    "token": token,
                    "data": { "firl": "wake" },
                    "android": { "priority": "HIGH", "ttl": "86400s" },
                }
            });
            let url = format!(
                "{}/v1/projects/{}/messages:send",
                self.fcm_url, self.project
            );
            let answer = self
                .http
                .post(url)
                .bearer_auth(access)
                .header("Content-Type", "application/json")
                .body(message.to_string())
                .send()
                .await
                .map_err(|_| PushError::Failed)?;
            match answer.status().as_u16() {
                200..=299 => Ok(()),
                // UNREGISTERED (404) and a token FCM no longer knows (400).
                400 | 404 => Err(PushError::Gone),
                401 | 403 => {
                    // The access token may have been revoked: get a new one next time.
                    *self.access.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    Err(PushError::Failed)
                }
                _ => Err(PushError::Failed),
            }
        })
    }
}

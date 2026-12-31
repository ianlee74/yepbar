//! HTTP for one organization: one retry after a stale sign-in, rate limits, and no retry for writes.
use crate::auth::{Credentials, Stamp};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use reqwest::{header, Method, StatusCode};
use serde_json::Value;
use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use yepbar_core::{
    log::Log,
    provider::{Outcome, ReadError, ReadResult},
};

const SAFE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');
/// A longer wait than this ends the pass instead of holding it open.
const SHORT_WAIT: Duration = Duration::from_secs(5);

pub fn enc(text: &str) -> String {
    utf8_percent_encode(text, SAFE).to_string()
}

pub struct Client {
    http: reqwest::Client,
    credentials: Credentials,
    tenant: Option<String>,
    slots: Semaphore,
    not_before: Mutex<Option<Instant>>,
    log: Arc<Log>,
}

struct Reply {
    status: StatusCode,
    retry_after: Option<Duration>,
    body: Vec<u8>,
}

impl Reply {
    /// Azure DevOps answers 203 or a redirect with its sign-in page instead of a plain 401.
    fn wants_sign_in(&self) -> bool {
        matches!(self.status.as_u16(), 401 | 203 | 302)
    }
    fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }
    fn message(&self) -> String {
        self.json().and_then(|j| j["message"].as_str().map(String::from)).unwrap_or_else(|| format!("HTTP {}", self.status.as_u16()))
    }
}

fn describe(e: &reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "it took too long to answer"
    } else if e.is_connect() {
        "can't reach Azure DevOps"
    } else {
        "the connection failed"
    }
}

impl Client {
    pub fn new(credentials: Credentials, tenant: Option<String>, log: Arc<Log>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            // Following a redirect could send the sign-in header somewhere else.
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("Yepbar")
            .build()
            .expect("the HTTP client has valid settings");
        Self { http, credentials, tenant, slots: Semaphore::new(4), not_before: Mutex::default(), log }
    }

    pub fn stamp(&self) -> Stamp {
        self.credentials.stamp()
    }

    pub async fn fresh_header(&self) -> Result<String, String> {
        self.timed(self.credentials.header(true)).await.map_err(|e| e.text())
    }

    /// Notes when signing in was slow, because that means the Azure CLI had to be started.
    async fn timed(&self, header: impl Future<Output = ReadResult<String>>) -> ReadResult<String> {
        let from = Instant::now();
        let result = header.await;
        if from.elapsed() > Duration::from_millis(500) {
            self.log.line(&format!("sign-in {} {}ms", if result.is_ok() { "ok" } else { "failed" }, from.elapsed().as_millis()));
        }
        result
    }

    pub fn wait_for(&self) -> Option<Duration> {
        self.not_before.lock().unwrap().and_then(|t| t.checked_duration_since(Instant::now()))
    }

    fn sign_in_text(&self) -> String {
        if self.credentials.is_pat() {
            return "Azure DevOps refused the access token. It may have expired or been revoked. Add a new one in Settings.".into();
        }
        match &self.tenant {
            Some(t) => format!("Azure DevOps refused the Azure CLI's sign-in. Run: az login --tenant {t}"),
            None => "Azure DevOps refused the Azure CLI's sign-in. Run az login again, or set the organization's tenant in Settings.".into(),
        }
    }

    async fn send(&self, method: Method, url: &str, header: &str, body: Option<&Value>) -> reqwest::Result<Reply> {
        let from = Instant::now();
        let mut request = self.http.request(method.clone(), url).header(header::AUTHORIZATION, header).header(header::ACCEPT, "application/json");
        if let Some(b) = body {
            request = request.json(b);
        }
        let result = async {
            let r = request.send().await?;
            let number = |name: &str| r.headers().get(name).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<f64>().ok());
            let retry_after = number("retry-after").filter(|s| *s > 0.0 && *s < 86_400.0).map(Duration::from_secs_f64);
            Ok::<_, reqwest::Error>(Reply { status: r.status(), retry_after, body: r.bytes().await?.to_vec() })
        }
        .await;
        let status = match &result {
            Ok(r) => r.status.as_u16().to_string(),
            Err(e) => describe(e).to_string(),
        };
        self.log.request(method.as_str(), url, &status, from.elapsed().as_millis());
        if let Ok(Reply { retry_after: Some(d), .. }) = &result {
            // Sent even with a 200, so honour it whatever the status.
            let until = Instant::now() + *d;
            let mut slot = self.not_before.lock().unwrap();
            *slot = Some(slot.map_or(until, |t| t.max(until)));
        }
        result
    }

    pub async fn get(&self, url: &str) -> ReadResult<Value> {
        self.read(url, None).await
    }

    /// With `header`, uses exactly that sign-in and never the cache.
    pub async fn read(&self, url: &str, header: Option<&str>) -> ReadResult<Value> {
        let _slot = self.slots.acquire().await.expect("never closed");
        if let Some(d) = self.wait_for() {
            if d > SHORT_WAIT {
                return Err(ReadError::RateLimited(d));
            }
            tokio::time::sleep(d).await;
        }
        let first = match header {
            Some(h) => h.to_string(),
            None => self.timed(self.credentials.header(false)).await?,
        };
        let failed = |e: reqwest::Error| ReadError::Failed(describe(&e).into());
        let mut reply = self.send(Method::GET, url, &first, None).await.map_err(failed)?;
        if reply.wants_sign_in() && header.is_none() {
            let again = self.timed(self.credentials.header_after(&first)).await?;
            reply = self.send(Method::GET, url, &again, None).await.map_err(failed)?;
        }
        if reply.wants_sign_in() {
            return Err(ReadError::SignedOut(self.sign_in_text()));
        }
        match reply.status.as_u16() {
            200..=299 => reply.json().ok_or_else(|| ReadError::Failed("the answer wasn't readable".into())),
            429 => Err(ReadError::RateLimited(reply.retry_after.unwrap_or(Duration::from_secs(60)))),
            403 => Err(ReadError::Failed("you don't have permission to read this".into())),
            404 => Err(ReadError::Failed("it wasn't found".into())),
            code => Err(ReadError::Failed(format!("Azure DevOps answered with an error ({code})"))),
        }
    }

    /// Sends a change exactly once.
    pub async fn write(&self, method: Method, url: &str, header: &str, body: &Value) -> Outcome {
        match self.send(method, url, header, Some(body)).await {
            // Never connected, so nothing was sent.
            Err(e) if e.is_connect() => Outcome::Refused("Can't reach Azure DevOps. Nothing was sent.".into()),
            Err(e) => Outcome::Unknown(describe(&e).into()),
            Ok(r) if r.wants_sign_in() => Outcome::Refused(self.sign_in_text()),
            Ok(r) if r.status.is_success() => Outcome::Done,
            Ok(r) if r.status.is_server_error() => Outcome::Unknown(r.message()),
            Ok(r) => Outcome::Refused(r.message()),
        }
    }
}

//! What a platform module must offer. The Azure DevOps one is the first.
use crate::{
    model::*,
    settings::{Rules, Source},
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, time::Duration};

#[derive(Clone, Debug, PartialEq)]
pub enum ReadError {
    /// The user has to do something about their sign-in. The text says what.
    SignedOut(String),
    RateLimited(Duration),
    Failed(String),
}

impl ReadError {
    pub fn text(&self) -> String {
        match self {
            Self::SignedOut(t) | Self::Failed(t) => t.clone(),
            Self::RateLimited(d) => format!("asked to slow down for {} s", d.as_secs().max(1)),
        }
    }
}

pub type ReadResult<T> = Result<T, ReadError>;

/// Each list stands alone, so one failure can't look like an empty list.
#[derive(Clone, Debug)]
pub struct SourceRead {
    pub source: String,
    pub prs: ReadResult<Vec<Pr>>,
    pub runs: ReadResult<Vec<Run>>,
    pub approvals: ReadResult<Vec<Approval>>,
}

#[derive(Clone, Debug, Default)]
pub struct WatchRead {
    pub sources: Vec<SourceRead>,
    /// Something worth telling the user that didn't stop the read.
    pub warning: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DetailRead {
    pub prs: HashMap<Key, PrDetail>,
    /// The failed stage of each run that was read.
    pub stages: HashMap<Key, Option<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// The name to use in "Open in …".
    pub platform: String,
    pub complete: bool,
    pub approve_own: bool,
    pub approve_draft: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundProject {
    pub name: String,
    pub repositories: Vec<String>,
}

/// What to act on, in the platform's ids.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub action: Action,
    pub project_id: String,
    pub repo_id: String,
    /// The PR number or the approval id.
    pub id: String,
    /// The run an approval belongs to.
    pub run_id: String,
    pub rules: Rules,
}

/// Exactly what a write would do, worked out from a fresh read. Shown in the confirm dialog.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub merge_strategy: Option<String>,
    pub deletes_source: bool,
    pub completes_work_items: bool,
    /// The source commit being approved or completed.
    pub commit: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Done,
    /// Accepted, but it happens later (a merge queue).
    Queued,
    /// The fresh check gave a different plan. Nothing was sent.
    Changed(Plan),
    /// Nothing happened, and this is why.
    Refused(String),
    /// It may have gone through. Never send it again automatically.
    Unknown(String),
}

#[async_trait]
pub trait Provider: Send + Sync {
    fn capabilities(&self) -> Capabilities;
    async fn identify(&self) -> ReadResult<Me>;
    async fn discover(&self) -> ReadResult<Vec<FoundProject>>;
    /// Cheap enough to run all day.
    async fn watch(&self, sources: &[Source]) -> WatchRead;
    async fn detail(&self, prs: &[Pr], runs: &[Run]) -> DetailRead;
    /// Reads only.
    async fn prepare(&self, target: &Target) -> Result<Plan, String>;
    /// Checks again with a fresh token, then writes once if the plan still holds.
    async fn execute(&self, target: &Target, plan: &Plan, comment: &str) -> Outcome;
    /// How long the platform asked us to wait before the next pass.
    fn wait_for(&self) -> Option<Duration> {
        None
    }
}

//! What a provider reports. These are facts; `rules` turns them into rows and decisions.
use serde::{Deserialize, Serialize};

/// Provider, account, kind and the platform's own id. Names never appear, so renames are harmless.
pub type Key = String;

pub fn key(provider: &str, account: &str, kind: &str, id: &str) -> Key {
    format!("{provider}/{account}/{kind}/{id}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MyReview {
    #[default]
    None,
    Approved,
    ApprovedWithSuggestions,
    WaitingForAuthor,
    Rejected,
    Declined,
}

impl MyReview {
    pub fn negative(self) -> bool {
        matches!(self, Self::WaitingForAuthor | Self::Rejected)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pr {
    pub key: Key,
    pub number: String,
    pub project_id: String,
    pub project: String,
    pub repo_id: String,
    pub repo: String,
    pub title: String,
    pub url: String,
    pub author: String,
    pub created_at: Option<i64>,
    /// I created it.
    pub mine: bool,
    pub draft: bool,
    pub source_branch: String,
    pub target_branch: String,
    pub head_commit: String,
    pub conflict: bool,
    /// The platform says it merges cleanly. False while it is still working that out.
    pub mergeable: bool,
    pub auto_complete: bool,
    pub my_review: MyReview,
    /// I am a reviewer by name.
    pub asked_directly: bool,
    /// A group I am in is a reviewer and nobody has voted for it yet.
    pub asked_via_group: bool,
    /// Branch names a run of this PR can carry.
    pub run_refs: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Passed,
    Failed,
    Running,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    pub blocking: bool,
    /// Set when the check is a build, and links to it.
    pub build_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub open: bool,
    pub last_comment: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkItem {
    pub id: String,
    pub url: String,
}

/// Slower facts, read only when needed. `None` means it could not be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrDetail {
    pub head_commit: String,
    pub checks: Option<Vec<Check>>,
    pub threads: Option<Vec<Thread>>,
    pub work_item: Option<WorkItem>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub key: Key,
    pub id: String,
    pub project_id: String,
    pub project: String,
    pub number: String,
    pub pipeline: String,
    pub repo: Option<String>,
    pub branch: String,
    pub requested_by: String,
    pub requested_by_me: bool,
    pub queued_at: Option<i64>,
    pub started_at: Option<i64>,
    pub in_progress: bool,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Approval {
    pub key: Key,
    pub id: String,
    pub run_key: Key,
    pub run_id: String,
    pub run_number: String,
    pub run_url: String,
    /// When its run was created, for a run the runs list may not hold.
    pub run_created_at: Option<i64>,
    pub project_id: String,
    pub project: String,
    pub pipeline: String,
    pub environment: Option<String>,
    pub stage: Option<String>,
    pub instructions: String,
    pub approvers: Vec<String>,
    /// The provider's answer to "can I decide this now?".
    pub can_act: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    ApprovePr,
    CompletePr,
    ApproveGate,
    RejectGate,
}

impl Action {
    /// What one press blocks. Either gate button blocks both.
    pub fn hold_key(self, item: &str) -> String {
        match self {
            Self::ApprovePr => format!("{item}#approve"),
            Self::CompletePr => format!("{item}#complete"),
            Self::ApproveGate | Self::RejectGate => item.to_string(),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::ApprovePr | Self::ApproveGate => "Approve",
            Self::CompletePr => "Complete",
            Self::RejectGate => "Reject",
        }
    }
    pub fn busy(self) -> &'static str {
        match self {
            Self::ApprovePr | Self::ApproveGate => "Approving…",
            Self::CompletePr => "Completing…",
            Self::RejectGate => "Rejecting…",
        }
    }
}

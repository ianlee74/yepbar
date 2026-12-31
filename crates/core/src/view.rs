//! What the panel receives. The interface shows this and sends back keys and ids, nothing else.
use crate::{
    model::*,
    provider::Plan,
    rules::{Issue, State},
};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub updated_at: Option<i64>,
    pub loaded: bool,
    pub stale: bool,
    pub refreshing: bool,
    pub notes: Vec<Note>,
    pub waiting_prs: usize,
    pub waiting_approvals: usize,
    pub prs: Vec<PrRow>,
    pub runs: Vec<RunRow>,
    pub accounts: Vec<AccountRow>,
    pub dialog: Option<Dialog>,
    pub paused_until: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub account: String,
    pub text: String,
    pub sign_in: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRow {
    pub id: String,
    pub name: String,
    pub signed_out: bool,
    pub failing: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Button {
    pub action: Action,
    pub label: String,
    /// Why it is off. `None` means it can be pressed.
    pub off: Option<String>,
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrRow {
    pub key: Key,
    pub account: String,
    pub source: String,
    pub project: String,
    pub repo: String,
    pub number: String,
    pub title: String,
    pub url: String,
    pub author: String,
    pub created_at: Option<i64>,
    pub target: String,
    pub draft: bool,
    pub my_review: MyReview,
    pub auto_complete: bool,
    pub work_item: Option<String>,
    pub work_item_url: Option<String>,
    pub issues: Vec<Issue>,
    pub state: State,
    pub waiting: bool,
    pub stale: bool,
    pub buttons: Vec<Button>,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRow {
    /// The approval's key when the row has a gate, else the run's.
    pub key: Key,
    pub account: String,
    pub source: String,
    pub project: String,
    pub pipeline: String,
    pub number: String,
    pub url: String,
    pub platform: String,
    pub label: String,
    pub repo: Option<String>,
    pub branch: String,
    pub requested_by: String,
    /// When the run was created, also on a gate's row.
    pub created_at: Option<i64>,
    pub since: Option<i64>,
    pub state: State,
    pub gate: bool,
    pub waiting: bool,
    /// Who a gate waits on, when it isn't me.
    pub waits_on: Vec<String>,
    pub stale: bool,
    pub buttons: Vec<Button>,
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Comment {
    None,
    Optional,
    Required,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dialog {
    /// Single use. Empty while still checking, or when refused.
    pub id: String,
    pub key: Key,
    pub action: Action,
    pub question: String,
    pub subtitle: String,
    pub instructions: String,
    pub comment: Comment,
    pub plan: Option<Plan>,
    pub target: String,
    pub checking: bool,
    /// The plan is different from the one the user agreed to.
    pub changed: bool,
    pub error: Option<String>,
}

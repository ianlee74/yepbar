//! Turns Azure DevOps' answers into the shared model.
use crate::{client::enc, AzureDevOps, Identity};
use serde_json::Value;
use std::collections::HashSet;
use yepbar_core::model::*;

pub type Groups = HashSet<String>;

/// A field as text, whether it was sent as text or a number.
pub fn text(v: &Value, field: &str) -> String {
    match &v[field] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Descriptors are documented as objects but sent as text. Accept both.
pub fn descriptor(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(_) => format!("{};{}", text(v, "identityType"), text(v, "identifier")),
        _ => String::new(),
    }
}

pub fn time(v: &Value, field: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(v[field].as_str()?).ok().map(|t| t.timestamp_millis())
}

pub fn branch(name: &str) -> String {
    name.strip_prefix("refs/heads/").unwrap_or(name).into()
}

fn list<'a>(v: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    v[field].as_array().into_iter().flatten()
}

fn is_me(v: &Value, who: &Identity) -> bool {
    text(v, "id").eq_ignore_ascii_case(&who.me.id)
}

fn is_my_group(v: &Value, who: &Identity) -> bool {
    [text(v, "id"), descriptor(&v["descriptor"])].iter().any(|x| !x.is_empty() && who.groups.contains(&x.to_lowercase()))
}

pub fn threads(v: &Value) -> Vec<Thread> {
    list(v, "value")
        .filter(|t| t["isDeleted"].as_bool() != Some(true))
        .filter_map(|t| {
            let open = match &t["status"] {
                Value::String(s) => matches!(&*s.to_lowercase(), "active" | "pending"),
                Value::Number(n) => matches!(n.as_i64(), Some(1 | 6)),
                _ => return None, // A system thread.
            };
            let last = list(t, "comments").filter(|c| c["isDeleted"].as_bool() != Some(true)).last();
            Some(Thread { open, last_comment: last.map(|c| text(c, "content")).unwrap_or_default() })
        })
        .collect()
}

pub fn check(e: &Value, run_url: impl Fn(&str) -> String) -> Check {
    let c = &e["configuration"];
    let build = text(&e["context"], "buildId");
    let name = [text(&c["settings"], "displayName"), text(&c["type"], "displayName")].into_iter().find(|n| !n.is_empty());
    Check {
        name: name.unwrap_or_else(|| "Policy".into()),
        state: match e["status"].as_str() {
            Some("approved" | "notApplicable") => CheckState::Passed,
            Some("rejected" | "broken") => CheckState::Failed,
            _ => CheckState::Running,
        },
        blocking: c["isBlocking"].as_bool().unwrap_or(false),
        build_url: (!build.is_empty()).then(|| run_url(&build)),
    }
}

pub fn failed_stage(timeline: &Value) -> Option<String> {
    list(timeline, "records").find(|r| r["type"] == "Stage" && r["result"] == "failed").map(|r| text(r, "name"))
}

/// The stage's name and the checkpoint's id.
pub fn approval_place(timeline: &Value, approval: &str) -> (Option<String>, Option<String>) {
    let record = |id: &str| list(timeline, "records").find(|r| text(r, "id").eq_ignore_ascii_case(id));
    let Some(a) = record(approval).filter(|r| r["type"] == "Checkpoint.Approval") else { return (None, None) };
    let checkpoint = text(a, "parentId");
    let stage = record(&checkpoint).and_then(|c| record(&text(c, "parentId"))).map(|s| text(s, "name")).filter(|n| !n.is_empty());
    (stage, (!checkpoint.is_empty()).then_some(checkpoint))
}

pub fn environment(checkpoint: &Value) -> Option<String> {
    let resources: Vec<&Value> = list(checkpoint, "checkRuns").map(|r| &r["checkConfigurationRef"]["resource"]).filter(|r| !text(r, "name").is_empty()).collect();
    resources.iter().find(|r| r["type"] == "environment").or(resources.first()).map(|r| text(r, "name"))
}

impl AzureDevOps {
    pub(crate) fn map_pr(&self, p: &Value, project: &str, who: &Identity) -> Pr {
        let number = text(p, "pullRequestId");
        let repo = &p["repository"];
        let source = text(p, "sourceRefName");
        let reviewers: Vec<&Value> = list(p, "reviewers").collect();
        let me = reviewers.iter().find(|r| is_me(r, who));
        let vote = |r: &Value| r["vote"].as_i64().unwrap_or(0);
        let declined = me.is_some_and(|r| r["hasDeclined"].as_bool() == Some(true));
        // A teammate's vote is recorded on them, with the groups it counted for.
        let voted_for: HashSet<String> = reviewers.iter().filter(|r| vote(r) != 0).flat_map(|r| list(r, "votedFor")).map(|g| text(g, "id").to_lowercase()).collect();
        Pr {
            key: self.key("pr", &number),
            url: format!("{}/{}/{}/_git/{}/pullrequest/{}", self.hosts.dev, self.org, enc(project), enc(&text(repo, "name")), enc(&number)),
            project_id: project.to_lowercase(),
            project: project.into(),
            repo_id: text(repo, "id"),
            repo: text(repo, "name"),
            title: text(p, "title"),
            author: text(&p["createdBy"], "displayName"),
            created_at: time(p, "creationDate"),
            mine: is_me(&p["createdBy"], who),
            draft: p["isDraft"].as_bool().unwrap_or(false),
            source_branch: branch(&source),
            target_branch: branch(&text(p, "targetRefName")),
            head_commit: text(&p["lastMergeSourceCommit"], "commitId"),
            conflict: p["mergeStatus"] == "conflicts",
            mergeable: p["mergeStatus"] == "succeeded",
            auto_complete: p["autoCompleteSetBy"].is_object(),
            my_review: match me.map(|r| vote(r)) {
                _ if declined => MyReview::Declined,
                Some(10) => MyReview::Approved,
                Some(5) => MyReview::ApprovedWithSuggestions,
                Some(-5) => MyReview::WaitingForAuthor,
                Some(-10) => MyReview::Rejected,
                _ => MyReview::None,
            },
            asked_directly: me.is_some(),
            asked_via_group: reviewers.iter().any(|r| is_my_group(r, who) && vote(r) == 0 && !voted_for.contains(&text(r, "id").to_lowercase())),
            run_refs: vec![format!("refs/pull/{number}/merge"), source],
            number,
        }
    }

    pub(crate) fn map_run(&self, b: &Value, project: &str, who: &Identity) -> Run {
        let id = text(b, "id");
        Run {
            key: self.key("run", &id),
            url: self.run_url(project, &id),
            project_id: project.to_lowercase(),
            project: project.into(),
            number: text(b, "buildNumber"),
            pipeline: text(&b["definition"], "name"),
            repo: Some(text(&b["repository"], "name")).filter(|n| !n.is_empty()),
            branch: text(b, "sourceBranch"),
            requested_by: text(&b["requestedFor"], "displayName"),
            requested_by_me: is_me(&b["requestedFor"], who),
            queued_at: time(b, "queueTime"),
            started_at: time(b, "startTime"),
            in_progress: b["status"] == "inProgress",
            id,
        }
    }

    pub(crate) fn map_approval(&self, a: &Value, project: &str, who: &Identity, assigned: &HashSet<String>) -> Approval {
        let id = text(a, "id");
        let run = text(&a["pipeline"]["owner"], "id");
        let steps: Vec<&Value> = list(a, "steps").collect();
        let approver = |s: &Value| s["assignedApprover"].clone();
        let mine: Vec<&&Value> = steps.iter().filter(|s| is_me(&approver(s), who) || is_my_group(&approver(s), who)).collect();
        let blocked = list(a, "blockedApprovers").any(|b| is_me(b, who));
        let my_turn = if mine.is_empty() { assigned.contains(&id.to_lowercase()) } else { mine.iter().any(|s| s["status"] == "pending") };
        let undecided = |s: &&&Value| matches!(s["status"].as_str(), None | Some("pending" | "uninitiated"));
        Approval {
            key: self.key("approval", &id),
            run_key: self.key("run", &run),
            run_url: self.run_url(project, &run),
            run_number: text(&a["pipeline"]["owner"], "name"),
            run_id: run,
            run_created_at: None,
            project_id: project.to_lowercase(),
            project: project.into(),
            pipeline: text(&a["pipeline"], "name"),
            environment: None,
            stage: None,
            instructions: text(a, "instructions"),
            approvers: steps.iter().filter(undecided).map(|s| text(&approver(s), "displayName")).filter(|n| !n.is_empty()).collect(),
            can_act: a["status"].as_str().is_none_or(|s| s == "pending") && !blocked && my_turn,
            id,
        }
    }
}

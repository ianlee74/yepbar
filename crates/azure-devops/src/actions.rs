//! The four writes. Each reads Azure DevOps again with a fresh sign-in before it sends anything.
//! The check that fills the confirm dialog reads the same things, but may reuse the app's sign-in: starting the Azure CLI is slow.
use crate::{
    client::enc,
    map::{branch, text},
    AzureDevOps,
};
use futures::future::join;
use reqwest::Method;
use serde_json::{json, Value};
use yepbar_core::{
    model::{Action, CheckState},
    provider::{Outcome, Plan, ReadError, Target},
    settings::Rules,
};

/// Azure DevOps' built-in "Require a merge strategy" policy.
const MERGE_POLICY: &str = "fa4e907d-c16b-4a4c-9dfa-4916e5d171ab";
const STRATEGIES: [(&str, &str); 4] = [("allowSquash", "squash"), ("allowNoFastForward", "noFastForward"), ("allowRebase", "rebase"), ("allowRebaseMerge", "rebaseMerge")];

/// A passed check: what would happen, and the one request that would do it.
pub(crate) struct Checked {
    pub plan: Plan,
    method: Method,
    url: String,
    body: Value,
}

fn unreadable(what: &str) -> impl Fn(ReadError) -> String + '_ {
    move |e| match e {
        ReadError::SignedOut(t) => t,
        e => format!("Couldn't read {what} again, so nothing was sent: {}", e.text()),
    }
}

/// The strategy a branch policy allows, ignoring policies for other repositories and branches.
fn allowed_strategy(policies: &Value, repo: &str, target: &str) -> Option<&'static str> {
    let applies = |scope: &Value| {
        let (for_repo, name) = (text(scope, "repositoryId"), text(scope, "refName"));
        let same_branch = match scope["matchKind"].as_str().map(str::to_lowercase).as_deref() {
            Some("prefix") => target.starts_with(&name),
            _ => name == target,
        };
        (for_repo.is_empty() || for_repo.eq_ignore_ascii_case(repo)) && (name.is_empty() || same_branch)
    };
    policies["value"]
        .as_array()?
        .iter()
        .filter(|p| p["isEnabled"] == true && p["isDeleted"] != true && text(&p["type"], "id").eq_ignore_ascii_case(MERGE_POLICY))
        .filter(|p| p["settings"]["scope"].as_array().is_some_and(|s| s.iter().any(applies)))
        .find_map(|p| STRATEGIES.iter().find(|(flag, _)| p["settings"][*flag] == true).map(|(_, s)| *s))
}

impl AzureDevOps {
    /// `header` is the fresh sign-in of a write. Without it, the app's own sign-in and identity are used, but everything else is still read again.
    pub(crate) async fn check(&self, t: &Target, header: Option<&str>) -> Result<Checked, String> {
        match t.action {
            Action::ApprovePr => self.check_vote(t, header).await,
            Action::CompletePr => self.check_complete(t, header).await,
            Action::ApproveGate | Action::RejectGate => self.check_gate(t, header).await,
        }
    }

    pub(crate) async fn act(&self, t: &Target, plan: &Plan, comment: &str) -> Outcome {
        let header = match self.client.fresh_header().await {
            Ok(h) => h,
            Err(e) => return Outcome::Refused(e),
        };
        let mut checked = match self.check(t, Some(&header)).await {
            Ok(c) => c,
            Err(e) => return Outcome::Refused(e),
        };
        if checked.plan != *plan {
            return Outcome::Changed(checked.plan);
        }
        if matches!(t.action, Action::ApproveGate | Action::RejectGate) {
            checked.body[0]["comment"] = json!(comment);
        }
        self.client.write(checked.method, &checked.url, &header, &checked.body).await
    }

    async fn active_pr(&self, t: &Target, header: Option<&str>) -> Result<(Value, String), String> {
        let api = self.api(&t.project_id);
        let pr = self.client.read(&format!("{api}/git/pullrequests/{}?api-version=7.1", enc(&t.id)), header).await.map_err(unreadable("the PR"))?;
        if pr["status"] != "active" {
            return Err("That PR is not active any more.".into());
        }
        let url = format!("{api}/git/repositories/{}/pullRequests/{}", enc(&text(&pr["repository"], "id")), enc(&t.id));
        Ok((pr, url))
    }

    async fn check_vote(&self, t: &Target, header: Option<&str>) -> Result<Checked, String> {
        let (pr, url) = self.active_pr(t, header).await?;
        // A vote can't name a commit, so a push after the question was asked has to change the plan.
        let commit = Some(text(&pr["lastMergeSourceCommit"], "commitId")).filter(|c| !c.is_empty());
        let me = self.identity(header).await.map_err(unreadable("who you are"))?.me.id;
        Ok(Checked {
            plan: Plan { commit, ..Plan::default() },
            method: Method::PUT,
            url: format!("{url}/reviewers/{}?api-version=7.1", enc(&me)),
            body: json!({ "vote": 10 }),
        })
    }

    async fn check_complete(&self, t: &Target, header: Option<&str>) -> Result<Checked, String> {
        let (pr, url) = self.active_pr(t, header).await?;
        if pr["isDraft"] == true {
            return Err("That PR is a draft.".into());
        }
        match pr["mergeStatus"].as_str() {
            Some("succeeded") => {}
            Some("conflicts") => return Err("That PR has conflicts.".into()),
            _ => return Err("Azure DevOps hasn't finished checking whether that PR merges cleanly.".into()),
        }
        let commit = text(&pr["lastMergeSourceCommit"], "commitId");
        if commit.is_empty() {
            return Err("Couldn't tell which commit would be completed.".into());
        }
        let project = text(&pr["repository"]["project"], "id");
        let (checks, options) = join(self.policies(&t.project_id, &project, &t.id, header), self.options(&pr, t, &t.rules, header)).await;
        let checks = checks.map_err(unreadable("the PR's policies"))?;
        let unmet: Vec<String> = checks.into_iter().filter(|c| c.blocking && c.state != CheckState::Passed).map(|c| c.name).collect();
        if !unmet.is_empty() {
            return Err(format!("These policies aren't met: {}", unmet.join(", ")));
        }
        let (strategy, deletes_source, completes_work_items) = options?;
        // Keep the PR's other options, such as its merge message.
        let mut options = pr["completionOptions"].as_object().cloned().unwrap_or_default();
        for gone in ["bypassReason", "squashMerge", "triggeredByAutoComplete"] {
            options.shift_remove(gone);
        }
        options.insert("mergeStrategy".into(), json!(strategy));
        options.insert("deleteSourceBranch".into(), json!(deletes_source));
        options.insert("transitionWorkItems".into(), json!(completes_work_items));
        options.insert("bypassPolicy".into(), json!(false));
        Ok(Checked {
            method: Method::PATCH,
            url: format!("{url}?api-version=7.1"),
            // The commit makes Azure DevOps refuse if someone pushed in between.
            body: json!({ "status": "completed", "lastMergeSourceCommit": { "commitId": commit }, "completionOptions": options }),
            plan: Plan { merge_strategy: Some(strategy), deletes_source, completes_work_items, commit: Some(commit) },
        })
    }

    async fn options(&self, pr: &Value, t: &Target, rules: &Rules, header: Option<&str>) -> Result<(String, bool, bool), String> {
        let (source, target_ref) = (branch(&text(pr, "sourceRefName")), text(pr, "targetRefName"));
        let own = &pr["completionOptions"];
        let work_items = own["transitionWorkItems"].as_bool().unwrap_or(rules.complete_work_items);
        if rules.is_promotion(&source, &branch(&target_ref)) {
            return Ok(("noFastForward".into(), false, work_items));
        }
        let mut strategy = text(own, "mergeStrategy");
        if strategy.is_empty() && own["squashMerge"] == true {
            strategy = "squash".into();
        }
        if strategy.is_empty() {
            let repo = text(&pr["repository"], "id");
            let url = format!("{}/policy/configurations?repositoryId={}&refName={}&api-version=7.1", self.api(&t.project_id), enc(&repo), enc(&target_ref));
            let policies = self.client.read(&url, header).await.map_err(unreadable("the branch's merge policy"))?;
            strategy = allowed_strategy(&policies, &repo, &target_ref).map_or_else(|| rules.merge_strategy.clone(), String::from);
        }
        let delete = own["deleteSourceBranch"].as_bool().unwrap_or(rules.delete_source_branch) && !rules.is_protected(&source);
        Ok((strategy, delete, work_items))
    }

    async fn check_gate(&self, t: &Target, header: Option<&str>) -> Result<Checked, String> {
        let who = self.identity(header).await.map_err(unreadable("who you are"))?;
        let pending = self.pending(&t.project_id, &who, header).await.map_err(unreadable("the approval"))?;
        let found = pending.into_iter().find(|a| a.id.eq_ignore_ascii_case(&t.id) && a.run_id == t.run_id).ok_or("That approval is not waiting on this run any more.")?;
        if !found.can_act {
            return Err(format!("You can't act on this approval. It waits on: {}", found.approvers.join(", ")));
        }
        let status = if t.action == Action::ApproveGate { "approved" } else { "rejected" };
        Ok(Checked {
            plan: Plan::default(),
            method: Method::PATCH,
            url: format!("{}/pipelines/approvals?api-version=7.1-preview.1", self.api(&t.project_id)),
            body: json!([{ "approvalId": found.id, "status": status, "comment": "" }]),
        })
    }
}

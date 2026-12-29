mod common;
use common::*;
use serde_json::json;
use std::{sync::Arc, time::Duration};
use yepbar_azure_devops::{auth::Credentials, AzureDevOps};
use yepbar_core::{log::Log, model::Action::*, provider::*, settings::Rules};

async fn setup() -> (Arc<Fake>, Cli, AzureDevOps) {
    let fake = Fake::start().await;
    let cli = Cli::default();
    let p = provider(&fake, &cli);
    (fake, cli, p)
}
/// Prepare, then execute with what was shown.
async fn go(p: &AzureDevOps, t: &Target, comment: &str) -> Outcome {
    match p.prepare(t).await {
        Ok(plan) => p.execute(t, &plan, comment).await,
        Err(e) => Outcome::Refused(e),
    }
}
fn refused(o: Outcome, part: &str) {
    assert!(matches!(&o, Outcome::Refused(t) if t.contains(part)), "{o:?} should mention {part}");
}

#[tokio::test]
async fn a_vote_goes_to_the_right_place() {
    let (fake, _, p) = setup().await;
    assert_eq!(go(&p, &on_pr(ApprovePr, 101), "").await, Outcome::Done);
    let w = &fake.writes()[0];
    assert_eq!((w.method.as_str(), w.path.as_str(), &w.body), ("PUT", "/contoso/my%20project/_apis/git/repositories/r1-id/pullRequests/101/reviewers/me-id", &json!({ "vote": 10 })));
    assert_eq!(fake.writes().len(), 1);
}

#[tokio::test]
async fn writes_always_use_a_fresh_sign_in() {
    let (fake, cli, p) = setup().await;
    p.watch(&[source("s1", "a1")]).await;
    let t = on_pr(ApprovePr, 101);
    let plan = p.prepare(&t).await.unwrap();
    fake.forget();
    p.execute(&t, &plan, "").await;
    let newest = format!("Bearer {TOKEN}-{}", cli.calls.lock().unwrap());
    assert!(fake.requests("").iter().all(|r| r.auth == newest));
    // Someone signed in as another person since the last read: the vote is theirs.
    fake.edit(|d| d.me = "new-me".into());
    go(&p, &t, "").await;
    assert!(fake.writes()[1].path.ends_with("/reviewers/new-me"));
}

/// Starting the Azure CLI takes a second or more, so the dialog must not wait for it.
#[tokio::test]
async fn the_dialogs_check_reuses_the_sign_in_but_reads_the_item_again() {
    let (fake, cli, p) = setup().await;
    p.watch(&[source("s1", "a1")]).await;
    for (t, requests) in [(on_pr(ApprovePr, 101), 1), (on_pr(CompletePr, 101), 3), (on_gate(ApproveGate, GATE_MINE, "5001"), 2)] {
        fake.forget();
        p.prepare(&t).await.unwrap();
        assert_eq!((*cli.calls.lock().unwrap(), fake.requests("").len()), (1, requests), "{:?}", t.action);
    }
    // A sign-in that stopped working is renewed once, as for any read.
    fake.fail("/git/pullrequests/101", 401, 1);
    p.prepare(&on_pr(ApprovePr, 101)).await.unwrap();
    assert_eq!(*cli.calls.lock().unwrap(), 2);
    // Another person signed in: neither the old sign-in nor the old identity is used.
    *cli.version.lock().unwrap() += 1;
    fake.forget();
    p.prepare(&on_pr(ApprovePr, 101)).await.unwrap();
    assert_eq!((*cli.calls.lock().unwrap(), fake.requests("/connectionData").len()), (3, 1));
}

#[tokio::test]
async fn complete_is_refused_with_nothing_sent() {
    let (fake, _, p) = setup().await;
    let t = on_pr(CompletePr, 101);
    fake.pr(101, |p| p["status"] = json!("abandoned"));
    refused(go(&p, &t, "").await, "not active any more");
    refused(go(&p, &on_pr(ApprovePr, 101), "").await, "not active any more");
    fake.pr(101, |p| {
        p["status"] = json!("active");
        p["isDraft"] = json!(true);
    });
    refused(go(&p, &t, "").await, "draft");
    fake.pr(101, |p| {
        p["isDraft"] = json!(false);
        p["mergeStatus"] = json!("conflicts");
    });
    refused(go(&p, &t, "").await, "conflicts");
    fake.pr(101, |p| p["mergeStatus"] = json!("queued"));
    refused(go(&p, &t, "").await, "hasn't finished checking");
    refused(go(&p, &on_pr(CompletePr, 103), "").await, "These policies aren't met: CI");
    fake.fail("/policy/evaluations", 500, 9);
    refused(go(&p, &on_pr(CompletePr, 111), "").await, "nothing was sent");
    assert!(fake.writes().is_empty());
}

#[tokio::test]
async fn complete_sends_the_commit_and_never_bypasses() {
    let (fake, _, p) = setup().await;
    assert_eq!(go(&p, &on_pr(CompletePr, 104), "").await, Outcome::Done);
    let w = &fake.writes()[0];
    assert_eq!((w.method.as_str(), w.path.as_str()), ("PATCH", "/contoso/my%20project/_apis/git/repositories/r1-id/pullRequests/104"));
    let options = json!({ "bypassPolicy": false, "transitionWorkItems": true, "mergeStrategy": "squash", "deleteSourceBranch": false, "mergeCommitMessage": "Keep me" });
    assert_eq!(w.body, json!({ "status": "completed", "lastMergeSourceCommit": { "commitId": "commit-104" }, "completionOptions": options }));
}

#[tokio::test]
async fn completion_options_in_order() {
    let (fake, _, p) = setup().await;
    let plan = |t: Target| {
        let p = &p;
        async move { p.prepare(&t).await.map(|x| (x.merge_strategy.unwrap(), x.deletes_source, x.completes_work_items)).unwrap() }
    };
    let s = |x: &str| x.to_string();
    for id in [108, 110] {
        assert_eq!(plan(on_pr(CompletePr, id)).await, (s("noFastForward"), false, false), "a promotion pair beats PR {id}'s own options");
    }
    assert_eq!(plan(on_pr(CompletePr, 105)).await.0, "noFastForward", "r1's policy is ignored");
    assert_eq!(plan(on_pr(CompletePr, 101)).await.0, "squash");
    let with = |id, delete, work, strategy: &str| Target { rules: Rules { delete_source_branch: delete, complete_work_items: work, merge_strategy: strategy.into(), ..rules() }, ..on_pr(CompletePr, id) };
    assert_eq!(plan(with(101, true, true, "rebase")).await, (s("squash"), true, true), "the branch policy beats the rule");
    fake.edit(|d| d.branch_policies.clear());
    assert_eq!(plan(with(101, false, false, "rebase")).await.0, "rebase");
    fake.pr(101, |p| p["sourceRefName"] = json!("refs/heads/release/1.0"));
    assert!(!plan(with(101, true, false, "squash")).await.1, "a protected branch is kept");
    fake.pr(101, |p| p["completionOptions"] = json!({ "deleteSourceBranch": true, "mergeStrategy": "rebaseMerge" }));
    assert_eq!(plan(on_pr(CompletePr, 101)).await, (s("rebaseMerge"), false, false), "even when the PR asks");
}

#[tokio::test]
async fn a_changed_result_asks_again() {
    let (fake, _, p) = setup().await;
    for action in [ApprovePr, CompletePr] {
        let t = on_pr(action, 101);
        fake.pr(101, |p| p["lastMergeSourceCommit"]["commitId"] = json!("seen"));
        let plan = p.prepare(&t).await.unwrap();
        fake.pr(101, |p| p["lastMergeSourceCommit"]["commitId"] = json!("pushed"));
        assert!(matches!(p.execute(&t, &plan, "").await, Outcome::Changed(n) if n.commit.as_deref() == Some("pushed")), "{action:?}");
    }
    assert!(fake.writes().is_empty());
}

#[tokio::test]
async fn gates_send_an_array() {
    let (fake, _, p) = setup().await;
    assert_eq!(go(&p, &on_gate(ApproveGate, GATE_MINE, "5001"), "ok").await, Outcome::Done);
    assert_eq!(go(&p, &on_gate(RejectGate, GATE_GROUP, "5003"), "not today").await, Outcome::Done);
    let w = fake.writes();
    assert_eq!((w[0].method.as_str(), w[0].path.as_str()), ("PATCH", "/contoso/my%20project/_apis/pipelines/approvals"));
    assert_eq!(w[0].body, json!([{ "approvalId": GATE_MINE, "status": "approved", "comment": "ok" }]));
    assert_eq!(w[1].body, json!([{ "approvalId": GATE_GROUP, "status": "rejected", "comment": "not today" }]));
}

#[tokio::test]
async fn gates_are_refused_with_nothing_sent() {
    let (fake, _, p) = setup().await;
    refused(go(&p, &on_gate(ApproveGate, GATE_MINE, "9999"), "").await, "not waiting on this run any more");
    refused(go(&p, &on_gate(ApproveGate, GATE_OTHER, "5002"), "").await, "It waits on: Pat Other");
    refused(go(&p, &on_gate(ApproveGate, GATE_LATER, "5001"), "").await, "You can't act");
    fake.fail("/pipelines/approvals", 500, 9);
    refused(go(&p, &on_gate(ApproveGate, GATE_MINE, "5001"), "").await, "nothing was sent");
    fake.heal();
    fake.edit(|d| d.approvals.clear());
    refused(go(&p, &on_gate(ApproveGate, GATE_MINE, "5001"), "").await, "any more");
    assert!(fake.writes().is_empty());
}

#[tokio::test]
async fn answers_to_a_write_are_told_apart_and_never_repeated() {
    let (fake, _, p) = setup().await;
    let t = on_pr(ApprovePr, 101);
    fake.fail("PUT ", 409, 1);
    refused(go(&p, &t, "").await, "The server says no");
    fake.fail("PUT ", 401, 1);
    refused(go(&p, &t, "").await, "az login");
    fake.fail("PUT ", 503, 1);
    assert!(matches!(go(&p, &t, "").await, Outcome::Unknown(_)));
    assert_eq!(fake.writes().len(), 3);
}

#[tokio::test]
async fn no_token_reaches_the_log_or_an_error() {
    let fake = Fake::start().await;
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("log.txt");
    let p = AzureDevOps::with(&account("a1"), Credentials::cli(Cli::default()), None, fake.hosts(), Arc::new(Log::to(log.clone())));
    p.watch(&[source("s1", "a1")]).await;
    go(&p, &on_pr(CompletePr, 104), "").await;
    fake.fail("PATCH ", 400, 1);
    let mut said = format!("{:?}", go(&p, &on_gate(RejectGate, GATE_MINE, "5001"), "my private reason").await);
    fake.instead("/connectionData", Instead { status: 401, headers: vec![], body: json!({}), times: 9, delay: Duration::ZERO });
    said += &format!("{:?}", go(&p, &on_pr(ApprovePr, 101), "").await);
    let text = std::fs::read_to_string(log).unwrap();
    assert!(text.lines().count() > 10);
    for bad in [TOKEN, "Bearer", "private reason", "Title 1", "artifactId"] {
        assert!(!text.contains(bad) && !said.contains(bad), "{bad}");
    }
    assert!(fake.requests("").iter().all(|r| !r.path.contains(TOKEN) && !r.query.contains(TOKEN)));
}

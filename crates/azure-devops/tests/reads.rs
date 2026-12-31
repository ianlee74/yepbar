mod common;
use common::*;
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use yepbar_azure_devops::{auth::Credentials, AzureDevOps};
use yepbar_core::{engine::*, log::Log, model::*, provider::*, rules::State, settings::*, view::Snapshot};

async fn setup() -> (Arc<Fake>, Cli, AzureDevOps) {
    let fake = Fake::start().await;
    let cli = Cli::default();
    let p = provider(&fake, &cli);
    (fake, cli, p)
}
async fn read(p: &AzureDevOps) -> SourceRead {
    p.watch(&[source("s1", "a1")]).await.sources.remove(0)
}
/// One full look, as the panel would show it.
async fn panel(p: &AzureDevOps, rules: Rules) -> (Engine, Snapshot) {
    let settings = Settings { accounts: vec![account("a1")], sources: vec![source("s1", "a1")], rules, ..Settings::default() };
    let mut e = Engine::new(settings, Saved::default());
    e.set_capabilities("a1", p.capabilities());
    look(p, &mut e).await;
    let s = e.snapshot(1);
    (e, s)
}
async fn look(p: &AzureDevOps, e: &mut Engine) {
    e.apply_watch("a1", p.watch(&[source("s1", "a1")]).await, 1);
    let (prs, runs) = e.items("a1");
    e.apply_detail("a1", p.detail(&prs, &runs).await, 1);
}
fn number(s: &Snapshot, n: &str) -> yepbar_core::view::PrRow {
    s.prs.iter().find(|p| p.number == n).unwrap().clone()
}

#[tokio::test]
async fn approvals_know_whose_turn_it_is_and_where_they_are() {
    let (_fake, _, p) = setup().await;
    let list = read(&p).await.approvals.unwrap();
    let by = |id: &str| list.iter().find(|a| a.id == id).unwrap();
    assert_eq!([GATE_MINE, GATE_OTHER, GATE_GROUP, GATE_NOT_MY_GROUP, GATE_LATER].map(|g| by(g).can_act), [true, false, true, false, false]);
    assert_eq!((by(GATE_MINE).stage.as_deref(), by(GATE_MINE).environment.as_deref()), (Some("Deploy to production"), Some("Production")));
    assert_eq!((by(GATE_OTHER).environment.as_deref(), by(GATE_NOT_MY_GROUP).approvers[0].as_str()), (None, "Other group"));
    assert!(by(GATE_MINE).run_url.ends_with("/contoso/My%20Project/_build/results?buildId=5001"));
}

#[tokio::test]
async fn rows_say_when_they_were_created_even_for_a_run_the_list_left_out() {
    let (fake, _, p) = setup().await;
    let mut old = build(5003, "inProgress");
    old["queueTime"] = json!("2026-11-01T08:00:00Z");
    fake.edit(|d| d.old_builds.push(old));
    let at = |t: &str| Some(chrono::DateTime::parse_from_rfc3339(t).unwrap().timestamp_millis());
    let (_, s) = panel(&p, Rules::default()).await;
    assert_eq!(number(&s, "101").created_at, at("2026-12-20T09:30:00.123Z"));
    let run = |n: &str| s.runs.iter().find(|r| r.number == n && r.waiting).unwrap().created_at;
    assert_eq!([run("2026.5001"), run("2026.5003")], [at("2026-12-24T10:00:00.123Z"), at("2026-11-01T08:00:00Z")]);
    let asked = || fake.requests("/build/builds").into_iter().filter(|r| r.query.contains("buildIds")).map(|r| r.query).collect::<Vec<_>>();
    assert_eq!(asked(), ["buildIds=5003&api-version=7.1"], "only the missing one that waits on me");
    read(&p).await;
    assert_eq!(asked().len(), 1, "and only once");

    let (fake, _, p) = setup().await;
    fake.fail("buildIds", 500, 9);
    let approvals = read(&p).await.approvals.unwrap();
    assert_eq!(approvals.iter().find(|a| a.id == GATE_GROUP).unwrap().run_created_at, None, "the approval stays");
}

#[tokio::test]
async fn a_blocked_approver_cannot_act() {
    let (fake, _, p) = setup().await;
    fake.edit(|d| d.approvals[0]["blockedApprovers"] = json!([{ "id": "me-id" }]));
    assert!(!read(&p).await.approvals.unwrap()[0].can_act);
}

#[tokio::test]
async fn reviewers_match_directly_and_through_groups() {
    let (fake, _, p) = setup().await;
    let group = |vote: i64| json!({ "id": "GRP-OK", "vote": vote, "isContainer": true });
    // Still running, so none waits on me only because I could complete it.
    fake.edit(|d| (101..=111).filter(|n| *n != 103).for_each(|n| drop(d.policies.insert(n, vec![policy("CI", "running", true, Some(1))]))));
    fake.pr(101, |p| p["reviewers"] = json!([{ "id": "ME-ID", "vote": 0 }]));
    fake.pr(103, |p| p["reviewers"] = json!([group(0)]));
    fake.pr(104, |p| p["reviewers"] = json!([group(10)]));
    fake.pr(105, |p| p["reviewers"] = json!([group(0), { "id": "other", "vote": 10, "votedFor": [{ "id": "grp-ok" }] }]));
    fake.pr(108, |p| p["reviewers"] = json!([{ "id": "grp-no", "vote": 0 }]));
    fake.pr(110, |p| p["reviewers"] = json!([{ "id": "me-id", "vote": 0, "hasDeclined": true }]));
    let (_, s) = panel(&p, Rules::default()).await;
    let waiting: Vec<_> = s.prs.iter().filter(|p| p.waiting).map(|p| &*p.number).collect();
    assert_eq!(waiting, ["101", "103"], "103 is stopped, so it sorts lower but still waits");
    let all = Rules { scope: Scope::All, include_mine: Some(true), ..Rules::default() };
    let (_, s) = panel(&p, all).await;
    assert_eq!(s.waiting_prs, 7, "all but the declined one");
}

#[tokio::test]
async fn rows_carry_issues_checks_and_buttons() {
    let (fake, _, p) = setup().await;
    let thread = |status: Value| json!({ "status": status, "comments": [{ "content": "hm" }] });
    fake.edit(|d| {
        let mut deleted = thread(json!("active"));
        deleted["isDeleted"] = json!(true);
        d.threads.insert(101, vec![thread(json!("active")), thread(json!("pending")), thread(json!("fixed")), thread(Value::Null), deleted]);
        d.policies.insert(104, vec![policy("CI", "running", true, Some(1)), policy("Reviewers", "queued", true, None)]);
        d.builds[0]["sourceBranch"] = json!("refs/pull/102/merge");
    });
    let (_, s) = panel(&p, Rules::default()).await;
    let texts = |n: &str| number(&s, n).issues.iter().map(|i| i.text.clone()).collect::<Vec<_>>();
    assert_eq!(texts("101"), ["2 unresolved threads"]);
    assert_eq!(texts("102"), ["Gate waiting: Production", "Gate waiting: environment unknown"]);
    assert_eq!(texts("103"), ["Build failed: CI"], "an optional failure isn't an issue");
    assert_eq!(texts("104"), ["Running: CI", "Waiting: Reviewers"]);
    assert!(number(&s, "103").issues[0].url.as_ref().unwrap().ends_with("buildId=7001"));
    let row = number(&s, "101");
    assert_eq!((row.work_item.as_deref(), row.url.ends_with("/contoso/My%20Project/_git/r1/pullrequest/101")), (Some("77"), true));
    let can = |n: &str| number(&s, n).buttons.iter().map(|b| b.action).collect::<Vec<_>>();
    assert_eq!((can("102"), can("103")), (vec![Action::ApprovePr, Action::CompletePr], vec![Action::ApprovePr]));
    let run = |n: &str| s.runs.iter().find(|r| r.number == n).unwrap();
    assert_eq!((run("2026.5005").label.as_str(), run("2026.5005").state), ("Stage failed: Test", State::Stopped));
    assert_eq!((run("2026.5006").label.as_str(), run("2026.5006").state), ("Queued", State::NotStarted));
}

#[tokio::test]
async fn unread_policies_hide_complete() {
    let (fake, _, p) = setup().await;
    fake.fail("/policy/evaluations", 500, 1000);
    let (_, s) = panel(&p, Rules::default()).await;
    assert!(s.prs.iter().all(|p| p.buttons.iter().all(|b| b.action != Action::CompletePr)));
}

#[tokio::test]
async fn reads_every_page() {
    let (fake, _, p) = setup().await;
    fake.edit(|d| d.prs = (1..=450).map(|n| pr(n, "r1", "x", "dev", "other-id")).collect());
    assert_eq!(read(&p).await.prs.unwrap().len(), 450);
    assert_eq!(fake.requests("/git/pullrequests").len(), 3);
}

#[tokio::test]
async fn a_failed_page_fails_the_whole_list() {
    let (fake, _, p) = setup().await;
    fake.edit(|d| d.prs = (1..=250).map(|n| pr(n, "r1", "x", "dev", "other-id")).collect());
    fake.fail("skip=200", 500, 9);
    assert!(read(&p).await.prs.is_err());
}

#[tokio::test]
async fn each_list_fails_alone() {
    let (fake, _, p) = setup().await;
    for (path, bad) in [("/pipelines/approvals", 2), ("/build/builds?", 1), ("/git/pullrequests", 0)] {
        fake.heal();
        fake.fail(path, 500, 9);
        let r = read(&p).await;
        assert_eq!([r.prs.is_err(), r.runs.is_err(), r.approvals.is_err()], [0, 1, 2].map(|i| i == bad), "{path}");
    }
    fake.heal();
    fake.edit(|d| d.approvals.clear());
    assert!(read(&p).await.approvals.unwrap().is_empty());
}

#[tokio::test]
async fn unknown_groups_are_reported_not_guessed() {
    let (fake, _, p) = setup().await;
    fake.fail("/identities", 500, 9);
    let r = p.watch(&[source("s1", "a1")]).await;
    assert!(r.warning.is_some());
    assert!(!r.sources[0].approvals.as_ref().unwrap().iter().any(|a| a.id == GATE_GROUP && a.can_act));
}

#[tokio::test]
async fn sign_in_is_refreshed_once_then_reported() {
    let (fake, cli, p) = setup().await;
    fake.fail("/connectionData", 203, 1);
    assert!(read(&p).await.prs.is_ok());
    assert_eq!((*cli.calls.lock().unwrap(), fake.requests("/connectionData").len()), (2, 2));
    let p = provider(&fake, &cli);
    fake.forget();
    fake.fail("/connectionData", 401, 9);
    let r = read(&p).await;
    assert!(matches!(&r.prs, Err(ReadError::SignedOut(t)) if t.contains("az login")));
    assert_eq!(fake.requests("/connectionData").len(), 2);
    fake.heal();
    assert!(read(&p).await.prs.is_ok(), "signing in again recovers without a restart");
}

#[tokio::test]
async fn tokens_are_reused_until_something_changes() {
    let (_fake, cli, p) = setup().await;
    read(&p).await;
    read(&p).await;
    let calls = || *cli.calls.lock().unwrap();
    assert_eq!(calls(), 1);
    *cli.version.lock().unwrap() += 1;
    read(&p).await;
    assert_eq!(calls(), 2, "someone switched account");
    *cli.version.lock().unwrap() += 1;
    *cli.life.lock().unwrap() = Some(200);
    p.identify().await.unwrap();
    let before = calls();
    read(&p).await;
    assert!(calls() > before + 1, "a token about to expire is not kept");
}

/// Each call starts a program that keeps a slow computer busy for seconds.
#[tokio::test]
async fn an_undated_token_does_not_start_the_cli_for_every_request() {
    let (_fake, cli, p) = setup().await;
    *cli.life.lock().unwrap() = Some(0);
    read(&p).await;
    read(&p).await;
    assert_eq!(*cli.calls.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_slow_cli_is_not_a_sign_out() {
    let (_fake, cli, p) = setup().await;
    *cli.slow.lock().unwrap() = true;
    assert!(matches!(read(&p).await.prs, Err(ReadError::Failed(t)) if t.contains("too long")));
    *cli.slow.lock().unwrap() = false;
    assert!(read(&p).await.prs.is_ok());
}

#[tokio::test]
async fn reads_refused_together_ask_the_cli_once() {
    for same in [false, true] {
        let (fake, cli, p) = setup().await;
        read(&p).await;
        *cli.same.lock().unwrap() = same;
        ["/git/pullrequests", "/build/builds", "/pipelines/approvals"].iter().for_each(|path| fake.fail(path, 401, 1));
        read(&p).await;
        assert_eq!(*cli.calls.lock().unwrap(), 2, "same token again: {same}");
    }
}

#[tokio::test]
async fn a_switched_account_is_followed() {
    let (fake, cli, p) = setup().await;
    assert!(read(&p).await.prs.unwrap().iter().any(|x| x.mine));
    fake.edit(|d| d.me = "someone-else".into());
    *cli.version.lock().unwrap() += 1;
    assert!(!read(&p).await.prs.unwrap().iter().any(|x| x.mine));
}

#[tokio::test]
async fn a_token_from_the_pat_store_is_used_and_can_be_missing() {
    let fake = Fake::start().await;
    let with = |s: Option<String>| AzureDevOps::with(&account("a1"), Credentials::Pat(Arc::new(move || s.clone())), None, fake.hosts(), Arc::new(Log::off()));
    assert_eq!(with(Some("pat".into())).identify().await.unwrap().id, "me-id");
    assert_eq!(fake.requests("/connectionData")[0].auth, "Basic OnBhdA==");
    assert!(matches!(with(None).identify().await, Err(ReadError::SignedOut(_))));
}

#[tokio::test]
async fn asked_to_slow_down() {
    let (fake, _, p) = setup().await;
    let slow = |status, body| Instead { status, headers: vec![("retry-after", "120".into())], body, times: 1, delay: Duration::ZERO };
    fake.instead("/build/builds?", slow(200, json!({ "value": [] })));
    assert!(read(&p).await.runs.is_ok());
    assert!(p.wait_for().unwrap() > Duration::from_secs(100), "honoured even with a good answer");
    let sent = fake.requests("").len();
    assert!(matches!(read(&p).await.prs, Err(ReadError::RateLimited(_))));
    assert_eq!(fake.requests("").len(), sent);
    let p = provider(&fake, &Cli::default());
    fake.instead("/build/builds?", slow(429, json!({})));
    assert!(matches!(read(&p).await.runs, Err(ReadError::RateLimited(_))));
}

#[tokio::test]
async fn at_most_four_requests_and_no_detail_in_a_watch() {
    let (fake, _, p) = setup().await;
    read(&p).await;
    for path in ["/policy/", "/threads", "/workitems"] {
        assert!(fake.requests(path).is_empty(), "{path}");
    }
    panel(&p, Rules::default()).await;
    assert!(fake.data.lock().unwrap().most_active <= 4);
    let n = fake.requests("/policy/evaluations").len();
    let (mut e, _) = panel(&p, Rules::default()).await;
    assert_eq!(fake.requests("/policy/evaluations").len(), n, "kept for a minute");
    fake.pr(101, |p| p["lastMergeSourceCommit"]["commitId"] = json!("new"));
    look(&p, &mut e).await;
    assert_eq!(fake.requests("/policy/evaluations").len(), n + 1, "but only for the same commit");
}

#[tokio::test]
async fn repositories_filter_prs_and_runs_but_not_my_approvals() {
    let (_fake, _, p) = setup().await;
    let only: Source = serde_json::from_value(json!({ "id": "s2", "account": "a1", "project": "MY project", "repositories": ["r2"] })).unwrap();
    let r = p.watch(&[source("s1", "a1"), only]).await;
    assert_eq!(r.sources[1].prs.as_ref().unwrap().iter().map(|p| &*p.number).collect::<Vec<_>>(), ["105"]);
    assert!(r.sources[1].runs.as_ref().unwrap().is_empty());
    assert!(r.sources[1].approvals.as_ref().unwrap().iter().any(|a| a.id == GATE_MINE));
}

#[tokio::test]
async fn lists_what_can_be_added() {
    let (_fake, _, p) = setup().await;
    let found = p.discover().await.unwrap();
    assert_eq!((found[0].name.as_str(), found[0].repositories.clone(), found[1].name.as_str()), ("My Project", vec!["r1".to_string(), "r2".into()], "Zed"));
}

#[tokio::test]
async fn lists_my_organizations() {
    let fake = Fake::start().await;
    let hosts = fake.hosts();
    let ask = |cli: &Cli| yepbar_azure_devops::organizations(Credentials::cli(cli.clone()), &hosts, Arc::new(Log::off()));
    let cli = Cli::default();
    assert_eq!(ask(&cli).await.unwrap(), ["Contoso", "fabrikam"], "sorted, and a name that can't be an address is left out");
    assert!(fake.writes().is_empty());
    fake.fail("/_apis/accounts", 403, 1);
    assert!(matches!(ask(&cli).await, Err(ReadError::Failed(_))));
    *cli.signed_out.lock().unwrap() = true;
    assert!(matches!(ask(&cli).await, Err(ReadError::SignedOut(t)) if t.contains("az login")));
}

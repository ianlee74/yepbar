//! A local server that imitates Azure DevOps and records every request.
#![allow(dead_code)]
use async_trait::async_trait;
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderName, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    Router,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};
use yepbar_azure_devops::{
    auth::{Credentials, Token, TokenSource},
    AzureDevOps, Hosts,
};
use yepbar_core::{log::Log, model::*, provider::*, settings::*};

pub const GATE_MINE: &str = "11111111-1111-4111-8111-111111111111";
pub const GATE_OTHER: &str = "22222222-2222-4222-8222-222222222222";
pub const GATE_GROUP: &str = "33333333-3333-4333-8333-333333333333";
pub const GATE_NOT_MY_GROUP: &str = "44444444-4444-4444-8444-444444444444";
pub const GATE_LATER: &str = "55555555-5555-4555-8555-555555555555";
pub const OLD_GROUP: &str = "Microsoft.TeamFoundation.Identity;S-1-9-OK";
pub const TOKEN: &str = "SECRET-TOKEN-VALUE";

#[derive(Clone, Debug)]
pub struct Req {
    pub method: String,
    pub path: String,
    pub query: String,
    pub auth: String,
    pub body: Value,
}

/// An answer to give instead of the normal one, for paths containing the key.
#[derive(Clone)]
pub struct Instead {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Value,
    pub times: usize,
    pub delay: Duration,
}

#[derive(Default)]
pub struct Data {
    pub requests: Vec<Req>,
    pub instead: HashMap<String, Instead>,
    pub prs: Vec<Value>,
    pub approvals: Vec<Value>,
    pub assigned: Vec<String>,
    pub builds: Vec<Value>,
    /// Active, but too old for the runs list. Only given when asked for by id.
    pub old_builds: Vec<Value>,
    pub policies: HashMap<i64, Vec<Value>>,
    pub threads: HashMap<i64, Vec<Value>>,
    pub branch_policies: Vec<Value>,
    pub me: String,
    pub active: usize,
    pub most_active: usize,
}

pub struct Fake {
    pub data: Mutex<Data>,
    pub url: Mutex<String>,
}

pub fn pr(id: i64, repo: &str, source: &str, target: &str, author: &str) -> Value {
    json!({
        "pullRequestId": id, "status": "active", "creationDate": "2026-12-20T09:30:00.1234567Z", "title": format!("Title {id}"), "isDraft": false, "mergeStatus": "succeeded",
        "sourceRefName": format!("refs/heads/{source}"), "targetRefName": format!("refs/heads/{target}"),
        "createdBy": { "id": author, "displayName": format!("Name of {author}") }, "reviewers": [],
        "lastMergeSourceCommit": { "commitId": format!("commit-{id}") },
        "repository": { "id": format!("{repo}-id"), "name": repo, "project": { "id": "proj-guid", "name": "My Project" } }
    })
}
pub fn policy(name: &str, status: &str, blocking: bool, build: Option<i64>) -> Value {
    json!({ "status": status, "configuration": { "isBlocking": blocking, "settings": { "displayName": name }, "type": { "displayName": "Build" } }, "context": build.map(|b| json!({ "buildId": b })) })
}
pub fn merge_policy(repo: &str, flags: Value) -> Value {
    let mut settings = flags;
    settings["scope"] = json!([{ "repositoryId": repo, "refName": "refs/heads/dev", "matchKind": "Exact" }]);
    json!({ "isEnabled": true, "isDeleted": false, "type": { "id": "fa4e907d-c16b-4a4c-9dfa-4916e5d171ab" }, "settings": settings })
}
pub fn gate(id: &str, build: i64, steps: Value) -> Value {
    json!({ "id": id, "status": "pending", "instructions": "Check the plan", "steps": steps, "pipeline": { "id": "9", "name": "deploy", "owner": { "id": build, "name": format!("2026.{build}") } } })
}
pub fn step(status: &str, id: &str, descriptor: &str, name: &str) -> Value {
    json!({ "status": status, "assignedApprover": { "id": id, "descriptor": descriptor, "displayName": name } })
}
pub fn build(id: i64, status: &str) -> Value {
    json!({
        "id": id, "buildNumber": format!("2026.{id}"), "status": status, "definition": { "name": "deploy" }, "repository": { "name": "r1" },
        "sourceBranch": "refs/heads/dev", "requestedFor": { "id": "other-id", "displayName": "Pat Other" },
        "queueTime": "2026-12-24T10:00:00.1234567Z", "startTime": if status == "inProgress" { json!("2026-12-24T10:01:00Z") } else { Value::Null }
    })
}

impl Fake {
    pub async fn start() -> Arc<Self> {
        let mut own = [pr(104, "r1", "feature/d", "dev", "other-id"), pr(110, "r1", "test", "main", "other-id")];
        own[0]["completionOptions"] = json!({ "bypassPolicy": true, "bypassReason": "because", "transitionWorkItems": true, "mergeStrategy": "squash", "deleteSourceBranch": false, "mergeCommitMessage": "Keep me" });
        own[1]["completionOptions"] = json!({ "mergeStrategy": "squash" });
        let [p104, p110] = own;
        let data = Data {
            me: "me-id".into(),
            prs: vec![
                pr(101, "r1", "feature/a", "dev", "other-id"),
                pr(102, "r1", "feature/b", "dev", "me-id"),
                pr(103, "r1", "feature/c", "dev", "other-id"),
                p104,
                pr(105, "r2", "feature/e", "dev", "other-id"),
                pr(108, "r1", "dev", "test", "other-id"),
                p110,
                pr(111, "r1", "feature/f", "dev", "other-id"),
            ],
            approvals: vec![
                gate(GATE_MINE, 5001, json!([step("pending", "me-id", "aad.me", "Test Person")])),
                gate(GATE_OTHER, 5002, json!([step("pending", "other-id", "aad.other", "Pat Other")])),
                gate(GATE_GROUP, 5003, json!([step("pending", "GRP-OK", "vssgp.ok", "Release approvers")])),
                gate(GATE_NOT_MY_GROUP, 5004, json!([step("pending", "grp-no", "vssgp.no", "Other group")])),
                gate(GATE_LATER, 5001, json!([step("pending", "other-id", "aad.other", "Pat Other"), step("uninitiated", "me-id", "aad.me", "Test Person")])),
            ],
            // The service may list one that is only mine later on.
            assigned: vec![GATE_MINE.into(), GATE_LATER.into()],
            builds: vec![build(5001, "inProgress"), build(5005, "inProgress"), build(5006, "notStarted")],
            policies: [(103, vec![policy("CI", "rejected", true, Some(7001)), policy("Lint", "rejected", false, None)])].into(),
            branch_policies: vec![merge_policy("r1-id", json!({ "allowSquash": true })), merge_policy("r2-id", json!({ "allowNoFastForward": true }))],
            ..Data::default()
        };
        let me = Arc::new(Self { data: Mutex::new(data), url: Mutex::default() });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        *me.url.lock().unwrap() = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().fallback(answer).with_state(me.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        me
    }

    pub fn hosts(&self) -> Hosts {
        let url = self.url.lock().unwrap().clone();
        Hosts { dev: url.clone(), identity: url.clone(), profile: url }
    }
    pub fn edit(&self, change: impl FnOnce(&mut Data)) {
        change(&mut self.data.lock().unwrap());
    }
    pub fn pr(&self, id: i64, change: impl FnOnce(&mut Value)) {
        self.edit(|d| change(d.prs.iter_mut().find(|p| p["pullRequestId"] == id).unwrap()));
    }
    pub fn fail(&self, path: &str, status: u16, times: usize) {
        self.instead(path, Instead { status, headers: vec![], body: json!({ "message": "The server says no" }), times, delay: Duration::ZERO });
    }
    pub fn instead(&self, path: &str, i: Instead) {
        self.edit(|d| {
            d.instead.insert(path.into(), i);
        });
    }
    pub fn heal(&self) {
        self.edit(|d| d.instead.clear());
    }
    pub fn forget(&self) {
        self.edit(|d| d.requests.clear());
    }
    pub fn requests(&self, path: &str) -> Vec<Req> {
        self.data.lock().unwrap().requests.iter().filter(|r| r.path.contains(path)).cloned().collect()
    }
    pub fn writes(&self) -> Vec<Req> {
        self.data.lock().unwrap().requests.iter().filter(|r| r.method != "GET").cloned().collect()
    }
}

fn param(query: &str, name: &str) -> Option<String> {
    let raw = query.split('&').find_map(|p| p.strip_prefix(&format!("{name}=")))?;
    Some(percent_encoding::percent_decode_str(raw).decode_utf8_lossy().into_owned())
}

async fn answer(State(fake): State<Arc<Fake>>, method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let (path, query) = (uri.path().to_string(), uri.query().unwrap_or("").to_string());
    let special = {
        let mut d = fake.data.lock().unwrap();
        d.active += 1;
        d.most_active = d.most_active.max(d.active);
        d.requests.push(Req {
            method: method.to_string(),
            path: path.clone(),
            query: query.clone(),
            auth: headers.get("authorization").map(|h| h.to_str().unwrap().to_string()).unwrap_or_default(),
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        });
        let line = format!("{method} {path}?{query}");
        d.instead.iter_mut().find(|(k, i)| i.times > 0 && line.contains(&***k)).map(|(_, i)| {
            i.times -= 1;
            i.clone()
        })
    };
    tokio::time::sleep(special.as_ref().map_or(Duration::from_millis(3), |s| s.delay)).await;
    let mut d = fake.data.lock().unwrap();
    d.active -= 1;
    if let Some(s) = special {
        let mut r = (StatusCode::from_u16(s.status).unwrap(), s.body.to_string()).into_response();
        for (k, v) in s.headers {
            r.headers_mut().insert(HeaderName::from_static(k), v.parse().unwrap());
        }
        return r;
    }
    let list = |v: Vec<Value>| json!({ "count": v.len(), "value": v });
    let after = |name: &str| path.split(name).nth(1).map(|s| s.trim_start_matches('/').to_string()).unwrap_or_default();
    let out = if method != Method::GET {
        json!({})
    } else if path.ends_with("/connectionData") {
        json!({ "authenticatedUser": { "id": d.me, "providerDisplayName": "Test Person", "descriptor": "aad.me" } })
    } else if path.ends_with("/identities") {
        if query.contains("queryMembership") {
            list(vec![json!({ "id": d.me, "memberOf": [OLD_GROUP] })])
        } else {
            assert_eq!(param(&query, "descriptors").as_deref(), Some(OLD_GROUP));
            list(vec![json!({ "id": "grp-ok", "descriptor": OLD_GROUP, "subjectDescriptor": "vssgp.ok" })])
        }
    } else if path.ends_with("/profile/profiles/me") {
        json!({ "id": "profile-id", "displayName": "Test Person" })
    } else if path.ends_with("/_apis/accounts") {
        assert_eq!(param(&query, "memberId").as_deref(), Some("profile-id"));
        list(["fabrikam", "Contoso", "bad/name"].map(|n| json!({ "accountName": n })).to_vec())
    } else if path.ends_with("/projects") {
        list(vec![json!({ "name": "Zed" }), json!({ "name": "My Project" })])
    } else if path.ends_with("/git/repositories") {
        list(["r2", "r1"].map(|n| json!({ "name": n, "project": { "name": "My Project" } })).to_vec())
    } else if path.ends_with("/git/pullrequests") {
        let n = |k| param(&query, k).unwrap().parse::<usize>().unwrap();
        list(d.prs.iter().filter(|p| p["status"] == "active").skip(n("$skip")).take(n("$top")).cloned().collect())
    } else if path.contains("/git/pullrequests/") {
        let id: i64 = after("/git/pullrequests").parse().unwrap();
        match d.prs.iter().find(|p| p["pullRequestId"] == id) {
            Some(p) => p.clone(),
            None => return StatusCode::NOT_FOUND.into_response(),
        }
    } else if path.ends_with("/threads") {
        let id: i64 = after("/pullRequests").split('/').next().unwrap().parse().unwrap();
        list(d.threads.get(&id).cloned().unwrap_or_default())
    } else if path.ends_with("/workitems") {
        list(if path.contains("/101/") { vec![json!({ "id": "77" })] } else { vec![] })
    } else if path.ends_with("/policy/evaluations") {
        let id = param(&query, "artifactId").unwrap();
        let id: i64 = id.strip_prefix("vstfs:///CodeReview/CodeReviewId/proj-guid/").expect("the project's id").parse().unwrap();
        list(d.policies.get(&id).cloned().unwrap_or_default())
    } else if path.ends_with("/policy/configurations") {
        list(d.branch_policies.clone())
    } else if path.ends_with("/build/builds") {
        match param(&query, "buildIds") {
            Some(ids) => list(d.old_builds.iter().filter(|b| ids.split(',').any(|id| b["id"].to_string() == id)).cloned().collect()),
            None => list(d.builds.clone()),
        }
    } else if path.ends_with("/timeline") {
        let stage = |id: &str, name: &str, result: Value| json!({ "id": id, "type": "Stage", "name": name, "result": result });
        match &*after("/builds").replace("/timeline", "") {
            "5001" => json!({ "records": [
                stage("d1", "Deploy to production", Value::Null), { "id": "c1", "type": "Checkpoint", "parentId": "d1" },
                { "id": GATE_MINE, "type": "Checkpoint.Approval", "parentId": "c1" } ] }),
            "5005" => json!({ "records": [stage("b", "Build", Value::Null), stage("t", "Test", json!("failed"))] }),
            _ => return StatusCode::NOT_FOUND.into_response(),
        }
    } else if path.contains("/pipelines/checks/runs/") {
        json!({ "checkRuns": [{ "checkConfigurationRef": { "resource": { "type": "endpoint", "name": "azure" } } }, { "checkConfigurationRef": { "resource": { "type": "environment", "name": "Production" } } }] })
    } else if path.ends_with("/pipelines/approvals") {
        if param(&query, "userIds").is_some() {
            list(d.assigned.iter().map(|a| json!({ "id": a })).collect())
        } else {
            list(d.approvals.clone())
        }
    } else {
        return (StatusCode::NOT_FOUND, "no such path in the fake").into_response();
    };
    axum::Json(out).into_response()
}

/// Stands in for the Azure CLI. Each call gives a new token, so tests can tell them apart.
#[derive(Clone, Default)]
pub struct Cli {
    pub calls: Arc<Mutex<usize>>,
    pub signed_out: Arc<Mutex<bool>>,
    pub version: Arc<Mutex<u64>>,
    pub life: Arc<Mutex<Option<i64>>>,
    pub slow: Arc<Mutex<bool>>,
    /// Give the first token again, as the real one does until it is about to expire.
    pub same: Arc<Mutex<bool>>,
}
#[async_trait]
impl TokenSource for Cli {
    async fn token(&self) -> ReadResult<Token> {
        let mut n = self.calls.lock().unwrap();
        *n += 1;
        if *self.signed_out.lock().unwrap() {
            return Err(ReadError::SignedOut("The Azure CLI isn't signed in. Run: az login".into()));
        }
        if *self.slow.lock().unwrap() {
            return Err(ReadError::Failed("the Azure CLI took too long to answer".into()));
        }
        let life = self.life.lock().unwrap().unwrap_or(3600);
        let n = if *self.same.lock().unwrap() { 1 } else { *n };
        Ok(Token { value: format!("{TOKEN}-{n}"), expires_on: (life > 0).then(|| yepbar_core::now_ms() / 1000 + life) })
    }
    fn stamp(&self) -> Vec<Option<(SystemTime, u64)>> {
        vec![Some((SystemTime::UNIX_EPOCH, *self.version.lock().unwrap()))]
    }
}

pub fn account(id: &str) -> Account {
    Account { id: id.into(), provider: "azure-devops".into(), organization: "contoso".into(), ..Account::default() }
}
pub fn source(id: &str, account: &str) -> Source {
    Source { id: id.into(), account: account.into(), project: "My Project".into(), ..Source::default() }
}
pub fn provider(fake: &Fake, cli: &Cli) -> AzureDevOps {
    AzureDevOps::with(&account("a1"), Credentials::cli(cli.clone()), None, fake.hosts(), Arc::new(Log::off()))
}
pub fn rules() -> Rules {
    Rules { promotion_pairs: vec![["dev", "test"], ["test", "main"]].into_iter().map(|p| p.map(String::from).into()).collect(), ..Rules::default() }
}
pub fn on_pr(action: Action, id: i64) -> Target {
    Target { action, project_id: "my project".into(), repo_id: "row-is-not-trusted".into(), id: id.to_string(), run_id: String::new(), rules: rules() }
}
pub fn on_gate(action: Action, id: &str, run: &str) -> Target {
    Target { action, project_id: "my project".into(), repo_id: String::new(), id: id.into(), run_id: run.into(), rules: rules() }
}

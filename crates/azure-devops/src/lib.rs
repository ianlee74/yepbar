//! Azure DevOps Services. See `azure-devops.md` for where each request and rule comes from.
pub mod auth;
mod actions;
mod address;
mod client;
#[cfg(windows)]
mod job;
mod map;

pub use address::{parse_address, Address};

use async_trait::async_trait;
use auth::{AzCli, Credentials, Secret, Stamp};
use client::{enc, Client};
use futures::future::{join3, join_all};
use map::Groups;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use yepbar_core::{
    log::Log,
    model::*,
    provider::*,
    settings::{Account, SignIn, Source},
};

pub const PROVIDER: &str = "azure-devops";
const PAGE: usize = 200;
/// A big project fills in over several passes instead of sending thousands of requests at once.
const DETAILS_PER_PASS: usize = 60;
const FIVE_MINUTES: Duration = Duration::from_secs(300);

/// Where the services live. Only tests change these.
#[derive(Clone)]
pub struct Hosts {
    pub dev: String,
    pub identity: String,
    pub profile: String,
}
impl Default for Hosts {
    fn default() -> Self {
        Self { dev: "https://dev.azure.com".into(), identity: "https://vssps.dev.azure.com".into(), profile: "https://app.vssps.visualstudio.com".into() }
    }
}

/// The organizations this sign-in belongs to, so nobody has to paste an address. Needs an Azure CLI sign-in:
/// an access token usually covers one organization and can't ask.
pub async fn organizations(credentials: Credentials, hosts: &Hosts, log: Arc<Log>) -> ReadResult<Vec<String>> {
    let client = Client::new(credentials, None, log);
    let me = client.get(&format!("{}/_apis/profile/profiles/me?api-version=7.1", hosts.profile)).await?;
    let id = me["id"].as_str().ok_or_else(|| ReadError::Failed("the answer wasn't readable".into()))?;
    let found = client.get(&format!("{}/_apis/accounts?memberId={}&api-version=7.1", hosts.profile, enc(id))).await?;
    let names = found["value"].as_array().into_iter().flatten().filter_map(|o| o["accountName"].as_str());
    let mut names: Vec<String> = names.filter(|n| parse_address(n).is_some_and(|a| a.organization == **n)).map(String::from).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    Ok(names)
}

struct Cache<T> {
    map: Mutex<HashMap<String, (Instant, String, T)>>,
    life: Duration,
}
impl<T: Clone> Cache<T> {
    fn new(life: Duration) -> Self {
        Self { map: Mutex::default(), life }
    }
    /// A value that is young enough and was read for the same `tag`.
    fn fresh(&self, key: &str, tag: &str) -> Option<T> {
        self.map.lock().unwrap().get(key).filter(|(at, t, _)| at.elapsed() < self.life && t == tag).map(|(_, _, v)| v.clone())
    }
    /// Any value for the same `tag`, for when a new read failed.
    fn old(&self, key: &str, tag: &str) -> Option<T> {
        self.map.lock().unwrap().get(key).filter(|(_, t, _)| t == tag).map(|(_, _, v)| v.clone())
    }
    fn put(&self, key: &str, tag: &str, value: T) {
        self.map.lock().unwrap().insert(key.into(), (Instant::now(), tag.into(), value));
    }
    fn keep(&self, keys: &HashSet<&str>) {
        self.map.lock().unwrap().retain(|k, _| keys.contains(&**k));
    }
}

#[derive(Clone)]
pub(crate) struct Identity {
    me: Me,
    groups: Groups,
    groups_known: bool,
}

/// Where an approval sits in its run.
#[derive(Clone, Default)]
struct Place {
    stage: Option<String>,
    environment: Option<String>,
}

pub struct AzureDevOps {
    account: String,
    org: String,
    hosts: Hosts,
    client: Client,
    identity: Mutex<Option<(Instant, Stamp, Identity)>>,
    projects: Mutex<HashMap<String, String>>,
    places: Cache<Place>,
    checks: Cache<Vec<Check>>,
    threads: Cache<Vec<Thread>>,
    work_items: Cache<Option<WorkItem>>,
    timelines: Cache<Option<String>>,
    /// When a run was created, for runs the runs list left out. `None` when the service didn't say.
    created: Cache<Option<i64>>,
}

impl AzureDevOps {
    pub fn new(account: &Account, secret: Secret, log: Arc<Log>) -> Self {
        let tenant = account.tenant.clone().filter(|t| !t.trim().is_empty());
        let credentials = match account.sign_in {
            SignIn::AzureCli => Credentials::cli(AzCli { tenant: tenant.clone() }),
            SignIn::Pat => Credentials::Pat(secret),
        };
        Self::with(account, credentials, tenant, Hosts::default(), log)
    }

    pub fn with(account: &Account, credentials: Credentials, tenant: Option<String>, hosts: Hosts, log: Arc<Log>) -> Self {
        let secs = Duration::from_secs;
        Self {
            account: account.id.clone(),
            org: enc(&account.organization),
            hosts,
            client: Client::new(credentials, tenant, log),
            identity: Mutex::default(),
            projects: Mutex::default(),
            places: Cache::new(FIVE_MINUTES),
            checks: Cache::new(secs(60)),
            threads: Cache::new(secs(90)),
            work_items: Cache::new(FIVE_MINUTES),
            timelines: Cache::new(secs(30)),
            created: Cache::new(FIVE_MINUTES),
        }
    }

    fn api(&self, project: &str) -> String {
        format!("{}/{}/{}/_apis", self.hosts.dev, self.org, enc(project))
    }
    fn key(&self, kind: &str, id: &str) -> Key {
        key(PROVIDER, &self.account, kind, id)
    }

    /// Who I am and which groups I'm in. `header` reads both anew with that sign-in.
    async fn identity(&self, header: Option<&str>) -> ReadResult<Identity> {
        let stamp = self.client.stamp();
        if header.is_none() {
            if let Some((at, s, i)) = self.identity.lock().unwrap().as_ref() {
                if at.elapsed() < FIVE_MINUTES && *s == stamp {
                    return Ok(i.clone());
                }
            }
        }
        let data = self.client.read(&format!("{}/{}/_apis/connectionData", self.hosts.dev, self.org), header).await?;
        let user = &data["authenticatedUser"];
        let id = map::text(user, "id");
        if id.is_empty() || map::text(user, "providerDisplayName") == "Anonymous" {
            return Err(ReadError::SignedOut("Azure DevOps doesn't recognise this sign-in for the organization.".into()));
        }
        let groups = self.groups(&map::descriptor(&user["descriptor"]), header).await;
        let found = Identity { me: Me { id, name: map::text(user, "providerDisplayName") }, groups_known: groups.is_ok(), groups: groups.unwrap_or_default() };
        if found.groups_known {
            *self.identity.lock().unwrap() = Some((Instant::now(), stamp, found.clone()));
        }
        Ok(found)
    }

    /// Every form a group of mine can appear in. `memberOf` uses an older descriptor style than reviewers
    /// and approvers do, so each group is looked up for its id and its newer descriptor too.
    async fn groups(&self, me: &str, header: Option<&str>) -> ReadResult<Groups> {
        let base = format!("{}/{}/_apis/identities", self.hosts.identity, self.org);
        let mine = self.client.read(&format!("{base}?descriptors={}&queryMembership=expandedUp&api-version=7.1", enc(me)), header).await?;
        let member_of: Vec<String> = mine["value"][0]["memberOf"].as_array().into_iter().flatten().map(map::descriptor).filter(|d| !d.is_empty()).collect();
        let mut out: Groups = member_of.iter().map(|d| d.to_lowercase()).collect();
        for some in member_of.chunks(40) {
            let list = some.iter().map(|d| enc(d)).collect::<Vec<_>>().join(",");
            let found = self.client.read(&format!("{base}?descriptors={list}&api-version=7.1"), header).await?;
            for g in found["value"].as_array().into_iter().flatten() {
                out.extend(["id", "subjectDescriptor"].map(|f| map::text(g, f).to_lowercase()).into_iter().filter(|s| !s.is_empty()));
            }
        }
        Ok(out)
    }

    async fn active_prs(&self, project: &str, who: &Identity) -> ReadResult<Vec<Pr>> {
        let mut out: Vec<Pr> = vec![];
        let mut seen = HashSet::new();
        for page in 0.. {
            let url = format!("{}/git/pullrequests?searchCriteria.status=active&$top={PAGE}&$skip={}&api-version=7.1", self.api(project), page * PAGE);
            let read = self.client.get(&url).await?;
            let list = read["value"].as_array().ok_or_else(|| ReadError::Failed("the answer wasn't readable".into()))?;
            for p in list {
                let id = map::text(&p["repository"]["project"], "id");
                if !id.is_empty() {
                    self.projects.lock().unwrap().insert(project.to_lowercase(), id);
                }
                let pr = self.map_pr(p, project, who);
                if seen.insert(pr.key.clone()) {
                    out.push(pr);
                }
            }
            if list.len() < PAGE {
                break;
            }
        }
        Ok(out)
    }

    async fn active_runs(&self, project: &str, who: &Identity) -> ReadResult<Vec<Run>> {
        let url = format!("{}/build/builds?statusFilter=inProgress,notStarted&$top=50&queryOrder=queueTimeDescending&api-version=7.1", self.api(project));
        let read = self.client.get(&url).await?;
        let list = read["value"].as_array().ok_or_else(|| ReadError::Failed("the answer wasn't readable".into()))?;
        Ok(list.iter().map(|b| self.map_run(b, project, who)).collect())
    }

    async fn pending(&self, project: &str, who: &Identity, header: Option<&str>) -> ReadResult<Vec<Approval>> {
        let base = format!("{}/pipelines/approvals?state=pending", self.api(project));
        let all = self.client.read(&format!("{base}&$expand=steps,permissions&api-version=7.1-preview.1"), header).await?;
        let mine = self.client.read(&format!("{base}&userIds={}&api-version=7.1-preview.1", enc(&who.me.id)), header).await?;
        let assigned: HashSet<String> = mine["value"].as_array().into_iter().flatten().map(|a| map::text(a, "id").to_lowercase()).collect();
        let list = all["value"].as_array().ok_or_else(|| ReadError::Failed("the answer wasn't readable".into()))?;
        Ok(list.iter().map(|a| self.map_approval(a, project, who, &assigned)).collect())
    }

    /// When the runs behind my approvals were created. The runs list holds only the newest 50, and a run can wait for weeks.
    /// Each missing one is asked for once, all in one request.
    async fn created(&self, project: &str, runs: &[Run], approvals: &mut [Approval]) {
        let listed: HashMap<&str, Option<i64>> = runs.iter().map(|r| (&*r.key, r.queued_at)).collect();
        let known = |key: &str| self.created.old(key, "").flatten();
        let mut ids: Vec<&str> = approvals
            .iter()
            .filter(|a| a.can_act && !a.run_id.is_empty() && !listed.contains_key(&*a.run_key) && known(&a.run_key).is_none() && self.created.fresh(&a.run_key, "").is_none())
            .map(|a| &*a.run_id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids.truncate(100);
        if !ids.is_empty() {
            let list = ids.iter().map(|id| enc(id)).collect::<Vec<_>>().join(",");
            // Without an answer the row only lacks its time, so this never fails the approvals.
            if let Ok(read) = self.client.get(&format!("{}/build/builds?buildIds={list}&api-version=7.1", self.api(project))).await {
                ids.iter().for_each(|id| self.created.put(&self.key("run", id), "", None));
                for b in read["value"].as_array().into_iter().flatten() {
                    self.created.put(&self.key("run", &map::text(b, "id")), "", map::time(b, "queueTime"));
                }
            }
        }
        for a in approvals {
            a.run_created_at = listed.get(&*a.run_key).copied().flatten().or_else(|| known(&a.run_key));
        }
    }

    /// The stage and environment, from the run's timeline and the checkpoint's own record.
    async fn place(&self, project: &str, a: &Approval) -> Place {
        if let Some(p) = self.places.fresh(&a.id, "") {
            return p;
        }
        let old = || self.places.old(&a.id, "").unwrap_or_default();
        let Ok(timeline) = self.timeline(project, &a.run_id).await else { return old() };
        let (stage, checkpoint) = map::approval_place(&timeline, &a.id);
        let mut place = Place { stage, environment: None };
        if let Some(id) = checkpoint {
            let url = format!("{}/pipelines/checks/runs/{}?$expand=1&api-version=7.1-preview.1", self.api(project), enc(&id));
            match self.client.get(&url).await {
                Ok(run) => {
                    place.environment = map::environment(&run);
                    self.places.put(&a.id, "", place.clone());
                }
                Err(_) => place.environment = old().environment,
            }
        }
        place
    }

    async fn timeline(&self, project: &str, build: &str) -> ReadResult<Value> {
        self.client.get(&format!("{}/build/builds/{}/timeline?api-version=7.1", self.api(project), enc(build))).await
    }

    async fn pr_detail(&self, p: &Pr) -> PrDetail {
        let api = self.api(&p.project);
        let pr = format!("{api}/git/repositories/{}/pullRequests/{}", enc(&p.repo_id), enc(&p.number));
        let checks = async {
            if let Some(c) = self.checks.fresh(&p.key, &p.head_commit) {
                return Some(c);
            }
            let project = self.projects.lock().unwrap().get(&p.project.to_lowercase()).cloned()?;
            match self.policies(&p.project, &project, &p.number, None).await {
                Ok(c) => {
                    self.checks.put(&p.key, &p.head_commit, c.clone());
                    Some(c)
                }
                Err(_) => self.checks.old(&p.key, &p.head_commit),
            }
        };
        let threads = async {
            if let Some(t) = self.threads.fresh(&p.key, &p.head_commit) {
                return Some(t);
            }
            match self.client.get(&format!("{pr}/threads?api-version=7.1")).await {
                Ok(v) => {
                    let t = map::threads(&v);
                    self.threads.put(&p.key, &p.head_commit, t.clone());
                    Some(t)
                }
                Err(_) => self.threads.old(&p.key, &p.head_commit),
            }
        };
        let item = async {
            if let Some(w) = self.work_items.fresh(&p.key, "") {
                return w;
            }
            match self.client.get(&format!("{pr}/workitems?api-version=7.1")).await {
                Ok(v) => {
                    let id = map::text(&v["value"][0], "id");
                    let w = (!id.is_empty()).then(|| WorkItem { url: format!("{}/{}/{}/_workitems/edit/{}", self.hosts.dev, self.org, enc(&p.project), enc(&id)), id });
                    self.work_items.put(&p.key, "", w.clone());
                    w
                }
                Err(_) => self.work_items.old(&p.key, "").flatten(),
            }
        };
        let (checks, threads, work_item) = join3(checks, threads, item).await;
        PrDetail { head_commit: p.head_commit.clone(), checks, threads, work_item }
    }

    async fn policies(&self, project: &str, project_id: &str, number: &str, header: Option<&str>) -> ReadResult<Vec<Check>> {
        let artifact = enc(&format!("vstfs:///CodeReview/CodeReviewId/{project_id}/{number}"));
        let read = self.client.read(&format!("{}/policy/evaluations?artifactId={artifact}&api-version=7.1-preview.1", self.api(project)), header).await?;
        let list = read["value"].as_array().ok_or_else(|| ReadError::Failed("the answer wasn't readable".into()))?;
        Ok(list.iter().map(|e| map::check(e, |build| self.run_url(project, build))).collect())
    }

    fn run_url(&self, project: &str, build: &str) -> String {
        format!("{}/{}/{}/_build/results?buildId={}", self.hosts.dev, self.org, enc(project), enc(build))
    }
}

#[async_trait]
impl Provider for AzureDevOps {
    fn capabilities(&self) -> Capabilities {
        Capabilities { platform: "Azure DevOps".into(), complete: true, approve_own: true, approve_draft: true }
    }

    async fn identify(&self) -> ReadResult<Me> {
        Ok(self.identity(None).await?.me)
    }

    async fn discover(&self) -> ReadResult<Vec<FoundProject>> {
        let base = format!("{}/{}/_apis", self.hosts.dev, self.org);
        let projects = self.client.get(&format!("{base}/projects?$top=1000&api-version=7.1")).await?;
        // Repositories are a convenience here; without them, a project can still be added whole.
        let repos = self.client.get(&format!("{base}/git/repositories?api-version=7.1")).await.unwrap_or_default();
        let mut out: Vec<FoundProject> = projects["value"].as_array().into_iter().flatten().map(|p| FoundProject { name: map::text(p, "name"), repositories: vec![] }).collect();
        for r in repos["value"].as_array().into_iter().flatten() {
            if let Some(p) = out.iter_mut().find(|p| p.name == map::text(&r["project"], "name")) {
                p.repositories.push(map::text(r, "name"));
            }
        }
        out.iter_mut().for_each(|p| p.repositories.sort_by_key(|r| r.to_lowercase()));
        out.sort_by_key(|p| p.name.to_lowercase());
        Ok(out)
    }

    async fn watch(&self, sources: &[Source]) -> WatchRead {
        let who = match self.identity(None).await {
            Ok(w) => w,
            Err(e) => {
                let all = |s: &Source| SourceRead { source: s.id.clone(), prs: Err(e.clone()), runs: Err(e.clone()), approvals: Err(e.clone()) };
                return WatchRead { sources: sources.iter().map(all).collect(), warning: None };
            }
        };
        let mut names: Vec<&str> = vec![];
        for s in sources {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&s.project)) {
                names.push(&s.project);
            }
        }
        // Each project is read once, however many sources use it.
        let reads = join_all(names.iter().map(|project| async {
            let (prs, runs, approvals) = join3(self.active_prs(project, &who), self.active_runs(project, &who), self.pending(project, &who, None)).await;
            let approvals = match approvals {
                Ok(mut list) => {
                    // After a failed read the panel still has the last runs. Don't ask a struggling service for more.
                    if let Ok(runs) = &runs {
                        self.created(project, runs, &mut list).await;
                    }
                    Ok(join_all(list.into_iter().map(|a| async {
                        let p = self.place(project, &a).await;
                        Approval { stage: p.stage, environment: p.environment, ..a }
                    }))
                    .await)
                }
                Err(e) => Err(e),
            };
            (prs, runs, approvals)
        }))
        .await;
        if reads.iter().all(|(_, _, a)| a.is_ok()) {
            let ids: HashSet<&str> = reads.iter().filter_map(|(_, _, a)| a.as_ref().ok()).flatten().map(|a| &*a.id).collect();
            self.places.keep(&ids);
            self.created.keep(&reads.iter().filter_map(|(_, _, a)| a.as_ref().ok()).flatten().map(|a| &*a.run_key).collect());
        }
        let mut out = vec![];
        for s in sources {
            let Some(at) = names.iter().position(|n| n.eq_ignore_ascii_case(&s.project)) else { continue };
            let (prs, runs, approvals) = &reads[at];
            let repo_of = |a: &Approval| runs.as_ref().ok().and_then(|r| r.iter().find(|r| r.key == a.run_key)).and_then(|r| r.repo.clone());
            out.push(SourceRead {
                source: s.id.clone(),
                prs: prs.clone().map(|l| l.into_iter().filter(|p| s.wants_repo(&p.repo)).collect()),
                runs: runs.clone().map(|l| l.into_iter().filter(|r| r.repo.as_deref().is_none_or(|n| s.wants_repo(n))).collect()),
                approvals: approvals.clone().map(|l| l.into_iter().filter(|a| a.can_act || repo_of(a).is_none_or(|n| s.wants_repo(&n))).collect()),
            });
        }
        let warning = (!who.groups_known).then(|| "Couldn't read your groups, so requests to your teams may be missing.".to_string());
        WatchRead { sources: out, warning }
    }

    async fn detail(&self, prs: &[Pr], runs: &[Run]) -> DetailRead {
        let keys: HashSet<&str> = prs.iter().map(|p| &*p.key).collect();
        self.work_items.keep(&keys);
        self.checks.keep(&keys);
        self.threads.keep(&keys);
        self.timelines.keep(&runs.iter().map(|r| &*r.key).collect());
        let known = |p: &Pr| self.checks.fresh(&p.key, &p.head_commit).is_some() && self.threads.fresh(&p.key, &p.head_commit).is_some();
        let (_, mut stale): (Vec<&Pr>, Vec<&Pr>) = prs.iter().partition(|p| known(p));
        // Ones never read first, and among those the ones that concern me.
        stale.sort_by_key(|p| (self.checks.old(&p.key, &p.head_commit).is_some(), !(p.asked_directly || p.asked_via_group || p.mine)));
        stale.truncate(DETAILS_PER_PASS);
        let details = join_all(stale.into_iter().map(|p| async { (p.key.clone(), self.pr_detail(p).await) }));
        let stages = join_all(runs.iter().map(|r| async {
            if let Some(s) = self.timelines.fresh(&r.key, "") {
                return Some((r.key.clone(), s));
            }
            match self.timeline(&r.project, &r.id).await {
                Ok(t) => {
                    let s = map::failed_stage(&t);
                    self.timelines.put(&r.key, "", s.clone());
                    Some((r.key.clone(), s))
                }
                // A queued run may have no timeline yet. That is not a failure.
                Err(_) if !r.in_progress => Some((r.key.clone(), None)),
                Err(_) => None,
            }
        }));
        let (details, stages) = futures::future::join(details, stages).await;
        DetailRead { prs: details.into_iter().collect(), stages: stages.into_iter().flatten().collect() }
    }

    async fn prepare(&self, target: &Target) -> Result<Plan, String> {
        // Nothing is sent from here. `execute` checks again with a fresh sign-in.
        self.check(target, None).await.map(|c| c.plan)
    }

    async fn execute(&self, target: &Target, plan: &Plan, comment: &str) -> Outcome {
        self.act(target, plan, comment).await
    }

    fn wait_for(&self) -> Option<Duration> {
        self.client.wait_for()
    }
}

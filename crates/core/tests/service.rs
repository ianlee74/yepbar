//! Polling and actions, with a made-up provider. It also shows a second platform needs no core change.
use async_trait::async_trait;
use serde_json::json;
use std::{
    sync::{atomic::{AtomicUsize, Ordering::SeqCst}, Arc, Mutex},
    time::Duration,
};
use tokio::time::{advance, sleep};
use yepbar_core::{engine::{Confirmed, Event}, log::Log, model::*, provider::*, service::*, settings::*};

#[derive(Default)]
struct Fake {
    watches: AtomicUsize,
    active: AtomicUsize,
    overlapped: AtomicUsize,
    details: AtomicUsize,
    writes: AtomicUsize,
    slow: Mutex<Duration>,
    fail: Mutex<Option<ReadError>>,
    outcome: Mutex<Option<Outcome>>,
    hang: Mutex<bool>,
    mergeable: Mutex<bool>,
    plan: Mutex<Option<Result<Plan, String>>>,
}
#[async_trait]
impl Provider for Fake {
    fn capabilities(&self) -> Capabilities {
        Capabilities { platform: "Made up".into(), complete: true, approve_own: false, approve_draft: false }
    }
    async fn identify(&self) -> ReadResult<Me> {
        Ok(Me { id: "me".into(), name: "Me".into() })
    }
    async fn discover(&self) -> ReadResult<Vec<FoundProject>> {
        Ok(vec![])
    }
    async fn watch(&self, sources: &[Source]) -> WatchRead {
        self.watches.fetch_add(1, SeqCst);
        if self.active.fetch_add(1, SeqCst) > 0 {
            self.overlapped.fetch_add(1, SeqCst);
        }
        let slow = *self.slow.lock().unwrap();
        sleep(slow).await;
        self.active.fetch_sub(1, SeqCst);
        let fail = self.fail.lock().unwrap().clone();
        let pr = Pr { key: "made-up/a1/pr/1".into(), number: "1".into(), asked_directly: true, head_commit: "c".into(), mergeable: *self.mergeable.lock().unwrap(), ..Pr::default() };
        fn or<T>(f: &Option<ReadError>, v: T) -> ReadResult<T> {
            f.clone().map_or(Ok(v), Err)
        }
        WatchRead {
            sources: sources.iter().map(|s| SourceRead { source: s.id.clone(), prs: or(&fail, vec![pr.clone()]), runs: or(&fail, vec![]), approvals: or(&fail, vec![]) }).collect(),
            warning: None,
        }
    }
    async fn detail(&self, _: &[Pr], _: &[Run]) -> DetailRead {
        self.details.fetch_add(1, SeqCst);
        DetailRead::default()
    }
    async fn prepare(&self, _: &Target) -> Result<Plan, String> {
        self.plan.lock().unwrap().clone().unwrap_or(Ok(Plan::default()))
    }
    async fn execute(&self, _: &Target, _: &Plan, _: &str) -> Outcome {
        self.writes.fetch_add(1, SeqCst);
        if *self.hang.lock().unwrap() {
            std::future::pending::<()>().await;
        }
        self.outcome.lock().unwrap().clone().unwrap_or(Outcome::Done)
    }
}
struct Quiet;
impl Host for Quiet {
    fn event(&self, _: Event) {}
    fn changed(&self) {}
}
fn start(fake: &Arc<Fake>) -> Arc<Service> {
    let settings: Settings = serde_json::from_value(json!({
        "accounts": [{ "id": "a1", "provider": "made-up", "organization": "o" }],
        "sources": [{ "id": "s1", "account": "a1", "project": "P" }]
    }))
    .unwrap();
    let fake = fake.clone();
    Service::start(settings, None, Box::new(move |_| fake.clone()), Arc::new(Quiet), Arc::new(Log::off()))
}
async fn go(ms: u64) {
    for _ in 0..(ms / 50) {
        advance(Duration::from_millis(50)).await;
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn passes_never_overlap_and_a_refresh_runs_one_more() {
    let fake = Arc::new(Fake::default());
    *fake.slow.lock().unwrap() = Duration::from_secs(5);
    let s = start(&fake);
    go(1_000).await;
    (0..5).for_each(|_| s.refresh());
    go(20_000).await;
    assert_eq!((fake.watches.load(SeqCst), fake.overlapped.load(SeqCst)), (2, 0));
    go(30_000).await;
    assert_eq!(fake.watches.load(SeqCst), 3);
}

#[tokio::test(start_paused = true)]
async fn a_closed_panel_reads_details_only_for_prs_that_may_complete() {
    let fake = Arc::new(Fake::default());
    let s = start(&fake);
    go(65_000).await;
    assert_eq!((fake.watches.load(SeqCst), fake.details.load(SeqCst)), (3, 0));
    s.set_panel_open(true);
    go(500).await;
    assert_eq!(fake.details.load(SeqCst), 1);
    s.set_panel_open(false);
    *fake.mergeable.lock().unwrap() = true;
    go(35_000).await;
    assert_eq!(fake.details.load(SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn slows_down_when_asked_failing_or_locked() {
    let fake = Arc::new(Fake::default());
    *fake.fail.lock().unwrap() = Some(ReadError::RateLimited(Duration::from_secs(200)));
    let _s = start(&fake);
    go(190_000).await;
    assert_eq!(fake.watches.load(SeqCst), 1);

    let fake = Arc::new(Fake::default());
    *fake.fail.lock().unwrap() = Some(ReadError::Failed("x".into()));
    let _s = start(&fake);
    go(1_000_000).await;
    assert!((5..=7).contains(&fake.watches.load(SeqCst)), "backs off to five minutes: {}", fake.watches.load(SeqCst));

    let fake = Arc::new(Fake::default());
    let s = start(&fake);
    s.set_locked(true);
    go(119_000).await;
    let locked = fake.watches.load(SeqCst);
    s.set_locked(false);
    go(500).await;
    assert!(locked <= 2 && fake.watches.load(SeqCst) == locked + 1);
}

#[tokio::test(start_paused = true)]
async fn a_double_click_writes_once_and_a_timeout_never_retries() {
    let fake = Arc::new(Fake::default());
    *fake.hang.lock().unwrap() = true;
    let s = start(&fake);
    go(500).await;
    s.open_action("made-up/a1/pr/1", Action::ApprovePr).await.unwrap();
    let id = s.snapshot().dialog.unwrap().id;
    assert!(s.confirm(&id, "").await.is_ok() && s.confirm(&id, "").await.is_err());
    assert!(s.open_action("made-up/a1/pr/1", Action::ApprovePr).await.is_err());
    go(100_000).await;
    assert_eq!(fake.writes.load(SeqCst), 1);
    assert!(s.snapshot().prs[0].message.as_ref().unwrap().contains("may have gone through"));
}

#[tokio::test(start_paused = true)]
async fn after_an_action_it_reads_again_soon() {
    let fake = Arc::new(Fake::default());
    let s = start(&fake);
    go(500).await;
    s.open_action("made-up/a1/pr/1", Action::ApprovePr).await.unwrap();
    s.confirm(&s.snapshot().dialog.unwrap().id, "").await.unwrap();
    go(6_000).await;
    assert_eq!(fake.watches.load(SeqCst), 4);
}

#[tokio::test]
async fn an_old_confirmation_is_checked_again_before_anything_is_sent() {
    let fake = Fake::default();
    let mut c = Confirmed {
        account: "a1".into(),
        target: Target { action: Action::CompletePr, project_id: Default::default(), repo_id: Default::default(), id: Default::default(), run_id: Default::default(), rules: Default::default() },
        plan: Plan::default(),
        key: "k".into(),
        hold: "k".into(),
        expired: true,
    };
    let other = Plan { deletes_source: true, ..Plan::default() };
    *fake.plan.lock().unwrap() = Some(Ok(other.clone()));
    assert_eq!(carry_out(&fake, &c, "").await, Outcome::Changed(other));
    *fake.plan.lock().unwrap() = Some(Err("gone".into()));
    assert_eq!(carry_out(&fake, &c, "").await, Outcome::Refused("gone".into()));
    assert_eq!(fake.writes.load(SeqCst), 0);
    *fake.plan.lock().unwrap() = None;
    assert_eq!(carry_out(&fake, &c, "").await, Outcome::Done);
    c.expired = false;
    assert_eq!(carry_out(&fake, &c, "").await, Outcome::Done);
    assert_eq!(fake.writes.load(SeqCst), 2);
}

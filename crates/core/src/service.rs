//! Runs the passes and the actions. One task per account, so a slow one can't hold up another.
use crate::{
    engine::{Confirmed, Engine, Event, Saved, in_words},
    log::Log,
    model::Action,
    now_ms,
    provider::*,
    settings::*,
    view::Snapshot,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::Duration,
};
use tokio::{sync::Notify, task::JoinHandle, time::Instant};

pub const ACTION_TIMEOUT: Duration = Duration::from_secs(40);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
const LOCKED_EVERY: Duration = Duration::from_secs(120);

/// The desktop side: notifications, tray and panel.
pub trait Host: Send + Sync {
    fn event(&self, event: Event);
    /// Something the panel or tray shows may have changed.
    fn changed(&self);
}

pub type Factory = Box<dyn Fn(&Account) -> Arc<dyn Provider> + Send + Sync>;

struct Worker {
    provider: Arc<dyn Provider>,
    wake: Arc<Notify>,
    task: JoinHandle<()>,
}

pub struct Service {
    engine: Mutex<Engine>,
    workers: Mutex<HashMap<String, Worker>>,
    factory: Factory,
    host: Arc<dyn Host>,
    log: Arc<Log>,
    state_file: Option<PathBuf>,
    written: Mutex<Option<Saved>>,
    panel_open: AtomicBool,
    locked: AtomicBool,
    last_reminder: Mutex<Instant>,
}

impl Service {
    /// Must be called inside a Tokio runtime.
    pub fn start(settings: Settings, state_file: Option<PathBuf>, factory: Factory, host: Arc<dyn Host>, log: Arc<Log>) -> Arc<Self> {
        let saved = state_file.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let me = Arc::new(Self {
            engine: Mutex::new(Engine::new(settings.clone(), saved)),
            workers: Mutex::default(),
            factory,
            host,
            log,
            state_file,
            written: Mutex::default(),
            panel_open: false.into(),
            locked: false.into(),
            last_reminder: Mutex::new(Instant::now()),
        });
        me.clone().update_settings(settings, &[]);
        let weak = Arc::downgrade(&me);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let Some(me) = weak.upgrade() else { return };
                me.tick();
            }
        });
        me
    }

    pub fn engine(&self) -> MutexGuard<'_, Engine> {
        self.engine.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self) -> Snapshot {
        self.engine().snapshot(now_ms())
    }

    fn save(&self) {
        let Some(path) = &self.state_file else { return };
        let mut written = self.written.lock().unwrap_or_else(|e| e.into_inner());
        let saved = self.engine().saved.clone();
        if written.as_ref() != Some(&saved) {
            match write_json(path, &saved) {
                Ok(()) => *written = Some(saved),
                Err(e) => self.log.line(&format!("state not saved: {}", e.kind())),
            }
        }
    }

    fn publish(&self, events: Vec<Event>) {
        self.save();
        events.into_iter().for_each(|e| self.host.event(e));
        self.host.changed();
    }

    fn tick(&self) {
        if self.engine().tick(now_ms()) {
            self.publish(vec![]);
        }
        // This runs every second, so count only when there is a reminder to give.
        let (minutes, paused, (prs, approvals)) = {
            let e = self.engine();
            let (minutes, paused) = (e.settings.app.reminder_minutes, e.saved.paused_until.is_some());
            (minutes, paused, if minutes == 0 || paused { (0, 0) } else { e.counts() })
        };
        let mut last = self.last_reminder.lock().unwrap_or_else(|e| e.into_inner());
        if minutes == 0 || paused || prs + approvals == 0 {
            *last = Instant::now();
        } else if last.elapsed() >= Duration::from_secs(minutes * 60) {
            *last = Instant::now();
            drop(last);
            self.host.event(Event::Summary(format!("Reminder: {} still waiting on you", in_words(prs, approvals))));
        }
    }

    /// `renewed` lists accounts whose secret changed, so they start again even if their settings didn't.
    pub fn update_settings(self: Arc<Self>, settings: Settings, renewed: &[String]) {
        let old = self.engine().settings.clone();
        let mut workers = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        workers.retain(|id, w| {
            let keep = !renewed.contains(id) && settings.accounts.iter().any(|a| a.id == *id && old.accounts.contains(a));
            if !keep {
                w.task.abort();
                self.engine().reset_account(id);
            }
            keep
        });
        let events = self.engine().set_settings(settings.clone());
        for account in &settings.accounts {
            if let Some(w) = workers.get(&account.id) {
                w.wake.notify_one();
                continue;
            }
            let provider = (self.factory)(account);
            self.engine().set_capabilities(&account.id, provider.capabilities());
            let wake = Arc::new(Notify::new());
            let task = tokio::spawn(run(Arc::downgrade(&self), account.id.clone(), provider.clone(), wake.clone()));
            workers.insert(account.id.clone(), Worker { provider, wake, task });
        }
        drop(workers);
        self.publish(events);
    }

    pub fn refresh(&self) {
        self.workers.lock().unwrap_or_else(|e| e.into_inner()).values().for_each(|w| w.wake.notify_one());
    }

    pub fn set_panel_open(&self, open: bool) {
        if !self.panel_open.swap(open, Ordering::SeqCst) && open {
            // Nothing was sent to the panel while it was closed.
            self.host.changed();
            self.refresh();
        }
    }

    pub fn is_panel_open(&self) -> bool {
        self.panel_open.load(Ordering::SeqCst)
    }

    pub fn set_locked(&self, locked: bool) {
        if self.locked.swap(locked, Ordering::SeqCst) && !locked {
            self.refresh();
        }
    }

    pub fn pause_until(&self, until: Option<i64>) {
        self.engine().saved.paused_until = until;
        self.publish(vec![]);
    }

    fn provider(&self, account: &str) -> Option<Arc<dyn Provider>> {
        self.workers.lock().unwrap_or_else(|e| e.into_inner()).get(account).map(|w| w.provider.clone())
    }

    /// Opens the confirm dialog, then fills it from a fresh check. Never writes.
    pub async fn open_action(&self, key: &str, action: Action) -> Result<(), String> {
        let (account, target) = self.engine().open_dialog(key, action, now_ms())?;
        self.host.changed();
        let provider = self.provider(&account).ok_or("That account was removed.")?;
        let from = Instant::now();
        let result = tokio::time::timeout(ACTION_TIMEOUT, provider.prepare(&target)).await.unwrap_or_else(|_| Err("The check took too long. Nothing was sent.".into()));
        self.log.line(&format!("check {action:?} {} {}ms", if result.is_ok() { "ok" } else { "refused" }, from.elapsed().as_millis()));
        self.engine().dialog_ready(key, action, result, false, now_ms());
        self.host.changed();
        Ok(())
    }

    pub fn cancel_action(&self) {
        self.engine().cancel_dialog();
        self.host.changed();
    }

    /// The only way to a write. `id` works once.
    pub async fn confirm(self: &Arc<Self>, id: &str, comment: &str) -> Result<(), String> {
        let (c, comment) = self.engine().confirm(id, comment, now_ms())?;
        let Some(provider) = self.provider(&c.account) else {
            self.engine().finish(&c, Outcome::Refused("That account was removed.".into()), now_ms());
            return Ok(());
        };
        // On disk before anything is sent, so a crash can't lose it.
        self.publish(vec![]);
        let me = self.clone();
        // Its own task: closing the panel must not cut a write short.
        tokio::spawn(async move {
            let work = carry_out(&*provider, &c, &comment);
            let outcome = tokio::time::timeout(ACTION_TIMEOUT, work).await.unwrap_or_else(|_| Outcome::Unknown("it took too long".into()));
            me.log.line(&format!("action {:?} item {} -> {}", c.target.action, c.target.id, outcome_name(&outcome)));
            me.engine().finish(&c, outcome, now_ms());
            me.publish(vec![]);
            for wait in [0, 1_500, 3_500] {
                tokio::time::sleep(Duration::from_millis(wait)).await;
                if let Some(w) = me.workers.lock().unwrap_or_else(|e| e.into_inner()).get(&c.account) {
                    w.wake.notify_one();
                }
            }
        });
        Ok(())
    }
}

fn outcome_name(o: &Outcome) -> &'static str {
    match o {
        Outcome::Done => "done",
        Outcome::Queued => "queued",
        Outcome::Changed(_) => "changed",
        Outcome::Refused(_) => "refused",
        Outcome::Unknown(_) => "unknown",
    }
}

async fn run(service: std::sync::Weak<Service>, account: String, provider: Arc<dyn Provider>, wake: Arc<Notify>) {
    let mut failures = 0u32;
    loop {
        let delay = {
            let Some(me) = service.upgrade() else { return };
            let (failed, asked) = me.pass(&account, &*provider).await;
            failures = if failed { (failures + 1).min(8) } else { 0 };
            let every = Duration::from_secs(me.engine().settings.app.poll_seconds.max(15));
            let mut delay = (every * 2u32.pow(failures)).min(MAX_BACKOFF.max(every));
            if me.locked.load(Ordering::SeqCst) {
                delay = delay.max(LOCKED_EVERY);
            }
            delay.max(asked)
        };
        // `notify_one` keeps one permit, so a refresh asked for during a pass runs exactly one more.
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = wake.notified() => {}
        }
    }
}

impl Service {
    /// One pass. Returns whether everything failed, and how long the platform asked us to wait.
    async fn pass(&self, account: &str, provider: &dyn Provider) -> (bool, Duration) {
        let sources: Vec<Source> = self.engine().settings.sources.iter().filter(|s| s.account == account).cloned().collect();
        if sources.is_empty() {
            return (false, Duration::ZERO);
        }
        self.engine().set_refreshing(account, true);
        self.host.changed();
        let read = provider.watch(&sources).await;
        let (mut failed, mut asked) = (true, Duration::ZERO);
        for s in &read.sources {
            for e in [s.prs.as_ref().err(), s.runs.as_ref().err(), s.approvals.as_ref().err()] {
                match e {
                    None => failed = false,
                    Some(ReadError::RateLimited(d)) => asked = asked.max(*d),
                    Some(_) => {}
                }
            }
        }
        let events = self.engine().apply_watch(account, read, now_ms());
        self.publish(events);

        let open = self.panel_open.load(Ordering::SeqCst);
        let (prs, runs) = if open { self.engine().items(account) } else { self.engine().background_items(account) };
        if !failed && (open || !prs.is_empty() || !runs.is_empty()) && !self.engine().is_signed_out(account) {
            let detail = provider.detail(&prs, &runs).await;
            let events = self.engine().apply_detail(account, detail, now_ms());
            self.publish(events);
        }
        self.engine().set_refreshing(account, false);
        self.host.changed();
        (failed, asked.max(provider.wait_for().unwrap_or_default()))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.workers.get_mut().unwrap_or_else(|e| e.into_inner()).values().for_each(|w| w.task.abort());
    }
}

/// Sends one write. A confirmation that sat too long is checked again first, and asked again if the result changed.
pub async fn carry_out(provider: &dyn Provider, c: &Confirmed, comment: &str) -> Outcome {
    if c.expired {
        match provider.prepare(&c.target).await {
            Ok(plan) if plan == c.plan => {}
            Ok(plan) => return Outcome::Changed(plan),
            Err(e) => return Outcome::Refused(e),
        }
    }
    provider.execute(&c.target, &c.plan, comment).await
}

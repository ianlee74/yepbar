//! The app's memory: last good lists, waiting episodes, holds and the open dialog.
//! It does no reading or writing of its own, so every rule here can be tested directly.
use crate::{model::*, provider::*, rules, settings::*, view::*};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const HOLD_MS: i64 = 120_000;
pub const CONFIRM_MS: i64 = 120_000;
pub const GROUP_OVER: usize = 3;
pub const MAX_COMMENT: usize = 1_000;

/// Kept on disk between runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Saved {
    /// Items already notified, with the list each came from.
    pub waiting: BTreeMap<String, String>,
    /// The source commit when I gave a negative vote.
    pub reviewed_at: BTreeMap<Key, String>,
    pub holds: BTreeMap<String, Hold>,
    /// Accounts whose first summary was shown.
    pub introduced: BTreeSet<String>,
    pub told_signed_out: BTreeSet<String>,
    pub paused_until: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hold {
    pub item: Key,
    pub account: String,
    pub source: String,
    pub action: Action,
    pub since: i64,
    /// No clear answer came back.
    pub unknown: bool,
    /// Two minutes passed; the button works again but carries a warning.
    pub released: bool,
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Pr,
    Approval,
    Ready,
    StageFailed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// The episode's key. Same as the item's key for PRs and approvals.
    pub key: String,
    pub item: Key,
    pub kind: NoticeKind,
    pub title: String,
    pub lines: Vec<String>,
    pub platform: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Notices(Vec<Notice>),
    /// One notification that stands for several items.
    Summary(String),
    Withdraw(Vec<String>),
    SignedOut { account: String, text: String },
}

#[derive(Debug)]
struct List<T> {
    items: Vec<T>,
    error: Option<String>,
    loaded: bool,
}
impl<T> Default for List<T> {
    fn default() -> Self {
        Self { items: vec![], error: None, loaded: false }
    }
}
impl<T> List<T> {
    fn good(&self) -> bool {
        self.loaded && self.error.is_none()
    }
    fn take(&mut self, read: ReadResult<Vec<T>>) {
        match read {
            Ok(items) => *self = Self { items, error: None, loaded: true },
            Err(e) => self.error = Some(e.text()),
        }
    }
}

#[derive(Debug, Default)]
struct Lists {
    prs: List<Pr>,
    runs: List<Run>,
    approvals: List<Approval>,
}

#[derive(Debug, Default)]
struct AccountState {
    capabilities: Capabilities,
    lists: HashMap<String, Lists>,
    details: HashMap<Key, PrDetail>,
    stages: HashMap<Key, Option<String>>,
    signed_out: Option<String>,
    warning: Option<String>,
    updated_at: Option<i64>,
    refreshing: bool,
}

struct Open {
    dialog: Dialog,
    account: String,
    target: Target,
    at: i64,
}

/// A confirmed action, ready to run.
#[derive(Clone, Debug)]
pub struct Confirmed {
    pub account: String,
    pub target: Target,
    pub plan: Plan,
    pub key: Key,
    pub hold: String,
    pub expired: bool,
}

#[derive(Default)]
pub struct Engine {
    pub settings: Settings,
    pub saved: Saved,
    accounts: HashMap<String, AccountState>,
    errors: HashMap<String, String>,
    open: Option<Open>,
}

fn list_id(source: &str, kind: &str) -> String {
    format!("{source}|{kind}")
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "2 PRs and 1 approval", leaving out what is zero.
pub fn in_words(prs: usize, approvals: usize) -> String {
    let (p, a) = (count(prs, "PR", "PRs"), count(approvals, "approval", "approvals"));
    match (prs, approvals) {
        (0, 0) => "Nothing".into(),
        (_, 0) => p,
        (0, _) => a,
        _ => format!("{p} and {a}"),
    }
}

impl Engine {
    pub fn new(settings: Settings, mut saved: Saved) -> Self {
        // The app may have closed before an answer came, so none of these can be trusted to have failed.
        for h in saved.holds.values_mut() {
            h.unknown = true;
            h.note.get_or_insert_with(|| "Yepbar closed before this finished. It may have gone through.".into());
        }
        Self { settings, saved, ..Self::default() }
    }

    pub fn set_capabilities(&mut self, account: &str, capabilities: Capabilities) {
        self.accounts.entry(account.into()).or_default().capabilities = capabilities;
    }

    /// Replaces the settings and forgets whatever belonged to removed accounts and sources.
    pub fn set_settings(&mut self, settings: Settings) -> Vec<Event> {
        self.settings = settings;
        let accounts: HashSet<&str> = self.settings.accounts.iter().map(|a| &*a.id).collect();
        let sources: HashSet<&str> = self.settings.sources.iter().map(|s| &*s.id).collect();
        let account_of = |key: &str| key.split(':').next_back().unwrap_or(key).split('/').nth(1).unwrap_or("").to_string();
        self.accounts.retain(|id, _| accounts.contains(&**id));
        for a in self.accounts.values_mut() {
            a.lists.retain(|id, _| sources.contains(&**id));
        }
        let gone: Vec<String> = self
            .saved
            .waiting
            .iter()
            .filter(|(_, list)| !sources.contains(list.split('|').next().unwrap_or("")))
            .map(|(k, _)| k.clone())
            .collect();
        self.saved.waiting.retain(|k, _| !gone.contains(k));
        self.saved.reviewed_at.retain(|k, _| accounts.contains(&*account_of(k)));
        self.saved.holds.retain(|_, h| accounts.contains(&*h.account));
        self.saved.introduced.retain(|a| accounts.contains(&**a));
        self.saved.told_signed_out.retain(|a| accounts.contains(&**a));
        self.errors.retain(|k, _| accounts.contains(&*account_of(k)));
        if self.open.as_ref().is_some_and(|o| !accounts.contains(&*o.account)) {
            self.open = None;
        }
        if gone.is_empty() { vec![] } else { vec![Event::Withdraw(gone)] }
    }

    /// Forgets what was read for an account whose sign-in or organization changed.
    pub fn reset_account(&mut self, account: &str) {
        self.accounts.remove(account);
    }

    fn sources_of<'a>(&'a self, account: &'a str) -> impl Iterator<Item = &'a Source> {
        self.settings.sources.iter().filter(move |s| s.account == account)
    }

    pub fn set_refreshing(&mut self, account: &str, on: bool) {
        self.accounts.entry(account.into()).or_default().refreshing = on;
    }

    pub fn is_signed_out(&self, account: &str) -> bool {
        self.accounts.get(account).is_some_and(|a| a.signed_out.is_some())
    }

    /// Everything known for an account, for the detail pass.
    pub fn items(&self, account: &str) -> (Vec<Pr>, Vec<Run>) {
        let Some(state) = self.accounts.get(account) else { return Default::default() };
        let (mut prs, mut runs, mut seen) = (vec![], vec![], HashSet::new());
        for s in self.sources_of(account) {
            let Some(l) = state.lists.get(&s.id) else { continue };
            prs.extend(l.prs.items.iter().filter(|p| seen.insert(&p.key)).cloned());
            runs.extend(l.runs.items.iter().filter(|r| seen.insert(&r.key)).cloned());
        }
        (prs, runs)
    }

    /// What needs details even while the panel is closed: PRs I may be able to complete, for the count, and the optional notifications.
    pub fn background_items(&self, account: &str) -> (Vec<Pr>, Vec<Run>) {
        let (ready, stages) = self.sources_of(account).map(|s| self.settings.rules_for(s)).fold((false, false), |(p, r), x| (p || x.notify_ready, r || x.notify_stage_failed));
        let completes = self.accounts.get(account).is_some_and(|a| a.capabilities.complete) && self.settings.accounts.iter().any(|a| a.id == account && !a.read_only);
        let (mut prs, mut runs) = self.items(account);
        prs.retain(|p| ready && p.mine || completes && rules::may_complete(p));
        runs.retain(|r| stages && r.requested_by_me);
        (prs, runs)
    }

    pub fn apply_watch(&mut self, account: &str, read: WatchRead, now: i64) -> Vec<Event> {
        let known: HashSet<String> = self.sources_of(account).map(|s| s.id.clone()).collect();
        let state = self.accounts.entry(account.into()).or_default();
        state.warning = read.warning;
        let (mut signed_out, mut any_good) = (None, false);
        for s in read.sources {
            if !known.contains(&s.source) {
                continue; // Removed while the read was under way.
            }
            for e in [s.prs.as_ref().err(), s.runs.as_ref().err(), s.approvals.as_ref().err()].into_iter().flatten() {
                if let ReadError::SignedOut(t) = e {
                    signed_out = Some(t.clone());
                }
            }
            any_good |= s.prs.is_ok() || s.runs.is_ok() || s.approvals.is_ok();
            let l = state.lists.entry(s.source).or_default();
            l.prs.take(s.prs);
            l.runs.take(s.runs);
            l.approvals.take(s.approvals);
        }
        if any_good {
            state.updated_at = Some(now);
        }
        state.signed_out = signed_out.clone();
        if let Some(text) = signed_out {
            let first = self.saved.told_signed_out.insert(account.into());
            return if first && self.settings.app.notify_sign_in {
                vec![Event::SignedOut { account: self.account_name(account), text }]
            } else {
                vec![]
            };
        }
        if any_good {
            self.saved.told_signed_out.remove(account);
        }
        let prs: HashSet<Key> = state.lists.values().flat_map(|l| l.prs.items.iter().map(|p| p.key.clone())).collect();
        let runs: HashSet<Key> = state.lists.values().flat_map(|l| l.runs.items.iter().map(|r| r.key.clone()).chain(l.approvals.items.iter().map(|a| a.run_key.clone()))).collect();
        state.details.retain(|k, _| prs.contains(k));
        state.stages.retain(|k, _| runs.contains(k));
        self.track_negative_votes(account);
        self.settle_holds(account);
        self.episodes(account, now)
    }

    pub fn apply_detail(&mut self, account: &str, read: DetailRead, now: i64) -> Vec<Event> {
        let state = self.accounts.entry(account.into()).or_default();
        state.details.extend(read.prs);
        state.stages.extend(read.stages);
        if state.signed_out.is_some() { vec![] } else { self.episodes(account, now) }
    }

    fn track_negative_votes(&mut self, account: &str) {
        let Some(state) = self.accounts.get(account) else { return };
        let prefix = |k: &str| k.split('/').nth(1) == Some(account);
        let lists: Vec<&Lists> = state.lists.values().collect();
        let mut present = HashSet::new();
        for p in lists.iter().flat_map(|l| &l.prs.items) {
            present.insert(p.key.clone());
            if p.my_review.negative() {
                self.saved.reviewed_at.entry(p.key.clone()).or_insert_with(|| p.head_commit.clone());
            } else {
                self.saved.reviewed_at.remove(&p.key);
            }
        }
        if !lists.is_empty() && lists.iter().all(|l| l.prs.good()) {
            self.saved.reviewed_at.retain(|k, _| !prefix(k) || present.contains(k));
        }
    }

    fn new_commits(&self, pr: &Pr) -> bool {
        self.saved.reviewed_at.get(&pr.key).is_some_and(|c| *c != pr.head_commit)
    }

    /// A detail only counts for the commit it was read for.
    fn detail<'a>(state: &'a AccountState, pr: &Pr) -> Option<&'a PrDetail> {
        state.details.get(&pr.key).filter(|d| d.head_commit == pr.head_commit)
    }

    /// Ends holds that a good read shows are finished.
    fn settle_holds(&mut self, account: &str) {
        let Some(state) = self.accounts.get(account) else { return };
        let mut done = vec![];
        for (key, h) in self.saved.holds.iter().filter(|(_, h)| h.account == account) {
            let Some(l) = state.lists.get(&h.source) else {
                done.push((key.clone(), h.item.clone()));
                continue;
            };
            let finished = match h.action {
                Action::ApprovePr => l.prs.good() && l.prs.items.iter().find(|p| p.key == h.item).is_none_or(|p| p.my_review == MyReview::Approved),
                Action::CompletePr => l.prs.good() && !l.prs.items.iter().any(|p| p.key == h.item),
                Action::ApproveGate | Action::RejectGate => l.approvals.good() && !l.approvals.items.iter().any(|a| a.key == h.item),
            };
            if finished {
                done.push((key.clone(), h.item.clone()));
            }
        }
        for (key, _) in done {
            self.saved.holds.remove(&key);
            self.errors.remove(&key);
        }
    }

    /// Releases holds that have waited too long. Returns whether anything changed.
    pub fn tick(&mut self, now: i64) -> bool {
        let mut changed = false;
        for h in self.saved.holds.values_mut().filter(|h| !h.released && now - h.since >= HOLD_MS) {
            let platform = self.accounts.get(&h.account).map_or("The platform", |a| match &*a.capabilities.platform {
                "" => "The platform",
                p => p,
            });
            let what = if matches!(h.action, Action::ApprovePr | Action::CompletePr) { "PR" } else { "gate" };
            h.note = Some(format!("{platform} hasn't shown this yet. Check the {what} there before pressing again."));
            h.released = true;
            changed = true;
        }
        if self.saved.paused_until.is_some_and(|t| now >= t) {
            self.saved.paused_until = None;
            changed = true;
        }
        changed
    }

    fn episodes(&mut self, account: &str, now: i64) -> Vec<Event> {
        let Some(state) = self.accounts.get(account) else { return vec![] };
        let platform = &state.capabilities.platform;
        // Still waiting as far as anyone knows, including lists that went stale.
        let mut still: HashSet<String> = HashSet::new();
        let mut found: Vec<(String, bool, Notice)> = vec![];
        for s in self.sources_of(account) {
            let (Some(l), rules) = (state.lists.get(&s.id), self.settings.rules_for(s)) else { continue };
            for p in &l.prs.items {
                let line = format!("{} → {}", p.author, p.target_branch);
                let notice = |key: String, kind, title| Notice { key, item: p.key.clone(), kind, title, lines: vec![p.title.clone(), line.clone()], platform: platform.clone() };
                if rules::waiting(p, &rules, self.new_commits(p)) {
                    still.insert(p.key.clone());
                    if l.prs.good() {
                        found.push((list_id(&s.id, "prs"), rules.notify_pr, notice(p.key.clone(), NoticeKind::Pr, format!("PR waiting: {} #{}", p.repo, p.number))));
                    }
                }
                let ready = format!("ready:{}", p.key);
                if p.mine && rules.notify_ready {
                    let detail = Self::detail(state, p);
                    if rules::can_complete(p, detail) {
                        still.insert(ready.clone());
                        if l.prs.good() {
                            found.push((list_id(&s.id, "prs"), true, notice(ready, NoticeKind::Ready, format!("Ready to complete: {} #{}", p.repo, p.number))));
                        }
                    } else if detail.and_then(|d| d.checks.as_ref()).is_none() {
                        still.insert(ready);
                    }
                }
            }
            for a in l.approvals.items.iter().filter(|a| a.can_act) {
                still.insert(a.key.clone());
                if l.approvals.good() {
                    let stage = a.stage.as_ref().map(|s| format!(" ({s})")).unwrap_or_default();
                    let n = Notice {
                        key: a.key.clone(),
                        item: a.key.clone(),
                        kind: NoticeKind::Approval,
                        title: format!("Approval waiting: {}", a.environment.as_deref().unwrap_or("environment unknown")),
                        lines: vec![format!("{} #{}{stage}", a.pipeline, a.run_number)],
                        platform: platform.clone(),
                    };
                    found.push((list_id(&s.id, "approvals"), rules.notify_approval, n));
                }
            }
            for r in l.runs.items.iter().filter(|r| r.requested_by_me && rules.notify_stage_failed) {
                let key = format!("stage:{}", r.key);
                match state.stages.get(&r.key) {
                    Some(Some(stage)) => {
                        still.insert(key.clone());
                        if l.runs.good() {
                            let n = Notice { key, item: r.key.clone(), kind: NoticeKind::StageFailed, title: format!("Stage failed: {stage}"), lines: vec![format!("{} #{}", r.pipeline, r.number)], platform: platform.clone() };
                            found.push((list_id(&s.id, "runs"), true, n));
                        }
                    }
                    Some(None) => {}
                    None => {
                        still.insert(key);
                    }
                }
            }
        }
        let good: HashSet<String> = state
            .lists
            .iter()
            .flat_map(|(s, l)| [("prs", l.prs.good()), ("runs", l.runs.good()), ("approvals", l.approvals.good())].map(|(k, g)| (list_id(s, k), g)))
            .filter_map(|(id, g)| g.then_some(id))
            .collect();
        let gone: Vec<String> = self.saved.waiting.iter().filter(|(k, list)| good.contains(*list) && !still.contains(*k)).map(|(k, _)| k.clone()).collect();
        self.saved.waiting.retain(|k, _| !gone.contains(k));

        let mut fresh = vec![];
        for (list, tell, notice) in found {
            if self.saved.waiting.insert(notice.key.clone(), list).is_none() && tell {
                fresh.push(notice);
            }
        }
        let mut events = vec![];
        if !gone.is_empty() {
            events.push(Event::Withdraw(gone));
        }
        // The first good look at an account gives one summary, not a burst.
        let first = !good.is_empty() && self.saved.introduced.insert(account.into());
        let paused = self.saved.paused_until.is_some_and(|t| now < t);
        if !paused && !fresh.is_empty() {
            let of = |k| fresh.iter().filter(|n| n.kind == k).count();
            let (prs, approvals) = (of(NoticeKind::Pr), of(NoticeKind::Approval));
            let only_waiting = prs + approvals == fresh.len();
            events.push(if first && fresh.len() > 1 || fresh.len() > GROUP_OVER {
                let verb = if fresh.len() == 1 { "is" } else { "are" };
                Event::Summary(match only_waiting {
                    true if first => format!("{} {verb} waiting on you", in_words(prs, approvals)),
                    true => format!("{} started waiting on you", in_words(prs, approvals)),
                    false => format!("{} new things need a look", fresh.len()),
                })
            } else {
                Event::Notices(fresh)
            });
        }
        events
    }

    fn account_name(&self, id: &str) -> String {
        self.settings.accounts.iter().find(|a| a.id == id).map_or_else(|| id.into(), |a| if a.name.is_empty() { a.organization.clone() } else { a.name.clone() })
    }

    // ---- actions

    fn find<'a>(&'a self, key: &str) -> Option<(&'a Account, &'a Source, &'a AccountState, Item<'a>)> {
        for s in &self.settings.sources {
            let Some(account) = self.settings.accounts.iter().find(|a| a.id == s.account) else { continue };
            let Some(state) = self.accounts.get(&s.account) else { continue };
            let Some(l) = state.lists.get(&s.id) else { continue };
            if let Some(p) = l.prs.items.iter().find(|p| p.key == key) {
                return Some((account, s, state, Item::Pr(p)));
            }
            if let Some(a) = l.approvals.items.iter().find(|a| a.key == key) {
                return Some((account, s, state, Item::Approval(a)));
            }
        }
        None
    }

    pub fn url_of(&self, key: &str) -> Option<String> {
        if let Some((_, _, _, item)) = self.find(key) {
            return Some(match item {
                Item::Pr(p) => p.url.clone(),
                Item::Approval(a) => a.run_url.clone(),
            });
        }
        self.accounts.values().flat_map(|a| a.lists.values()).flat_map(|l| &l.runs.items).find(|r| r.key == key).map(|r| r.url.clone())
    }

    /// Every address the panel may open: only those the provider built.
    pub fn knows_url(&self, url: &str) -> bool {
        let s = self.snapshot(0);
        s.prs.iter().any(|p| p.url == url || p.work_item_url.as_deref() == Some(url) || p.issues.iter().any(|i| i.url.as_deref() == Some(url))) || s.runs.iter().any(|r| r.url == url)
    }

    /// Opens the dialog in its "checking" state and says what to check. The row is only used to find the item.
    pub fn open_dialog(&mut self, key: &str, action: Action, now: i64) -> Result<(String, Target), String> {
        let (account, source, state, item) = self.find(key).ok_or("That is not waiting any more.")?;
        if account.read_only {
            return Err("This account is read-only.".into());
        }
        if let Some(t) = &state.signed_out {
            return Err(t.clone());
        }
        let hold = action.hold_key(key);
        if self.saved.holds.get(&hold).is_some_and(|h| !h.released) {
            return Err("That is already under way.".into());
        }
        let rules = self.settings.rules_for(source);
        let (question, subtitle, instructions, comment, target, branch) = match (&item, action) {
            (Item::Pr(p), Action::ApprovePr | Action::CompletePr) => (
                match action {
                    Action::ApprovePr => format!("Approve {} #{}?", p.repo, p.number),
                    _ => format!("Complete {} #{} into {} now?", p.repo, p.number, p.target_branch),
                },
                p.title.clone(),
                String::new(),
                Comment::None,
                Target { action, project_id: p.project_id.clone(), repo_id: p.repo_id.clone(), id: p.number.clone(), run_id: String::new(), rules },
                p.source_branch.clone(),
            ),
            (Item::Approval(a), Action::ApproveGate | Action::RejectGate) => {
                let stage = a.stage.as_ref().map(|s| format!(" ({s})")).unwrap_or_default();
                let environment = a.environment.as_deref().unwrap_or("environment unknown");
                (
                    format!("{} {} #{} for {environment}{stage}?", action.label(), a.pipeline, a.run_number),
                    String::new(),
                    a.instructions.clone(),
                    if action == Action::RejectGate { Comment::Required } else { Comment::Optional },
                    Target { action, project_id: a.project_id.clone(), repo_id: String::new(), id: a.id.clone(), run_id: a.run_id.clone(), rules },
                    String::new(),
                )
            }
            _ => return Err("That action doesn't apply here.".into()),
        };
        let account = account.id.clone();
        self.errors.remove(&hold);
        let dialog = Dialog { id: String::new(), key: key.into(), action, question, subtitle, instructions, comment, plan: None, target: branch, checking: true, changed: false, error: None };
        self.open = Some(Open { dialog, account: account.clone(), target: target.clone(), at: now });
        Ok((account, target))
    }

    /// The result of the check. Ignored if the user has moved on to another dialog.
    pub fn dialog_ready(&mut self, key: &str, action: Action, result: Result<Plan, String>, changed: bool, now: i64) {
        let Some(o) = self.open.as_mut().filter(|o| o.dialog.key == key && o.dialog.action == action) else { return };
        o.dialog.checking = false;
        o.at = now;
        match result {
            Ok(plan) => {
                o.dialog.id = uuid::Uuid::new_v4().to_string();
                o.dialog.plan = Some(plan);
                o.dialog.changed = changed;
                o.dialog.error = None;
            }
            Err(e) => {
                o.dialog.id.clear();
                o.dialog.error = Some(cut(&e));
            }
        }
    }

    pub fn has_dialog(&self) -> bool {
        self.open.is_some()
    }

    pub fn cancel_dialog(&mut self) {
        self.open = None;
    }

    /// Uses up the confirmation and starts the hold. After this, exactly one write may follow.
    pub fn confirm(&mut self, id: &str, comment: &str, now: i64) -> Result<(Confirmed, String), String> {
        let comment = comment.trim();
        let o = self.open.as_ref().filter(|o| !id.is_empty() && o.dialog.id == id).ok_or("That confirmation is no longer valid.")?;
        if o.dialog.comment == Comment::Required && comment.is_empty() {
            return Err("A reason is required to reject.".into());
        }
        if comment.chars().count() > MAX_COMMENT {
            return Err(format!("Keep it to {MAX_COMMENT} characters."));
        }
        let hold = o.dialog.action.hold_key(&o.dialog.key);
        if self.saved.holds.get(&hold).is_some_and(|h| !h.released) {
            return Err("That is already under way.".into());
        }
        let source = self.find(&o.dialog.key).map(|(_, s, _, _)| s.id.clone()).ok_or("That is not waiting any more.")?;
        let o = self.open.take().expect("checked above");
        let c = Confirmed {
            account: o.account.clone(),
            target: o.target,
            plan: o.dialog.plan.unwrap_or_default(),
            key: o.dialog.key.clone(),
            hold: hold.clone(),
            expired: now - o.at >= CONFIRM_MS,
        };
        self.errors.remove(&hold);
        self.saved.holds.insert(hold, Hold { item: o.dialog.key, account: o.account, source, action: o.dialog.action, since: now, unknown: false, released: false, note: None });
        Ok((c, if o.dialog.comment == Comment::None { String::new() } else { comment.to_string() }))
    }

    /// Records what came back from the platform.
    pub fn finish(&mut self, c: &Confirmed, outcome: Outcome, now: i64) {
        match outcome {
            Outcome::Done => {}
            Outcome::Queued => {
                if let Some(h) = self.saved.holds.get_mut(&c.hold) {
                    h.note = Some("Queued. It will complete when its turn comes.".into());
                }
            }
            Outcome::Refused(why) => {
                self.saved.holds.remove(&c.hold);
                self.errors.insert(c.hold.clone(), cut(&why));
            }
            Outcome::Unknown(why) => {
                if let Some(h) = self.saved.holds.get_mut(&c.hold) {
                    h.unknown = true;
                    h.note = Some(format!("No clear answer ({}). It may have gone through.", cut(&why)));
                }
            }
            Outcome::Changed(plan) => {
                self.saved.holds.remove(&c.hold);
                let busy = self.open.is_some();
                if busy || self.open_dialog(&c.key, c.target.action, now).is_err() {
                    self.errors.insert(c.hold.clone(), "The result would have been different, so nothing was sent. Try again.".into());
                } else {
                    self.dialog_ready(&c.key, c.target.action, Ok(plan), true, now);
                }
            }
        }
    }

    // ---- the panel

    pub fn counts(&self) -> (usize, usize) {
        let s = self.snapshot(0);
        (s.waiting_prs, s.waiting_approvals)
    }

    /// Whether any account works, is signed out, or can't be reached.
    pub fn health(&self) -> Health {
        let mut all = self.accounts.iter().filter(|(id, _)| self.settings.accounts.iter().any(|a| a.id == **id)).map(|(_, a)| a).filter(|a| a.signed_out.is_some() || !a.lists.is_empty()).peekable();
        if all.peek().is_none() {
            return Health { trouble: false, working: true, signed_out: false };
        }
        let (mut trouble, mut working, mut signed_out) = (false, false, false);
        for a in all {
            let failing = a.lists.values().all(|l| l.prs.error.is_some() && l.runs.error.is_some() && l.approvals.error.is_some());
            signed_out |= a.signed_out.is_some();
            trouble |= a.signed_out.is_some() || failing;
            working |= a.signed_out.is_none() && !failing;
        }
        Health { trouble, working, signed_out }
    }

    fn button(&self, key: &str, action: Action, off: Option<String>) -> Button {
        let hold = self.saved.holds.get(&action.hold_key(key)).filter(|h| !h.released);
        let mine = hold.is_some_and(|h| h.action == action);
        Button {
            action,
            label: if mine { action.busy().into() } else { action.label().into() },
            off: hold.map(|h| h.note.clone().unwrap_or_else(|| "Waiting for the platform to show it.".into())).or(off),
            busy: mine,
        }
    }

    fn message(&self, key: &str, actions: &[Action]) -> Option<String> {
        actions.iter().map(|a| a.hold_key(key)).find_map(|h| self.errors.get(&h).cloned().or_else(|| self.saved.holds.get(&h).and_then(|h| h.note.clone())))
    }

    pub fn snapshot(&self, _now: i64) -> Snapshot {
        let mut out = Snapshot { dialog: self.open.as_ref().map(|o| o.dialog.clone()), paused_until: self.saved.paused_until, ..Default::default() };
        let empty = AccountState::default();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut run_sort: Vec<(rules::State, u64, RunRow)> = vec![];
        let (mut lists_seen, mut lists_loaded) = (0, 0);
        for account in &self.settings.accounts {
            let state = self.accounts.get(&account.id).unwrap_or(&empty);
            let name = self.account_name(&account.id);
            out.refreshing |= state.refreshing;
            out.updated_at = out.updated_at.max(state.updated_at);
            let signed_out = state.signed_out.as_ref();
            if let Some(t) = signed_out {
                out.notes.push(Note { account: name.clone(), text: t.clone(), sign_in: true });
            }
            if let Some(t) = &state.warning {
                out.notes.push(Note { account: name.clone(), text: t.clone(), sign_in: false });
            }
            let mut failing = false;
            for source in self.sources_of(&account.id) {
                lists_seen += 1;
                let Some(l) = state.lists.get(&source.id) else { continue };
                lists_loaded += (l.prs.loaded || l.runs.loaded || l.approvals.loaded || l.prs.error.is_some()) as usize;
                let rules = self.settings.rules_for(source);
                if signed_out.is_none() {
                    for (what, e) in [("PRs", &l.prs.error), ("pipelines", &l.runs.error), ("approvals", &l.approvals.error)] {
                        if let Some(e) = e {
                            failing = true;
                            let text = format!("Couldn't read {what} in {}: {e} (showing the last read)", source.project);
                            out.notes.push(Note { account: name.clone(), text, sign_in: false });
                        }
                    }
                }
                let gate_repo = |a: &Approval| l.runs.items.iter().find(|r| r.key == a.run_key).and_then(|r| r.repo.clone());
                let gate_branch = |a: &Approval| l.runs.items.iter().find(|r| r.key == a.run_key).map(|r| r.branch.clone()).unwrap_or_default();
                let stale_prs = l.prs.error.is_some();
                let off = |stale: bool, why: &str| signed_out.cloned().or_else(|| stale.then(|| why.to_string()));

                for p in &l.prs.items {
                    if !seen.insert(&p.key) {
                        continue;
                    }
                    let detail = Self::detail(state, p);
                    let gates: Vec<&Approval> = l.approvals.items.iter().filter(|a| rules::run_belongs(p, &a.project_id, &gate_branch(a), gate_repo(a).as_deref())).collect();
                    let review = rules::waiting(p, &rules, self.new_commits(p));
                    let completable = state.capabilities.complete && !account.read_only && rules::can_complete(p, detail);
                    let waiting = review || completable;
                    let why = off(stale_prs, "Can't confirm this PR is still open");
                    let caps = &state.capabilities;
                    let mut buttons = vec![];
                    if !account.read_only {
                        if p.my_review != MyReview::Approved && (caps.approve_own || !p.mine) && (caps.approve_draft || !p.draft) {
                            buttons.push(self.button(&p.key, Action::ApprovePr, why.clone()));
                        }
                        let completing = self.saved.holds.contains_key(&Action::CompletePr.hold_key(&p.key));
                        if caps.complete && (completing || completable) {
                            buttons.push(self.button(&p.key, Action::CompletePr, why));
                        }
                    }
                    let linked = detail.and_then(|d| d.work_item.as_ref());
                    out.waiting_prs += waiting as usize;
                    out.prs.push(PrRow {
                        key: p.key.clone(),
                        account: name.clone(),
                        source: source.id.clone(),
                        project: p.project.clone(),
                        repo: p.repo.clone(),
                        number: p.number.clone(),
                        title: p.title.clone(),
                        url: p.url.clone(),
                        author: p.author.clone(),
                        created_at: p.created_at,
                        target: p.target_branch.clone(),
                        draft: p.draft,
                        my_review: p.my_review,
                        auto_complete: p.auto_complete,
                        work_item: linked.map(|w| w.id.clone()).or_else(|| rules::ticket(p, &rules)),
                        work_item_url: linked.map(|w| w.url.clone()),
                        issues: rules::issues(p, detail, &gates, &rules, signed_out.is_some()),
                        state: rules::pr_state(p, detail, review, !gates.is_empty()),
                        waiting,
                        stale: stale_prs || signed_out.is_some(),
                        buttons,
                        message: self.message(&p.key, &[Action::CompletePr, Action::ApprovePr]),
                    });
                }

                let stage_of = |key: &str| state.stages.get(key).and_then(|s| s.as_deref());
                for a in &l.approvals.items {
                    if !seen.insert(&a.key) {
                        continue;
                    }
                    let run = l.runs.items.iter().find(|r| r.key == a.run_key);
                    let failed = stage_of(&a.run_key);
                    let stale = l.approvals.error.is_some();
                    let why = off(stale, "Can't confirm this approval is still pending");
                    out.waiting_approvals += a.can_act as usize;
                    let row = RunRow {
                        key: a.key.clone(),
                        account: name.clone(),
                        source: source.id.clone(),
                        project: a.project.clone(),
                        pipeline: a.pipeline.clone(),
                        number: a.run_number.clone(),
                        url: a.run_url.clone(),
                        platform: state.capabilities.platform.clone(),
                        label: rules::run_label(Some(a), failed, true),
                        repo: run.and_then(|r| r.repo.clone()),
                        branch: run.map(|r| short_branch(&r.branch)).unwrap_or_default(),
                        requested_by: run.map(|r| r.requested_by.clone()).unwrap_or_default(),
                        created_at: run.and_then(|r| r.queued_at).or(a.run_created_at),
                        since: run.and_then(|r| r.started_at.or(r.queued_at)),
                        state: rules::run_state(failed.is_some(), true, true),
                        gate: true,
                        waiting: a.can_act,
                        waits_on: if a.can_act { vec![] } else { a.approvers.clone() },
                        stale: stale || signed_out.is_some(),
                        buttons: if a.can_act && !account.read_only {
                            [Action::ApproveGate, Action::RejectGate].map(|x| self.button(&a.key, x, why.clone())).to_vec()
                        } else {
                            vec![]
                        },
                        message: self.message(&a.key, &[Action::ApproveGate]),
                    };
                    run_sort.push((row.state, a.run_id.parse().unwrap_or(0), row));
                }
                for r in &l.runs.items {
                    if l.approvals.items.iter().any(|a| a.run_key == r.key) || !seen.insert(&r.key) {
                        continue;
                    }
                    let failed = stage_of(&r.key);
                    let row = RunRow {
                        key: r.key.clone(),
                        account: name.clone(),
                        source: source.id.clone(),
                        project: r.project.clone(),
                        pipeline: r.pipeline.clone(),
                        number: r.number.clone(),
                        url: r.url.clone(),
                        platform: state.capabilities.platform.clone(),
                        label: rules::run_label(None, failed, r.in_progress),
                        repo: r.repo.clone(),
                        branch: short_branch(&r.branch),
                        requested_by: r.requested_by.clone(),
                        created_at: r.queued_at,
                        since: r.started_at.or(r.queued_at),
                        state: rules::run_state(failed.is_some(), false, r.in_progress),
                        gate: false,
                        waiting: false,
                        waits_on: vec![],
                        stale: l.runs.error.is_some() || signed_out.is_some(),
                        buttons: vec![],
                        message: None,
                    };
                    run_sort.push((row.state, r.id.parse().unwrap_or(0), row));
                }
            }
            out.stale |= failing || signed_out.is_some();
            out.accounts.push(AccountRow { id: account.id.clone(), name, signed_out: signed_out.is_some(), failing });
        }
        out.loaded = lists_seen == 0 || lists_loaded > 0;
        out.prs.sort_by_key(|p| (p.state, std::cmp::Reverse(p.number.parse::<u64>().unwrap_or(0))));
        run_sort.sort_by_key(|(state, id, _)| (*state, std::cmp::Reverse(*id)));
        out.runs = run_sort.into_iter().map(|(_, _, r)| r).collect();
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    /// At least one account has a problem.
    pub trouble: bool,
    /// At least one account works.
    pub working: bool,
    pub signed_out: bool,
}

enum Item<'a> {
    Pr(&'a Pr),
    Approval(&'a Approval),
}

fn short_branch(b: &str) -> String {
    b.strip_prefix("refs/heads/").unwrap_or(b).to_string()
}

fn cut(text: &str) -> String {
    if text.chars().count() <= 300 { text.into() } else { text.chars().take(299).chain(['…']).collect() }
}

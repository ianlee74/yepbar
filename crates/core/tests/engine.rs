//! Sections 3, 6.3, 8 and 9 of the spec, against the engine alone.
use serde_json::json;
use yepbar_core::{engine::*, model::*, provider::*, rules::State, settings::*};

const T: i64 = 1_000_000;

fn settings() -> Settings {
    serde_json::from_value(json!({
        "accounts": [{ "id": "a1", "provider": "x", "organization": "one" }, { "id": "a2", "provider": "x", "organization": "two" }],
        "sources": [{ "id": "s1", "account": "a1", "project": "P" }, { "id": "s2", "account": "a2", "project": "Q" }]
    }))
    .unwrap()
}
fn caps() -> Capabilities {
    Capabilities { platform: "Azure DevOps".into(), complete: true, approve_own: true, approve_draft: true }
}
fn engine() -> Engine {
    with(settings(), Saved::default())
}
fn with(settings: Settings, saved: Saved) -> Engine {
    let mut e = Engine::new(settings, saved);
    ["a1", "a2"].iter().for_each(|a| e.set_capabilities(a, caps()));
    e
}
fn pr(n: u32) -> Pr {
    Pr {
        key: key("x", "a1", "pr", &n.to_string()),
        number: n.to_string(),
        title: format!("Title {n}"),
        repo: "r1".into(),
        project_id: "p".into(),
        url: format!("https://x/{n}"),
        head_commit: "c1".into(),
        mergeable: true,
        asked_directly: true,
        run_refs: vec![format!("refs/pull/{n}/merge")],
        ..Pr::default()
    }
}
fn gate(id: &str, run: &str, can_act: bool) -> Approval {
    Approval {
        key: key("x", "a1", "approval", id),
        id: id.into(),
        run_id: run.into(),
        run_key: key("x", "a1", "run", run),
        run_number: format!("n{run}"),
        run_url: format!("https://x/run/{run}"),
        project_id: "p".into(),
        environment: Some("Prod".into()),
        approvers: vec!["Pat".into()],
        can_act,
        ..Approval::default()
    }
}
fn run(id: &str, in_progress: bool) -> Run {
    Run { key: key("x", "a1", "run", id), id: id.into(), number: format!("n{id}"), project_id: "p".into(), in_progress, ..Run::default() }
}
fn read(source: &str, prs: ReadResult<Vec<Pr>>, runs: ReadResult<Vec<Run>>, approvals: ReadResult<Vec<Approval>>) -> WatchRead {
    WatchRead { sources: vec![SourceRead { source: source.into(), prs, runs, approvals }], warning: None }
}
fn prs(list: Vec<Pr>) -> WatchRead {
    read("s1", Ok(list), Ok(vec![]), Ok(vec![]))
}
fn gates(list: Vec<Approval>) -> WatchRead {
    read("s1", Ok(vec![]), Ok(vec![]), Ok(list))
}
fn down<X>() -> ReadResult<X> {
    Err(ReadError::Failed("no network".into()))
}
fn out<X>() -> ReadResult<X> {
    Err(ReadError::SignedOut("Sign in again".into()))
}
fn detail(p: &Pr, checks: Vec<Check>) -> DetailRead {
    let d = PrDetail { head_commit: p.head_commit.clone(), checks: Some(checks), threads: Some(vec![]), work_item: None };
    DetailRead { prs: [(p.key.clone(), d)].into(), ..DetailRead::default() }
}
fn titles(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .flat_map(|e| match e {
            Event::Notices(n) => n.iter().map(|n| n.title.clone()).collect(),
            Event::Summary(s) => vec![format!("summary: {s}")],
            Event::Withdraw(k) => vec![format!("withdraw {}", k.len())],
            Event::SignedOut { .. } => vec!["signed out".into()],
        })
        .collect()
}
/// Past the first look, so later items notify one by one.
fn warm() -> Engine {
    let mut e = engine();
    e.apply_watch("a1", prs(vec![]), T);
    e
}

#[test]
fn one_notification_per_episode_even_after_a_restart_or_failure() {
    let mut e = warm();
    assert_eq!(titles(&e.apply_watch("a1", prs(vec![pr(1)]), T)), ["PR waiting: r1 #1"]);
    assert!(e.apply_watch("a1", prs(vec![pr(1)]), T).is_empty());
    assert!(e.apply_watch("a1", read("s1", down(), down(), down()), T).is_empty());
    let mut again = with(settings(), e.saved.clone());
    assert!(again.apply_watch("a1", read("s1", down(), Ok(vec![]), Ok(vec![])), T).is_empty());
    assert!(again.apply_watch("a1", prs(vec![pr(1)]), T).is_empty());
    let approved = Pr { my_review: MyReview::Approved, ..pr(1) };
    assert_eq!(titles(&again.apply_watch("a1", prs(vec![approved]), T)), ["withdraw 1"]);
    assert_eq!(titles(&again.apply_watch("a1", prs(vec![pr(1)]), T)), ["PR waiting: r1 #1"], "a vote reset notifies again");
}

#[test]
fn a_rejection_waits_again_only_after_new_commits() {
    let mut e = warm();
    let no = Pr { my_review: MyReview::Rejected, ..pr(1) };
    assert!(e.apply_watch("a1", prs(vec![no.clone()]), T).is_empty());
    let mut e = with(settings(), e.saved);
    let pushed = Pr { head_commit: "c2".into(), ..no };
    assert_eq!(titles(&e.apply_watch("a1", prs(vec![pushed]), T)), ["PR waiting: r1 #1"]);
    e.apply_watch("a1", prs(vec![]), T);
    assert!(e.saved.reviewed_at.is_empty());
}

#[test]
fn first_look_and_floods_are_summed_up() {
    let mut e = engine();
    let first = read("s1", Ok(vec![pr(1), pr(2)]), Ok(vec![]), Ok(vec![gate("g", "5", true)]));
    assert_eq!(titles(&e.apply_watch("a1", first, T)), ["summary: 2 PRs and 1 approval are waiting on you"]);
    let mut e = warm();
    assert_eq!(e.apply_watch("a1", prs((1..=3).map(pr).collect()), T).len(), 1);
    assert_eq!(titles(&e.apply_watch("a1", prs((1..=7).map(pr).collect()), T)), ["summary: 4 PRs started waiting on you"]);
}

#[test]
fn others_approvals_show_but_never_count_or_notify() {
    let mut e = warm();
    assert!(e.apply_watch("a1", gates(vec![gate("g", "5", false)]), T).is_empty());
    let s = e.snapshot(T);
    assert_eq!((s.waiting_approvals, s.runs.len()), (0, 1));
    assert_eq!((s.runs[0].waits_on.as_slice(), s.runs[0].buttons.len()), (["Pat".to_string()].as_slice(), 0));
    assert_eq!(titles(&e.apply_watch("a1", gates(vec![gate("g", "5", true)]), T)), ["Approval waiting: Prod"]);
    assert_eq!(e.counts(), (0, 1));
}

#[test]
fn switches_and_pause_silence_without_losing_the_count() {
    let mut s = settings();
    s.rules.notify_pr = false;
    let mut e = with(s, Saved::default());
    e.apply_watch("a1", prs(vec![]), T);
    assert!(e.apply_watch("a1", prs(vec![pr(1)]), T).is_empty());
    assert_eq!(e.counts(), (1, 0));
    let mut e = warm();
    e.saved.paused_until = Some(T + 10);
    assert!(e.apply_watch("a1", prs(vec![pr(1)]), T).is_empty());
    assert!(e.tick(T + 10) && e.saved.paused_until.is_none());
}

#[test]
fn optional_events_use_details() {
    let mut s = settings();
    s.rules.notify_ready = true;
    s.rules.notify_stage_failed = true;
    let mut e = with(s, Saved::default());
    e.apply_watch("a1", prs(vec![]), T);
    let mine = Pr { mine: true, ..pr(1) };
    let my_run = Run { requested_by_me: true, ..run("5", true) };
    assert!(e.apply_watch("a1", read("s1", Ok(vec![mine.clone()]), Ok(vec![my_run.clone()]), Ok(vec![])), T).is_empty());
    assert_eq!(e.background_items("a1"), (vec![mine.clone()], vec![my_run.clone()]));
    let mut d = detail(&mine, vec![]);
    d.stages.insert(my_run.key.clone(), Some("Test".into()));
    assert_eq!(titles(&e.apply_detail("a1", d.clone(), T)), ["Ready to complete: r1 #1", "Stage failed: Test"]);
    assert!(e.apply_detail("a1", d, T).is_empty());
}

#[test]
fn a_pr_i_can_complete_waits_on_me_without_notifying() {
    let mut e = warm();
    let p = Pr { asked_directly: false, ..pr(1) };
    let never = [Pr { draft: true, ..pr(2) }, Pr { conflict: true, ..pr(3) }, Pr { mergeable: false, ..pr(4) }].map(|p| Pr { asked_directly: false, ..p });
    let all = || prs([p.clone()].into_iter().chain(never.clone()).collect());
    e.apply_watch("a1", all(), T);
    assert_eq!((e.counts(), e.background_items("a1").0), ((0, 0), vec![p.clone()]), "its checks are read with the panel closed");
    let ci = |state| detail(&p, vec![Check { name: "CI".into(), state, blocking: true, build_url: None }]);
    e.apply_detail("a1", ci(CheckState::Running), T);
    assert_eq!(e.counts(), (0, 0));
    assert!(e.apply_detail("a1", ci(CheckState::Passed), T).is_empty());
    let row = e.snapshot(T).prs.into_iter().find(|r| r.number == "1").unwrap();
    assert_eq!((e.counts(), row.waiting, row.state), ((1, 0), true, State::Done));
    e.apply_watch("a1", read("s1", down(), Ok(vec![]), Ok(vec![])), T);
    assert_eq!(e.counts(), (1, 0), "a failed read keeps it");

    // My review and the Complete button are still one PR.
    let asked = pr(1);
    e.apply_watch("a1", prs(vec![asked]), T);
    assert_eq!(e.counts(), (1, 0));
    e.apply_watch("a1", prs(vec![Pr { head_commit: "c2".into(), ..p.clone() }]), T);
    assert_eq!(e.counts(), (0, 0), "new commits need new checks");

    e.apply_watch("a1", all(), T);
    assert_eq!(e.counts(), (1, 0));
    let mut s = settings();
    s.accounts[0].read_only = true;
    e.set_settings(s);
    assert_eq!((e.counts(), e.background_items("a1").0.len()), ((0, 0), 0), "no button on a read-only account");
    e.set_settings(settings());
    e.set_capabilities("a1", Capabilities { complete: false, ..caps() });
    assert_eq!((e.counts(), e.background_items("a1").0.len()), ((0, 0), 0));
}

#[test]
fn each_list_goes_stale_alone() {
    let mut e = engine();
    e.apply_watch("a1", read("s1", Ok(vec![pr(1)]), Ok(vec![run("6", true)]), Ok(vec![gate("g", "5", true)])), T);
    e.apply_watch("a1", read("s1", Ok(vec![pr(2)]), Ok(vec![]), down()), T);
    let s = e.snapshot(T);
    assert_eq!((s.prs[0].number.as_str(), s.prs[0].stale, s.runs.len()), ("2", false, 1));
    assert!(s.runs[0].stale && s.stale);
    assert_eq!(s.runs[0].state, State::Next);
    assert_eq!(s.runs[0].buttons[0].off.as_deref(), Some("Can't confirm this approval is still pending"));
    assert_eq!(s.notes[0].text, "Couldn't read approvals in P: no network (showing the last read)");
    e.apply_watch("a1", read("s1", down(), down(), Ok(vec![])), T);
    let s = e.snapshot(T);
    assert_eq!((s.prs.len(), s.prs[0].stale, s.runs.len()), (1, true, 0));
    e.apply_watch("a1", prs(vec![]), T);
    assert!(e.snapshot(T).prs.is_empty(), "a good empty read empties the list");
}

#[test]
fn signed_out_keeps_rows_tells_once_and_recovers() {
    let mut e = warm();
    e.apply_watch("a1", prs(vec![pr(1)]), T);
    let gone = || read("s1", out(), out(), out());
    assert_eq!(titles(&e.apply_watch("a1", gone(), T)), ["signed out"]);
    assert!(e.apply_watch("a1", gone(), T).is_empty());
    let s = e.snapshot(T);
    assert_eq!((s.prs.len(), s.notes[0].sign_in), (1, true));
    assert_eq!(s.prs[0].issues[0].text, "Needs sign-in");
    assert_eq!(s.prs[0].buttons[0].off.as_deref(), Some("Sign in again"));
    assert_eq!(e.health(), Health { trouble: true, working: false, signed_out: true });
    assert!(e.apply_watch("a1", prs(vec![pr(1)]), T).is_empty());
    assert!(e.health().working && !e.health().trouble);
    assert_eq!(titles(&e.apply_watch("a1", gone(), T)), ["signed out"]);
}

#[test]
fn one_account_failing_leaves_the_other_alone() {
    let mut e = engine();
    e.apply_watch("a1", prs(vec![pr(1)]), T);
    let other = Pr { key: key("x", "a2", "pr", "9"), number: "9".into(), ..pr(9) };
    e.apply_watch("a2", read("s2", Ok(vec![other]), Ok(vec![]), Ok(vec![])), T);
    e.apply_watch("a1", read("s1", down(), down(), down()), T);
    let s = e.snapshot(T);
    let row = |n: &str| s.prs.iter().find(|p| p.number == n).unwrap();
    assert!(row("1").stale && !row("9").stale && row("9").buttons[0].off.is_none());
    assert_eq!((s.waiting_prs, e.health()), (2, Health { trouble: true, working: true, signed_out: false }));
}

#[test]
fn overlapping_sources_and_removed_accounts() {
    let mut s = settings();
    s.sources.push(Source { id: "s3".into(), account: "a1".into(), project: "P".into(), ..Source::default() });
    let mut e = with(s, Saved::default());
    let mut both = prs(vec![pr(1)]);
    both.sources.extend(read("s3", Ok(vec![pr(1)]), Ok(vec![]), Ok(vec![])).sources);
    assert_eq!(titles(&e.apply_watch("a1", both, T)).len(), 1);
    assert_eq!((e.snapshot(T).prs.len(), e.counts()), (1, (1, 0)));
    let mut s = settings();
    s.accounts.remove(0);
    s.sources.remove(0);
    e.saved.reviewed_at.insert(pr(1).key, "c".into());
    assert_eq!(titles(&e.set_settings(s)), ["withdraw 1"]);
    assert!(e.saved.waiting.is_empty() && e.saved.reviewed_at.is_empty() && e.saved.introduced.is_empty());
    assert!(e.snapshot(T).prs.is_empty());
}

#[test]
fn rows_sort_and_show_gates() {
    let mut e = engine();
    let red = Pr { conflict: true, asked_directly: false, ..pr(9) };
    let quiet = Pr { asked_directly: false, ..pr(3) };
    let gated = Pr { asked_directly: false, ..pr(4) };
    let runs = vec![Run { branch: "refs/pull/4/merge".into(), ..run("5", false) }, run("7", true), run("8", false), run("6", true)];
    let approvals = vec![gate("g1", "5", true), gate("g2", "5", true)];
    e.apply_watch("a1", read("s1", Ok(vec![quiet.clone(), red, pr(1), pr(2), gated]), Ok(runs), Ok(approvals)), T);
    e.apply_detail("a1", detail(&quiet, vec![]), T);
    let s = e.snapshot(T);
    assert_eq!(s.prs.iter().map(|p| &*p.number).collect::<Vec<_>>(), ["4", "2", "1", "9", "3"]);
    assert_eq!(s.prs[0].issues.iter().map(|i| &*i.text).collect::<Vec<_>>(), ["Gate waiting: Prod"; 2]);
    assert_eq!(s.prs[4].state, State::Done);
    assert_eq!(s.runs.iter().map(|r| &*r.number).collect::<Vec<_>>(), ["n5", "n5", "n7", "n6", "n8"], "both gates of a run held before it started come first");
    assert_ne!(s.runs[0].key, s.runs[1].key);
}

#[test]
fn details_for_an_older_commit_do_not_count() {
    let mut e = engine();
    let p = Pr { asked_directly: false, ..pr(1) };
    e.apply_watch("a1", prs(vec![p.clone()]), T);
    e.apply_detail("a1", detail(&p, vec![]), T);
    let complete = |e: &Engine| e.snapshot(T).prs[0].buttons.iter().any(|b| b.action == Action::CompletePr);
    assert!(complete(&e));
    e.apply_watch("a1", prs(vec![Pr { head_commit: "c2".into(), ..p }]), T);
    assert!(!complete(&e));
}

fn ask(e: &mut Engine, key: &str, action: Action) -> String {
    e.open_dialog(key, action, T).unwrap();
    e.dialog_ready(key, action, Ok(Plan::default()), false, T);
    e.snapshot(T).dialog.unwrap().id
}

#[test]
fn a_confirmation_works_once_and_a_reason_is_needed_to_reject() {
    let mut e = engine();
    let g = gate("g", "5", true);
    e.apply_watch("a1", gates(vec![g.clone()]), T);
    e.open_dialog(&g.key, Action::RejectGate, T).unwrap();
    assert!(e.confirm("", "x", T).is_err(), "nothing can be confirmed while still checking");
    let id = ask(&mut e, &g.key, Action::RejectGate);
    assert_eq!(e.confirm(&id, "  ", T).unwrap_err(), "A reason is required to reject.");
    assert!(e.confirm(&id, &"x".repeat(1001), T).is_err() && e.confirm("other", "x", T).is_err());
    let (c, comment) = e.confirm(&id, " no ", T).unwrap();
    assert_eq!((comment.as_str(), c.expired), ("no", false));
    assert!(e.confirm(&id, "no", T).is_err());
    assert!(e.open_dialog(&g.key, Action::ApproveGate, T).is_err(), "either button holds both");
    let id = {
        let mut e2 = engine();
        e2.apply_watch("a1", gates(vec![g.clone()]), T);
        let id = ask(&mut e2, &g.key, Action::ApproveGate);
        e2.confirm(&id, "", T + CONFIRM_MS).unwrap().0.expired
    };
    assert!(id);
}

#[test]
fn holds_end_only_on_a_good_read_that_shows_it() {
    let mut e = engine();
    e.apply_watch("a1", prs(vec![pr(1)]), T);
    let id = ask(&mut e, &pr(1).key, Action::ApprovePr);
    let (c, _) = e.confirm(&id, "", T).unwrap();
    e.finish(&c, Outcome::Done, T);
    let button = |e: &Engine| e.snapshot(T).prs[0].buttons.first().cloned();
    for r in [prs(vec![pr(1)]), read("s1", down(), down(), down()), read("s1", out(), out(), out())] {
        e.apply_watch("a1", r, T);
        assert_eq!(button(&e).unwrap().label, "Approving…");
    }
    e.apply_watch("a1", prs(vec![Pr { my_review: MyReview::Approved, ..pr(1) }]), T);
    assert!(e.saved.holds.is_empty() && button(&e).is_none());
}

#[test]
fn a_hold_is_released_with_a_warning_after_two_minutes() {
    let mut e = engine();
    e.apply_watch("a1", prs(vec![pr(1)]), T);
    let id = ask(&mut e, &pr(1).key, Action::ApprovePr);
    let (c, _) = e.confirm(&id, "", T).unwrap();
    e.finish(&c, Outcome::Unknown("timeout".into()), T);
    let row = |e: &Engine| e.snapshot(T).prs[0].clone();
    assert!(row(&e).message.unwrap().contains("may have gone through") && row(&e).buttons[0].off.is_some());
    assert!(!e.tick(T + HOLD_MS - 1) && e.tick(T + HOLD_MS));
    assert_eq!(row(&e).message.as_deref(), Some("Azure DevOps hasn't shown this yet. Check the PR there before pressing again."));
    assert!(row(&e).buttons[0].off.is_none());
    e.apply_watch("a1", prs(vec![pr(1)]), T);
    assert!(row(&e).message.is_some());
    e.apply_watch("a1", prs(vec![Pr { my_review: MyReview::Approved, ..pr(1) }]), T);
    assert!(row(&e).message.is_none());
}

#[test]
fn a_restart_keeps_an_unfinished_hold() {
    let mut e = engine();
    e.apply_watch("a1", prs(vec![pr(1)]), T);
    let id = ask(&mut e, &pr(1).key, Action::ApprovePr);
    e.confirm(&id, "", T).unwrap();
    let mut e = with(settings(), e.saved);
    e.apply_watch("a1", prs(vec![pr(1)]), T);
    let row = e.snapshot(T).prs[0].clone();
    assert!(row.buttons[0].busy && row.message.unwrap().contains("may have gone through"));
    assert!(e.open_dialog(&pr(1).key, Action::ApprovePr, T).is_err());
}

#[test]
fn a_refusal_is_shown_and_a_changed_plan_asks_again() {
    let mut e = engine();
    e.apply_watch("a1", prs(vec![pr(1)]), T);
    let id = ask(&mut e, &pr(1).key, Action::CompletePr);
    let (c, _) = e.confirm(&id, "", T).unwrap();
    e.finish(&c, Outcome::Refused("é".repeat(500)), T);
    assert_eq!(e.snapshot(T).prs[0].message.as_ref().unwrap().chars().count(), 300);
    assert!(e.saved.holds.is_empty());
    let id = ask(&mut e, &pr(1).key, Action::CompletePr);
    let (c, _) = e.confirm(&id, "", T).unwrap();
    let plan = Plan { deletes_source: true, ..Plan::default() };
    e.finish(&c, Outcome::Changed(plan.clone()), T);
    let d = e.snapshot(T).dialog.unwrap();
    assert!(d.changed && d.plan == Some(plan) && d.id != id);
}

#[test]
fn capabilities_and_read_only_decide_the_buttons() {
    let mut s = settings();
    let mut e = with(s.clone(), Saved::default());
    e.set_capabilities("a1", Capabilities { platform: "Other".into(), complete: false, approve_own: false, approve_draft: false });
    let mine = Pr { mine: true, ..pr(1) };
    e.apply_watch("a1", prs(vec![mine.clone(), pr(2)]), T);
    e.apply_detail("a1", detail(&mine, vec![]), T);
    let snap = e.snapshot(T);
    let buttons = |n: &str| snap.prs.iter().find(|p| p.number == n).unwrap().buttons.len();
    assert_eq!((buttons("1"), buttons("2")), (0, 1));
    s.accounts[0].read_only = true;
    e.set_settings(s);
    assert!(e.snapshot(T).prs.iter().all(|p| p.buttons.is_empty()));
    assert!(e.open_dialog(&pr(2).key, Action::ApprovePr, T).is_err());
}

#[test]
fn only_addresses_from_the_provider_are_known() {
    let mut e = engine();
    e.apply_watch("a1", prs(vec![pr(1)]), T);
    assert!(e.knows_url("https://x/1") && !e.knows_url("https://evil"));
    assert_eq!(e.url_of(&pr(1).key).as_deref(), Some("https://x/1"));
}

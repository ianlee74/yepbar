//! Section 6 of the spec: what each row means and what waits on me.
use crate::{
    model::*,
    settings::{Rules, Scope},
};
use regex::Regex;
use serde::Serialize;
use std::{cell::RefCell, collections::HashMap};

/// Compiling a pattern costs far more than using it, and the same few run for every PR each time the panel is drawn.
fn regex(pattern: &str) -> Option<Regex> {
    const KEEP: usize = 64;
    thread_local!(static SEEN: RefCell<HashMap<String, Option<Regex>>> = RefCell::default());
    SEEN.with_borrow_mut(|seen| {
        if let Some(r) = seen.get(pattern) {
            return r.clone();
        }
        // Only editing the settings brings new ones.
        if seen.len() >= KEEP {
            seen.clear();
        }
        let r = Regex::new(pattern).ok();
        seen.insert(pattern.into(), r.clone());
        r
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
/// In sort order.
pub enum State {
    Next,
    Stopped,
    InProgress,
    Done,
    NotStarted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    Red,
    Amber,
    Blue,
    Grey,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Issue {
    pub text: String,
    pub tone: Tone,
    pub url: Option<String>,
}

/// Whether my review is needed. A PR I can complete also waits on me, but that needs its checks.
pub fn waiting(pr: &Pr, rules: &Rules, new_commits: bool) -> bool {
    if pr.draft {
        return false;
    }
    let in_scope = if pr.mine {
        rules.includes_mine()
    } else {
        rules.scope == Scope::All || pr.asked_directly || pr.asked_via_group
    };
    in_scope
        && match pr.my_review {
            MyReview::None => true,
            MyReview::WaitingForAuthor | MyReview::Rejected => new_commits,
            MyReview::Approved | MyReview::ApprovedWithSuggestions | MyReview::Declined => false,
        }
}

/// Whether only the checks can still stop it.
pub fn may_complete(pr: &Pr) -> bool {
    !pr.draft && !pr.conflict && pr.mergeable
}

pub fn can_complete(pr: &Pr, detail: Option<&PrDetail>) -> bool {
    may_complete(pr)
        && detail.and_then(|d| d.checks.as_ref()).is_some_and(|c| c.iter().all(|c| !c.blocking || c.state == CheckState::Passed))
}

/// The required-comment thread, if the rule applies to this PR.
enum Required<'a> {
    Off,
    Missing,
    NotPass(&'a Thread),
    Pass(&'a Thread),
}

fn required<'a>(pr: &Pr, threads: &'a [Thread], rules: &Rules) -> Required<'a> {
    let rule = &rules.required_comment;
    if !rule.enabled || !regex(&rule.branch_pattern).is_some_and(|r| r.is_match(&pr.source_branch)) {
        return Required::Off;
    }
    match threads.iter().rev().find(|t| t.last_comment.trim_end().ends_with(rule.marker.trim_end())) {
        None => Required::Missing,
        Some(t) if regex(&rule.pass_pattern).is_some_and(|r| r.is_match(&t.last_comment)) => Required::Pass(t),
        Some(t) => Required::NotPass(t),
    }
}

pub fn unresolved(pr: &Pr, threads: &[Thread], rules: &Rules) -> usize {
    let skip = match required(pr, threads, rules) {
        Required::Pass(t) | Required::NotPass(t) => Some(t as *const Thread),
        _ => None,
    };
    threads.iter().filter(|t| t.open && Some(*t as *const Thread) != skip).count()
}

pub fn issues(pr: &Pr, detail: Option<&PrDetail>, gates: &[&Approval], rules: &Rules, signed_out: bool) -> Vec<Issue> {
    let mut out = vec![];
    let mut add = |text: String, tone, url: Option<String>| out.push(Issue { text, tone, url });
    if pr.conflict {
        add("Conflict".into(), Tone::Red, None);
    }
    if signed_out {
        add("Needs sign-in".into(), Tone::Grey, None);
    } else if let Some(checks) = detail.and_then(|d| d.checks.as_ref()) {
        for (state, tone, build, other) in
            [(CheckState::Failed, Tone::Red, "Build failed", "Blocked"), (CheckState::Running, Tone::Blue, "Running", "Waiting")]
        {
            for c in checks.iter().filter(|c| c.blocking && c.state == state) {
                add(format!("{}: {}", if c.build_url.is_some() { build } else { other }, c.name), tone, c.build_url.clone());
            }
        }
    }
    if let Some(threads) = detail.and_then(|d| d.threads.as_ref()) {
        match unresolved(pr, threads, rules) {
            0 => {}
            1 => add("1 unresolved thread".into(), Tone::Amber, None),
            n => add(format!("{n} unresolved threads"), Tone::Amber, None),
        }
        match required(pr, threads, rules) {
            Required::Missing => add(rules.required_comment.missing_text.clone(), Tone::Amber, None),
            Required::NotPass(_) => add(rules.required_comment.not_pass_text.clone(), Tone::Amber, None),
            Required::Off | Required::Pass(_) => {}
        }
    }
    for g in gates {
        add(format!("Gate waiting: {}", g.environment.as_deref().unwrap_or("environment unknown")), Tone::Amber, Some(g.run_url.clone()));
    }
    out
}

pub fn pr_state(pr: &Pr, detail: Option<&PrDetail>, waiting: bool, gate: bool) -> State {
    let has = |state| detail.and_then(|d| d.checks.as_ref()).is_some_and(|c| c.iter().any(|c| c.blocking && c.state == state));
    if pr.conflict || has(CheckState::Failed) {
        State::Stopped
    } else if waiting || gate {
        State::Next
    } else if has(CheckState::Running) {
        State::InProgress
    } else if can_complete(pr, detail) {
        State::Done
    } else {
        State::NotStarted
    }
}

/// The ticket number named in the title, then in the branch.
pub fn ticket(pr: &Pr, rules: &Rules) -> Option<String> {
    let re = regex(&rules.ticket_pattern)?;
    [&pr.title, &pr.source_branch].into_iter().find_map(|text| {
        let c = re.captures(text)?;
        c.iter().skip(1).flatten().next().or(c.get(0)).map(|m| m.as_str().to_string())
    })
}

pub fn run_belongs(pr: &Pr, project_id: &str, branch: &str, repo: Option<&str>) -> bool {
    pr.project_id == project_id && pr.run_refs.iter().any(|r| r == branch) && repo.is_none_or(|r| r.eq_ignore_ascii_case(&pr.repo))
}

pub fn run_state(failed_stage: bool, gate: bool, in_progress: bool) -> State {
    match (failed_stage, gate, in_progress) {
        (true, _, _) => State::Stopped,
        (_, true, _) => State::Next,
        (_, _, true) => State::InProgress,
        _ => State::NotStarted,
    }
}

pub fn run_label(gate: Option<&Approval>, failed_stage: Option<&str>, in_progress: bool) -> String {
    match (gate, failed_stage) {
        (Some(g), _) => {
            let environment = g.environment.as_deref().unwrap_or("environment unknown");
            match &g.stage {
                Some(s) => format!("Waiting on approval: {environment} ({s})"),
                None => format!("Waiting on approval: {environment}"),
            }
        }
        (None, Some(s)) => format!("Stage failed: {s}"),
        _ if in_progress => "Running".into(),
        _ => "Queued".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr() -> Pr {
        Pr { mergeable: true, asked_directly: true, source_branch: "feature/a".into(), ..Pr::default() }
    }
    fn check(state: CheckState, blocking: bool, build: bool) -> Check {
        Check { name: "CI".into(), state, blocking, build_url: build.then(|| "https://b".into()) }
    }
    fn detail(checks: Vec<Check>) -> PrDetail {
        PrDetail { checks: Some(checks), threads: Some(vec![]), ..PrDetail::default() }
    }
    fn thread(open: bool, last: &str) -> Thread {
        Thread { open, last_comment: last.into() }
    }

    #[test]
    fn my_review_so_far() {
        let r = Rules::default();
        for (review, before, after) in [
            (MyReview::None, true, true),
            (MyReview::Approved, false, false),
            (MyReview::ApprovedWithSuggestions, false, false),
            (MyReview::WaitingForAuthor, false, true),
            (MyReview::Rejected, false, true),
            (MyReview::Declined, false, false),
        ] {
            let p = Pr { my_review: review, ..pr() };
            assert_eq!((waiting(&p, &r, false), waiting(&p, &r, true)), (before, after), "{review:?}");
        }
        assert!(!waiting(&Pr { draft: true, ..pr() }, &r, false));
    }

    #[test]
    fn scopes_and_my_own_prs() {
        let (reviewer, all) = (Rules::default(), Rules { scope: Scope::All, ..Rules::default() });
        let stranger = Pr { asked_directly: false, ..pr() };
        assert!(!waiting(&stranger, &reviewer, false) && waiting(&stranger, &all, false));
        assert!(waiting(&Pr { asked_via_group: true, ..stranger.clone() }, &reviewer, false));
        let mine = Pr { mine: true, ..stranger };
        assert!(!waiting(&mine, &reviewer, false) && waiting(&mine, &all, false));
        assert!(waiting(&mine, &Rules { include_mine: Some(true), ..reviewer }, false));
        assert!(!waiting(&mine, &Rules { include_mine: Some(false), ..all }, false));
    }

    #[test]
    fn completing_needs_every_blocking_check() {
        let ok = detail(vec![check(CheckState::Passed, true, true), check(CheckState::Failed, false, true)]);
        assert!(can_complete(&pr(), Some(&ok)) && can_complete(&pr(), Some(&detail(vec![]))));
        assert!(!can_complete(&pr(), None) && !can_complete(&pr(), Some(&PrDetail::default())));
        for bad in [Pr { draft: true, ..pr() }, Pr { conflict: true, ..pr() }, Pr { mergeable: false, ..pr() }] {
            assert!(!can_complete(&bad, Some(&ok)));
        }
        assert!(!can_complete(&pr(), Some(&detail(vec![check(CheckState::Running, true, false)]))));
    }

    #[test]
    fn issues_come_in_order() {
        let gate = Approval { environment: Some("Prod".into()), run_url: "https://r".into(), ..Approval::default() };
        let mut d = detail(vec![
            check(CheckState::Running, true, false),
            check(CheckState::Running, true, true),
            check(CheckState::Failed, true, false),
            check(CheckState::Failed, true, true),
            check(CheckState::Failed, false, true),
        ]);
        d.threads = Some(vec![thread(true, "a"), thread(true, "b"), thread(false, "c")]);
        let p = Pr { conflict: true, ..pr() };
        let texts = |signed_out| issues(&p, Some(&d), &[&gate], &Rules::default(), signed_out).into_iter().map(|i| i.text).collect::<Vec<_>>();
        assert_eq!(
            texts(false),
            ["Conflict", "Blocked: CI", "Build failed: CI", "Waiting: CI", "Running: CI", "2 unresolved threads", "Gate waiting: Prod"]
        );
        assert_eq!(texts(true), ["Conflict", "Needs sign-in", "2 unresolved threads", "Gate waiting: Prod"]);
        let all = issues(&p, Some(&d), &[&gate], &Rules::default(), false);
        assert_eq!((all[2].url.as_deref(), all[2].tone), (Some("https://b"), Tone::Red));
        assert_eq!((all[6].url.as_deref(), all[6].tone), (Some("https://r"), Tone::Amber));
    }

    #[test]
    fn pr_states_in_precedence() {
        let failed = detail(vec![check(CheckState::Failed, true, true)]);
        let running = detail(vec![check(CheckState::Running, true, true)]);
        let clean = detail(vec![]);
        let s = |d: &PrDetail, w, g| pr_state(&pr(), Some(d), w, g);
        assert_eq!(s(&failed, true, true), State::Stopped);
        assert_eq!((s(&running, true, false), s(&running, false, true)), (State::Next, State::Next));
        assert_eq!((s(&running, false, false), s(&clean, false, false)), (State::InProgress, State::Done));
        assert_eq!(pr_state(&pr(), None, false, false), State::NotStarted);
    }

    #[test]
    fn required_comment_rule() {
        let mut r = Rules::default();
        r.required_comment = crate::settings::RequiredComment {
            enabled: true, branch_pattern: "^feature/".into(), marker: "[bot]".into(), pass_pattern: "PASS".into(), ..Default::default()
        };
        let text = |t: Vec<Thread>, p: &Pr| {
            let d = PrDetail { threads: Some(t), ..PrDetail::default() };
            issues(p, Some(&d), &[], &r, false).into_iter().map(|i| i.text).collect::<Vec<_>>()
        };
        assert_eq!(text(vec![], &pr()), ["Required comment missing"]);
        assert_eq!(text(vec![thread(true, "FAIL [bot]"), thread(true, "x")], &pr()), ["1 unresolved thread", "Required comment is not a pass"]);
        assert!(text(vec![thread(true, "PASS [bot]\n")], &pr()).is_empty());
        assert!(text(vec![], &Pr { source_branch: "fix/a".into(), ..pr() }).is_empty());
    }

    #[test]
    fn tickets() {
        let t = |title: &str, branch: &str| ticket(&Pr { title: title.into(), source_branch: branch.into(), ..pr() }, &Rules::default());
        assert_eq!(t("123 fix", "9-x").as_deref(), Some("123"));
        assert_eq!(t("Fix AB#45", "").as_deref(), Some("45"));
        assert_eq!(t("Fix it", "77-fix").as_deref(), Some("77"));
        assert_eq!(t("Fix it", "feature/x"), None);
    }

    #[test]
    fn runs() {
        let g = Approval { environment: Some("Prod".into()), stage: Some("Deploy".into()), ..Approval::default() };
        assert_eq!(run_label(Some(&g), Some("Test"), true), "Waiting on approval: Prod (Deploy)");
        assert_eq!(run_label(Some(&Approval::default()), None, true), "Waiting on approval: environment unknown");
        assert_eq!(run_label(None, Some("Test"), true), "Stage failed: Test");
        assert_eq!((run_label(None, None, true), run_label(None, None, false)), ("Running".into(), "Queued".into()));
        assert_eq!(run_state(true, true, true), State::Stopped);
        assert_eq!((run_state(false, true, false), run_state(false, false, true)), (State::Next, State::InProgress));
        let p = Pr { project_id: "p".into(), repo: "r1".into(), run_refs: vec!["refs/pull/1/merge".into(), "refs/heads/a".into()], ..pr() };
        assert!(run_belongs(&p, "p", "refs/heads/a", Some("R1")) && run_belongs(&p, "p", "refs/pull/1/merge", None));
        assert!(!run_belongs(&p, "p", "refs/heads/a", Some("r2")) && !run_belongs(&p, "q", "refs/heads/a", None));
    }
}

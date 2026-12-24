//! The settings file: accounts, sources and rules. It never holds secrets.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{fs, io, path::Path};

pub const SCHEMA_VERSION: u32 = 1;
pub const TICKET_PATTERN: &str = r"^\s*(?:AB#|#)?(\d+)\b|\bAB#(\d+)\b";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schema_version: u32,
    pub accounts: Vec<Account>,
    pub sources: Vec<Source>,
    pub rules: Rules,
    pub app: AppSettings,
    /// Fields this version doesn't know. Kept, so an older copy doesn't lose them.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { schema_version: SCHEMA_VERSION, accounts: vec![], sources: vec![], rules: Rules::default(), app: AppSettings::default(), extra: Map::new() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SignIn {
    #[default]
    AzureCli,
    Pat,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Account {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub organization: String,
    pub sign_in: SignIn,
    pub tenant: Option<String>,
    pub read_only: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Source {
    pub id: String,
    pub account: String,
    pub project: String,
    /// Empty means every repository.
    pub repositories: Vec<String>,
    /// Only the rules this source changes, in the same shape as `Rules`.
    pub rules: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Source {
    pub fn wants_repo(&self, repo: &str) -> bool {
        self.repositories.is_empty() || self.repositories.iter().any(|r| r.eq_ignore_ascii_case(repo))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    #[default]
    Reviewer,
    All,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rules {
    pub scope: Scope,
    /// Unset follows the scope: off for reviewer, on for all.
    pub include_mine: Option<bool>,
    pub notify_pr: bool,
    pub notify_approval: bool,
    pub notify_ready: bool,
    pub notify_stage_failed: bool,
    /// Used when neither the PR nor the repository's policy names one.
    pub merge_strategy: String,
    pub delete_source_branch: bool,
    pub complete_work_items: bool,
    pub promotion_pairs: Vec<(String, String)>,
    pub protected_branches: Vec<String>,
    pub ticket_pattern: String,
    pub required_comment: RequiredComment,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            scope: Scope::Reviewer,
            include_mine: None,
            notify_pr: true,
            notify_approval: true,
            notify_ready: false,
            notify_stage_failed: false,
            merge_strategy: "squash".into(),
            delete_source_branch: false,
            complete_work_items: false,
            promotion_pairs: vec![],
            protected_branches: ["dev", "develop", "test", "main", "master", "release/*"].map(String::from).to_vec(),
            ticket_pattern: TICKET_PATTERN.into(),
            required_comment: RequiredComment::default(),
        }
    }
}

impl Rules {
    pub fn includes_mine(&self) -> bool {
        self.include_mine.unwrap_or(self.scope == Scope::All)
    }
    pub fn is_protected(&self, branch: &str) -> bool {
        self.protected_branches.iter().any(|p| match p.strip_suffix('*') {
            Some(prefix) => branch.to_lowercase().starts_with(&prefix.to_lowercase()),
            None => p.eq_ignore_ascii_case(branch),
        })
    }
    pub fn is_promotion(&self, source: &str, target: &str) -> bool {
        self.promotion_pairs.iter().any(|(s, t)| s.eq_ignore_ascii_case(source) && t.eq_ignore_ascii_case(target))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RequiredComment {
    pub enabled: bool,
    pub branch_pattern: String,
    /// The thread's last comment must end with this.
    pub marker: String,
    pub pass_pattern: String,
    pub missing_text: String,
    pub not_pass_text: String,
}

impl Default for RequiredComment {
    fn default() -> Self {
        Self {
            enabled: false,
            branch_pattern: String::new(),
            marker: String::new(),
            pass_pattern: String::new(),
            missing_text: "Required comment missing".into(),
            not_pass_text: "Required comment is not a pass".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub poll_seconds: u64,
    pub start_at_sign_in: bool,
    pub taskbar_button: bool,
    pub theme: Theme,
    pub notify_sign_in: bool,
    /// 0 is off.
    pub reminder_minutes: u64,
    pub check_for_updates: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            poll_seconds: 30,
            start_at_sign_in: false,
            taskbar_button: false,
            theme: Theme::System,
            notify_sign_in: true,
            reminder_minutes: 0,
            check_for_updates: true,
            extra: Map::new(),
        }
    }
}

fn merge(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(a), Value::Object(b)) => b.iter().for_each(|(k, v)| merge(a.entry(k.clone()).or_insert(Value::Null), v)),
        (a, b) => *a = b.clone(),
    }
}

impl Settings {
    /// Global rules with the source's own changes on top.
    pub fn rules_for(&self, source: &Source) -> Rules {
        let mut all = serde_json::to_value(&self.rules).unwrap_or_default();
        merge(&mut all, &Value::Object(source.rules.clone()));
        serde_json::from_value(all).unwrap_or_else(|_| self.rules.clone())
    }

    /// Problems in plain words. Empty means it can be saved.
    pub fn problems(&self) -> Vec<String> {
        let mut out = vec![];
        if self.app.poll_seconds < 15 {
            out.push("Check at least 15 seconds apart.".into());
        }
        let mut ids: Vec<&str> = self.accounts.iter().map(|a| &*a.id).chain(self.sources.iter().map(|s| &*s.id)).collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != total || ids.contains(&"") || ids.iter().any(|i| i.contains(['/', '#', '|'])) {
            out.push("Account and source ids must be unique and simple.".into());
        }
        for a in &self.accounts {
            let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
            if a.organization.is_empty() || !a.organization.chars().all(ok) {
                out.push(format!("\"{}\" is not a valid organization name.", a.organization));
            }
        }
        for s in &self.sources {
            if !self.accounts.iter().any(|a| a.id == s.account) {
                out.push(format!("\"{}\" belongs to an account that doesn't exist.", s.project));
            }
            if s.project.trim().is_empty() {
                out.push("A source has no project.".into());
            }
            let mut all = serde_json::to_value(&self.rules).unwrap_or_default();
            merge(&mut all, &Value::Object(s.rules.clone()));
            match serde_json::from_value::<Rules>(all) {
                Ok(rules) => check_rules(&rules, &s.project, &mut out),
                Err(_) => out.push(format!("The rules for \"{}\" can't be read.", s.project)),
            }
        }
        check_rules(&self.rules, "all sources", &mut out);
        out.dedup();
        out
    }
}

fn check_rules(rules: &Rules, whose: &str, out: &mut Vec<String>) {
    let c = &rules.required_comment;
    for (name, pattern) in [("ticket", &rules.ticket_pattern), ("comment branch", &c.branch_pattern), ("comment pass", &c.pass_pattern)] {
        if regex::Regex::new(pattern).is_err() {
            out.push(format!("The {name} pattern for {whose} is not a valid regular expression."));
        }
    }
    if c.enabled && (c.marker.trim().is_empty() || c.pass_pattern.is_empty()) {
        out.push(format!("The required-comment rule for {whose} needs a marker and a pass pattern."));
    }
    if !["squash", "noFastForward", "rebase", "rebaseMerge"].contains(&&*rules.merge_strategy) {
        out.push(format!("The merge strategy for {whose} is not one Yepbar knows."));
    }
}

#[derive(Debug, PartialEq)]
pub enum Loaded {
    Ok(Settings),
    /// No file yet.
    New(Settings),
    /// The file could not be read. It was moved aside, under this name.
    SetAside(Settings, String),
    /// Written by a newer version. Use it, but never save over it.
    Newer(Settings),
}

pub fn load(path: &Path) -> io::Result<Loaded> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Loaded::New(Settings::default())),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => String::new(),
        Err(e) => return Err(e),
    };
    let text = text.trim_start_matches('\u{feff}');
    let version = serde_json::from_str::<Value>(text).ok().and_then(|v| v["schemaVersion"].as_u64());
    match serde_json::from_str::<Settings>(text) {
        Ok(s) if s.schema_version > SCHEMA_VERSION => Ok(Loaded::Newer(s)),
        Ok(s) => Ok(Loaded::Ok(s)),
        Err(_) if version.is_some_and(|v| v > SCHEMA_VERSION as u64) => Ok(Loaded::Newer(Settings::default())),
        Err(_) => {
            let name = format!("settings.unreadable-{}.json", crate::now_ms());
            fs::rename(path, path.with_file_name(&name))?;
            Ok(Loaded::SetAside(Settings::default(), name))
        }
    }
}

/// Writes a new file, then swaps it in, so a crash can't leave half a file.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    fs::write(&temp, serde_json::to_vec_pretty(value)?)?;
    fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Settings {
        serde_json::from_value(json!({
            "accounts": [{ "id": "a1", "provider": "azure-devops", "organization": "contoso", "future": 1 }],
            "sources": [{ "id": "s1", "account": "a1", "project": "Pay", "rules": { "scope": "all", "requiredComment": { "marker": "x" } } }],
            "rules": { "ticketPattern": "T-(\\d+)" },
            "somethingNew": { "a": [1] }
        }))
        .unwrap()
    }

    #[test]
    fn a_source_changes_only_what_it_names() {
        let mut s = sample();
        let r = s.rules_for(&s.sources[0]);
        assert_eq!((r.scope, r.ticket_pattern.as_str(), r.required_comment.marker.as_str()), (Scope::All, "T-(\\d+)", "x"));
        assert_eq!(r.required_comment.missing_text, "Required comment missing");
        s.sources[0].rules.shift_remove("scope");
        assert_eq!(s.rules_for(&s.sources[0]).scope, Scope::Reviewer);
    }

    #[test]
    fn unknown_fields_survive_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        write_json(&path, &sample()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("somethingNew") && text.contains("future"));
        assert_eq!(load(&path).unwrap(), Loaded::Ok(sample()));
    }

    #[test]
    fn a_broken_file_is_set_aside_and_a_newer_one_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert!(matches!(load(&path).unwrap(), Loaded::New(_)));
        fs::write(&path, "{ nope").unwrap();
        let Loaded::SetAside(_, name) = load(&path).unwrap() else { panic!() };
        assert_eq!(fs::read_to_string(dir.path().join(name)).unwrap(), "{ nope");
        fs::write(&path, r#"{ "schemaVersion": 9, "accounts": "changed shape" }"#).unwrap();
        assert!(matches!(load(&path).unwrap(), Loaded::Newer(_)));
        assert!(path.exists());
    }

    #[test]
    fn mistakes_are_named() {
        assert_eq!(sample().problems(), Vec::<String>::new());
        let mut s = sample();
        s.app.poll_seconds = 5;
        s.accounts[0].organization = "a/../b".into();
        s.rules.ticket_pattern = "(".into();
        s.sources[0].account = "gone".into();
        assert_eq!(s.problems().len(), 5);
    }

    #[test]
    fn protected_branches_and_promotions() {
        let r = Rules { promotion_pairs: vec![("dev".into(), "test".into())], ..Rules::default() };
        assert!(r.is_protected("release/1.2") && r.is_protected("Main") && !r.is_protected("feature/main"));
        assert!(r.is_promotion("dev", "test") && !r.is_promotion("test", "dev"));
    }
}

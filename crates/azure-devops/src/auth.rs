//! Sign-in: the Azure CLI's token, or a personal access token. Neither is ever logged or shown.
use async_trait::async_trait;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::Mutex;

/// Azure DevOps itself. The same for everyone.
const RESOURCE: &str = "499b84ac-1321-427f-aa17-267ca6975798";
const KEEP: Duration = Duration::from_secs(600);
const MARGIN_SECS: i64 = 300;

/// Times and sizes of the files that hold the sign-in.
pub type Stamp = Vec<Option<(SystemTime, u64)>>;

pub struct Token {
    pub value: String,
    /// Seconds since 1970, when known.
    pub expires_on: Option<i64>,
}

#[async_trait]
pub trait TokenSource: Send + Sync {
    async fn token(&self) -> Result<Token, String>;
    /// Changes when someone signs in, out or switches account.
    fn stamp(&self) -> Stamp;
}

pub struct AzCli {
    pub tenant: Option<String>,
}

fn config_dir() -> PathBuf {
    let home = || PathBuf::from(std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default()).join(".azure");
    std::env::var_os("AZURE_CONFIG_DIR").map_or_else(home, PathBuf::from)
}

#[async_trait]
impl TokenSource for AzCli {
    async fn token(&self) -> Result<Token, String> {
        let tenant = self.tenant.as_deref().map(str::trim).filter(|t| !t.is_empty());
        if tenant.is_some_and(|t| !t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))) {
            return Err("The tenant in Settings isn't valid.".into());
        }
        let mut cmd = tokio::process::Command::new(if cfg!(windows) { "az.cmd" } else { "az" });
        cmd.args(["account", "get-access-token", "--resource", RESOURCE, "-o", "json"]);
        if let Some(t) = tenant {
            cmd.args(["--tenant", t]);
        }
        // An app started from Finder isn't given the shell's PATH, so add where Homebrew, Microsoft and MacPorts put `az`.
        #[cfg(target_os = "macos")]
        cmd.env("PATH", format!("{}:/opt/homebrew/bin:/usr/local/bin:/opt/local/bin", std::env::var("PATH").unwrap_or_default()));
        cmd.stdin(std::process::Stdio::null()).kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // No console window.
        let out = match tokio::time::timeout(Duration::from_secs(30), cmd.output()).await {
            Err(_) => return Err("The Azure CLI took too long to answer.".into()),
            Ok(Err(_)) => return Err("The Azure CLI isn't installed. Install it, or use an access token instead.".into()),
            Ok(Ok(o)) => o,
        };
        let json: Option<serde_json::Value> = serde_json::from_slice(&out.stdout).ok().filter(|_| out.status.success());
        // The CLI's own error text can name accounts, so it isn't passed on.
        let value = json.as_ref().and_then(|j| j["accessToken"].as_str()).ok_or_else(|| match tenant {
            Some(t) => format!("The Azure CLI isn't signed in. Run: az login --tenant {t}"),
            None => "The Azure CLI isn't signed in. Run: az login".to_string(),
        })?;
        Ok(Token { value: value.into(), expires_on: json.as_ref().and_then(|j| j["expires_on"].as_i64()) })
    }

    fn stamp(&self) -> Stamp {
        ["msal_token_cache.json", "msal_token_cache.bin", "azureProfile.json"]
            .map(|f| std::fs::metadata(config_dir().join(f)).ok().and_then(|m| Some((m.modified().ok()?, m.len()))))
            .to_vec()
    }
}

/// Private to this module's functions; its fields can't be read from outside.
pub struct Cached {
    header: String,
    at: Instant,
    expires_on: i64,
    stamp: Stamp,
}

pub type Secret = Arc<dyn Fn() -> Option<String> + Send + Sync>;

pub enum Credentials {
    Cli { source: Box<dyn TokenSource>, cached: Mutex<Option<Cached>> },
    Pat(Secret),
}

impl Credentials {
    pub fn cli(source: impl TokenSource + 'static) -> Self {
        Self::Cli { source: Box::new(source), cached: Mutex::new(None) }
    }

    /// The Authorization header. `fresh` skips the app's own cache.
    pub async fn header(&self, fresh: bool) -> Result<String, String> {
        match self {
            Self::Pat(secret) => {
                let pat = secret().ok_or("There is no access token saved for this account. Add one in Settings.")?;
                Ok(format!("Basic {}", base64(format!(":{pat}").as_bytes())))
            }
            Self::Cli { source, cached } => {
                let mut cached = cached.lock().await;
                let stamp = source.stamp();
                if fresh {
                    *cached = None;
                }
                if let Some(c) = cached.as_ref() {
                    if c.stamp == stamp && c.at.elapsed() < KEEP && c.expires_on - yepbar_core::now_ms() / 1000 > MARGIN_SECS {
                        return Ok(c.header.clone());
                    }
                }
                *cached = None;
                let token = source.token().await?;
                let header = format!("Bearer {}", token.value);
                if let Some(expires_on) = token.expires_on {
                    // Asking the CLI can itself rewrite its files, so look again.
                    *cached = Some(Cached { header: header.clone(), at: Instant::now(), expires_on, stamp: source.stamp() });
                }
                Ok(header)
            }
        }
    }

    /// Changes when a different person may be signed in.
    pub fn stamp(&self) -> Stamp {
        match self {
            Self::Pat(_) => vec![],
            Self::Cli { source, .. } => source.stamp(),
        }
    }

    pub fn is_pat(&self) -> bool {
        matches!(self, Self::Pat(_))
    }
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes
        .chunks(3)
        .flat_map(|c| {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            [0, 1, 2, 3].map(|i| if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_known_values() {
        assert_eq!(["", "f", "fo", "foo", ":pat~"].map(|s| super::base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "OnBhdH4="]);
    }
}

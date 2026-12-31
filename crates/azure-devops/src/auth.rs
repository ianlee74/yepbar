//! Sign-in: the Azure CLI's token, or a personal access token. Neither is ever logged or shown.
use async_trait::async_trait;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use tokio::sync::Mutex;
use yepbar_core::provider::{ReadError, ReadResult};

/// Azure DevOps itself. The same for everyone.
const RESOURCE: &str = "499b84ac-1321-427f-aa17-267ca6975798";
/// Starting the CLI is by far the heaviest thing Yepbar does, so don't do it more than needed.
const KEEP: Duration = Duration::from_secs(3600);
/// Older versions of the CLI don't say when a token expires. Azure DevOps refusing it ends it sooner.
const KEEP_UNDATED: Duration = Duration::from_secs(300);
/// How long to believe the CLI when it gives a refused token again.
const ASKED: Duration = Duration::from_secs(20);
const MARGIN_SECS: i64 = 300;
/// It usually takes a second or two, but a busy computer can need far longer. Giving up early only starts it again.
const CLI_LIMIT: Duration = Duration::from_secs(90);

/// Times and sizes of the files that hold the sign-in.
pub type Stamp = Vec<Option<(SystemTime, u64)>>;

pub struct Token {
    pub value: String,
    /// Seconds since 1970, when known.
    pub expires_on: Option<i64>,
}

#[async_trait]
pub trait TokenSource: Send + Sync {
    /// `SignedOut` only when the user has to do something. Being slow isn't that.
    async fn token(&self) -> ReadResult<Token>;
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
    async fn token(&self) -> ReadResult<Token> {
        let signed_out = |t: &str| ReadError::SignedOut(t.into());
        let tenant = self.tenant.as_deref().map(str::trim).filter(|t| !t.is_empty());
        if tenant.is_some_and(|t| !t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))) {
            return Err(signed_out("The tenant in Settings isn't valid."));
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
        cmd.creation_flags(0x0800_0000 | 0x0000_4000); // No console window, and below normal priority. What it starts inherits that.
        cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        let missing = |_| signed_out("The Azure CLI isn't installed. Install it, or use an access token instead.");
        let child = cmd.spawn().map_err(missing)?;
        #[cfg(windows)]
        let _all = crate::job::Job::holding(&child);
        let out = tokio::time::timeout(CLI_LIMIT, child.wait_with_output()).await.map_err(|_| ReadError::Failed("the Azure CLI took too long to answer".into()))?.map_err(missing)?;
        let json: Option<serde_json::Value> = serde_json::from_slice(&out.stdout).ok().filter(|_| out.status.success());
        // The CLI's own error text can name accounts, so it isn't passed on.
        let value = json.as_ref().and_then(|j| j["accessToken"].as_str()).ok_or_else(|| match tenant {
            Some(t) => signed_out(&format!("The Azure CLI isn't signed in. Run: az login --tenant {t}")),
            None => signed_out("The Azure CLI isn't signed in. Run: az login"),
        })?;
        Ok(Token { value: value.into(), expires_on: json.as_ref().and_then(|j| j["expires_on"].as_i64()) })
    }

    fn stamp(&self) -> Stamp {
        ["msal_token_cache.json", "msal_token_cache.bin", "azureProfile.json"]
            .map(|f| std::fs::metadata(config_dir().join(f)).ok().and_then(|m| Some((m.modified().ok()?, m.len()))))
            .to_vec()
    }
}

impl Cached {
    fn good(&self, stamp: &Stamp) -> bool {
        let young = match self.expires_on {
            Some(t) => self.at.elapsed() < KEEP && t - yepbar_core::now_ms() / 1000 > MARGIN_SECS,
            None => self.at.elapsed() < KEEP_UNDATED,
        };
        young && self.stamp == *stamp
    }
}

/// Private to this module's functions; its fields can't be read from outside.
pub struct Cached {
    header: String,
    at: Instant,
    expires_on: Option<i64>,
    stamp: Stamp,
    /// The CLI gave the same token as before.
    repeated: bool,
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
    pub async fn header(&self, fresh: bool) -> ReadResult<String> {
        self.find(|_| !fresh).await
    }

    /// Another header after `refused` was. Reads run side by side, so they are often refused together:
    /// the first asks the CLI and the rest use its answer.
    pub async fn header_after(&self, refused: &str) -> ReadResult<String> {
        self.find(|c| c.header != refused || c.repeated && c.at.elapsed() < ASKED).await
    }

    async fn find(&self, usable: impl Fn(&Cached) -> bool) -> ReadResult<String> {
        match self {
            Self::Pat(secret) => {
                let pat = secret().ok_or_else(|| ReadError::SignedOut("There is no access token saved for this account. Add one in Settings.".into()))?;
                Ok(format!("Basic {}", base64(format!(":{pat}").as_bytes())))
            }
            Self::Cli { source, cached } => {
                let mut cached = cached.lock().await;
                let stamp = source.stamp();
                if let Some(c) = cached.as_ref().filter(|c| c.good(&stamp) && usable(c)) {
                    return Ok(c.header.clone());
                }
                let old = cached.take();
                let token = source.token().await?;
                let header = format!("Bearer {}", token.value);
                let repeated = old.is_some_and(|c| c.header == header);
                // Asking the CLI can itself rewrite its files, so look again.
                *cached = Some(Cached { header: header.clone(), at: Instant::now(), expires_on: token.expires_on, stamp: source.stamp(), repeated });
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

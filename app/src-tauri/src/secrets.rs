//! Access tokens, in Windows Credential Manager or the Mac's Keychain. Nothing here ever returns one to the interface.
use keyring::{Entry, Error};

const STORE: &str = if cfg!(target_os = "macos") { "Keychain" } else { "Windows Credential Manager" };

fn entry(account: &str) -> Result<Entry, String> {
    Entry::new(crate::toast::NAME, account).map_err(|_| format!("{STORE} isn't available."))
}

pub fn read(account: &str) -> Option<String> {
    entry(account).ok()?.get_password().ok()
}

pub fn save(account: &str, secret: &str) -> Result<(), String> {
    entry(account)?.set_password(secret).map_err(|_| format!("{STORE} didn't save the token."))
}

pub fn delete(account: &str) -> Result<(), String> {
    match entry(account)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(_) => Err(format!("{STORE} didn't remove the token.")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_secret_is_kept_and_then_gone() {
        let id = format!("test-{}", std::process::id());
        super::save(&id, "value").unwrap();
        assert_eq!(super::read(&id).as_deref(), Some("value"));
        super::delete(&id).unwrap();
        super::delete(&id).unwrap();
        assert_eq!(super::read(&id), None);
    }
}

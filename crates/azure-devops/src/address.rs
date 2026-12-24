//! Reads the address someone pastes when adding an account.
use percent_encoding::percent_decode_str;

#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub organization: String,
    pub project: Option<String>,
}

/// Accepts `dev.azure.com/org/project`, `org.visualstudio.com/project`, or just an organization's name.
pub fn parse_address(text: &str) -> Option<Address> {
    let text = text.trim().trim_start_matches("https://").trim_start_matches("http://");
    let text = text.split(['?', '#']).next()?;
    let mut parts = text.split('/').filter(|p| !p.is_empty());
    let host = parts.next()?;
    // Clone addresses look like name@dev.azure.com.
    let host = host.rsplit('@').next()?.to_lowercase();
    let organization = if host == "dev.azure.com" {
        parts.next()?.to_string()
    } else if let Some(org) = host.strip_suffix(".visualstudio.com") {
        org.to_string()
    } else if host.contains('.') || parts.clone().next().is_some() {
        return None;
    } else {
        text.to_string()
    };
    let ok = |c: char| c.is_ascii_alphanumeric() || c == '-';
    if organization.is_empty() || !organization.chars().all(ok) {
        return None;
    }
    let project = parts.find(|p| !p.eq_ignore_ascii_case("DefaultCollection")).filter(|p| !p.starts_with('_'));
    Some(Address { organization, project: project.map(|p| percent_decode_str(p).decode_utf8_lossy().into_owned()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_usual_forms() {
        let is = |text: &str, org: &str, project: Option<&str>| {
            assert_eq!(parse_address(text), Some(Address { organization: org.into(), project: project.map(String::from) }), "{text}");
        };
        is("https://dev.azure.com/contoso", "contoso", None);
        is(" https://dev.azure.com/contoso/My%20Project/_git/web?path=/a ", "contoso", Some("My Project"));
        is("https://me@dev.azure.com/contoso/Pay/_git/web", "contoso", Some("Pay"));
        is("https://contoso.visualstudio.com/DefaultCollection/Pay", "contoso", Some("Pay"));
        is("https://dev.azure.com/contoso/_settings", "contoso", None);
        is("contoso", "contoso", None);
        for bad in ["", "https://github.com/a/b", "https://dev.azure.com/", "con toso", "a/b", "https://dev.azure.com.evil.com/x"] {
            assert_eq!(parse_address(bad), None, "{bad}");
        }
    }
}

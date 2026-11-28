//! Direct connection to your own Jcode daemon: a paired Harness gateway
//! reached by HTTPS origin, for example `tailscale serve --https=8443`
//! in front of the daemon's loopback gateway. No Jcode Cloud account, relay
//! or SSH hop is involved.
//!
//! The paired server is stored as an [`Account`] whose `api_base` carries the
//! origin behind a `direct+` scheme and whose `api_key` is the Harness token.
//! That reuses the platform credential store (Android Keystore, iOS Keychain)
//! and fails closed: every Jcode Cloud call built from such an account has an
//! unsupported URL scheme, so the token can never be sent to the cloud API.

use crate::cloud::Account;
use std::net::IpAddr;

const SCHEME: &str = "direct+";

/// The gateway origin when `account` is a direct pairing, `None` for a cloud account.
pub fn origin(account: &Account) -> Option<&str> {
    account.api_base.strip_prefix(SCHEME)
}

pub fn is_direct(account: &Account) -> bool {
    origin(account).is_some()
}

/// Turn what a person types (`host`, `host:8443`, `https://host:8443/`) into
/// the HTTPS origin the SDK accepts. Plain HTTP is only valid for a literal
/// loopback address, as in the SDK: tailnet traffic needs `serve --https`.
pub fn normalize_origin(input: &str) -> Result<String, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter your computer's address, like my-mac.tailnet-name.ts.net:8443".into());
    }
    let with_scheme = if input.contains("://") { input.to_owned() } else { format!("https://{input}") };
    let mut url = url::Url::parse(&with_scheme).map_err(|_| "That address is not valid".to_string())?;
    // A bare loopback address (an adb-forwarded or local test daemon) has no certificate to trust.
    if !input.contains("://") && is_loopback(&url) {
        url = url::Url::parse(&format!("http://{input}")).map_err(|_| "That address is not valid".to_string())?;
    }
    if !(url.scheme() == "https" || (url.scheme() == "http" && is_loopback(&url))) {
        return Err("Use an https address. Run `tailscale serve --https=8443 http://127.0.0.1:<gateway port>` on your computer".into());
    }
    if url.host().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err("That address is not valid".into());
    }
    if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
        return Err("Enter only the address, without a path".into());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn is_loopback(url: &url::Url) -> bool {
    url.host_str().and_then(|host| host.trim_matches(['[', ']']).parse::<IpAddr>().ok()).is_some_and(|ip| ip.is_loopback())
}

/// Pairing invites print as `123 456` or `123-456`; the daemon wants the bare code.
pub fn normalize_code(input: &str) -> String {
    input.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// Redeem a one-use `jcode pair --harness` invite and return the account to save.
/// Blocks on the network: call it from a background thread.
pub fn pair(origin_input: &str, code_input: &str, device_name: &str) -> Result<Account, String> {
    let origin = normalize_origin(origin_input)?;
    let code = normalize_code(code_input);
    if code.is_empty() {
        return Err("Enter the pairing code from `jcode pair --harness`".into());
    }
    let device_id = uuid::Uuid::new_v4().to_string();
    let paired = jcode_sdk::pair_harness(&origin, &code, &device_id, device_name).map_err(|e| e.message)?;
    let host = url::Url::parse(&origin).ok().and_then(|u| u.host_str().map(str::to_owned));
    Ok(Account {
        api_key: paired.token,
        email: host,
        given_name: None,
        name: None,
        api_base: format!("{SCHEME}{origin}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_are_https_only_except_literal_loopback() {
        assert_eq!(normalize_origin("my-mac.tail.ts.net:8443").unwrap(), "https://my-mac.tail.ts.net:8443");
        assert_eq!(normalize_origin(" https://my-mac.tail.ts.net/ ").unwrap(), "https://my-mac.tail.ts.net");
        assert_eq!(normalize_origin("http://127.0.0.1:7643").unwrap(), "http://127.0.0.1:7643");
        assert_eq!(normalize_origin("127.0.0.1:7643").unwrap(), "http://127.0.0.1:7643");
        for bad in ["", "http://100.64.0.1:7643", "http://my-mac.tail.ts.net", "https://u:p@host", "https://host/path", "https://host/?x=1"] {
            assert!(normalize_origin(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn invite_codes_drop_separators() {
        assert_eq!(normalize_code(" 123 456\n"), "123456");
        assert_eq!(normalize_code("123-456"), "123456");
    }

    #[test]
    fn direct_accounts_are_recognised_and_never_look_like_cloud_urls() {
        let account = Account {
            api_key: "t".into(),
            email: None,
            given_name: None,
            name: None,
            api_base: format!("{SCHEME}https://my-mac.tail.ts.net:8443"),
        };
        assert_eq!(origin(&account), Some("https://my-mac.tail.ts.net:8443"));
        assert!(url::Url::parse(&account.api_base).unwrap().scheme().starts_with("direct"));
        let cloud = Account { api_base: "https://api.jcode.sh".into(), ..account };
        assert!(!is_direct(&cloud));
    }
}

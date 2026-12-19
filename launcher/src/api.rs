//! Calls to the Noir API: device-code login, cosmetics, and the hosted server list.

use crate::config::{account_label, account_path, save_account, Account, AccountUser, CosmeticsFile};
use anyhow::{anyhow, bail, Context, Result};
use reqwest::blocking::Client;
use reqwest::StatusCode;
use serde::Deserialize;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Deserialize)]
pub struct DeviceStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default)]
    pub interval: Option<u64>,
    #[serde(default)]
    pub expires_in: Option<u64>,
}

/// Result of one device login poll.
#[derive(Debug)]
pub enum DevicePoll {
    Pending { interval: Option<u64>, slow_down: bool },
    Approved(Account),
}

#[derive(Debug, Deserialize, Default)]
struct PollResponse {
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    user: Option<AccountUser>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    interval: Option<u64>,
}

#[derive(Debug, Deserialize, Default)]
struct ErrorBody {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ServersResponse {
    #[serde(default)]
    servers: Vec<ServerInfo>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub memory_mb: Option<u32>,
    #[serde(default)]
    pub max_players: Option<u32>,
}

/// Ask the Noir API for a new device login code.
pub fn start_device_login(client: &Client, api_url: &str) -> Result<DeviceStart> {
    let start_url = format!("{api_url}/api/auth/device/start");
    let response = client
        .post(&start_url)
        .json(&serde_json::json!({ "client_name": "noir-launcher" }))
        .send()
        .with_context(|| format!("Could not reach the Noir API at {api_url}"))?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!("{}", api_error_message(status, &text));
    }

    serde_json::from_str(&text).context("The Noir API returned an unexpected device login response")
}

/// Poll the device login once. Returns `Pending` until the user approves the code.
pub fn poll_device_login(client: &Client, api_url: &str, device_code: &str) -> Result<DevicePoll> {
    let token_url = format!("{api_url}/api/auth/device/token");
    let response = client
        .post(&token_url)
        .json(&serde_json::json!({ "device_code": device_code }))
        .send()
        .with_context(|| format!("Could not reach the Noir API at {api_url}"))?;
    let status = response.status();
    let text = response.text().unwrap_or_default();

    let poll: PollResponse = serde_json::from_str(&text).unwrap_or_default();

    // Only HTTP 200 carries a token. HTTP 202 means the user has not approved yet.
    if status == StatusCode::OK {
        let token = match poll.token {
            Some(token) if !token.trim().is_empty() => token,
            _ => bail!("The Noir API returned a login response without a token."),
        };
        let mut account = Account {
            token,
            user: poll.user,
            label: poll.label,
            api_url: Some(api_url.to_owned()),
        };
        if account.label.is_none() {
            account.label = account
                .user
                .as_ref()
                .and_then(|user| user.name.clone().or_else(|| user.email.clone()));
        }
        return Ok(DevicePoll::Approved(account));
    }

    let code = poll
        .error
        .clone()
        .or_else(|| serde_json::from_str::<ErrorBody>(&text).ok().and_then(|b| b.error));

    match code.as_deref() {
        Some("authorization_pending")
            if status == StatusCode::ACCEPTED
                || status == StatusCode::BAD_REQUEST
                || status == StatusCode::FORBIDDEN =>
        {
            return Ok(DevicePoll::Pending {
                interval: poll.interval,
                slow_down: false,
            });
        }
        Some("slow_down") => {
            return Ok(DevicePoll::Pending {
                interval: poll.interval,
                slow_down: true,
            });
        }
        Some("access_denied") | Some("denied") => {
            bail!("Login was denied in the browser. Run `noir login` again if this was a mistake.");
        }
        Some("expired_token") | Some("expired") => {
            bail!("The login code expired. Run `noir login` again to get a new code.");
        }
        _ => {
            if status == StatusCode::ACCEPTED {
                return Ok(DevicePoll::Pending {
                    interval: poll.interval,
                    slow_down: false,
                });
            }
            let message = poll
                .message
                .clone()
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| api_error_message(status, &text));
            bail!("{message}");
        }
    }
}

/// Link this computer with a code approved in the web account page.
pub fn login(client: &Client, api_url: &str) -> Result<()> {
    let start = start_device_login(client, api_url)?;

    println!("Open this page in your browser:");
    println!("  {}", start.verification_uri);
    println!("Enter this code:");
    println!("  {}", start.user_code);
    println!("Waiting for approval...");
    let _ = std::io::stdout().flush();

    open_browser(&start.verification_uri);

    let expires_in = start.expires_in.unwrap_or(600).max(1);
    let deadline = Instant::now() + Duration::from_secs(expires_in);
    let mut interval = Duration::from_secs(start.interval.unwrap_or(5).max(1));

    loop {
        if Instant::now() >= deadline {
            bail!("The login code expired. Run `noir login` again to get a new code.");
        }

        match poll_device_login(client, api_url, &start.device_code)? {
            DevicePoll::Approved(account) => {
                save_account(&account)?;
                println!();
                println!(
                    "Logged in as {}. Account saved to {}.",
                    account_label(&account),
                    account_path().display()
                );
                return Ok(());
            }
            DevicePoll::Pending { interval: next, slow_down } => {
                if slow_down {
                    interval = Duration::from_secs(next.unwrap_or(interval.as_secs() + 1).max(1));
                } else if let Some(next) = next {
                    interval = Duration::from_secs(next.max(1));
                }
                thread::sleep(interval);
            }
        }
    }
}

/// Download the cosmetic list and write the mod's config file.
pub fn sync_cosmetics(client: &Client, api_url: &str, account: &Account) -> Result<CosmeticsFile> {
    let url = format!("{api_url}/api/launcher/cosmetics");
    let response = client
        .get(&url)
        .bearer_auth(&account.token)
        .send()
        .with_context(|| format!("Could not reach the Noir API at {api_url}"))?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        if status == StatusCode::UNAUTHORIZED {
            bail!("Not logged in or the saved token is no longer valid. Run `noir login` again.");
        }
        bail!("{}", api_error_message(status, &text));
    }
    let data: CosmeticsFile =
        serde_json::from_str(&text).context("The Noir API returned an unexpected cosmetic response")?;
    Ok(data)
}

pub fn fetch_servers(client: &Client, api_url: &str, account: &Account) -> Result<Vec<ServerInfo>> {
    let url = format!("{api_url}/api/servers");
    let response = client
        .get(&url)
        .bearer_auth(&account.token)
        .send()
        .with_context(|| format!("Could not reach the Noir API at {api_url}"))?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        if status == StatusCode::UNAUTHORIZED {
            bail!("Not logged in or the saved token is no longer valid. Run `noir login` again.");
        }
        bail!("{}", api_error_message(status, &text));
    }
    let data: ServersResponse =
        serde_json::from_str(&text).context("The Noir API returned an unexpected server list")?;
    Ok(data.servers)
}

pub fn print_servers(servers: &[ServerInfo]) {
    if servers.is_empty() {
        println!("No servers yet. Create one in the Noir web panel.");
        return;
    }

    println!(
        "{:<10} {:<22} {:<10} {:<24} {:<8} {:<6}",
        "ID", "NAME", "STATUS", "ADDRESS", "VERSION", "SLOTS"
    );
    for server in servers {
        let address = server.address.clone().unwrap_or_else(|| {
            server
                .port
                .map(|port| format!("localhost:{port}"))
                .unwrap_or_else(|| "-".to_owned())
        });
        let slots = server
            .max_players
            .map(|n| n.to_string())
            .unwrap_or_else(|| "-".to_owned());
        let version = server.version.clone().unwrap_or_else(|| "-".to_owned());
        println!(
            "{:<10} {:<22} {:<10} {:<24} {:<8} {:<6}",
            short(&server.id, 8),
            short(&server.name, 22),
            short(&server.status, 10),
            short(&address, 24),
            short(&version, 8),
            slots
        );
    }
}

pub fn api_error_message(status: StatusCode, text: &str) -> String {
    if let Ok(body) = serde_json::from_str::<ErrorBody>(text) {
        let message = body.message.filter(|m| !m.trim().is_empty());
        let code = body.error.filter(|c| !c.trim().is_empty());
        match (code, message) {
            (Some(code), Some(message)) => return format!("{message} ({code})"),
            (Some(code), None) => return format!("The Noir API returned HTTP {} ({code}).", status.as_u16()),
            (None, Some(message)) => return message,
            (None, None) => {}
        }
    }
    let snippet: String = text.trim().chars().take(200).collect();
    if snippet.is_empty() {
        format!("The Noir API returned HTTP {}.", status.as_u16())
    } else {
        format!("The Noir API returned HTTP {}: {snippet}", status.as_u16())
    }
}

fn short(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = value.chars().take(keep).collect();
    out.push('~');
    out
}

pub fn open_browser(url: &str) {
    let result = {
        #[cfg(target_os = "windows")]
        {
            Command::new("cmd")
                .args(["/C", "start", "", url])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        }
        #[cfg(target_os = "macos")]
        {
            Command::new("open")
                .arg(url)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            Command::new("xdg-open")
                .arg(url)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        }
    };
    // Opening a browser is a convenience. The URL and code are always printed.
    let _ = result;
}

#[allow(dead_code)]
fn _keep_anyhow_used() -> anyhow::Error {
    anyhow!("unused")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_body_uses_message_and_code() {
        let status = StatusCode::BAD_REQUEST;
        let text = r#"{"error":"invalid_code","message":"That code is not valid."}"#;
        assert_eq!(api_error_message(status, text), "That code is not valid. (invalid_code)");
    }

    #[test]
    fn error_body_plain_text_is_truncated_safely() {
        let status = StatusCode::BAD_GATEWAY;
        let message = api_error_message(status, "bad gateway");
        assert!(message.contains("502"));
        assert!(message.contains("bad gateway"));
    }

    #[test]
    fn short_names_fit_columns() {
        assert_eq!(short("abcdefgh", 8), "abcdefgh");
        assert_eq!(short("abcdefghi", 8), "abcdefg~");
    }
}

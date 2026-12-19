//! Launcher actions shared by the CLI and the desktop app.

use crate::config;
use crate::minecraft;
use anyhow::{bail, Result};
use std::env;

/// Pick the Minecraft auth values: environment token pair, or an offline dev account.
pub fn resolve_auth(cli_username: Option<&str>) -> Result<minecraft::Auth> {
    let env_token = env::var("NOIR_MC_ACCESS_TOKEN")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let env_uuid = env::var("NOIR_MC_UUID")
        .ok()
        .filter(|value| !value.trim().is_empty());

    match (env_token, env_uuid) {
        (Some(token), Some(uuid)) => {
            let uuid = uuid.trim().replace('-', "");
            if uuid.len() != 32 || !uuid.chars().all(|c| c.is_ascii_hexdigit()) {
                bail!("NOIR_MC_UUID must be a 32-character hex UUID (dashes are allowed).");
            }
            let username = cli_username
                .map(str::to_owned)
                .or_else(|| env::var("NOIR_USERNAME").ok())
                .unwrap_or_else(|| "Player".to_owned());
            validate_username(&username)?;
            Ok(minecraft::Auth {
                player_name: username,
                uuid,
                access_token: token,
                user_type: "msa".to_owned(),
            })
        }
        (Some(_), None) | (None, Some(_)) => {
            bail!("Set both NOIR_MC_ACCESS_TOKEN and NOIR_MC_UUID, or neither for offline development mode.");
        }
        (None, None) => {
            let username = cli_username
                .map(str::to_owned)
                .or_else(|| env::var("NOIR_USERNAME").ok().filter(|value| !value.trim().is_empty()))
                .unwrap_or_else(|| "Player".to_owned());
            validate_username(&username)?;
            Ok(minecraft::Auth {
                player_name: username.clone(),
                uuid: minecraft::offline_uuid(&username).replace('-', ""),
                access_token: "0".to_owned(),
                user_type: "legacy".to_owned(),
            })
        }
    }
}

pub fn validate_username(username: &str) -> Result<()> {
    if username.is_empty() || username.len() > 16 {
        bail!("Username must be 1 to 16 characters long.");
    }
    if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        bail!("Username may contain only letters, digits, and underscore.");
    }
    Ok(())
}

/// API URL from `--api`, then `NOIR_API_URL`, then the saved login URL, then localhost.
pub fn resolve_api(cli: Option<&str>, account: Option<&config::Account>) -> String {
    if cli.is_some()
        || env::var("NOIR_API_URL")
            .ok()
            .is_some_and(|value| !value.trim().is_empty())
    {
        return config::resolve_api_url(cli);
    }
    account
        .and_then(|account| account.api_url.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.trim_end_matches('/').to_owned())
        .unwrap_or_else(|| config::DEFAULT_API_URL.to_owned())
}

/// Like `resolve_api`, but `None` when nothing was chosen and no account is linked.
pub fn saved_or_cli_api(cli: Option<&str>, account: Option<&config::Account>) -> Option<String> {
    if cli.is_some()
        || env::var("NOIR_API_URL")
            .ok()
            .is_some_and(|value| !value.trim().is_empty())
    {
        return Some(config::resolve_api_url(cli));
    }
    account
        .and_then(|account| account.api_url.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.trim_end_matches('/').to_owned())
}

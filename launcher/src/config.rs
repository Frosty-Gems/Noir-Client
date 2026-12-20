//! Local paths, saved account data, and the cosmetic config shared with the mod.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_API_URL: &str = "http://localhost:3000";
pub const DEFAULT_MC_VERSION: &str = "1.21.4";
pub const DEFAULT_FABRIC_LOADER: &str = "0.20.1";

pub fn user_agent() -> String {
    format!(
        "NoirClient/{} (github.com/Frosty-Gems/Noir-Client)",
        env!("CARGO_PKG_VERSION")
    )
}

/// Root folder for Noir data. `NOIR_HOME` wins on every platform.
pub fn noir_root() -> PathBuf {
    if let Some(value) = env::var_os("NOIR_HOME") {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("noir");
        }
        if let Some(profile) = env::var_os("USERPROFILE") {
            return PathBuf::from(profile).join(".noir");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("noir");
        }
    }

    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".noir")
}

/// Default Minecraft game directory (`<noir root>/client`).
pub fn game_dir(cli_override: Option<&Path>) -> PathBuf {
    match cli_override {
        Some(path) => path.to_path_buf(),
        None => noir_root().join("client"),
    }
}

/// Game directory for one Minecraft version: `<noir root>/instances/<version>`.
/// Each version gets its own mods, worlds, and config so versions never mix.
pub fn instance_dir(version: &str) -> PathBuf {
    let safe: String = version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = if safe.is_empty() { "default".to_owned() } else { safe };
    noir_root().join("instances").join(safe)
}

pub fn account_path() -> PathBuf {
    noir_root().join("account.json")
}

pub fn cosmetics_path(game_dir: &Path) -> PathBuf {
    game_dir.join("config").join("noir-cosmetics.json")
}

/// Base URL for the Noir API: `--api`, then `NOIR_API_URL`, then localhost.
pub fn resolve_api_url(cli_value: Option<&str>) -> String {
    let raw = cli_value
        .map(str::to_owned)
        .or_else(|| env::var("NOIR_API_URL").ok())
        .unwrap_or_else(|| DEFAULT_API_URL.to_owned());
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        DEFAULT_API_URL.to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub fn build_http_client(timeout: Duration) -> Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .user_agent(user_agent())
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .build()
        .context("Could not create the HTTP client")
}

/// Validate a JVM heap value such as `2G` or `2048M` and return the `-Xmx` value.
pub fn parse_memory(raw: &str) -> Result<String> {
    let value = raw.trim();
    if value.is_empty() {
        bail!("Memory value is empty. Use a value like 2G or 2048M.");
    }

    let digits_end = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    let (digits, unit_raw) = value.split_at(digits_end);
    if digits.is_empty() {
        bail!("Invalid memory value `{raw}`. Use a value like 2G or 2048M.");
    }

    let unit = match unit_raw.trim().to_ascii_uppercase().as_str() {
        "" | "M" | "MB" => "M",
        "G" | "GB" => "G",
        "K" | "KB" => "K",
        _ => bail!("Invalid memory unit in `{raw}`. Use K, M, or G."),
    };

    let amount: u64 = digits
        .parse()
        .with_context(|| format!("Invalid memory value `{raw}`"))?;
    if amount == 0 {
        bail!("Memory must be more than zero.");
    }

    let megabytes = match unit {
        "K" => amount / 1024,
        "M" => amount,
        "G" => amount.saturating_mul(1024),
        _ => unreachable!(),
    };
    if megabytes < 256 {
        bail!("Memory must be at least 256M.");
    }
    if megabytes > 65_536 {
        bail!("Memory is too large. Use 64G or less.");
    }

    Ok(format!("{amount}{unit}"))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct AccountUser {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Account {
    pub token: String,
    #[serde(default)]
    pub user: Option<AccountUser>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub api_url: Option<String>,
}

pub fn load_account() -> Result<Option<Account>> {
    let path = account_path();
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .with_context(|| format!("Could not read {}", path.display()))?;
    let account: Account = serde_json::from_str(&text)
        .with_context(|| format!("{} is not valid. Run `noir login` again.", path.display()))?;
    if account.token.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(account))
}

/// Save the account token with owner-only permissions on Unix.
pub fn save_account(account: &Account) -> Result<()> {
    let path = account_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Could not create {}", parent.display()))?;
    }

    let tmp = path.with_extension("json.tmp");
    let _ = fs::remove_file(&tmp);

    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file = options
        .open(&tmp)
        .with_context(|| format!("Could not create {}", tmp.display()))?;
    let mut text = serde_json::to_string_pretty(account)?;
    text.push('\n');
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, &path)
        .with_context(|| format!("Could not save {}", path.display()))?;
    Ok(())
}

/// Remove the saved account file, if it exists.
pub fn clear_account() -> Result<()> {
    let path = account_path();
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("Could not remove {}", path.display())),
    }
}

/// A label that is safe to print. Never includes the token.
pub fn account_label(account: &Account) -> String {
    if let Some(label) = account.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return label.to_owned();
    }
    if let Some(user) = &account.user {
        if let Some(name) = user.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return name.to_owned();
        }
        if let Some(email) = user.email.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return email.to_owned();
        }
    }
    "Noir account".to_owned()
}

/// The JSON file read by the Fabric mod. Field names are part of the mod contract.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct CosmeticsFile {
    #[serde(default)]
    pub equipped: Option<String>,
    #[serde(default)]
    pub cosmetics: Vec<Cosmetic>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Cosmetic {
    pub id: String,
    pub name: String,
    pub style: String,
    pub primary: String,
    pub secondary: String,
}

pub fn load_cosmetics_file(game_dir: &Path) -> Result<Option<CosmeticsFile>> {
    let path = cosmetics_path(game_dir);
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)
        .with_context(|| format!("Could not read {}", path.display()))?;
    let data: CosmeticsFile = serde_json::from_str(&text)
        .with_context(|| format!("{} is not valid cosmetic JSON", path.display()))?;
    Ok(Some(data))
}

pub fn write_cosmetics_file(game_dir: &Path, data: &CosmeticsFile) -> Result<PathBuf> {
    let path = cosmetics_path(game_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Could not create {}", parent.display()))?;
    }
    let mut text = serde_json::to_string_pretty(data)?;
    text.push('\n');
    fs::write(&path, text).with_context(|| format!("Could not write {}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_values_are_normalized() {
        assert_eq!(parse_memory("2G").unwrap(), "2G");
        assert_eq!(parse_memory(" 2048m ").unwrap(), "2048M");
        assert_eq!(parse_memory("4096").unwrap(), "4096M");
        assert_eq!(parse_memory("2gb").unwrap(), "2G");
        assert_eq!(parse_memory("1048576K").unwrap(), "1048576K");
    }

    #[test]
    fn bad_memory_values_are_rejected() {
        for bad in ["", "G", "0M", "128M", "1.5G", "2T", "-2G", "2 G extra"] {
            assert!(parse_memory(bad).is_err(), "`{bad}` should fail");
        }
    }

    #[test]
    fn cosmetics_json_field_names_are_fixed() {
        let data = CosmeticsFile {
            equipped: Some("nova-halo".into()),
            cosmetics: vec![Cosmetic {
                id: "nova-halo".into(),
                name: "Nova Halo".into(),
                style: "halo".into(),
                primary: "#FFD166".into(),
                secondary: "#FFF4C2".into(),
            }],
        };
        let text = serde_json::to_string(&data).unwrap();
        assert!(text.contains("\"equipped\":\"nova-halo\""));
        assert!(text.contains("\"primary\":\"#FFD166\""));
        assert!(text.contains("\"secondary\":\"#FFF4C2\""));
        assert!(text.contains("\"cosmetics\":["));
    }

    #[test]
    fn account_label_prefers_label_then_name_then_email() {
        let mut account = Account::default();
        assert_eq!(account_label(&account), "Noir account");
        account.user = Some(AccountUser {
            id: None,
            email: Some("a@example.com".into()),
            name: Some("Alex".into()),
        });
        assert_eq!(account_label(&account), "Alex");
        account.label = Some("My PC".into());
        assert_eq!(account_label(&account), "My PC");
    }
}

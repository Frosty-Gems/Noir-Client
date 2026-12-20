//! CurseForge mod browser and installer (official API, needs a free API key).
//! The key comes from `CURSEFORGE_API_KEY` or from `<noir root>/curseforge.key`.

use crate::config;
use crate::minecraft::{ensure_download, Checksums};
use crate::mods::{self, ModInstall, ModMeta};
use anyhow::{bail, Context, Result};
use reqwest::blocking::Client;
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub const API_BASE: &str = "https://api.curseforge.com/v1";
pub const GAME_ID: u32 = 432;
pub const MOD_CLASS_ID: u32 = 6;
pub const KEY_URL: &str = "https://console.curseforge.com/";

const KEY_FILE: &str = "curseforge.key";

#[derive(Debug, Deserialize)]
struct CfResponse<T> {
    data: T,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfAuthor {
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfCategory {
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub slug: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfMod {
    pub id: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub download_count: u64,
    #[serde(default)]
    pub authors: Vec<CfAuthor>,
    #[serde(default)]
    pub categories: Vec<CfCategory>,
}

impl CfMod {
    pub fn author_names(&self) -> String {
        self.authors
            .iter()
            .map(|author| author.name.trim())
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn category_names(&self) -> String {
        self.categories
            .iter()
            .map(|category| category.name.trim())
            .filter(|name| !name.is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfHash {
    pub value: String,
    #[serde(default)]
    pub algo: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfFile {
    pub id: u32,
    #[serde(default)]
    pub mod_id: u32,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub file_name: String,
    /// 1 = release, 2 = beta, 3 = alpha.
    #[serde(default)]
    pub release_type: u32,
    #[serde(default)]
    pub file_date: String,
    #[serde(default)]
    pub file_length: u64,
    #[serde(default)]
    pub download_count: u64,
    #[serde(default)]
    pub download_url: Option<String>,
    #[serde(default)]
    pub hashes: Vec<CfHash>,
    #[serde(default)]
    pub game_versions: Vec<String>,
}

impl CfFile {
    pub fn release_label(&self) -> &'static str {
        match self.release_type {
            1 => "release",
            2 => "beta",
            3 => "alpha",
            _ => "file",
        }
    }

    pub fn sha1(&self) -> Option<&str> {
        self.hashes
            .iter()
            .find(|hash| hash.algo == 1)
            .map(|hash| hash.value.as_str())
            .filter(|value| !value.is_empty())
    }
}

/// CurseForge key file inside the Noir root folder.
pub fn key_file_path() -> PathBuf {
    config::noir_root().join(KEY_FILE)
}

/// Read the API key from the environment first, then from the key file.
pub fn api_key() -> Option<String> {
    if let Ok(value) = env::var("CURSEFORGE_API_KEY") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    fs::read_to_string(key_file_path())
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|key| !key.is_empty())
}

/// True when the key came from the environment (read-only in the app).
pub fn key_from_env() -> bool {
    env::var("CURSEFORGE_API_KEY")
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

pub fn has_key() -> bool {
    api_key().is_some()
}

/// Save the key to `<noir root>/curseforge.key`. The key is not logged.
pub fn save_key(key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() {
        bail!("Enter a CurseForge API key first.");
    }
    if key.chars().any(char::is_whitespace) || key.chars().any(char::is_control) {
        bail!("The CurseForge API key must be one line with no spaces.");
    }
    let path = key_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, format!("{key}\n"))
        .with_context(|| format!("Could not write {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn clear_key() -> Result<()> {
    let path = key_file_path();
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("Could not remove {}", path.display())),
    }
}

fn require_key() -> Result<String> {
    api_key().with_context(|| {
        format!(
            "CurseForge needs a free API key. Get one at {KEY_URL}, then paste it in Settings > CurseForge API key, or set CURSEFORGE_API_KEY."
        )
    })
}

fn api_error(status: reqwest::StatusCode, body: &str) -> String {
    let detail: String = body.trim().chars().take(160).collect();
    if status.as_u16() == 403 || status.as_u16() == 401 {
        format!(
            "CurseForge rejected the API key (HTTP {}). Check the key in Settings. {detail}",
            status.as_u16()
        )
    } else {
        format!("CurseForge request failed (HTTP {}): {detail}", status.as_u16())
    }
}

/// Build the public CDN link used when CurseForge hides `downloadUrl`.
pub fn cdn_url(file_id: u32, file_name: &str) -> String {
    format!(
        "https://mediafilez.forgecdn.net/files/{}/{}/{}",
        file_id / 1000,
        file_id % 1000,
        encode_segment(file_name)
    )
}

pub fn file_download_url(file: &CfFile) -> String {
    file.download_url
        .clone()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| cdn_url(file.id, &file.file_name))
}

fn encode_segment(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        let plain = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if plain {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// List the Minecraft mod categories CurseForge offers (class 6).
pub fn list_categories(client: &Client) -> Result<Vec<CfCategory>> {
    let key = require_key()?;
    let url = format!("{API_BASE}/categories");
    let response = client
        .get(&url)
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .query(&[
            ("gameId", GAME_ID.to_string()),
            ("classId", MOD_CLASS_ID.to_string()),
        ])
        .send()
        .with_context(|| "Could not reach CurseForge")?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!("{}", api_error(status, &text));
    }
    let parsed: CfResponse<Vec<CfCategory>> =
        serde_json::from_str(&text).with_context(|| "CurseForge returned bad category JSON")?;
    Ok(parsed.data)
}

/// Names CurseForge uses for one of our generic category keys.
fn category_aliases(key: &str) -> &'static [&'static str] {
    match key {
        "optimization" => &["optimization", "performance"],
        "utility" => &["utility-qol", "utility"],
        "management" => &["management", "server-utility"],
        "gameplay" => &["gameplay"],
        "decoration" => &["decoration", "cosmetic"],
        "library" => &["library-api", "library"],
        "worldgen" => &["world-gen", "worldgen", "world gen"],
        "equipment" => &["armor-weapons-tools", "equipment"],
        "magic" => &["magic"],
        "technology" => &["technology"],
        "adventure" => &["adventure-rpg", "adventure"],
        "mobs" => &["mobs"],
        "storage" => &["storage"],
        "transportation" => &["transportation"],
        _ => &[],
    }
}

/// True when a CurseForge category matches one of our generic category keys.
fn category_matches(key: &str, category: &CfCategory) -> bool {
    let aliases = category_aliases(key);
    if aliases.is_empty() {
        return false;
    }
    let slug = category.slug.trim().to_ascii_lowercase();
    let name = category.name.trim().to_ascii_lowercase();
    let normalized_name = name.replace([' ', '_'], "-");
    aliases.iter().any(|alias| {
        slug == *alias || name == *alias || normalized_name == *alias
    })
}

/// Find the CurseForge category id for a generic category key, if any.
pub fn resolve_category_id(client: &Client, key: &str) -> Result<Option<u32>> {
    let key = key.trim().to_ascii_lowercase();
    if key.is_empty() || key == "all" || category_aliases(&key).is_empty() {
        return Ok(None);
    }
    let categories = list_categories(client)?;
    Ok(categories
        .iter()
        .find(|category| category_matches(&key, category))
        .map(|category| category.id))
}

/// Search CurseForge mods (class 6) for a Minecraft version and loader.
/// `loader` is `fabric`, `quilt`, `forge`, or `neoforge`.
/// `category` uses the same keys as the Modrinth category list; `all` is no filter.
pub fn search_mods(
    client: &Client,
    query: &str,
    mc_version: &str,
    loader: &str,
    category: &str,
    sort: &str,
) -> Result<Vec<CfMod>> {
    let key = require_key()?;
    let mod_loader = crate::loader::Loader::parse(loader)
        .and_then(|loader| loader.curseforge_type())
        .with_context(|| format!("CurseForge needs a mod loader, not `{loader}`"))?;
    let sort_field = match sort {
        "downloads" => "6",
        "updated" | "newest" => "3",
        _ => "2",
    };
    let mut params: Vec<(&str, String)> = vec![
        ("gameId", GAME_ID.to_string()),
        ("classId", MOD_CLASS_ID.to_string()),
        ("searchFilter", query.trim().to_owned()),
        ("sortField", sort_field.to_owned()),
        ("sortOrder", "desc".to_owned()),
        ("index", "0".to_owned()),
        ("pageSize", "20".to_owned()),
        ("modLoaderType", mod_loader.to_string()),
    ];
    if !mc_version.trim().is_empty() {
        params.push(("gameVersion", mc_version.trim().to_owned()));
    }
    if let Some(category_id) = resolve_category_id(client, category)? {
        params.push(("categoryId", category_id.to_string()));
    }
    let url = format!("{API_BASE}/mods/search");
    let response = client
        .get(&url)
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .query(&params)
        .send()
        .with_context(|| "Could not reach CurseForge")?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!("{}", api_error(status, &text));
    }
    let parsed: CfResponse<Vec<CfMod>> = serde_json::from_str(&text)
        .with_context(|| "CurseForge returned bad search JSON")?;
    Ok(parsed.data)
}

/// Get one mod by its numeric CurseForge id.
pub fn fetch_mod(client: &Client, mod_id: u32) -> Result<CfMod> {
    let key = require_key()?;
    let url = format!("{API_BASE}/mods/{mod_id}");
    let response = client
        .get(&url)
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .send()
        .with_context(|| "Could not reach CurseForge")?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!("{}", api_error(status, &text));
    }
    let parsed: CfResponse<CfMod> =
        serde_json::from_str(&text).with_context(|| "CurseForge returned bad mod JSON")?;
    Ok(parsed.data)
}

/// Files of a mod that fit the Minecraft version and loader, newest first.
pub fn list_files(
    client: &Client,
    mod_id: u32,
    mc_version: &str,
    loader: &str,
) -> Result<Vec<CfFile>> {
    let key = require_key()?;
    let mod_loader = crate::loader::Loader::parse(loader)
        .and_then(|loader| loader.curseforge_type())
        .with_context(|| format!("CurseForge needs a mod loader, not `{loader}`"))?;
    let mut params: Vec<(&str, String)> = vec![
        ("index", "0".to_owned()),
        ("pageSize", "50".to_owned()),
        ("modLoaderType", mod_loader.to_string()),
    ];
    if !mc_version.trim().is_empty() {
        params.push(("gameVersion", mc_version.trim().to_owned()));
    }
    let url = format!("{API_BASE}/mods/{mod_id}/files");
    let response = client
        .get(&url)
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .query(&params)
        .send()
        .with_context(|| "Could not reach CurseForge")?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!("{}", api_error(status, &text));
    }
    let parsed: CfResponse<Vec<CfFile>> =
        serde_json::from_str(&text).with_context(|| "CurseForge returned bad files JSON")?;
    Ok(parsed.data)
}

/// Download one CurseForge file into `game_dir/mods` and save its metadata.
pub fn install_file(
    client: &Client,
    game_dir: &Path,
    cf_mod: &CfMod,
    file: &CfFile,
) -> Result<ModInstall> {
    let filename = mods::safe_jar_filename(&file.file_name)?;
    let mods_dir = game_dir.join("mods");
    fs::create_dir_all(&mods_dir)?;
    let dest = mods_dir.join(filename);
    // Turn the mod back on when a new file replaces a disabled copy.
    let _ = fs::remove_file(mods_dir.join(format!("{filename}.disabled")));
    let size = (file.file_length > 0).then_some(file.file_length);
    let downloaded = ensure_download(
        client,
        &file_download_url(file),
        &dest,
        Checksums {
            sha1: file.sha1(),
            sha512: None,
            size,
            quick_skip: false,
        },
    )
    .with_context(|| format!("Could not download {} from CurseForge", file.file_name))?;

    let title = if cf_mod.name.trim().is_empty() {
        format!("CurseForge mod {}", cf_mod.id)
    } else {
        cf_mod.name.clone()
    };
    let slug = if cf_mod.slug.trim().is_empty() {
        format!("cf-{}", cf_mod.id)
    } else {
        cf_mod.slug.clone()
    };
    let project_id = format!("cf-{}", cf_mod.id);
    let display = if file.display_name.trim().is_empty() {
        file.file_name.clone()
    } else {
        file.display_name.clone()
    };

    let mut meta = mods::load_meta(game_dir);
    // Remove an older file of the same mod if the new version has a different name.
    let old_names: Vec<String> = meta
        .iter()
        .filter(|(name, item)| item.project_id == project_id && name.as_str() != filename)
        .map(|(name, _)| name.clone())
        .collect();
    for old in old_names {
        meta.remove(&old);
        let _ = fs::remove_file(mods::mod_file_path(&mods_dir, &old, true));
        let _ = fs::remove_file(mods::mod_file_path(&mods_dir, &old, false));
    }
    meta.insert(
        filename.to_owned(),
        ModMeta {
            project_id,
            slug: slug.clone(),
            title: title.clone(),
            version_number: display.clone(),
            version_id: file.id.to_string(),
            source: "curseforge".to_owned(),
        },
    );
    mods::save_meta(game_dir, &meta)?;

    Ok(ModInstall {
        slug,
        name: title,
        version: display,
        path: dest,
        downloaded,
    })
}

/// Install the newest matching CurseForge file for a numeric mod id.
pub fn install_latest(
    client: &Client,
    game_dir: &Path,
    mod_id: u32,
    mc_version: &str,
    loader: &str,
) -> Result<ModInstall> {
    let cf_mod = fetch_mod(client, mod_id)?;
    let files = list_files(client, mod_id, mc_version, loader)?;
    let file = files.first().with_context(|| {
        format!(
            "CurseForge mod {} has no {loader} file for Minecraft {mc_version}",
            cf_mod.id
        )
    })?;
    install_file(client, game_dir, &cf_mod, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cdn_url_uses_thousand_split_and_encodes_name() {
        assert_eq!(
            cdn_url(1234567, "my mod+1.jar"),
            "https://mediafilez.forgecdn.net/files/1234/567/my%20mod%2B1.jar"
        );
        assert_eq!(cdn_url(42, "a.jar"), "https://mediafilez.forgecdn.net/files/0/42/a.jar");
    }

    #[test]
    fn download_url_prefers_api_link() {
        let mut file = CfFile {
            id: 55,
            mod_id: 1,
            display_name: String::new(),
            file_name: "x.jar".to_owned(),
            release_type: 1,
            file_date: String::new(),
            file_length: 0,
            download_count: 0,
            download_url: Some("https://edge.forgecdn.net/x.jar".to_owned()),
            hashes: vec![CfHash {
                value: "abc".to_owned(),
                algo: 1,
            }],
            game_versions: Vec::new(),
        };
        assert_eq!(file_download_url(&file), "https://edge.forgecdn.net/x.jar");
        file.download_url = Some("  ".to_owned());
        assert_eq!(file_download_url(&file), cdn_url(55, "x.jar"));
        assert_eq!(file.sha1(), Some("abc"));
        assert_eq!(file.release_label(), "release");
    }

    #[test]
    fn category_keys_map_to_curseforge_categories() {
        let category = |id: u32, name: &str, slug: &str| CfCategory {
            id,
            name: name.to_owned(),
            slug: slug.to_owned(),
        };
        let performance = category(409, "Performance", "optimization");
        let utility = category(421, "Utility & QoL", "utility-qol");
        let library = category(406, "API and Library", "library-api");
        let worldgen = category(418, "World Gen", "world-gen");
        let tools = category(428, "Armor, Tools, and Weapons", "armor-weapons-tools");
        let magic = category(420, "Magic", "magic");
        assert!(category_matches("optimization", &performance));
        assert!(category_matches("utility", &utility));
        assert!(category_matches("library", &library));
        assert!(category_matches("worldgen", &worldgen));
        assert!(category_matches("equipment", &tools));
        assert!(category_matches("magic", &magic));
        assert!(!category_matches("magic", &utility));
        assert!(!category_matches("all", &magic));
        assert!(!category_matches("unknown", &magic));
    }

    #[test]
    fn key_validation_rejects_empty_and_spaces() {
        assert!(save_key("   ").is_err());
        assert!(save_key("bad key with spaces").is_err());
    }
}

//! Fetches the FPS mod set from Modrinth. Files come from the mod authors' own CDN.

use crate::minecraft::{ensure_download, Checksums};
use anyhow::{bail, Context, Result};
use reqwest::blocking::Client;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The compiled Noir mod (FPS presets, HUD, cosmetics) is embedded so a single
/// launcher binary is enough for a new player. It is our own code, built from `mod/`.
const BUNDLED_MOD: &[u8] = include_bytes!("../assets/noir-client-0.1.0.jar");
pub const BUNDLED_MOD_FILENAME: &str = "noir-client-0.1.0.jar";
pub const BUNDLED_MOD_VERSION: &str = "0.1.0";

/// Write the embedded Noir mod into `mods/` if it is missing or different.
pub fn install_bundled_mod(game_dir: &Path) -> Result<ModInstall> {
    let mods_dir = game_dir.join("mods");
    std::fs::create_dir_all(&mods_dir)
        .with_context(|| format!("Could not create {}", mods_dir.display()))?;
    let dest = mods_dir.join(BUNDLED_MOD_FILENAME);
    let downloaded = match std::fs::read(&dest) {
        Ok(existing) if existing == BUNDLED_MOD => false,
        _ => {
            let tmp = dest.with_extension("jar.tmp");
            std::fs::write(&tmp, BUNDLED_MOD)
                .with_context(|| format!("Could not write {}", tmp.display()))?;
            std::fs::rename(&tmp, &dest)
                .with_context(|| format!("Could not move the Noir mod to {}", dest.display()))?;
            true
        }
    };
    Ok(ModInstall {
        slug: "noir-client".to_owned(),
        name: "Noir Client".to_owned(),
        version: BUNDLED_MOD_VERSION.to_owned(),
        path: dest,
        downloaded,
    })
}

/// Sodium, Lithium, FerriteCore, Entity Culling, ImmediatelyFast, More Culling,
/// BadOptimizations, Krypton, plus the Fabric API and Cloth Config they need.
pub const FPS_MODS: &[&str] = &[
    "fabric-api",
    "cloth-config",
    "sodium",
    "lithium",
    "ferrite-core",
    "entityculling",
    "immediatelyfast",
    "moreculling",
    "badoptimizations",
    "krypton",
];

#[derive(Debug, Clone)]
pub struct ModInstall {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    pub downloaded: bool,
}

#[derive(Debug, Deserialize)]
struct ModrinthVersion {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version_number: String,
    #[serde(default)]
    files: Vec<ModFile>,
}

#[derive(Debug, Deserialize)]
struct ModFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    hashes: HashMap<String, String>,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct ModrinthProject {
    #[serde(default)]
    title: String,
}

/// Download the best available Fabric build of each mod for the given game version.
pub fn install_fps_mods(
    client: &Client,
    game_dir: &Path,
    mc_version: &str,
) -> Result<Vec<ModInstall>> {
    let mods_dir = game_dir.join("mods");
    std::fs::create_dir_all(&mods_dir)
        .with_context(|| format!("Could not create {}", mods_dir.display()))?;

    let mut installed = Vec::new();
    for slug in FPS_MODS {
        let install = install_one(client, &mods_dir, slug, mc_version)
            .with_context(|| format!("Could not install mod `{slug}` for Minecraft {mc_version}"))?;
        installed.push(install);
    }
    Ok(installed)
}

fn install_one(client: &Client, mods_dir: &Path, slug: &str, mc_version: &str) -> Result<ModInstall> {
    let url = format!("https://api.modrinth.com/v2/project/{slug}/version");
    let loaders = "[\"fabric\"]".to_owned();
    let game_versions = format!("[\"{mc_version}\"]");

    let response = client
        .get(&url)
        .query(&[("loaders", loaders.as_str()), ("game_versions", game_versions.as_str())])
        .send()
        .with_context(|| format!("Modrinth request failed for {slug}"))?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!(
            "Modrinth returned HTTP {} for {slug}: {}",
            status.as_u16(),
            text.trim().chars().take(160).collect::<String>()
        );
    }

    let versions: Vec<ModrinthVersion> = serde_json::from_str(&text)
        .with_context(|| format!("Modrinth returned bad JSON for {slug}"))?;
    let version = versions.first().with_context(|| {
        format!("No Fabric build of {slug} is available for Minecraft {mc_version}")
    })?;

    let file = version
        .files
        .iter()
        .find(|file| file.primary)
        .or_else(|| version.files.first())
        .with_context(|| format!("No downloadable file for {slug}"))?;

    let filename = file.filename.trim();
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.starts_with('.')
    {
        bail!("Modrinth returned an unsafe file name for {slug}: `{filename}`");
    }

    let sha512 = file
        .hashes
        .get("sha512")
        .map(String::as_str)
        .filter(|hash| !hash.is_empty())
        .with_context(|| format!("Modrinth gave no sha512 hash for {slug}"))?;

    let dest = mods_dir.join(filename);
    let downloaded = ensure_download(
        client,
        &file.url,
        &dest,
        Checksums {
            sha1: None,
            sha512: Some(sha512),
            size: file.size,
            quick_skip: false,
        },
    )?;

    let display_name = if version.name.trim().is_empty() {
        project_title(client, slug).unwrap_or_else(|| slug.to_owned())
    } else {
        version.name.clone()
    };

    Ok(ModInstall {
        slug: (*slug).to_owned(),
        name: display_name,
        version: version.version_number.clone(),
        path: dest,
        downloaded,
    })
}

fn project_title(client: &Client, slug: &str) -> Option<String> {
    let response = client
        .get(format!("https://api.modrinth.com/v2/project/{slug}"))
        .send()
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let project: ModrinthProject = response.json().ok()?;
    (!project.title.trim().is_empty()).then_some(project.title)
}

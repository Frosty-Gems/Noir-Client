//! Minecraft + Fabric setup and launch planning.
//!
//! The launcher never ships Mojang files. It downloads the client, libraries,
//! natives, assets, and Fabric Loader from their official sources at run time.

use crate::loader::Loader;
use anyhow::{bail, Context, Result};
use regex::Regex;
use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::Value;
use sha1::Sha1;
use sha2::{Digest, Sha512};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use zip::ZipArchive;

pub const VERSION_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const RESOURCES_URL: &str = "https://resources.download.minecraft.net";
const DEFAULT_LIBRARY_URL: &str = "https://libraries.minecraft.net/";
const FABRIC_MAVEN_URL: &str = "https://maven.fabricmc.net/";
const FABRIC_PROFILE_URL: &str = "https://meta.fabricmc.net/v2/versions/loader";
const ASSET_WORKERS: usize = 8;

/// Authentication values passed to the game. `uuid` has no dashes.
#[derive(Debug, Clone)]
pub struct Auth {
    pub player_name: String,
    pub uuid: String,
    pub access_token: String,
    pub user_type: String,
}

/// Which mods `prepare` may change in the instance folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSetup {
    /// Normal launch: install the automatic mods (OneClient's bundles when it
    /// has them for this version, otherwise the FPS mod list) and the embedded Noir mod.
    Default,
    /// Imported instance: keep the pack's mods and add only the embedded Noir mod.
    BundledOnly,
    /// Do not install or remove any mods.
    None,
}

/// A fully resolved Java command. `args` includes JVM args, main class, and game args.
#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub java: Option<PathBuf>,
    pub args: Vec<String>,
    pub game_dir: PathBuf,
    pub main_class: String,
    pub classpath_entries: usize,
    pub mods_installed: usize,
}

/// Progress sink for `prepare`: `Some` forwards lines to a UI, `None` prints to stdout.
pub type Progress<'a> = &'a dyn Fn(&str);

fn note(progress: Option<Progress<'_>>, message: impl AsRef<str>) {
    let message = message.as_ref();
    match progress {
        Some(callback) => callback(message),
        None => println!("{message}"),
    }
}

#[derive(Debug, Clone)]
pub struct Checksums<'a> {
    pub sha1: Option<&'a str>,
    pub sha512: Option<&'a str>,
    pub size: Option<u64>,
    /// Trust an existing file when its size matches. Only for content-addressed assets.
    pub quick_skip: bool,
}

impl<'a> Checksums<'a> {
    pub const NONE: Checksums<'static> = Checksums {
        sha1: None,
        sha512: None,
        size: None,
        quick_skip: false,
    };
}

#[derive(Debug, Deserialize)]
struct VersionManifest {
    versions: Vec<VersionEntry>,
}

/// One entry of the Mojang version manifest. `version_type` is `release`,
/// `snapshot`, `old_beta`, or `old_alpha`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct VersionEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub version_type: String,
    #[serde(default)]
    pub url: String,
}

/// Fetch every Minecraft version Mojang lists (releases, snapshots, betas, alphas).
pub fn list_versions(client: &Client) -> Result<Vec<VersionEntry>> {
    let manifest: VersionManifest = fetch_json(client, VERSION_MANIFEST_URL)?;
    Ok(manifest.versions)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VersionJson {
    #[allow(dead_code)]
    id: String,
    #[serde(rename = "type")]
    version_type: String,
    main_class: String,
    #[serde(default)]
    java_version: Option<JavaVersion>,
    assets: String,
    #[serde(default)]
    asset_index: AssetIndexRef,
    downloads: VersionDownloads,
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    arguments: Option<Arguments>,
    #[serde(default)]
    minecraft_arguments: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct JavaVersion {
    #[serde(default)]
    major_version: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssetIndexRef {
    #[serde(default)]
    id: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct VersionDownloads {
    client: DownloadInfo,
    #[serde(default)]
    server: Option<DownloadInfo>,
}

#[derive(Debug, Clone, Deserialize)]
struct DownloadInfo {
    url: String,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct Library {
    name: String,
    #[serde(default)]
    downloads: Option<LibraryDownloads>,
    #[serde(default)]
    natives: Option<HashMap<String, String>>,
    #[serde(default)]
    rules: Option<Vec<Rule>>,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct LibraryDownloads {
    #[serde(default)]
    artifact: Option<Artifact>,
    #[serde(default)]
    classifiers: Option<HashMap<String, Artifact>>,
}

#[derive(Debug, Clone, Deserialize)]
struct Artifact {
    #[serde(default)]
    path: Option<String>,
    url: String,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
struct Rule {
    action: String,
    #[serde(default)]
    os: Option<OsRule>,
    #[serde(default)]
    features: Option<HashMap<String, bool>>,
}

#[derive(Debug, Clone, Deserialize)]
struct OsRule {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arch: Option<String>,
    #[serde(default)]
    version: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Arguments {
    #[serde(default)]
    game: Option<Vec<Value>>,
    #[serde(default)]
    jvm: Option<Vec<Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FabricProfile {
    #[serde(default)]
    id: String,
    main_class: String,
    #[serde(default)]
    libraries: Vec<FabricLibrary>,
}

#[derive(Debug, Deserialize)]
struct FabricLibrary {
    name: String,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AssetIndexFile {
    objects: HashMap<String, AssetObject>,
}

#[derive(Debug, Clone, Deserialize)]
struct AssetObject {
    hash: String,
    size: u64,
}

/// Download `url` to `dest` unless a valid copy is already there. Returns true if downloaded.
pub fn ensure_download(
    client: &Client,
    url: &str,
    dest: &Path,
    checksums: Checksums<'_>,
) -> Result<bool> {
    if dest.is_file() {
        let metadata = fs::metadata(dest)
            .with_context(|| format!("Could not read {}", dest.display()))?;
        // Assets are content-addressed, so the exact expected size is enough here.
        if checksums.quick_skip && checksums.size.is_some_and(|size| metadata.len() == size) {
            return Ok(false);
        }
        if !checksums.quick_skip && verify_file(dest, &checksums)? {
            return Ok(false);
        }
    }

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Could not create {}", parent.display()))?;
    }

    let file_name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("download");
    let part = dest.with_file_name(format!("{file_name}.part"));
    let _ = fs::remove_file(&part);

    let mut response = client
        .get(url)
        .send()
        .with_context(|| format!("Could not start download: {url}"))?;
    if !response.status().is_success() {
        bail!(
            "Download failed with HTTP {} for {url}",
            response.status().as_u16()
        );
    }

    let mut file = File::create(&part)
        .with_context(|| format!("Could not create {}", part.display()))?;
    io::copy(&mut response, &mut file)
        .with_context(|| format!("Download was interrupted: {url}"))?;
    drop(file);

    if !verify_file(&part, &checksums)? {
        let _ = fs::remove_file(&part);
        bail!("Downloaded file failed its size or hash check: {url}");
    }

    fs::rename(&part, dest)
        .with_context(|| format!("Could not move download into {}", dest.display()))?;
    Ok(true)
}

fn verify_file(path: &Path, checksums: &Checksums<'_>) -> Result<bool> {
    let metadata = fs::metadata(path)?;
    if let Some(size) = checksums.size {
        if metadata.len() != size {
            return Ok(false);
        }
    }

    if checksums.sha1.is_none() && checksums.sha512.is_none() {
        return Ok(true);
    }

    let mut file = File::open(path)?;
    let mut sha1 = checksums.sha1.map(|_| Sha1::new());
    let mut sha512 = checksums.sha512.map(|_| Sha512::new());
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        if let Some(hasher) = sha1.as_mut() {
            hasher.update(&buffer[..read]);
        }
        if let Some(hasher) = sha512.as_mut() {
            hasher.update(&buffer[..read]);
        }
    }

    if let (Some(expected), Some(hasher)) = (checksums.sha1, sha1) {
        if hex::encode(hasher.finalize()) != expected.to_ascii_lowercase() {
            return Ok(false);
        }
    }
    if let (Some(expected), Some(hasher)) = (checksums.sha512, sha512) {
        if hex::encode(hasher.finalize()) != expected.to_ascii_lowercase() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn fetch_json_text(client: &Client, url: &str) -> Result<String> {
    let response = client
        .get(url)
        .send()
        .with_context(|| format!("Could not reach {url}"))?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!(
            "Request failed with HTTP {} for {url}: {}",
            status.as_u16(),
            text.trim().chars().take(160).collect::<String>()
        );
    }
    Ok(text)
}

fn fetch_json<T: for<'de> Deserialize<'de>>(client: &Client, url: &str) -> Result<T> {
    let text = fetch_json_text(client, url)?;
    serde_json::from_str(&text).with_context(|| format!("Unexpected JSON from {url}"))
}

/// Version data changes rarely. A fresh local copy saves two network round
/// trips on every launch so the game can start sooner.
const CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);

fn cache_dir() -> PathBuf {
    crate::config::noir_root().join("cache")
}

/// Cache file for a URL. The name is a hash, so any URL is safe on disk.
fn cache_file_for(url: &str) -> PathBuf {
    let digest = Sha1::digest(url.as_bytes());
    cache_dir().join(format!("{}.json", hex::encode(digest)))
}

/// Text of a saved copy, when it is younger than `max_age`.
fn read_cache_text(path: &Path, max_age: std::time::Duration) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    let age = metadata.modified().ok()?.elapsed().ok()?;
    if age > max_age {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn write_cache_text(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, text);
}

/// Fetch JSON with a short-lived local cache. A saved copy is used while it is
/// fresh, and an older saved copy is the fallback when the network is down.
fn fetch_json_cached<T: for<'de> Deserialize<'de>>(
    client: &Client,
    url: &str,
    max_age: std::time::Duration,
) -> Result<T> {
    let path = cache_file_for(url);
    if let Some(text) = read_cache_text(&path, max_age) {
        if let Ok(value) = serde_json::from_str(&text) {
            return Ok(value);
        }
    }
    match fetch_json_text(client, url) {
        Ok(text) => {
            write_cache_text(&path, &text);
            serde_json::from_str(&text).with_context(|| format!("Unexpected JSON from {url}"))
        }
        Err(error) => {
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(value) = serde_json::from_str(&text) {
                    return Ok(value);
                }
            }
            Err(error)
        }
    }
}

/// Prepare files and return the full Java command. Does not start the game.
/// Fetch a URL's JSON without using the saved copy, then replace the saved
/// copy. Used when the saved manifest is too old to list the wanted version.
fn fetch_json_refresh<T: for<'de> Deserialize<'de>>(client: &Client, url: &str) -> Result<T> {
    let path = cache_file_for(url);
    let text = fetch_json_text(client, url)?;
    write_cache_text(&path, &text);
    serde_json::from_str(&text).with_context(|| format!("Unexpected JSON from {url}"))
}

#[allow(clippy::too_many_arguments)]
pub fn prepare(
    client: &Client,
    game_dir: &Path,
    mc_version: &str,
    // Mod loader to install: Vanilla, Fabric, Quilt, Forge, or NeoForge.
    loader: Loader,
    // Loader version to pin (for example a modpack's Forge or Fabric version).
    loader_version: Option<&str>,
    mod_setup: ModSetup,
    auth: &Auth,
    memory: &str,
    server: Option<&str>,
    extra_jvm_args: &[String],
    window: Option<(u32, u32)>,
    optimize: crate::optimize::LaunchOptimization,
    progress: Option<Progress<'_>>,
) -> Result<LaunchPlan> {
    fs::create_dir_all(game_dir)
        .with_context(|| format!("Could not create game directory {}", game_dir.display()))?;
    let loader_version = match loader_version.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => Some(validate_loader_version(value)?),
        None => None,
    };
    let loader_version = loader_version.as_deref();

    note(progress, format!("Reading Minecraft {mc_version} manifest..."));
    let mut manifest: VersionManifest = fetch_json_cached(client, VERSION_MANIFEST_URL, CACHE_TTL)?;
    if !manifest.versions.iter().any(|version| version.id == mc_version) {
        // A saved copy can be up to 6 hours old. Ask Mojang again once so a
        // version released today still launches.
        if let Ok(fresh) = fetch_json_refresh::<VersionManifest>(client, VERSION_MANIFEST_URL) {
            manifest = fresh;
        }
    }
    let entry = manifest
        .versions
        .iter()
        .find(|version| version.id == mc_version)
        .with_context(|| format!("Minecraft version {mc_version} was not found in the manifest"))?;
    let version: VersionJson = fetch_json_cached(client, &entry.url, CACHE_TTL)?;
    let java_arch = required_java_arch(&version);

    let version_dir = game_dir.join("versions").join(mc_version);
    fs::create_dir_all(&version_dir)?;

    let client_jar = version_dir.join(format!("{mc_version}.jar"));
    note(progress, "Checking the Minecraft client jar...");
    ensure_download(
        client,
        &version.downloads.client.url,
        &client_jar,
        Checksums {
            sha1: version.downloads.client.sha1.as_deref(),
            sha512: None,
            size: version.downloads.client.size,
            quick_skip: false,
        },
    )?;

    download_assets(client, game_dir, &version, progress)?;

    let libraries_dir = game_dir.join("libraries");
    let natives_dir = game_dir.join("natives");
    fs::create_dir_all(&natives_dir)?;

    note(progress, "Checking libraries and natives...");
    let features = HashMap::new();
    let mut classpath: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    // Loader libraries go first so newer copies (for example ASM) win over vanilla copies.
    let mut loader_groups_artifacts: HashSet<String> = HashSet::new();
    let mut overlay: Option<LoaderOverlay> = None;

    match loader {
        Loader::Vanilla => {}
        Loader::Fabric => {
            let fabric_loader = loader_version.unwrap_or(crate::config::DEFAULT_FABRIC_LOADER);
            let fabric_url = format!(
                "{FABRIC_PROFILE_URL}/{mc_version}/{fabric_loader}/profile/json"
            );
            match fetch_json::<FabricProfile>(client, &fabric_url) {
                Ok(found) => {
                    let id = if found.id.trim().is_empty() {
                        format!("noir-{mc_version}-fabric-{fabric_loader}")
                    } else {
                        found.id.clone()
                    };
                    overlay = Some(LoaderOverlay {
                        id,
                        main_class: found.main_class.clone(),
                        libraries: found
                            .libraries
                            .iter()
                            .map(|item| Library {
                                name: item.name.clone(),
                                downloads: None,
                                natives: None,
                                rules: None,
                                url: item.url.clone(),
                            })
                            .collect(),
                        extra_jvm: Vec::new(),
                        extra_game: Vec::new(),
                        default_base: FABRIC_MAVEN_URL,
                    });
                }
                Err(_) => note(
                    progress,
                    format!(
                        "Fabric Loader is not available for Minecraft {mc_version}. Starting it without a loader."
                    ),
                ),
            }
        }
        Loader::Quilt => match quilt_overlay(client, mc_version, loader_version) {
            Ok(found) => overlay = Some(found),
            Err(error) => note(
                progress,
                format!(
                    "Quilt Loader is not available for Minecraft {mc_version} ({error:#}). Starting it without a loader."
                ),
            ),
        },
        Loader::Forge => {
            note(progress, format!("Preparing Forge for Minecraft {mc_version}..."));
            overlay = Some(forge_overlay(client, game_dir, mc_version, loader_version, progress)?);
        }
        Loader::NeoForge => {
            note(progress, format!("Preparing NeoForge for Minecraft {mc_version}..."));
            overlay = Some(neoforge_overlay(client, game_dir, mc_version, loader_version, progress)?);
        }
    }

    if let Some(found) = &overlay {
        for library in &found.libraries {
            install_library(
                client,
                &libraries_dir,
                &natives_dir,
                library,
                found.default_base,
                &features,
                &mut classpath,
                &mut seen,
            )?;
            if let Some(group_artifact) = maven_group_artifact(&library.name) {
                loader_groups_artifacts.insert(group_artifact);
            }
        }
    }

    for library in &version.libraries {
        if let Some(group_artifact) = maven_group_artifact(&library.name) {
            if loader_groups_artifacts.contains(&group_artifact) {
                continue;
            }
        }
        install_library(
            client,
            &libraries_dir,
            &natives_dir,
            library,
            DEFAULT_LIBRARY_URL,
            &features,
            &mut classpath,
            &mut seen,
        )?;
    }

    if seen.insert(client_jar.to_string_lossy().into_owned()) {
        classpath.push(client_jar.clone());
    }

    let mut mods_installed = 0usize;
    match mod_setup {
        ModSetup::None => {
            note(progress, "Skipping automatic mods.");
        }
        ModSetup::BundledOnly => {
            if overlay.is_some() && loader.installs_fps_mods() {
                match crate::mods::bundled_mod_for(mc_version) {
                    Some(build) => {
                        let bundled = crate::mods::install_bundled_mod(game_dir, build)?;
                        note(
                            progress,
                            format!(
                                "  {} Noir Client mod {} for Minecraft {} (embedded)",
                                if bundled.downloaded { "+" } else { "=" },
                                bundled.version,
                                mc_version
                            ),
                        );
                        mods_installed = 1;
                    }
                    None => note(
                        progress,
                        format!(
                            "The Noir menu mod has no build for Minecraft {mc_version}. Existing mods are kept."
                        ),
                    ),
                }
            } else {
                note(progress, "Keeping the mods that came with this instance.");
            }
        }
        ModSetup::Default if overlay.is_none() => {
            crate::mods::remove_bundled_mod(game_dir);
            note(progress, "Skipping mods: no compatible loader was found for this version.");
        }
        ModSetup::Default if loader.installs_fps_mods() => {
            // OneClient's bundle mods (HUD, Performance, QoL, Utility) are the
            // main mod set when OneClient ships them for this Minecraft version.
            let oneclient = match crate::mods::install_oneclient_bundles(
                client, game_dir, mc_version, progress,
            ) {
                Ok(installed) => installed,
                Err(error) => {
                    note(
                        progress,
                        format!("Could not install the OneClient mod set: {error:#}"),
                    );
                    None
                }
            };
            let automatic_mods = if let Some(oneclient) = oneclient {
                note(
                    progress,
                    format!(
                        "OneClient bundles ready: {} bundles, {} mods, {} shaderpacks ({} downloaded, {} overrides){}.",
                        oneclient.bundles,
                        oneclient.mods,
                        oneclient.shaderpacks,
                        oneclient.downloaded,
                        oneclient.overrides,
                        if oneclient.failed > 0 {
                            format!(
                                ", {} files failed and will be tried again next launch",
                                oneclient.failed
                            )
                        } else {
                            String::new()
                        }
                    ),
                );
                oneclient.mods
            } else if crate::mods::oneclient_installed(game_dir) {
                // The bundle list could not be read this time. The pinned bundle
                // files are still in mods/, so adding the FPS list could load two
                // copies of the same mod.
                note(
                    progress,
                    "OneClient's files are already in this instance, so the built-in FPS mod list is not added. The OneClient bundle list was not available for this launch.",
                );
                crate::mods::installed_mods(game_dir)
                    .map(|mods| mods.len())
                    .unwrap_or(0)
            } else {
                note(
                    progress,
                    format!(
                        "OneClient bundles are not available for Minecraft {mc_version}. Installing FPS mods from Modrinth..."
                    ),
                );
                let installed = crate::mods::install_fps_mods(client, game_dir, mc_version)?;
                for item in &installed {
                    note(
                        progress,
                        format!(
                            "  {} {} {}",
                            if item.downloaded { "+" } else { "=" },
                            item.name,
                            item.version
                        ),
                    );
                }
                if installed.is_empty() {
                    note(
                        progress,
                        format!(
                            "No automatic FPS mods are available for Minecraft {mc_version}. Optimized Java flags and options.txt are still applied."
                        ),
                    );
                }
                installed.len()
            };
            // Install the embedded Noir mod build for this Minecraft version. Any
            // other copy in mods/ is removed first so Fabric never loads two Noir mods.
            let bundled = match crate::mods::bundled_mod_for(mc_version) {
                Some(build) => Some(crate::mods::install_bundled_mod(game_dir, build)?),
                None => {
                    crate::mods::remove_bundled_mod(game_dir);
                    None
                }
            };
            match &bundled {
                Some(bundled) => note(
                    progress,
                    format!(
                        "  {} Noir Client mod {} for Minecraft {} (embedded)",
                        if bundled.downloaded { "+" } else { "=" },
                        bundled.version,
                        mc_version
                    ),
                ),
                None => note(
                    progress,
                    format!(
                        "The Noir menu mod has no build for Minecraft {}. This version launches with the automatic mods only.",
                        mc_version
                    ),
                ),
            }
            mods_installed = automatic_mods + usize::from(bundled.is_some());
        }
        ModSetup::Default => {
            crate::mods::remove_bundled_mod(game_dir);
        note(
            progress,
            format!(
                "Installing optional FPS mods for {} from Modrinth...",
                loader.short()
            ),
        );
        let installed = crate::mods::install_fps_mods_for(client, game_dir, mc_version, loader)?;
        for item in &installed {
            note(
                progress,
                format!(
                    "  {} {} {}",
                    if item.downloaded { "+" } else { "=" },
                    item.name,
                    item.version
                ),
            );
        }
        if installed.is_empty() {
            note(
                progress,
                format!(
                    "No automatic FPS mods are available for {} {}. Optimized Java flags and options.txt are still applied.",
                    loader.short(),
                    mc_version
                ),
            );
        } else {
            note(
                progress,
                format!(
                    "{} optional FPS mod(s) ready. Add more mods from the Add Mods page.",
                    installed.len()
                ),
            );
        }
            mods_installed = installed.len();
        }
    }

    if let Some(path) = crate::optimize::ensure_options(game_dir, mc_version, optimize.fps_preset)?
    {
        note(
            progress,
            format!(
                "Wrote optimized options.txt ({}) with the {} preset.",
                path.display(),
                optimize.fps_preset.label()
            ),
        );
    }

    let game_dir_abs = absolute(game_dir)?;
    let assets_dir = game_dir_abs.join("assets");
    let natives_abs = absolute(&natives_dir)?;
    let classpath_string = std::env::join_paths(&classpath)
        .context("Could not build the Java classpath")?
        .to_string_lossy()
        .into_owned();

    let version_name = match overlay.as_ref() {
        Some(found) if !found.id.trim().is_empty() => found.id.clone(),
        Some(_) => format!("noir-{mc_version}-{}", loader.key()),
        None => format!("noir-{mc_version}-vanilla"),
    };

    let mut vars: HashMap<String, String> = HashMap::new();
    let add = |vars: &mut HashMap<String, String>, key: &str, value: String| {
        vars.insert(key.to_owned(), value);
    };
    add(&mut vars, "natives_directory", natives_abs.to_string_lossy().into_owned());
    add(&mut vars, "launcher_name", "noir".to_owned());
    add(&mut vars, "launcher_version", env!("CARGO_PKG_VERSION").to_owned());
    add(&mut vars, "classpath", classpath_string);
    add(&mut vars, "auth_player_name", auth.player_name.clone());
    add(&mut vars, "auth_uuid", auth.uuid.clone());
    add(&mut vars, "auth_access_token", auth.access_token.clone());
    add(&mut vars, "auth_xuid", String::new());
    add(&mut vars, "clientid", "noir".to_owned());
    add(&mut vars, "user_type", auth.user_type.clone());
    add(&mut vars, "version_name", version_name.clone());
    add(&mut vars, "version_type", version.version_type.clone());
    add(&mut vars, "game_directory", game_dir_abs.to_string_lossy().into_owned());
    add(&mut vars, "assets_root", assets_dir.to_string_lossy().into_owned());
    add(&mut vars, "assets_index_name", version.assets.clone());
    add(&mut vars, "user_properties", "{}".to_owned());
    add(&mut vars, "library_directory", absolute(&libraries_dir)?.to_string_lossy().into_owned());
    add(&mut vars, "classpath_separator", std::path::MAIN_SEPARATOR.to_string());

    let mut jvm_args: Vec<String> = match version.arguments.as_ref().and_then(|args| args.jvm.as_ref()) {
        Some(items) => expand_arguments(items, &features, &vars)?,
        None => Vec::new(),
    };
    if let Some(found) = &overlay {
        if !found.extra_jvm.is_empty() {
            jvm_args.extend(expand_arguments(&found.extra_jvm, &features, &vars)?);
        }
    }
    ensure_macos_jvm_arg(&mut jvm_args, cfg!(target_os = "macos"));
    if !jvm_args.iter().any(|arg| arg == "-cp" || arg == "-classpath") {
        jvm_args.push("-cp".to_owned());
        jvm_args.push(vars["classpath"].clone());
    }
    // Old versions have no `arguments` block, so the natives path must be added by hand.
    if !jvm_args
        .iter()
        .any(|arg| arg.starts_with("-Djava.library.path="))
    {
        jvm_args.push(format!(
            "-Djava.library.path={}",
            vars["natives_directory"]
        ));
    }

    let mut game_args: Vec<String> = match version.arguments.as_ref().and_then(|args| args.game.as_ref()) {
        Some(items) => expand_arguments(items, &features, &vars)?,
        None => version
            .minecraft_arguments
            .as_deref()
            .unwrap_or_default()
            .split_whitespace()
            .map(|part| substitute(part, &vars))
            .collect(),
    };
    if let Some(found) = &overlay {
        if !found.extra_game.is_empty() {
            game_args.extend(expand_arguments(&found.extra_game, &features, &vars)?);
        }
    }

    if let Some(address) = server.map(str::trim).filter(|address| !address.is_empty()) {
        if supports_quick_play(mc_version) {
            game_args.push("--quickPlayMultiplayer".to_owned());
            game_args.push(address.to_owned());
        } else {
            let (host, port) = match address.rsplit_once(':') {
                Some((host, port)) => (host, port),
                None => (address, "25565"),
            };
            game_args.push("--server".to_owned());
            game_args.push(host.to_owned());
            game_args.push("--port".to_owned());
            game_args.push(port.to_owned());
        }
    }

    if let Some((width, height)) = window {
        if width >= 320 && height >= 240 {
            game_args.push("--width".to_owned());
            game_args.push(width.to_string());
            game_args.push("--height".to_owned());
            game_args.push(height.to_string());
        }
    }

    let main_class = overlay
        .as_ref()
        .map(|found| found.main_class.clone())
        .unwrap_or_else(|| version.main_class.clone());

    // Pick the Java version this game version needs. Download a private runtime when missing.
    let required_java = version
        .java_version
        .as_ref()
        .and_then(|java| java.major_version)
        .map(normalize_java_major)
        .unwrap_or_else(|| required_java_for(mc_version));

    let mut args = Vec::new();
    args.push(format!("-Xmx{memory}"));
    if optimize.jvm {
        args.extend(crate::optimize::tuned_jvm_args(
            memory,
            required_java,
            extra_jvm_args,
        ));
    }
    args.extend(jvm_args);
    for extra in extra_jvm_args {
        let extra = extra.trim();
        if !extra.is_empty() {
            args.push(extra.to_owned());
        }
    }
    args.push(main_class.clone());
    args.extend(game_args);

    let java = match find_java_for_arch(required_java, java_arch) {
        Some(java) => Some(java),
        None => match install_java(client, required_java, progress, java_arch) {
            Ok(java) => Some(java),
            Err(error) => {
                note(
                    progress,
                    format!("Could not install Java {required_java} automatically: {error:#}"),
                );
                None
            }
        },
    };

    Ok(LaunchPlan {
        java,
        args,
        game_dir: game_dir_abs,
        main_class,
        classpath_entries: classpath.len(),
        mods_installed,
    })
}

const QUILT_META_URL: &str = "https://meta.quiltmc.org/v3/versions/loader";
const QUILT_MAVEN_URL: &str = "https://maven.quiltmc.org/repository/release/";
const FORGE_PROMOTIONS_URL: &str =
    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
const FORGE_METADATA_URL: &str =
    "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";
const FORGE_MAVEN_BASE: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const NEOFORGE_METADATA_URL: &str =
    "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
const NEOFORGE_MAVEN_BASE: &str =
    "https://maven.neoforged.net/releases/net/neoforged/neoforge";

/// Libraries, main class, and extra arguments added by a mod loader on top of vanilla.
struct LoaderOverlay {
    id: String,
    main_class: String,
    libraries: Vec<Library>,
    extra_jvm: Vec<Value>,
    extra_game: Vec<Value>,
    default_base: &'static str,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoaderVersionJson {
    #[serde(default)]
    id: String,
    #[serde(default)]
    main_class: String,
    #[serde(default)]
    arguments: Option<Arguments>,
    #[serde(default)]
    libraries: Vec<Library>,
}

#[derive(Debug, Deserialize)]
struct QuiltLoaderEntry {
    loader: QuiltLoaderInfo,
}

#[derive(Debug, Deserialize)]
struct QuiltLoaderInfo {
    version: String,
}

#[derive(Debug, Deserialize)]
struct LoaderPromotions {
    #[serde(default)]
    promos: HashMap<String, String>,
}

/// Download one library (artifact, native classifier, or plain Maven coordinate) and add it to the classpath.
#[allow(clippy::too_many_arguments)]
fn install_library(
    client: &Client,
    libraries_dir: &Path,
    natives_dir: &Path,
    library: &Library,
    default_base: &str,
    features: &HashMap<String, bool>,
    classpath: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
) -> Result<()> {
    if !rules_allow(library.rules.as_deref(), features) {
        return Ok(());
    }
    match &library.downloads {
        Some(downloads) => {
            if let Some(artifact) = &downloads.artifact {
                let relative = match &artifact.path {
                    Some(path) if !path.is_empty() => path.clone(),
                    _ => maven_path(&library.name)?,
                };
                let dest = libraries_dir.join(&relative);
                ensure_download(
                    client,
                    &artifact.url,
                    &dest,
                    Checksums {
                        sha1: artifact.sha1.as_deref(),
                        sha512: None,
                        size: artifact.size,
                        quick_skip: false,
                    },
                )
                .with_context(|| format!("Could not download library {}", library.name))?;
                extract_natives(&dest, natives_dir)
                    .with_context(|| format!("Could not extract natives from {}", dest.display()))?;
                if seen.insert(relative) {
                    classpath.push(dest);
                }
            }

            // Older manifests use a `natives` map plus classifiers.
            if let (Some(natives), Some(classifiers)) = (&library.natives, &downloads.classifiers) {
                if let Some(classifier_pattern) = natives.get(os_key()) {
                    let classifier = classifier_pattern.replace("${arch}", arch_bits());
                    if let Some(artifact) = classifiers.get(&classifier) {
                        let relative = match &artifact.path {
                            Some(path) if !path.is_empty() => path.clone(),
                            _ => format!(
                                "{}-{}.jar",
                                maven_path(&library.name)?.trim_end_matches(".jar"),
                                classifier
                            ),
                        };
                        let dest = libraries_dir.join(&relative);
                        ensure_download(
                            client,
                            &artifact.url,
                            &dest,
                            Checksums {
                                sha1: artifact.sha1.as_deref(),
                                sha512: None,
                                size: artifact.size,
                                quick_skip: false,
                            },
                        )?;
                        extract_natives(&dest, natives_dir)?;
                    }
                }
            }
        }
        None => {
            // Loader-style library entry with only a Maven coordinate and repo URL.
            let relative = maven_path(&library.name)?;
            let base = library
                .url
                .clone()
                .filter(|url| !url.trim().is_empty())
                .unwrap_or_else(|| default_base.to_owned());
            let url = maven_download_url(&base, &relative);
            let dest = libraries_dir.join(&relative);
            ensure_download(client, &url, &dest, Checksums::NONE)
                .with_context(|| format!("Could not download library {}", library.name))?;
            extract_natives(&dest, natives_dir)?;
            if seen.insert(relative) {
                classpath.push(dest);
            }
        }
    }
    Ok(())
}

fn fetch_text(client: &Client, url: &str) -> Result<String> {
    let response = client
        .get(url)
        .send()
        .with_context(|| format!("Could not reach {url}"))?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!(
            "{}",
            format!(
                "Request failed with HTTP {}: {}",
                status.as_u16(),
                text.trim().chars().take(160).collect::<String>()
            )
        );
    }
    Ok(text)
}

/// Accept a loader version made of safe version characters.
fn validate_loader_version(raw: &str) -> Result<String> {
    let value = raw.trim();
    let value = match value.strip_prefix('v') {
        Some(rest) if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) => rest,
        _ => value,
    };
    if value.is_empty()
        || value.len() > 64
        || value
            .chars()
            .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+')))
    {
        bail!("`{raw}` is not a valid loader version.");
    }
    Ok(value.to_owned())
}

fn quilt_overlay(
    client: &Client,
    mc_version: &str,
    wanted_version: Option<&str>,
) -> Result<LoaderOverlay> {
    let loader_version = match wanted_version {
        Some(version) => version.to_owned(),
        None => {
            let list_url = format!("{QUILT_META_URL}/{mc_version}");
            let entries: Vec<QuiltLoaderEntry> = fetch_json(client, &list_url)?;
            entries
                .first()
                .map(|entry| entry.loader.version.clone())
                .filter(|version| !version.trim().is_empty())
                .with_context(|| format!("No Quilt Loader build exists for Minecraft {mc_version}"))?
        }
    };
    let profile_url = format!("{QUILT_META_URL}/{mc_version}/{loader_version}/profile/json");
    let found: FabricProfile = fetch_json(client, &profile_url)?;
    let id = if found.id.trim().is_empty() {
        format!("noir-{mc_version}-quilt-{loader_version}")
    } else {
        found.id.clone()
    };
    Ok(LoaderOverlay {
        id,
        main_class: found.main_class.clone(),
        libraries: found
            .libraries
            .iter()
            .map(|item| Library {
                name: item.name.clone(),
                downloads: None,
                natives: None,
                rules: None,
                url: item.url.clone(),
            })
            .collect(),
        extra_jvm: Vec::new(),
        extra_game: Vec::new(),
        default_base: QUILT_MAVEN_URL,
    })
}

/// Forge version for a Minecraft version, from the official promotions list or Maven metadata.
pub fn resolve_forge_version(client: &Client, mc_version: &str) -> Result<String> {
    if let Ok(promotions) = fetch_json::<LoaderPromotions>(client, FORGE_PROMOTIONS_URL) {
        let recommended = format!("{mc_version}-recommended");
        let latest = format!("{mc_version}-latest");
        if let Some(version) = promotions
            .promos
            .get(&recommended)
            .or_else(|| promotions.promos.get(&latest))
            .filter(|version| !version.trim().is_empty())
        {
            return Ok(version.clone());
        }
    }
    let metadata = fetch_text(client, FORGE_METADATA_URL)?;
    let prefix = format!("{mc_version}-");
    let mut versions: Vec<String> = Vec::new();
    for chunk in metadata.split("<version>").skip(1) {
        if let Some(end) = chunk.find("</version>") {
            let version = chunk[..end].trim();
            if let Some(forge) = version.strip_prefix(&prefix) {
                if !forge.is_empty() && forge.chars().all(|c| c.is_ascii_digit() || c == '.') {
                    versions.push(version.to_owned());
                }
            }
        }
    }
    versions
        .last()
        .map(|version| version[prefix.len()..].to_owned())
        .with_context(|| format!("Forge has no build for Minecraft {mc_version}"))
}

/// NeoForge version prefix for a Minecraft version, for example 1.21.4 -> `21.4.`.
/// NeoForge starts at Minecraft 1.20.2 and does not make 1.20.1 builds.
pub fn neoforge_prefix(mc_version: &str) -> Option<String> {
    let mut parts = mc_version.trim().split('.');
    if parts.next()? != "1" {
        return None;
    }
    let minor: u32 = parts.next()?.parse().ok()?;
    let patch: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if (minor, patch) < (20, 2) {
        return None;
    }
    Some(format!("{minor}.{patch}."))
}

fn numeric_version_parts(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse().unwrap_or(0)
        })
        .collect()
}

/// Newest NeoForge version for a Minecraft version, from the official Maven metadata.
pub fn resolve_neoforge_version(client: &Client, mc_version: &str) -> Result<String> {
    let prefix = neoforge_prefix(mc_version).with_context(|| {
        format!("NeoForge supports Minecraft 1.20.2 and newer releases, not {mc_version}")
    })?;
    let metadata = fetch_text(client, NEOFORGE_METADATA_URL)?;
    let mut matching: Vec<&str> = Vec::new();
    for chunk in metadata.split("<version>").skip(1) {
        if let Some(end) = chunk.find("</version>") {
            let version = chunk[..end].trim();
            if version.starts_with(&prefix) {
                matching.push(version);
            }
        }
    }
    matching.sort_by(|a, b| numeric_version_parts(a).cmp(&numeric_version_parts(b)));
    matching
        .iter()
        .rev()
        .find(|version| !version.contains('-'))
        .or_else(|| matching.last())
        .map(|version| (*version).to_owned())
        .with_context(|| format!("NeoForge has no build for Minecraft {mc_version}"))
}

fn forge_overlay(
    client: &Client,
    game_dir: &Path,
    mc_version: &str,
    wanted_version: Option<&str>,
    progress: Option<Progress<'_>>,
) -> Result<LoaderOverlay> {
    let forge_version = match wanted_version {
        Some(version) => version
            .strip_prefix(&format!("{mc_version}-"))
            .unwrap_or(version)
            .to_owned(),
        None => resolve_forge_version(client, mc_version)?,
    };
    let url = format!(
        "{FORGE_MAVEN_BASE}/{mc_version}-{forge_version}/forge-{mc_version}-{forge_version}-installer.jar"
    );
    let filename = format!("forge-{mc_version}-{forge_version}-installer.jar");
    run_loader_installer(
        client,
        game_dir,
        mc_version,
        &url,
        &filename,
        progress,
        "Forge",
    )
}

fn neoforge_overlay(
    client: &Client,
    game_dir: &Path,
    mc_version: &str,
    wanted_version: Option<&str>,
    progress: Option<Progress<'_>>,
) -> Result<LoaderOverlay> {
    let version = match wanted_version {
        Some(version) => version
            .strip_prefix("neoforge-")
            .unwrap_or(version)
            .to_owned(),
        None => resolve_neoforge_version(client, mc_version)?,
    };
    let url = format!("{NEOFORGE_MAVEN_BASE}/{version}/neoforge-{version}-installer.jar");
    let filename = format!("neoforge-{version}-installer.jar");
    run_loader_installer(
        client,
        game_dir,
        mc_version,
        &url,
        &filename,
        progress,
        "NeoForge",
    )
}

/// Download a Forge/NeoForge installer, run it in headless mode, and read its version profile.
fn run_loader_installer(
    client: &Client,
    game_dir: &Path,
    mc_version: &str,
    url: &str,
    filename: &str,
    progress: Option<Progress<'_>>,
    label: &str,
) -> Result<LoaderOverlay> {
    let installers_dir = game_dir.join("installers");
    fs::create_dir_all(&installers_dir)?;
    let installer = installers_dir.join(filename);
    note(progress, format!("Downloading the {label} installer..."));
    ensure_download(client, url, &installer, Checksums::NONE)
        .with_context(|| format!("Could not download the {label} installer from {url}"))?;

    let profile_id = read_installer_profile_id(&installer)
        .with_context(|| format!("Could not read the {label} installer profile"))?;
    let profile_path = game_dir
        .join("versions")
        .join(&profile_id)
        .join(format!("{profile_id}.json"));

    if !profile_path.is_file() {
        let required_java = required_java_for(mc_version);
        let java = match find_java_for(required_java) {
            Some(java) => java,
            None => install_java(client, required_java, progress, None).with_context(|| {
                format!("Java {required_java} is needed to run the {label} installer and could not be installed")
            })?,
        };
        // Forge installers look for launcher_profiles.json in the target folder.
        let profiles = game_dir.join("launcher_profiles.json");
        if !profiles.exists() {
            fs::write(&profiles, "{\"profiles\":{}}\n")?;
        }
        note(
            progress,
            format!("Running the {label} installer (this can take a minute)..."),
        );
        let mut command = Command::new(&java);
        command
            .arg("-Djava.awt.headless=true")
            .arg("-jar")
            .arg(&installer)
            .arg("--installClient")
            .arg(absolute(game_dir)?)
            .current_dir(game_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let output = command.output().with_context(|| {
            format!(
                "Could not start the {label} installer with Java at {}",
                java.display()
            )
        })?;
        if !output.status.success() || !profile_path.is_file() {
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let lines: Vec<&str> = combined
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect();
            let tail: String = lines
                .iter()
                .rev()
                .take(6)
                .rev()
                .cloned()
                .collect::<Vec<_>>()
                .join(" | ");
            bail!(
                "The {label} installer failed ({}). {}",
                output.status,
                tail.chars().take(400).collect::<String>()
            );
        }
        note(progress, format!("{label} installed."));
    }

    let text = fs::read_to_string(&profile_path)
        .with_context(|| format!("Could not read the {label} profile {}", profile_path.display()))?;
    let profile: LoaderVersionJson = serde_json::from_str(&text)
        .with_context(|| format!("Could not parse the {label} profile {}", profile_path.display()))?;
    if profile.main_class.trim().is_empty() {
        bail!("The {label} profile has no main class");
    }
    let arguments = profile.arguments.unwrap_or_default();
    Ok(LoaderOverlay {
        id: if profile.id.trim().is_empty() {
            profile_id
        } else {
            profile.id
        },
        main_class: profile.main_class,
        libraries: profile.libraries,
        extra_jvm: arguments.jvm.unwrap_or_default(),
        extra_game: arguments.game.unwrap_or_default(),
        default_base: DEFAULT_LIBRARY_URL,
    })
}

fn read_installer_profile_id(installer: &Path) -> Result<String> {
    let file = File::open(installer)?;
    let mut archive = ZipArchive::new(file)?;
    let mut entry = archive
        .by_name("version.json")
        .context("the installer has no version.json")?;
    let mut text = String::new();
    entry.read_to_string(&mut text)?;
    let value: Value = serde_json::from_str(&text)?;
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
        bail!("the installer has an unsafe profile id");
    }
    Ok(id)
}

/// Start Java and wait for the game to exit. Returns the exit code.
pub fn run(plan: &LaunchPlan) -> Result<i32> {
    let java = plan.java.clone().context(
        "Java was not found and could not be downloaded. Check your internet connection, or install the Java this Minecraft version needs and set JAVA_HOME.",
    )?;
    let status = java_command(&java)
        .args(&plan.args)
        .current_dir(&plan.game_dir)
        .status()
        .with_context(|| format!("Could not start Java at {}", java.display()))?;
    Ok(status.code().unwrap_or(1))
}

/// Minecraft 1.20.5+ needs Java 21, and 26.1+ needs Java 25. Older versions need Java 8 or 17.
pub const MIN_JAVA_VERSION: u32 = 21;
const JAVA_DOWNLOAD_URL: &str =
    "https://api.adoptium.net/v3/binary/latest/{major}/ga/{os}/{arch}/jre/hotspot/normal/eclipse";

/// Java majors this launcher runs and downloads: 8, 17, 21, 25.
fn normalize_java_major(major: u32) -> u32 {
    if major <= 8 {
        8
    } else if major <= 20 {
        17
    } else if major <= 21 {
        21
    } else {
        25
    }
}

/// `"1.21.4"` -> `(1, 21, 4)`. Prereleases count as the release they lead to.
fn mc_release_numbers(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.trim().split('.');
    if parts.next()? != "1" {
        return None;
    }
    let minor: u32 = parts.next()?.parse().ok()?;
    let patch: u32 = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    Some((1, minor, patch))
}

/// Java major for a Minecraft version when the manifest gives none.
pub fn required_java_for(mc_version: &str) -> u32 {
    let trimmed = mc_version.trim();
    // Minecraft 26.1 and newer need Java 25.
    if trimmed
        .split('.')
        .next()
        .and_then(|part| part.parse::<u32>().ok())
        .is_some_and(|year| year >= 26)
    {
        return 25;
    }
    match mc_release_numbers(trimmed) {
        Some((_, minor, patch)) => {
            if (minor, patch) >= (20, 5) {
                21
            } else if minor >= 17 {
                17
            } else {
                8
            }
        }
        None if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) => 21,
        None => 8,
    }
}

/// `--quickPlayMultiplayer` exists from 1.20 on. Older versions take `--server`/`--port`.
pub fn supports_quick_play(mc_version: &str) -> bool {
    match mc_release_numbers(mc_version) {
        Some((_, minor, patch)) => (minor, patch) >= (20, 0),
        None => mc_version.chars().next().is_some_and(|c| c.is_ascii_digit()),
    }
}

/// True when a Java major can run a game version that needs `required`.
fn java_matches(major: u32, required: u32) -> bool {
    match required {
        8 => major == 8,
        17 => (17..21).contains(&major),
        other => major >= other,
    }
}

fn java_command(program: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // Do not open a black console window behind the launcher.
        command.creation_flags(0x0800_0000);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = &mut command;
    command
}

/// Run `java -XshowSettings:properties -version` and read its major version and CPU type.
fn java_probe(java: &Path) -> Option<(u32, Option<&'static str>)> {
    let output = java_command(java)
        .args(["-XshowSettings:properties", "-version"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Some((parse_java_version(&text)?, parse_java_arch(&text)))
}

/// Major version from `java -version`, for example 21. `None` if it does not run.
pub fn java_major_version(java: &Path) -> Option<u32> {
    java_probe(java).map(|(major, _)| major)
}

/// Turn Java's `os.arch` value into `x86_64` or `aarch64`.
fn normalize_java_arch(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" | "x64" => Some("x86_64"),
        "aarch64" | "arm64" => Some("aarch64"),
        _ => None,
    }
}

/// Read `os.arch = ...` from `java -XshowSettings:properties -version` output.
fn parse_java_arch(text: &str) -> Option<&'static str> {
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("os.arch") {
            if let Some((_, value)) = rest.split_once('=') {
                return normalize_java_arch(value);
            }
        }
    }
    None
}

fn host_java_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        other => other,
    }
}

fn parse_java_version(text: &str) -> Option<u32> {
    let lower = text.to_ascii_lowercase();
    let marker = "version \"";
    let start = lower.find(marker)? + marker.len();
    let rest = &text[start..];
    let end = rest.find('"')?;
    let version = &rest[..end];
    let mut parts = version.split(|c: char| c == '.' || c == '_' || c == '-');
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 {
        // Old style: 1.8.0_392 means Java 8.
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

fn java_binary_name() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

/// Folder name for a private Java runtime. On Apple Silicon, an Intel runtime
/// for old Minecraft versions lives beside the native one (`java-17-x64`).
fn managed_java_folder(major: u32, arch: Option<&str>, on_apple_silicon: bool) -> String {
    if on_apple_silicon && arch == Some("x86_64") {
        format!("java-{major}-x64")
    } else {
        format!("java-{major}")
    }
}

fn managed_java_dir_for(major: u32, arch: Option<&str>) -> PathBuf {
    let on_apple_silicon = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    crate::config::noir_root()
        .join("runtime")
        .join(managed_java_folder(major, arch, on_apple_silicon))
}

/// Find a `bin/java` executable inside `root`, at any small depth.
fn find_java_in(root: &Path) -> Option<PathBuf> {
    let direct = root.join("bin").join(java_binary_name());
    if direct.is_file() {
        return Some(direct);
    }
    let entries = fs::read_dir(root).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter().find_map(|dir| find_java_in(&dir))
}

fn push_java_home(candidates: &mut Vec<PathBuf>, home: &Path) {
    let java = home.join("bin").join(java_binary_name());
    if java.is_file() {
        candidates.push(java);
    }
}

/// Add `bin/java` of every child folder of `parent`, and of `parent` itself.
fn push_java_homes(candidates: &mut Vec<PathBuf>, parent: &Path) {
    push_java_home(candidates, parent);
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    for dir in dirs {
        push_java_home(candidates, &dir);
        // macOS JDK bundles keep `bin` under Contents/Home.
        push_java_home(candidates, &dir.join("Contents").join("Home"));
        // Homebrew openjdk keeps it under libexec/openjdk.jdk/Contents/Home.
        push_java_home(
            candidates,
            &dir.join("libexec").join("openjdk.jdk").join("Contents").join("Home"),
        );
    }
}

fn java_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();

    if let Some(value) = std::env::var_os("NOIR_JAVA") {
        let path = PathBuf::from(value);
        if path.is_file() {
            out.push(path);
        } else {
            push_java_home(&mut out, &path);
        }
    }
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        push_java_home(&mut out, &PathBuf::from(home));
    }

    // Private runtimes that `install_java` adds (newest first), including
    // the Intel runtime for old Minecraft versions on Apple Silicon.
    for major in [25, 21, 17, 8] {
        for suffix in ["", "-x64"] {
            let dir = crate::config::noir_root()
                .join("runtime")
                .join(format!("java-{major}{suffix}"));
            if let Some(java) = find_java_in(&dir) {
                out.push(java);
            }
        }
    }

    // `java` on PATH.
    out.push(PathBuf::from(java_binary_name()));

    #[cfg(target_os = "windows")]
    {
        let mut roots: Vec<PathBuf> = Vec::new();
        for key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(key) {
                let base = PathBuf::from(base);
                roots.push(base.join("Java"));
                roots.push(base.join("Eclipse Adoptium"));
                roots.push(base.join("AdoptOpenJDK"));
                roots.push(base.join("Microsoft"));
                roots.push(base.join("Zulu"));
                roots.push(base.join("Amazon Corretto"));
                roots.push(base.join("BellSoft"));
                roots.push(base.join("Semeru"));
            }
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let programs = PathBuf::from(local).join("Programs");
            roots.push(programs.join("Eclipse Adoptium"));
            roots.push(programs.join("Microsoft"));
            roots.push(programs.join("AdoptOpenJDK"));
        }
        for root in roots {
            push_java_homes(&mut out, &root);
        }
    }

    #[cfg(target_os = "macos")]
    {
        for parent in [
            "/Library/Java/JavaVirtualMachines",
            "/opt/homebrew/opt",
            "/usr/local/opt",
        ] {
            push_java_homes(&mut out, Path::new(parent));
        }
        if let Some(home) = std::env::var_os("HOME") {
            push_java_homes(
                &mut out,
                &PathBuf::from(home).join("Library").join("Java").join("JavaVirtualMachines"),
            );
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for parent in ["/usr/lib/jvm", "/usr/java", "/usr/local/lib/jvm", "/opt/java", "/opt/jdk"] {
            push_java_homes(&mut out, Path::new(parent));
        }
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            roots_java_homes(&mut out, &home);
        }
    }

    out
}

#[cfg(all(unix, not(target_os = "macos")))]
fn roots_java_homes(out: &mut Vec<PathBuf>, home: &Path) {
    for sub in [".local/jdk", ".jdks", ".sdkman/candidates/java"] {
        push_java_homes(out, &home.join(sub));
    }
}

/// Find an installed Java that can run a game version needing `required` (8, 17, 21, or 25).
pub fn find_java_for(required: u32) -> Option<PathBuf> {
    find_java_for_arch(required, None)
}

/// Find an installed Java for `required`, optionally limited to one CPU type
/// (`x86_64` or `aarch64`).
pub fn find_java_for_arch(required: u32, arch: Option<&str>) -> Option<PathBuf> {
    let mut seen = HashSet::new();
    for candidate in java_candidates() {
        if !seen.insert(candidate.clone()) {
            continue;
        }
        let Some((major, found_arch)) = java_probe(&candidate) else {
            continue;
        };
        if !java_matches(major, required) {
            continue;
        }
        if arch.is_some() && found_arch != arch {
            continue;
        }
        return Some(candidate);
    }
    None
}

/// True when this library provides native files for Apple Silicon Macs.
fn library_has_macos_arm64_native(library: &Library) -> bool {
    if let Some((_, classifier)) = library.name.rsplit_once(':') {
        if classifier.contains("natives-macos") && classifier.contains("arm64") {
            return true;
        }
    }
    let Some(downloads) = &library.downloads else {
        return false;
    };
    if let Some(classifiers) = &downloads.classifiers {
        if classifiers
            .keys()
            .any(|key| key.contains("natives-macos") && key.contains("arm64"))
        {
            return true;
        }
    }
    downloads
        .artifact
        .as_ref()
        .and_then(|artifact| artifact.path.as_deref())
        .is_some_and(|path| path.contains("natives-macos-arm64"))
}

fn version_has_macos_arm64_natives(version: &VersionJson) -> bool {
    version.libraries.iter().any(library_has_macos_arm64_native)
}

/// Minecraft 1.18.2 and older only ship Intel Mac natives, so Apple Silicon
/// runs them with an x86_64 Java runtime under Rosetta 2.
fn java_arch_for(version_has_arm64_natives: bool, on_apple_silicon: bool) -> Option<&'static str> {
    if on_apple_silicon && !version_has_arm64_natives {
        Some("x86_64")
    } else {
        None
    }
}

fn required_java_arch(version: &VersionJson) -> Option<&'static str> {
    java_arch_for(
        version_has_macos_arm64_natives(version),
        cfg!(all(target_os = "macos", target_arch = "aarch64")),
    )
}

/// Find an installed Java 21+ executable, or `None`.
pub fn find_java() -> Option<PathBuf> {
    find_java_for(21)
}

/// Return a Java 21+ executable. When none is installed, download a private
/// Adoptium Temurin JRE 21 into `<noir root>/runtime/java-21`.
pub fn ensure_java(client: &Client, progress: Option<Progress<'_>>) -> Result<PathBuf> {
    match find_java() {
        Some(java) => Ok(java),
        None => install_java(client, 21, progress, None),
    }
}

/// Return an installed Java for `required`, or download a private runtime for it.
pub fn ensure_java_for(required: u32, client: &Client, progress: Option<Progress<'_>>) -> Result<PathBuf> {
    match find_java_for(required) {
        Some(java) => Ok(java),
        None => install_java(client, required, progress, None),
    }
}

/// Download the official vanilla server jar for `mc_version` to `dest`.
pub fn fetch_server_jar(
    client: &Client,
    mc_version: &str,
    dest: &Path,
    progress: Option<Progress<'_>>,
) -> Result<()> {
    note(progress, format!("Fetching Minecraft {mc_version} server manifest..."));
    let manifest: VersionManifest = fetch_json(client, VERSION_MANIFEST_URL)?;
    let entry = manifest
        .versions
        .iter()
        .find(|version| version.id == mc_version)
        .with_context(|| format!("Minecraft version {mc_version} was not found in the manifest"))?;
    let version: VersionJson = fetch_json(client, &entry.url)?;
    let server = version
        .downloads
        .server
        .as_ref()
        .with_context(|| format!("Minecraft {mc_version} has no downloadable server"))?;
    note(progress, format!("Downloading the Minecraft {mc_version} server jar..."));
    ensure_download(
        client,
        &server.url,
        dest,
        Checksums {
            sha1: server.sha1.as_deref(),
            sha512: None,
            size: server.size,
            quick_skip: false,
        },
    )?;
    Ok(())
}

/// Remove extracted natives so the next `prepare` unpacks them again (repair).
pub fn clear_natives(game_dir: &Path) {
    let _ = fs::remove_dir_all(game_dir.join("natives"));
}

/// Download and unpack a private Java runtime for `major` (8, 17, 21, or 25).
/// `want_arch` is `Some("x86_64")` for old Minecraft versions on Apple Silicon.
/// Does not check for an installed Java.
fn install_java(
    client: &Client,
    major: u32,
    progress: Option<Progress<'_>>,
    want_arch: Option<&'static str>,
) -> Result<PathBuf> {
    let (os, extension) = if cfg!(target_os = "windows") {
        ("windows", "zip")
    } else if cfg!(target_os = "macos") {
        ("mac", "tar.gz")
    } else {
        ("linux", "tar.gz")
    };
    let mut target_arch: &'static str = want_arch.unwrap_or_else(host_java_arch);
    match target_arch {
        "x86_64" | "aarch64" => {}
        other => bail!(
            "No Java {major} download is available for this CPU type ({other}). Install Java {major} and set JAVA_HOME."
        ),
    }
    // Adoptium has no macOS arm64 build for Java 8. Apple Silicon runs the
    // Intel Java 8 runtime with Rosetta 2.
    if cfg!(target_os = "macos") && major <= 8 && target_arch == "aarch64" {
        target_arch = "x86_64";
    }
    let arch = match target_arch {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        other => unreachable!("checked CPU type {other}"),
    };
    let url = JAVA_DOWNLOAD_URL
        .replace("{major}", &major.to_string())
        .replace("{os}", os)
        .replace("{arch}", arch);

    let runtime_root = crate::config::noir_root().join("runtime");
    fs::create_dir_all(&runtime_root)
        .with_context(|| format!("Could not create {}", runtime_root.display()))?;
    let archive_path =
        runtime_root.join(format!("temurin-jre-{major}-{os}-{arch}.{extension}"));

    note(
        progress,
        format!(
            "Java {major} was not found. Downloading a private Java {major} runtime for {target_arch} (Adoptium Temurin JRE, about 50 MB)..."
        ),
    );
    ensure_download(client, &url, &archive_path, Checksums::NONE)
        .with_context(|| format!("Could not download the Java {major} runtime"))?;

    let install_dir = managed_java_dir_for(major, Some(target_arch));
    let folder = managed_java_folder(
        major,
        Some(target_arch),
        cfg!(all(target_os = "macos", target_arch = "aarch64")),
    );
    let staging = runtime_root.join(format!("{folder}.tmp"));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;

    note(progress, format!("Unpacking Java {major}..."));
    let extracted = if extension == "zip" {
        extract_zip(&archive_path, &staging)
    } else {
        let status = std::process::Command::new("tar")
            .arg("-xzf")
            .arg(&archive_path)
            .arg("-C")
            .arg(&staging)
            .status()
            .with_context(|| format!("Could not run `tar` to unpack Java {major}"))?;
        if status.success() {
            Ok(())
        } else {
            bail!("`tar` failed with status {status}")
        }
    };
    if let Err(error) = extracted {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_file(&archive_path);
        return Err(error.context(format!("Could not unpack the Java {major} runtime")));
    }

    let staged_java = find_java_in(&staging)
        .with_context(|| format!("The Java {major} download did not contain a java executable"))?;
    let Some((version, detected_arch)) = java_probe(&staged_java) else {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_file(&archive_path);
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) && target_arch == "x86_64" {
            bail!("The downloaded Java {major} (x86_64) runtime does not run on this computer. Minecraft 1.18.2 and older need Rosetta 2 on Apple Silicon. Run `softwareupdate --install-rosetta --agree-to-license`, then press Play again.");
        }
        bail!("The downloaded Java {major} runtime does not run on this computer");
    };
    if let Some(found) = detected_arch {
        if found != target_arch {
            let _ = fs::remove_dir_all(&staging);
            let _ = fs::remove_file(&archive_path);
            bail!("The downloaded Java runtime is for {found}, but {target_arch} is needed");
        }
    }
    if !java_matches(version, major) {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_file(&archive_path);
        bail!("The downloaded Java runtime is version {version}, but Java {major} is needed");
    }

    let _ = fs::remove_dir_all(&install_dir);
    fs::rename(&staging, &install_dir)
        .with_context(|| format!("Could not move Java {major} into {}", install_dir.display()))?;
    let _ = fs::remove_file(&archive_path);

    let java = find_java_in(&install_dir)
        .with_context(|| format!("Java {major} was installed but its executable was not found"))?;
    note(progress, format!("Java {major} installed to {}", install_dir.display()));
    Ok(java)
}

/// Old Minecraft versions have no JVM argument list, so make sure the game
/// starts on the first thread on macOS (GLFW needs the main thread there).
fn ensure_macos_jvm_arg(jvm_args: &mut Vec<String>, is_macos: bool) {
    if is_macos && !jvm_args.iter().any(|arg| arg == "-XstartOnFirstThread") {
        jvm_args.push("-XstartOnFirstThread".to_owned());
    }
}

fn extract_zip(archive_path: &Path, dest: &Path) -> Result<()> {
    let file = File::open(archive_path)
        .with_context(|| format!("Could not open {}", archive_path.display()))?;
    let mut archive = ZipArchive::new(file).context("The Java download is not a valid zip file")?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let output = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&output)?;
            continue;
        }
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&output)?;
        io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

fn download_assets(
    client: &Client,
    game_dir: &Path,
    version: &VersionJson,
    progress: Option<Progress<'_>>,
) -> Result<()> {
    let index_id = if version.asset_index.id.trim().is_empty() {
        version.assets.as_str()
    } else {
        version.asset_index.id.as_str()
    };
    if index_id.trim().is_empty() || version.asset_index.url.trim().is_empty() {
        bail!("The Minecraft manifest did not include an asset index");
    }

    let assets_dir = game_dir.join("assets");
    let index_path = assets_dir.join("indexes").join(format!("{index_id}.json"));
    note(progress, "Checking the asset index...");
    ensure_download(
        client,
        &version.asset_index.url,
        &index_path,
        Checksums {
            sha1: version.asset_index.sha1.as_deref(),
            sha512: None,
            size: version.asset_index.size,
            quick_skip: false,
        },
    )
    .context("Could not download the asset index")?;

    let index_text = fs::read_to_string(&index_path)
        .with_context(|| format!("Could not read {}", index_path.display()))?;
    let index: AssetIndexFile = serde_json::from_str(&index_text)
        .with_context(|| format!("{} is not a valid asset index", index_path.display()))?;

    let mut entries: Vec<(String, u64)> = Vec::with_capacity(index.objects.len());
    for object in index.objects.values() {
        if object.hash.len() < 2
            || !object.hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            bail!("The asset index contains an invalid hash");
        }
        entries.push((object.hash.to_ascii_lowercase(), object.size));
    }

    note(
        progress,
        format!("Checking {} assets (already-present files are skipped)...", entries.len()),
    );
    let objects_dir = assets_dir.join("objects");
    fs::create_dir_all(&objects_dir)?;

    let next = AtomicUsize::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let workers = ASSET_WORKERS.min(entries.len().max(1));

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= entries.len() {
                    break;
                }
                let (hash, size) = &entries[index];
                let prefix = &hash[..2];
                let dest = objects_dir.join(prefix).join(hash);
                let url = format!("{RESOURCES_URL}/{prefix}/{hash}");
                let result = ensure_download(
                    client,
                    &url,
                    &dest,
                    Checksums {
                        sha1: Some(hash),
                        sha512: None,
                        size: Some(*size),
                        quick_skip: true,
                    },
                );
                if let Err(error) = result {
                    errors
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push(format!("{hash}: {error}"));
                }
            });
        }
    });

    let errors = errors
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !errors.is_empty() {
        bail!(
            "Could not download {} asset(s). First error: {}",
            errors.len(),
            errors[0]
        );
    }
    Ok(())
}

fn expand_arguments(
    items: &[Value],
    features: &HashMap<String, bool>,
    vars: &HashMap<String, String>,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for item in items {
        match item {
            Value::String(text) => out.push(substitute(text, vars)),
            Value::Array(values) => {
                for value in values {
                    if let Some(text) = value.as_str() {
                        out.push(substitute(text, vars));
                    }
                }
            }
            Value::Object(map) => {
                let allowed = match map.get("rules") {
                    Some(rules_value) => {
                        let rules: Vec<Rule> = serde_json::from_value(rules_value.clone())
                            .context("Invalid argument rules in the version manifest")?;
                        rules_allow(Some(&rules), features)
                    }
                    None => true,
                };
                if !allowed {
                    continue;
                }
                match map.get("value") {
                    Some(Value::String(text)) => out.push(substitute(text, vars)),
                    Some(Value::Array(values)) => {
                        for value in values {
                            if let Some(text) = value.as_str() {
                                out.push(substitute(text, vars));
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn substitute(input: &str, vars: &HashMap<String, String>) -> String {
    let mut output = input.to_owned();
    for (key, value) in vars {
        output = output.replace(&format!("${{{key}}}"), value);
    }
    output
}

fn rules_allow(rules: Option<&[Rule]>, features: &HashMap<String, bool>) -> bool {
    let Some(rules) = rules else {
        return true;
    };
    let mut allowed = false;
    for rule in rules {
        if rule_matches(rule, features) {
            allowed = rule.action == "allow";
        }
    }
    allowed
}

fn rule_matches(rule: &Rule, features: &HashMap<String, bool>) -> bool {
    if let Some(os) = &rule.os {
        if let Some(name) = &os.name {
            if name != os_name() {
                return false;
            }
        }
        if let Some(arch) = &os.arch {
            if arch != os_arch_rule() {
                return false;
            }
        }
        if let Some(pattern) = &os.version {
            let Ok(regex) = Regex::new(pattern) else {
                return false;
            };
            if !regex.is_match(&os_version()) {
                return false;
            }
        }
    }

    if let Some(required) = &rule.features {
        for (name, wanted) in required {
            if features.get(name).copied().unwrap_or(false) != *wanted {
                return false;
            }
        }
    }
    true
}

fn os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

/// Mojang's rule value for 32-bit x86 is "x86"; 64-bit does not match it.
fn os_arch_rule() -> &'static str {
    match std::env::consts::ARCH {
        "x86" => "x86",
        "aarch64" => "arm64",
        other => other,
    }
}

fn arch_bits() -> &'static str {
    if cfg!(target_pointer_width = "64") { "64" } else { "32" }
}

fn os_key() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

fn os_version() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
        {
            if output.status.success() {
                return String::from_utf8_lossy(&output.stdout).trim().to_owned();
            }
        }
    }
    String::new()
}

/// Convert `group:artifact:version[:classifier][@ext]` into a Maven-relative path.
pub fn maven_path(coordinate: &str) -> Result<String> {
    let coordinate = coordinate.trim();
    let (coordinate, extension) = match coordinate.split_once('@') {
        Some((left, ext)) if !ext.is_empty() => (left, ext),
        Some(_) => bail!("Invalid Maven coordinate `{coordinate}`"),
        None => (coordinate, "jar"),
    };
    let parts: Vec<&str> = coordinate.split(':').collect();
    if parts.len() < 3 || parts.iter().any(|part| part.is_empty()) {
        bail!("Invalid Maven coordinate `{coordinate}`");
    }
    let (group, artifact, version) = (parts[0], parts[1], parts[2]);
    let classifier = parts.get(3).copied();
    if parts.len() > 4 || parts.iter().any(|part| part.contains('/') || part.contains('\\') || part.contains("..")) {
        bail!("Unsafe Maven coordinate `{coordinate}`");
    }
    let file = match classifier {
        Some(classifier) => format!("{artifact}-{version}-{classifier}.{extension}"),
        None => format!("{artifact}-{version}.{extension}"),
    };
    Ok(format!(
        "{}/{artifact}/{version}/{file}",
        group.replace('.', "/")
    ))
}

/// Return `group:artifact` from a Maven coordinate, ignoring version and classifier.
pub fn maven_group_artifact(coordinate: &str) -> Option<String> {
    let base = coordinate.trim().split('@').next()?;
    let mut parts = base.split(':');
    let group = parts.next()?;
    let artifact = parts.next()?;
    if group.is_empty() || artifact.is_empty() {
        None
    } else {
        Some(format!("{group}:{artifact}"))
    }
}

fn maven_download_url(base: &str, relative: &str) -> String {
    if base.ends_with(".jar") {
        base.to_owned()
    } else {
        format!("{}/{}", base.trim_end_matches('/'), relative)
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

fn extract_natives(jar_path: &Path, natives_dir: &Path) -> Result<()> {
    // Each library writes a small stamp with its file size and change time after
    // its natives are unpacked. Next launch the same jar is skipped, which saves
    // opening and rewriting every native jar before the game can start. Repair
    // clears the natives folder, stamps included, so a full unpack still runs
    // when the user asks for one.
    let metadata = fs::metadata(jar_path)?;
    let stamp = natives_dir.join(format!(
        ".noir-natives-{}.txt",
        &hex::encode(Sha1::digest(jar_path.to_string_lossy().as_bytes()))[..16]
    ));
    let want = format!("{}:{}", metadata.len(), modified_nanos(&metadata));
    if natives_stamp_ok(&stamp, natives_dir, &want) {
        return Ok(());
    }

    let file = File::open(jar_path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut extracted: Vec<String> = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_owned();
        let lower = name.to_ascii_lowercase();
        let is_native = lower.ends_with(".so")
            || lower.ends_with(".dll")
            || lower.ends_with(".dylib")
            || lower.ends_with(".jnilib");
        if !is_native
            || name.starts_with("META-INF/")
            || name.starts_with('/')
            || name.contains('\\')
            || name.split('/').any(|part| part == "..")
        {
            continue;
        }
        let output = natives_dir.join(&name);
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&output)?;
        io::copy(&mut entry, &mut out)?;
        extracted.push(name);
    }
    let mut stamp_text = want;
    for name in &extracted {
        stamp_text.push('\n');
        stamp_text.push_str(name);
    }
    let _ = fs::write(&stamp, stamp_text);
    Ok(())
}

/// True when the stamp matches this jar and every native file it lists is still
/// in the natives folder. A deleted or quarantined file makes the next launch
/// unpack again instead of starting with a missing library.
fn natives_stamp_ok(stamp: &Path, natives_dir: &Path, want: &str) -> bool {
    let Ok(text) = fs::read_to_string(stamp) else {
        return false;
    };
    let mut lines = text.lines();
    if lines.next() != Some(want) {
        return false;
    }
    let mut count = 0;
    for name in lines.filter(|line| !line.is_empty()) {
        count += 1;
        if !natives_dir.join(name).is_file() {
            return false;
        }
    }
    count > 0
}

fn modified_nanos(metadata: &fs::Metadata) -> u128 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|age| age.as_nanos())
        .unwrap_or(0)
}

/// Offline-mode UUID in the standard version-3 format. For local development only.
pub fn offline_uuid(username: &str) -> String {
    let digest = md5::Md5::digest(format!("OfflinePlayer:{username}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest);
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = hex::encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Print a short launch summary without dumping the whole classpath.
pub fn print_plan(plan: &LaunchPlan) {
    println!("Game directory: {}", plan.game_dir.display());
    println!("Main class:     {}", plan.main_class);
    println!("Classpath:      {} entries", plan.classpath_entries);
    println!("Mods installed: {}", plan.mods_installed);
    match &plan.java {
        Some(java) => println!("Java:           {}", java.display()),
        None => println!("Java:           not found"),
    }

    let mut shown: Vec<String> = Vec::new();
    let mut skipped_classpath = false;
    let mut index = 0;
    while index < plan.args.len() {
        let arg = &plan.args[index];
        if arg == "-cp" || arg == "-classpath" {
            shown.push(arg.clone());
            shown.push("<classpath>".to_owned());
            skipped_classpath = true;
            index += 2;
            continue;
        }
        if arg.len() > 600 {
            shown.push(format!("{}...", &arg[..600]));
        } else {
            shown.push(arg.clone());
        }
        index += 1;
    }
    println!(
        "Launch command: {} {}",
        plan.java
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "java".to_owned()),
        shell_join(&shown)
    );
    if skipped_classpath {
        println!("  (<classpath> is {} entries; not printed in full)", plan.classpath_entries);
    }
}

fn shell_join(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if !arg.is_empty()
                && arg
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_./:=+$,@".contains(c))
            {
                arg.clone()
            } else {
                format!("'{}'", arg.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(action: &str, os: Option<&str>, arch: Option<&str>) -> Rule {
        Rule {
            action: action.to_owned(),
            os: os.map(|name| OsRule {
                name: Some(name.to_owned()),
                arch: arch.map(str::to_owned),
                version: None,
            }),
            features: None,
        }
    }

    #[test]
    fn loader_versions_are_validated_and_normalized() {
        assert_eq!(validate_loader_version(" 0.16.10 ").unwrap(), "0.16.10");
        assert_eq!(validate_loader_version("v47.2.0").unwrap(), "47.2.0");
        assert_eq!(validate_loader_version("neoforge-21.1.66").unwrap(), "neoforge-21.1.66");
        assert!(validate_loader_version("").is_err());
        assert!(validate_loader_version("   ").is_err());
        assert!(validate_loader_version("../1.0").is_err());
        assert!(validate_loader_version("1.0 beta").is_err());
        assert!(validate_loader_version(&"1".repeat(65)).is_err());
    }

    #[test]
    fn java_version_text_is_parsed() {
        assert_eq!(
            parse_java_version("openjdk version \"21.0.5\" 2024-10-15 LTS"),
            Some(21)
        );
        assert_eq!(
            parse_java_version("java version \"17.0.9\" 2023-10-17 LTS"),
            Some(17)
        );
        assert_eq!(parse_java_version("java version \"1.8.0_392\""), Some(8));
        assert_eq!(parse_java_version("no version here"), None);
    }

    #[test]
    fn java_arch_text_and_game_arch_rules_are_parsed() {
        assert_eq!(parse_java_arch("  os.arch = aarch64"), Some("aarch64"));
        assert_eq!(parse_java_arch("os.arch = amd64"), Some("x86_64"));
        assert_eq!(parse_java_arch("java.version = 21.0.5"), None);
        assert_eq!(java_arch_for(false, true), Some("x86_64"));
        assert_eq!(java_arch_for(true, true), None);
        assert_eq!(java_arch_for(false, false), None);
        assert_eq!(managed_java_folder(17, Some("x86_64"), true), "java-17-x64");
        assert_eq!(managed_java_folder(17, Some("x86_64"), false), "java-17");
        assert_eq!(managed_java_folder(25, None, true), "java-25");
    }

    #[test]
    fn arm64_mac_natives_are_detected_in_version_libraries() {
        let with_arm64: Vec<Library> = serde_json::from_str(
            r#"[{"name":"org.lwjgl:lwjgl:3.3.3:natives-macos-arm64","downloads":{"artifact":{"path":"org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-macos-arm64.jar","url":"https://example.test/a.jar"}}}]"#,
        )
        .unwrap();
        assert!(with_arm64.iter().any(library_has_macos_arm64_native));
        let intel_only: Vec<Library> = serde_json::from_str(
            r#"[{"name":"org.lwjgl:lwjgl:3.2.1","natives":{"osx":"natives-macos"},"downloads":{"artifact":{"url":"https://example.test/a.jar"},"classifiers":{"natives-macos":{"url":"https://example.test/n.jar"}}}}]"#,
        )
        .unwrap();
        assert!(!intel_only.iter().any(library_has_macos_arm64_native));
    }

    #[test]
    fn macos_adds_start_on_first_thread_once() {
        let mut args = vec!["-cp".to_owned(), "game.jar".to_owned()];
        ensure_macos_jvm_arg(&mut args, true);
        ensure_macos_jvm_arg(&mut args, true);
        assert_eq!(
            args.iter().filter(|arg| *arg == "-XstartOnFirstThread").count(),
            1
        );
        let mut other = vec!["-cp".to_owned(), "game.jar".to_owned()];
        ensure_macos_jvm_arg(&mut other, false);
        assert!(!other.iter().any(|arg| arg == "-XstartOnFirstThread"));
    }

    #[test]
    fn offline_uuid_matches_java_name_uuid_format() {
        let first = offline_uuid("Steve");
        assert_eq!(first, "5627dd98-e6be-3c21-b8a8-e92344183641");
        assert_eq!(first, offline_uuid("Steve"));
        assert_ne!(first, offline_uuid("Alex"));
    }

    #[test]
    fn maven_coordinates_become_paths() {
        assert_eq!(
            maven_path("net.fabricmc:fabric-loader:0.20.1").unwrap(),
            "net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar"
        );
        assert_eq!(
            maven_path("org.lwjgl:lwjgl:3.3.3:natives-linux").unwrap(),
            "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar"
        );
        assert_eq!(
            maven_path("com.example:lib:1.0@zip").unwrap(),
            "com/example/lib/1.0/lib-1.0.zip"
        );
        assert!(maven_path("broken").is_err());
        assert!(maven_path("a:b:1/2").is_err());
    }

    #[test]
    fn rules_default_allow_and_respect_os() {
        let none = HashMap::new();
        assert!(rules_allow(None, &none));
        let rules = vec![rule("allow", None, None), rule("disallow", Some("windows"), None)];
        assert_eq!(rules_allow(Some(&rules), &none), os_name() != "windows");
        let rules = vec![rule("allow", Some("linux"), None)];
        assert_eq!(rules_allow(Some(&rules), &none), os_name() == "linux");
    }

    #[test]
    fn neoforge_prefixes_follow_minecraft_versions() {
        assert_eq!(neoforge_prefix("1.20.1"), None);
        assert_eq!(neoforge_prefix("1.20.2"), Some("20.2.".to_owned()));
        assert_eq!(neoforge_prefix("1.20.4"), Some("20.4.".to_owned()));
        assert_eq!(neoforge_prefix("1.21.4"), Some("21.4.".to_owned()));
        assert_eq!(neoforge_prefix("1.21"), None);
        assert_eq!(neoforge_prefix("1.21.4.1"), None);
        assert_eq!(neoforge_prefix("24w14a"), None);
        assert_eq!(neoforge_prefix("b1.7.3"), None);
    }

    #[test]
    fn forge_promotions_json_shape() {
        let parsed: LoaderPromotions = serde_json::from_str(
            r#"{"homepage":"https://example.test/","promos":{"1.20.1-recommended":"47.4.32","1.20.1-latest":"47.4.40"}}"#,
        )
        .unwrap();
        assert_eq!(
            parsed.promos.get("1.20.1-recommended").map(String::as_str),
            Some("47.4.32")
        );
        assert_eq!(
            parsed.promos.get("1.20.1-latest").map(String::as_str),
            Some("47.4.40")
        );
        let empty: LoaderPromotions = serde_json::from_str("{}").unwrap();
        assert!(empty.promos.is_empty());
    }

    #[test]
    fn fabric_wins_over_vanilla_copies_of_the_same_artifact() {
        assert_eq!(
            maven_group_artifact("org.ow2.asm:asm:9.6").as_deref(),
            Some("org.ow2.asm:asm")
        );
        assert_eq!(
            maven_group_artifact("org.ow2.asm:asm:9.10.1").as_deref(),
            Some("org.ow2.asm:asm")
        );
        assert_eq!(
            maven_group_artifact("org.lwjgl:lwjgl:3.3.3:natives-linux").as_deref(),
            Some("org.lwjgl:lwjgl")
        );
        assert_eq!(maven_group_artifact("broken"), None);
    }

    #[test]
    fn substitute_replaces_all_placeholders() {
        let mut vars = HashMap::new();
        vars.insert("a".to_owned(), "one".to_owned());
        vars.insert("b".to_owned(), "two".to_owned());
        assert_eq!(substitute("--x=${a} --y=${b} ${unknown}", &vars), "--x=one --y=two ${unknown}");
    }

    #[test]
    fn arguments_expand_strings_arrays_and_rules() {
        let mut vars = HashMap::new();
        vars.insert("name".to_owned(), "Alex".to_owned());
        let features = HashMap::new();
        let items = vec![
            Value::String("-Dname=${name}".to_owned()),
            serde_json::json!(["-Xss1M", "-XX:+UnlockDiagnosticVMOptions"]),
            serde_json::json!({"rules": [{"action": "allow", "os": {"name": "windows"}}], "value": ["--win"]}),
            serde_json::json!({"rules": [{"action": "allow", "features": {"is_demo_user": true}}], "value": ["--demo"]}),
        ];
        let expanded = expand_arguments(&items, &features, &vars).unwrap();
        assert_eq!(expanded[0], "-Dname=Alex");
        assert!(expanded.contains(&"-Xss1M".to_owned()));
        if os_name() == "windows" {
            assert!(expanded.contains(&"--win".to_owned()));
        } else {
            assert!(!expanded.contains(&"--win".to_owned()));
        }
        assert!(!expanded.contains(&"--demo".to_owned()));
    }

    #[test]
    fn java_and_join_args_follow_the_game_version() {
        assert_eq!(required_java_for("1.21.4"), 21);
        assert_eq!(required_java_for("1.20.5"), 21);
        assert_eq!(required_java_for("1.20.4"), 17);
        assert_eq!(required_java_for("1.18.2"), 17);
        assert_eq!(required_java_for("1.17.1"), 17);
        assert_eq!(required_java_for("1.16.5"), 8);
        assert_eq!(required_java_for("1.8.9"), 8);
        assert_eq!(required_java_for("b1.7.3"), 8);
        assert_eq!(required_java_for("24w14a"), 21);
        assert_eq!(required_java_for("1.21.5-pre1"), 21);
        assert_eq!(required_java_for("26.1"), 25);
        assert_eq!(required_java_for("26.1.2"), 25);
        assert_eq!(required_java_for("26.4.1"), 25);
        assert_eq!(normalize_java_major(25), 25);
        assert_eq!(normalize_java_major(21), 21);
        assert!(java_matches(25, 25));
        assert!(!java_matches(21, 25));
        assert!(java_matches(21, 21));
        assert!(java_matches(25, 21));
        assert!(!java_matches(17, 21));
        assert!(java_matches(17, 17));
        assert!(java_matches(20, 17));
        assert!(!java_matches(21, 17));
        assert!(java_matches(8, 8));
        assert!(!java_matches(17, 8));
        assert!(supports_quick_play("1.21.4"));
        assert!(supports_quick_play("1.20"));
        assert!(!supports_quick_play("1.19.4"));
        assert!(!supports_quick_play("1.8.9"));
        assert!(supports_quick_play("24w14a"));
        assert!(!supports_quick_play("b1.7.3"));
    }

    #[test]
    fn version_cache_reads_fresh_files_and_rejects_broken_ones() {
        let dir = std::env::temp_dir().join(format!(
            "noir-mc-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("manifest.json");
        write_cache_text(&path, r#"{"latest":{"release":"1.21.4"}}"#);

        let fresh = read_cache_text(&path, std::time::Duration::from_secs(3600));
        assert!(fresh.is_some());
        let parsed: Value = serde_json::from_str(&fresh.unwrap()).unwrap();
        assert_eq!(parsed["latest"]["release"], "1.21.4");

        // Zero age means no saved copy is used.
        let expired = read_cache_text(&path, std::time::Duration::ZERO);
        assert!(expired.is_none());

        // A damaged file is ignored instead of stopping the launch.
        fs::write(&path, "{not json").unwrap();
        let broken: Result<Value, _> = serde_json::from_str(&fs::read_to_string(&path).unwrap());
        assert!(broken.is_err());

        // Cache names are stable, differ by URL, and end in .json.
        let first = cache_file_for("https://example.test/a.json");
        let second = cache_file_for("https://example.test/b.json");
        assert_eq!(first, cache_file_for("https://example.test/a.json"));
        assert_ne!(first, second);
        assert_eq!(first.extension().and_then(|ext| ext.to_str()), Some("json"));
        assert_eq!(first.parent().and_then(|parent| parent.file_name()), Some(std::ffi::OsStr::new("cache")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_stamps_skip_ready_files_and_repair_missing_ones() {
        use std::io::Write as _;

        let dir = std::env::temp_dir().join(format!(
            "noir-natives-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let jar = dir.join("lib-natives.jar");
        {
            let file = File::create(&jar).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("demo.dll", options).unwrap();
            writer.write_all(b"native").unwrap();
            writer.finish().unwrap();
        }
        let natives = dir.join("natives");
        fs::create_dir_all(&natives).unwrap();
        extract_natives(&jar, &natives).unwrap();
        let dll = natives.join("demo.dll");
        assert!(dll.is_file());

        // A second call trusts the stamp and does not rewrite the file.
        let before = fs::metadata(&dll).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        extract_natives(&jar, &natives).unwrap();
        let after = fs::metadata(&dll).unwrap().modified().unwrap();
        assert_eq!(before, after, "stamp should skip a second unpack");

        // A missing file invalidates the stamp, so the next launch unpacks again.
        fs::remove_file(&dll).unwrap();
        extract_natives(&jar, &natives).unwrap();
        assert!(dll.is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_manifest_entries_are_parsed() {
        let manifest: VersionManifest = serde_json::from_str(
            r#"{"latest":{"release":"1.21.4"},"versions":[{"id":"1.21.4","type":"release","url":"https://example/1.21.4.json","time":"x"},{"id":"24w14a","type":"snapshot","url":"https://example/snap.json"},{"id":"b1.7.3","type":"old_beta","url":"https://example/beta.json"}]}"#,
        )
        .unwrap();
        assert_eq!(manifest.versions.len(), 3);
        assert_eq!(manifest.versions[0].id, "1.21.4");
        assert_eq!(manifest.versions[0].version_type, "release");
        assert_eq!(manifest.versions[1].version_type, "snapshot");
        assert_eq!(manifest.versions[2].version_type, "old_beta");
        assert_eq!(manifest.versions[0].url, "https://example/1.21.4.json");
    }
}

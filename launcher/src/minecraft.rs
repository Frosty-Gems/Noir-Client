//! Minecraft + Fabric setup and launch planning.
//!
//! The launcher never ships Mojang files. It downloads the client, libraries,
//! natives, assets, and Fabric Loader from their official sources at run time.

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
    versions: Vec<ManifestEntry>,
}

#[derive(Debug, Deserialize)]
struct ManifestEntry {
    id: String,
    url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VersionJson {
    #[allow(dead_code)]
    id: String,
    #[serde(rename = "type")]
    version_type: String,
    main_class: String,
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

fn fetch_json<T: for<'de> Deserialize<'de>>(client: &Client, url: &str) -> Result<T> {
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
    serde_json::from_str(&text).with_context(|| format!("Unexpected JSON from {url}"))
}

/// Prepare files and return the full Java command. Does not start the game.
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    client: &Client,
    game_dir: &Path,
    mc_version: &str,
    loader_version: &str,
    install_mods: bool,
    auth: &Auth,
    memory: &str,
    server: Option<&str>,
    progress: Option<Progress<'_>>,
) -> Result<LaunchPlan> {
    fs::create_dir_all(game_dir)
        .with_context(|| format!("Could not create game directory {}", game_dir.display()))?;

    note(progress, format!("Fetching Minecraft {mc_version} manifest..."));
    let manifest: VersionManifest = fetch_json(client, VERSION_MANIFEST_URL)?;
    let entry = manifest
        .versions
        .iter()
        .find(|version| version.id == mc_version)
        .with_context(|| format!("Minecraft version {mc_version} was not found in the manifest"))?;
    let version: VersionJson = fetch_json(client, &entry.url)?;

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
    // Fabric Loader rejects duplicate classes (for example two ASM versions) on the classpath.
    // Fabric libraries win, so vanilla copies of the same group:artifact are skipped below.
    let mut fabric_groups_artifacts: HashSet<String> = HashSet::new();

    // Fabric libraries go first so its newer ASM and Mixin win over older copies.
    let fabric_url = format!(
        "{FABRIC_PROFILE_URL}/{mc_version}/{loader_version}/profile/json"
    );
    let profile: FabricProfile = fetch_json(client, &fabric_url).with_context(|| {
        format!("Fabric Loader {loader_version} for Minecraft {mc_version} is not available")
    })?;
    for library in &profile.libraries {
        let relative = maven_path(&library.name)?;
        let base = library
            .url
            .clone()
            .filter(|url| !url.trim().is_empty())
            .unwrap_or_else(|| FABRIC_MAVEN_URL.to_owned());
        let url = maven_download_url(&base, &relative);
        let dest = libraries_dir.join(&relative);
        ensure_download(client, &url, &dest, Checksums::NONE)
            .with_context(|| format!("Could not download Fabric library {}", library.name))?;
        if seen.insert(relative) {
            classpath.push(dest);
        }
        if let Some(group_artifact) = maven_group_artifact(&library.name) {
            fabric_groups_artifacts.insert(group_artifact);
        }
    }

    for library in &version.libraries {
        if !rules_allow(library.rules.as_deref(), &features) {
            continue;
        }
        if let Some(group_artifact) = maven_group_artifact(&library.name) {
            if fabric_groups_artifacts.contains(&group_artifact) {
                continue;
            }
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
                    extract_natives(&dest, &natives_dir)
                        .with_context(|| format!("Could not extract natives from {}", dest.display()))?;
                    if seen.insert(relative) {
                        classpath.push(dest);
                    }
                }

                // Older manifests use a `natives` map plus classifiers.
                if let (Some(natives), Some(classifiers)) = (&library.natives, &downloads.classifiers)
                {
                    if let Some(classifier_pattern) = natives.get(os_key()) {
                        let classifier = classifier_pattern.replace("${arch}", arch_bits());
                        if let Some(artifact) = classifiers.get(&classifier) {
                            let relative = match &artifact.path {
                                Some(path) if !path.is_empty() => path.clone(),
                                _ => format!("{}-{}.jar", maven_path(&library.name)?.trim_end_matches(".jar"), classifier),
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
                            extract_natives(&dest, &natives_dir)?;
                        }
                    }
                }
            }
            None => {
                // Fabric-style library entry with only a Maven coordinate and repo URL.
                let relative = maven_path(&library.name)?;
                let base = library
                    .url
                    .clone()
                    .filter(|url| !url.trim().is_empty())
                    .unwrap_or_else(|| DEFAULT_LIBRARY_URL.to_owned());
                let url = maven_download_url(&base, &relative);
                let dest = libraries_dir.join(&relative);
                ensure_download(client, &url, &dest, Checksums::NONE)
                    .with_context(|| format!("Could not download library {}", library.name))?;
                extract_natives(&dest, &natives_dir)?;
                if seen.insert(relative) {
                    classpath.push(dest);
                }
            }
        }
    }

    if seen.insert(client_jar.to_string_lossy().into_owned()) {
        classpath.push(client_jar.clone());
    }

    let mut mods_installed = 0usize;
    if install_mods {
        note(progress, "Installing FPS mods from Modrinth...");
        let installed = crate::mods::install_fps_mods(client, game_dir, mc_version)?;
        let bundled = crate::mods::install_bundled_mod(game_dir)?;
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
        note(
            progress,
            format!(
                "  {} Noir Client mod {} (embedded)",
                if bundled.downloaded { "+" } else { "=" },
                bundled.version
            ),
        );
        mods_installed = installed.len() + 1;
    } else {
        note(progress, "Skipping mods (--skip-mods).");
    }

    let game_dir_abs = absolute(game_dir)?;
    let assets_dir = game_dir_abs.join("assets");
    let natives_abs = absolute(&natives_dir)?;
    let classpath_string = std::env::join_paths(&classpath)
        .context("Could not build the Java classpath")?
        .to_string_lossy()
        .into_owned();

    let version_name = if profile.id.trim().is_empty() {
        format!("noir-{mc_version}-fabric-{loader_version}")
    } else {
        profile.id.clone()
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
    if !jvm_args.iter().any(|arg| arg == "-cp" || arg == "-classpath") {
        jvm_args.push("-cp".to_owned());
        jvm_args.push(vars["classpath"].clone());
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

    if let Some(address) = server.map(str::trim).filter(|address| !address.is_empty()) {
        game_args.push("--quickPlayMultiplayer".to_owned());
        game_args.push(address.to_owned());
    }

    let mut args = Vec::new();
    args.push(format!("-Xmx{memory}"));
    args.extend(jvm_args);
    args.push(profile.main_class.clone());
    args.extend(game_args);

    Ok(LaunchPlan {
        java: find_java(),
        args,
        game_dir: game_dir_abs,
        main_class: profile.main_class,
        classpath_entries: classpath.len(),
        mods_installed,
    })
}

/// Start Java and wait for the game to exit. Returns the exit code.
pub fn run(plan: &LaunchPlan) -> Result<i32> {
    let java = plan
        .java
        .clone()
        .context("Java was not found. Install Java 21 or newer and set JAVA_HOME.")?;
    let status = std::process::Command::new(&java)
        .args(&plan.args)
        .current_dir(&plan.game_dir)
        .status()
        .with_context(|| format!("Could not start Java at {}", java.display()))?;
    Ok(status.code().unwrap_or(1))
}

/// Find a Java executable from JAVA_HOME or PATH.
pub fn find_java() -> Option<PathBuf> {
    if let Some(java_home) = std::env::var_os("JAVA_HOME") {
        let candidate = PathBuf::from(java_home).join("bin").join(java_binary_name());
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let probe = std::process::Command::new(java_binary_name())
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    probe.ok().filter(|status| status.success()).map(|_| PathBuf::from(java_binary_name()))
}

fn java_binary_name() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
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
    let file = File::open(jar_path)?;
    let mut archive = ZipArchive::new(file)?;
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
    }
    Ok(())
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
        None => println!("Java:           not found (install Java 21+ or set JAVA_HOME)"),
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
}

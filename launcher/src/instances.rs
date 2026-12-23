//! Import existing Minecraft instance folders and modpacks into Noir instances.
//!
//! Imported instances live in `<noir root>/instances/imported/<id>` with a
//! `noir-instance.json` metadata file. The launcher downloads the matching
//! Minecraft version and mod loader, keeps the imported mods and configs, and
//! never edits the source folder.

use crate::config;
use crate::curseforge;
use crate::loader::Loader;
use crate::minecraft::{self, Checksums};
use anyhow::{bail, Context, Result};
use regex::Regex;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::ZipArchive;

pub const IMPORTED_FOLDER: &str = "imported";
pub const META_FILE: &str = "noir-instance.json";
const MAX_SCAN_MODS: usize = 160;
const OPTION_FILES: [&str; 3] = ["options.txt", "optionsof.txt", "optionsshaders.txt"];
const SERVER_FILES: [&str; 2] = ["servers.dat", "servers.dat_old"];
const SCRIPT_DIRS: [&str; 3] = ["kubejs", "scripts", "defaultconfigs"];

/// Where an imported instance came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportKind {
    Folder,
    Modrinth,
    CurseForge,
}

impl ImportKind {
    pub fn label(self) -> &'static str {
        match self {
            ImportKind::Folder => "Instance folder",
            ImportKind::Modrinth => "Modrinth modpack",
            ImportKind::CurseForge => "CurseForge modpack",
        }
    }
}

/// Saved details for one imported instance.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstanceMeta {
    pub name: String,
    pub mc_version: String,
    pub loader: Loader,
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub source_path: String,
    #[serde(default)]
    pub pack_version: Option<String>,
    #[serde(default)]
    pub imported_at: u64,
    /// File groups or counts that were imported, shown in the Instances page.
    #[serde(default)]
    pub imported: Vec<String>,
}

/// One imported instance on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedInstance {
    pub id: String,
    pub dir: PathBuf,
    pub meta: InstanceMeta,
}

impl ImportedInstance {
    /// Number of mod jars (enabled or disabled) in this instance.
    pub fn mod_count(&self) -> usize {
        count_mod_jars(&self.dir.join("mods"))
    }

    /// Loader plus its pinned version, for example `Forge 47.2.0`.
    pub fn loader_display(&self) -> String {
        match self.loader_version() {
            Some(version) => format!("{} {}", self.meta.loader.short(), version),
            None => self.meta.loader.short().to_owned(),
        }
    }

    pub fn loader_version(&self) -> Option<&str> {
        self.meta
            .loader_version
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }
}

/// Which file groups to copy from an instance folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSelection {
    pub mods: bool,
    pub config: bool,
    pub saves: bool,
    pub resource_packs: bool,
    pub shader_packs: bool,
    pub scripts: bool,
    pub options: bool,
    pub servers: bool,
}

impl Default for ImportSelection {
    fn default() -> Self {
        Self {
            mods: true,
            config: true,
            saves: true,
            resource_packs: true,
            shader_packs: true,
            scripts: true,
            options: true,
            servers: true,
        }
    }
}

impl ImportSelection {
    pub fn any(&self) -> bool {
        self.mods
            || self.config
            || self.saves
            || self.resource_packs
            || self.shader_packs
            || self.scripts
            || self.options
            || self.servers
    }
}

/// The result of checking a folder or modpack before importing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    pub kind: ImportKind,
    pub source: PathBuf,
    /// Folder that holds the Minecraft files (for example the `.minecraft`
    /// subfolder of a Prism instance), or the modpack file for archives.
    pub root: PathBuf,
    pub name: String,
    pub mc_version: Option<String>,
    pub loader: Option<Loader>,
    pub loader_version: Option<String>,
    pub pack_version: Option<String>,
    pub mod_count: usize,
    pub config_files: usize,
    pub saves: usize,
    pub resource_packs: usize,
    pub shader_packs: usize,
    pub script_files: usize,
    pub has_options: bool,
    pub has_servers: bool,
    pub pack_files: usize,
    pub override_files: usize,
    pub notes: Vec<String>,
}

impl ImportPlan {
    /// True when the folder holds at least one file Noir can import.
    pub fn has_folder_files(&self) -> bool {
        self.mod_count > 0
            || self.config_files > 0
            || self.saves > 0
            || self.resource_packs > 0
            || self.shader_packs > 0
            || self.script_files > 0
            || self.has_options
            || self.has_servers
    }
}

/// User choices for importing a folder.
#[derive(Debug, Clone)]
pub struct FolderOptions {
    pub name: String,
    pub mc_version: String,
    pub loader: Loader,
    pub loader_version: Option<String>,
    pub selection: ImportSelection,
}

pub type ImportProgress<'a> = &'a dyn Fn(&str);

fn note(progress: Option<ImportProgress<'_>>, message: impl AsRef<str>) {
    if let Some(callback) = progress {
        callback(message.as_ref());
    }
}

// ---------------------------------------------------------------------------
// Paths, ids, and metadata files
// ---------------------------------------------------------------------------

/// Root folder for imported instances: `<noir root>/instances/imported`.
pub fn imported_root() -> PathBuf {
    config::noir_root()
        .join("instances")
        .join(IMPORTED_FOLDER)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// Make a safe folder id from an instance name.
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty()
            && !slug.ends_with('-')
            && (ch.is_whitespace() || matches!(ch, '-' | '_' | '.' | '+'))
        {
            slug.push('-');
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug.truncate(48);
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "instance".to_owned()
    } else {
        slug
    }
}

fn unique_instance_id(root: &Path, name: &str) -> String {
    let base = slugify(name);
    let mut id = base.clone();
    let mut number = 2;
    while root.join(&id).exists() {
        id = format!("{base}-{number}");
        number += 1;
    }
    id
}

fn meta_path(dir: &Path) -> PathBuf {
    dir.join(META_FILE)
}

fn save_meta(dir: &Path, meta: &InstanceMeta) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("Could not create {}", dir.display()))?;
    let mut text = serde_json::to_string_pretty(meta)?;
    text.push('\n');
    fs::write(meta_path(dir), text)
        .with_context(|| format!("Could not write {}", meta_path(dir).display()))
}

fn read_meta(dir: &Path) -> Result<Option<InstanceMeta>> {
    let path = meta_path(dir);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("Could not read {}", path.display())),
    };
    let meta: InstanceMeta = serde_json::from_str(&text)
        .with_context(|| format!("{} is not a valid Noir instance file", path.display()))?;
    Ok(Some(meta))
}

/// List imported instances in a specific folder (used by tests).
pub fn load_imported_instances_in(root: &Path) -> Vec<ImportedInstance> {
    let mut list = Vec::new();
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(_) => return list,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !valid_id(&id) {
            continue;
        }
        let Ok(Some(meta)) = read_meta(&path) else {
            continue;
        };
        list.push(ImportedInstance { id, dir: path, meta });
    }
    list.sort_by(|a, b| {
        a.meta
            .name
            .to_lowercase()
            .cmp(&b.meta.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    list
}

/// List every imported instance under the Noir data folder.
pub fn load_imported_instances() -> Vec<ImportedInstance> {
    load_imported_instances_in(&imported_root())
}

/// Load one imported instance from a specific folder (used by tests).
pub fn load_imported_instance_in(root: &Path, id: &str) -> Result<Option<ImportedInstance>> {
    if !valid_id(id) {
        bail!("Invalid instance id `{id}`.");
    }
    let dir = root.join(id);
    let Some(meta) = read_meta(&dir)? else {
        return Ok(None);
    };
    Ok(Some(ImportedInstance {
        id: id.to_owned(),
        dir,
        meta,
    }))
}

/// Load one imported instance under the Noir data folder.
pub fn load_imported_instance(id: &str) -> Result<Option<ImportedInstance>> {
    load_imported_instance_in(&imported_root(), id)
}

/// Delete an imported instance folder under a specific root.
pub fn delete_imported_instance_in(root: &Path, id: &str) -> Result<()> {
    if !valid_id(id) {
        bail!("Invalid instance id `{id}`.");
    }
    let dir = root.join(id);
    if !dir.is_dir() {
        bail!("Imported instance `{id}` was not found.");
    }
    fs::remove_dir_all(&dir)
        .with_context(|| format!("Could not delete {}", dir.display()))
}

/// Delete an imported instance folder under the Noir data folder.
pub fn delete_imported_instance(id: &str) -> Result<()> {
    delete_imported_instance_in(&imported_root(), id)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Small parsing helpers
// ---------------------------------------------------------------------------

fn read_json(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn json_str(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn json_string_list(value: &Value) -> Vec<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => vec![text.trim().to_owned()],
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// Accept a loader version made of safe version characters.
fn parse_loader_version(raw: &str) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    let value = match value.strip_prefix('v') {
        Some(rest) if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) => rest,
        _ => value,
    };
    if value.len() > 64
        || value
            .chars()
            .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+')))
    {
        return None;
    }
    Some(value.to_owned())
}

fn validate_loader_version(raw: &str) -> Result<Option<String>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    match parse_loader_version(trimmed) {
        Some(value) => Ok(Some(value)),
        None => bail!("`{raw}` is not a valid loader version."),
    }
}

fn clean_mc_version(raw: &str) -> Result<String> {
    let value = raw.trim();
    if value.is_empty() {
        bail!("Enter the Minecraft version for this instance.");
    }
    if value.len() > 64
        || value.chars().any(|c| {
            c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\' | ':' | '?' | '#' | '&')
        })
    {
        bail!("`{raw}` is not a valid Minecraft version.");
    }
    Ok(value.to_owned())
}

/// Parse loader text such as `fabric-0.16.9`, `forge-47.2.0`,
/// `neoforge-21.1.66`, `1.20.1-forge-47.2.0`, or `vanilla`.
fn parse_loader(raw: &str) -> Option<(Loader, Option<String>)> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if matches!(lower.as_str(), "vanilla" | "none" | "off" | "minecraft") {
        return Some((Loader::Vanilla, None));
    }
    for (needle, loader) in [
        ("neoforge", Loader::NeoForge),
        ("neoforged", Loader::NeoForge),
        ("fabric", Loader::Fabric),
        ("quilt", Loader::Quilt),
        ("forge", Loader::Forge),
    ] {
        if let Some(position) = lower.find(needle) {
            let mut rest = lower[position + needle.len()..].trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, '-' | '_' | '/' | ':' | ' ')
            });
            if let Some(after) = rest.strip_prefix("loader") {
                rest = after.trim_start_matches(|c: char| {
                    c.is_whitespace() || matches!(c, '-' | '_' | '/' | ':' | ' ')
                });
            }
            let version = if rest.is_empty() {
                None
            } else {
                parse_loader_version(rest)
            };
            return Some((loader, version));
        }
    }
    None
}

fn looks_like_version(text: &str) -> bool {
    let Ok(regex) = Regex::new(
        r"^(?:\d+\.\d+(?:\.\d+)?(?:[-.][A-Za-z0-9]+)*|\d{2}w\d{2}[a-z]|[ab]\d+\.\d+(?:\.\d+)?|inf-\d+|rd-\d+)$",
    ) else {
        return false;
    };
    regex.is_match(text.trim())
}

// ---------------------------------------------------------------------------
// Folder detection
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct MetaCandidate {
    name: Option<String>,
    mc_version: Option<String>,
    loader: Option<Loader>,
    loader_version: Option<String>,
    pack_version: Option<String>,
}

#[derive(Debug, Default)]
struct Detected {
    name: Option<String>,
    mc_version: Option<String>,
    loader: Option<Loader>,
    loader_version: Option<String>,
    pack_version: Option<String>,
    notes: Vec<String>,
}

impl Detected {
    fn apply(&mut self, candidate: MetaCandidate, label: &str) {
        let mut used = false;
        if self.name.is_none() {
            if let Some(name) = candidate.name.filter(|value| !value.trim().is_empty()) {
                self.name = Some(name);
                used = true;
            }
        }
        if self.mc_version.is_none() {
            if let Some(version) = candidate
                .mc_version
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
            {
                self.mc_version = Some(version);
                used = true;
            }
        }
        if self.loader.is_none() {
            if let Some(loader) = candidate.loader {
                self.loader = Some(loader);
                used = true;
                if loader == Loader::Vanilla {
                    self.loader_version = None;
                }
            }
        }
        if self.loader.is_some()
            && self.loader != Some(Loader::Vanilla)
            && self.loader_version.is_none()
        {
            if let Some(version) = candidate.loader_version {
                self.loader_version = Some(version);
                used = true;
            }
        }
        if self.pack_version.is_none() {
            if let Some(version) = candidate
                .pack_version
                .filter(|value| !value.trim().is_empty())
            {
                self.pack_version = Some(version);
                used = true;
            }
        }
        if used {
            self.notes.push(format!("Read instance details from {label}."));
        }
    }
}

fn looks_like_game_dir(dir: &Path) -> bool {
    dir.join("mods").is_dir()
        || dir.join("config").is_dir()
        || dir.join("saves").is_dir()
        || dir.join("options.txt").is_file()
        || dir.join("versions").is_dir()
        || dir.join("resourcepacks").is_dir()
        || dir.join("shaderpacks").is_dir()
}

/// Find the folder that holds the actual Minecraft files. Prism, MultiMC, and
/// some exports keep them in a `.minecraft` or `minecraft` subfolder.
fn find_content_root(dir: &Path) -> PathBuf {
    if looks_like_game_dir(dir) {
        return dir.to_path_buf();
    }
    for sub in [".minecraft", "minecraft"] {
        let candidate = dir.join(sub);
        if candidate.is_dir() && looks_like_game_dir(&candidate) {
            return candidate;
        }
    }
    for sub in [".minecraft", "minecraft"] {
        let candidate = dir.join(sub);
        if candidate.is_dir() {
            return candidate;
        }
    }
    dir.to_path_buf()
}

fn metadata_paths(source: &Path, root: &Path) -> Vec<PathBuf> {
    let mut paths = vec![source.to_path_buf()];
    if root != source {
        paths.push(root.to_path_buf());
    }
    paths
}

fn candidate_curseforge_app(value: &Value) -> Option<MetaCandidate> {
    let mc_version = json_str(value, "gameVersion");
    let name = json_str(value, "name");
    let loader_raw = value.get("baseModLoader").and_then(|loader| {
        loader
            .as_str()
            .map(str::to_owned)
            .or_else(|| json_str(loader, "name"))
    });
    let (loader, loader_version) = loader_raw
        .as_deref()
        .and_then(parse_loader)
        .map(|(loader, version)| (Some(loader), version))
        .unwrap_or((None, None));
    if mc_version.is_none() && loader.is_none() && name.is_none() {
        return None;
    }
    Some(MetaCandidate {
        name,
        mc_version,
        loader,
        loader_version,
        pack_version: None,
    })
}

fn candidate_modrinth_profile(value: &Value) -> Option<MetaCandidate> {
    let mc_version = json_str(value, "game_version").or_else(|| json_str(value, "gameVersion"));
    let name = json_str(value, "name");
    let loader_raw = json_str(value, "loader").or_else(|| json_str(value, "loader_type"));
    let loader_version_raw = value.get("loader_version").and_then(|version| {
        version
            .as_str()
            .map(str::to_owned)
            .or_else(|| json_str(version, "version"))
            .or_else(|| json_str(version, "id"))
    });
    let (loader, loader_version) = match loader_raw.as_deref().and_then(parse_loader) {
        Some((loader, version)) => {
            let version = version.or_else(|| {
                loader_version_raw
                    .as_deref()
                    .and_then(parse_loader_version)
            });
            (Some(loader), version)
        }
        None => (None, None),
    };
    if mc_version.is_none() && loader.is_none() {
        return None;
    }
    Some(MetaCandidate {
        name,
        mc_version,
        loader,
        loader_version,
        pack_version: None,
    })
}

fn read_instance_cfg_name(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("name=") {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

fn candidate_mmc_pack(value: &Value, name: Option<String>) -> Option<MetaCandidate> {
    let components = value.get("components").and_then(Value::as_array)?;
    let mut candidate = MetaCandidate {
        name,
        ..Default::default()
    };
    for component in components {
        let uid = component
            .get("uid")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let version = component
            .get("version")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        match uid {
            "net.minecraft" => {
                if candidate.mc_version.is_none() {
                    candidate.mc_version = version;
                }
            }
            "net.fabricmc.fabric-loader" => {
                if candidate.loader.is_none() {
                    candidate.loader = Some(Loader::Fabric);
                    candidate.loader_version = version;
                }
            }
            "org.quiltmc.quilt-loader" => {
                if candidate.loader.is_none() {
                    candidate.loader = Some(Loader::Quilt);
                    candidate.loader_version = version;
                }
            }
            "net.minecraftforge" => {
                if candidate.loader.is_none() {
                    candidate.loader = Some(Loader::Forge);
                    candidate.loader_version = version;
                }
            }
            "net.neoforged" | "net.neoforged.neoforge" => {
                if candidate.loader.is_none() {
                    candidate.loader = Some(Loader::NeoForge);
                    candidate.loader_version = version;
                }
            }
            _ => {}
        }
    }
    if candidate.mc_version.is_none() && candidate.loader.is_none() && candidate.name.is_none() {
        return None;
    }
    Some(candidate)
}

fn candidate_curseforge_manifest(value: &Value) -> Option<MetaCandidate> {
    let minecraft = value.get("minecraft")?;
    if !minecraft.is_object() {
        return None;
    }
    let mc_version = json_str(minecraft, "version");
    let loaders = minecraft
        .get("modLoaders")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let chosen = loaders
        .iter()
        .find(|item| item.get("primary").and_then(Value::as_bool) == Some(true))
        .or_else(|| loaders.first());
    let (loader, loader_version) = chosen
        .and_then(|item| json_str(item, "id"))
        .as_deref()
        .and_then(parse_loader)
        .map(|(loader, version)| (Some(loader), version))
        .unwrap_or((Some(Loader::Vanilla), None));
    if mc_version.is_none() && chosen.is_none() {
        return None;
    }
    Some(MetaCandidate {
        name: json_str(value, "name"),
        mc_version,
        loader,
        loader_version,
        pack_version: json_str(value, "version"),
    })
}

fn candidate_modrinth_index(value: &Value) -> Option<MetaCandidate> {
    let dependencies = value.get("dependencies")?.as_object()?;
    let dep = |key: &str| {
        dependencies
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let mc_version = dep("minecraft");
    let mut loader = None;
    let mut loader_version = None;
    for (key, kind) in [
        ("fabric-loader", Loader::Fabric),
        ("quilt-loader", Loader::Quilt),
        ("neoforge", Loader::NeoForge),
        ("forge", Loader::Forge),
    ] {
        if let Some(version) = dep(key) {
            loader = Some(kind);
            loader_version = parse_loader_version(&version);
            break;
        }
    }
    if loader.is_none() && mc_version.is_some() {
        loader = Some(Loader::Vanilla);
    }
    if mc_version.is_none() && loader.is_none() {
        return None;
    }
    Some(MetaCandidate {
        name: json_str(value, "name"),
        mc_version,
        loader,
        loader_version,
        pack_version: json_str(value, "versionId"),
    })
}

fn extract_profile_loader_version(id: &str, marker: &str, mc_version: &str) -> Option<String> {
    let lower = id.to_ascii_lowercase();
    let position = lower.find(marker)?;
    let mut rest = id[position + marker.len()..].trim_start_matches(['-', '_', ' ']);
    if let Some(stripped) = rest.strip_suffix(mc_version) {
        rest = stripped.trim_end_matches(['-', '_', ' ']);
    }
    parse_loader_version(rest)
}

/// Look for a Fabric/Quilt/Forge/NeoForge profile JSON in `versions/`.
fn candidate_versions(root: &Path) -> Option<MetaCandidate> {
    let versions = root.join("versions");
    let mut dirs: Vec<PathBuf> = fs::read_dir(&versions)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    let mut single_vanilla: Option<String> = None;
    let mut vanilla_count = 0usize;
    for dir in dirs {
        let Some(folder_name) = dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let json_path = dir.join(format!("{folder_name}.json"));
        let Some(value) = read_json(&json_path) else {
            continue;
        };
        let id = json_str(&value, "id").unwrap_or_else(|| folder_name.to_owned());
        let main_class = json_str(&value, "mainClass")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if let Some(inherits) = json_str(&value, "inheritsFrom") {
            let lower_id = id.to_ascii_lowercase();
            let (loader, loader_version) = if lower_id.contains("fabric")
                || main_class.contains("fabricmc")
            {
                (
                    Loader::Fabric,
                    extract_profile_loader_version(&id, "fabric-loader-", &inherits),
                )
            } else if lower_id.contains("quilt") || main_class.contains("quiltmc") {
                (
                    Loader::Quilt,
                    extract_profile_loader_version(&id, "quilt-loader-", &inherits),
                )
            } else if lower_id.contains("neoforge") || main_class.contains("neoforged") {
                (
                    Loader::NeoForge,
                    extract_profile_loader_version(&id, "neoforge-", &inherits),
                )
            } else if lower_id.contains("forge") || main_class.contains("bootstraplauncher") {
                (
                    Loader::Forge,
                    extract_profile_loader_version(&id, "forge-", &inherits),
                )
            } else {
                continue;
            };
            return Some(MetaCandidate {
                name: None,
                mc_version: Some(inherits),
                loader: Some(loader),
                loader_version,
                pack_version: None,
            });
        }
        if looks_like_version(&id) {
            vanilla_count += 1;
            single_vanilla = Some(id);
        }
    }
    if vanilla_count == 1 {
        return Some(MetaCandidate {
            mc_version: single_vanilla,
            ..Default::default()
        });
    }
    None
}

// ---------------------------------------------------------------------------
// Mods folder scan (version and loader hints)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct ModScan {
    fabric: usize,
    quilt: usize,
    forge: usize,
    neoforge: usize,
    unknown: usize,
    version: Option<String>,
    version_guessed: bool,
}

fn read_zip_text(archive: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let entry = archive.by_name(name).ok()?;
    let mut text = String::new();
    entry.take(512 * 1024).read_to_string(&mut text).ok()?;
    Some(text)
}

fn version_key(version: &str) -> Vec<u64> {
    version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// Pull a concrete Minecraft version out of a Fabric or Forge version range.
fn guess_version_from_constraint(raw: &str) -> Option<String> {
    let Ok(regex) = Regex::new(r"(?i)([0-9]+)\.([0-9]+)(?:\.([0-9]+|x))?") else {
        return None;
    };
    for alternative in raw.split("||") {
        // Only an upper bound (`<1.21`, `<=1.21`) does not name a version to run.
        if alternative.trim_start().starts_with('<') {
            continue;
        }
        let Some(captures) = regex.captures(alternative) else {
            continue;
        };
        let major = &captures[1];
        let minor = &captures[2];
        let patch = captures
            .get(3)
            .map(|value| value.as_str())
            .filter(|value| !value.eq_ignore_ascii_case("x"));
        let version = match patch {
            Some(patch) => format!("{major}.{minor}.{patch}"),
            None => format!("{major}.{minor}"),
        };
        return Some(version);
    }
    None
}

fn toml_minecraft_ranges(text: &str) -> Vec<String> {
    let mut ranges = Vec::new();
    let Ok(block_regex) = Regex::new(r"(?s)\[\[dependencies(?:\.[^\]]+)?\]\](.*?)(?=\[\[|\z)")
    else {
        return ranges;
    };
    let Ok(modid_regex) = Regex::new(r#"(?i)modId\s*=\s*"minecraft""#) else {
        return ranges;
    };
    let Ok(range_regex) = Regex::new(r#"(?i)versionRange\s*=\s*"([^"]+)""#) else {
        return ranges;
    };
    for captures in block_regex.captures_iter(text) {
        let block = &captures[1];
        if modid_regex.is_match(block) {
            if let Some(range) = range_regex.captures(block) {
                ranges.push(range[1].to_owned());
            }
        }
    }
    ranges
}

fn scan_mods(mods_dir: &Path) -> ModScan {
    let mut scan = ModScan::default();
    let Ok(entries) = fs::read_dir(mods_dir) else {
        return scan;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    let mut guessed_versions: Vec<String> = Vec::new();

    for path in files.into_iter().take(MAX_SCAN_MODS) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if !(lower.ends_with(".jar") || lower.ends_with(".jar.disabled")) {
            continue;
        }
        let Ok(file) = File::open(&path) else {
            scan.unknown += 1;
            continue;
        };
        let Ok(mut archive) = ZipArchive::new(file) else {
            scan.unknown += 1;
            continue;
        };
        let quilt = read_zip_text(&mut archive, "quilt.mod.json");
        let fabric = read_zip_text(&mut archive, "fabric.mod.json");
        let neoforge_toml = read_zip_text(&mut archive, "META-INF/neoforge.mods.toml");
        let forge_toml = read_zip_text(&mut archive, "META-INF/mods.toml");
        let mut counted = false;

        if quilt.is_some() {
            scan.quilt += 1;
            counted = true;
        }
        if let Some(text) = &fabric {
            if quilt.is_none() {
                scan.fabric += 1;
                counted = true;
            }
            if let Ok(value) = serde_json::from_str::<Value>(text) {
                if let Some(depends) = value.get("depends").and_then(|depends| depends.get("minecraft"))
                {
                    for constraint in json_string_list(depends) {
                        if let Some(version) = guess_version_from_constraint(&constraint) {
                            guessed_versions.push(version);
                        }
                    }
                }
            }
        }
        if neoforge_toml.is_some() {
            scan.neoforge += 1;
            counted = true;
        }
        if let Some(text) = &forge_toml {
            let lower_text = text.to_ascii_lowercase();
            let is_neoforge = neoforge_toml.is_some()
                || lower_text.contains("modid=\"neoforge\"")
                || lower_text.contains("modid = \"neoforge\"")
                || lower_text.contains("neoforged");
            if is_neoforge {
                if neoforge_toml.is_none() {
                    scan.neoforge += 1;
                    counted = true;
                }
            } else {
                scan.forge += 1;
                counted = true;
            }
            for constraint in toml_minecraft_ranges(text) {
                if let Some(version) = guess_version_from_constraint(&constraint) {
                    guessed_versions.push(version);
                }
            }
        }
        if !counted {
            scan.unknown += 1;
        }
    }

    if !guessed_versions.is_empty() {
        guessed_versions.sort_by(|a, b| version_key(a).cmp(&version_key(b)));
        scan.version = guessed_versions.pop();
        scan.version_guessed = true;
    }
    scan
}

impl ModScan {
    fn total(&self) -> usize {
        self.fabric + self.quilt + self.forge + self.neoforge + self.unknown
    }

    fn dominant_loader(&self) -> Option<Loader> {
        if self.total() == 0 {
            return None;
        }
        if self.quilt > 0 {
            return Some(Loader::Quilt);
        }
        let choices = [
            (Loader::Fabric, self.fabric),
            (Loader::Forge, self.forge),
            (Loader::NeoForge, self.neoforge),
        ];
        choices
            .iter()
            .max_by_key(|(_, count)| *count)
            .filter(|(_, count)| *count > 0)
            .map(|(loader, _)| *loader)
    }

    fn kinds_present(&self) -> usize {
        [self.fabric > 0, self.quilt > 0, self.forge > 0, self.neoforge > 0]
            .iter()
            .filter(|present| **present)
            .count()
    }
}

// ---------------------------------------------------------------------------
// File counting and copying
// ---------------------------------------------------------------------------

fn count_mod_jars(mods_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(mods_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            name.ends_with(".jar") || name.ends_with(".jar.disabled")
        })
        .count()
}

fn count_files_recursive(dir: &Path) -> usize {
    let Ok(metadata) = fs::symlink_metadata(dir) else {
        return 0;
    };
    if metadata.file_type().is_symlink() {
        return 0;
    }
    if metadata.is_file() {
        return 1;
    }
    if !metadata.is_dir() {
        return 0;
    }
    let mut count = 0;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            count += count_files_recursive(&entry.path());
        }
    }
    count
}

fn count_world_dirs(saves_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(saves_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && entry.path().is_dir()
        })
        .count()
}

fn count_pack_entries(packs_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(packs_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.')
        })
        .count()
}

fn copy_tree(src: &Path, dest: &Path) -> Result<u64> {
    let metadata = fs::symlink_metadata(src)
        .with_context(|| format!("Could not read {}", src.display()))?;
    if metadata.file_type().is_symlink() {
        return Ok(0);
    }
    if metadata.is_dir() {
        fs::create_dir_all(dest)
            .with_context(|| format!("Could not create {}", dest.display()))?;
        let mut files = 0u64;
        for entry in fs::read_dir(src).with_context(|| format!("Could not read {}", src.display()))?
        {
            let entry = entry?;
            files += copy_tree(&entry.path(), &dest.join(entry.file_name()))?;
        }
        Ok(files)
    } else if metadata.is_file() {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dest)
            .with_context(|| format!("Could not copy {} to {}", src.display(), dest.display()))?;
        Ok(1)
    } else {
        Ok(0)
    }
}

fn copy_dir_group(
    src: &Path,
    dest: &Path,
    label: &str,
    progress: Option<ImportProgress<'_>>,
) -> Result<Option<u64>> {
    let Ok(metadata) = fs::symlink_metadata(src) else {
        return Ok(None);
    };
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Ok(None);
    }
    note(progress, format!("Copying {label}..."));
    let files = copy_tree(src, dest)?;
    Ok(Some(files))
}

fn copy_file_group(
    src: &Path,
    dest: &Path,
    label: &str,
    progress: Option<ImportProgress<'_>>,
) -> Result<bool> {
    let Ok(metadata) = fs::symlink_metadata(src) else {
        return Ok(false);
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Ok(false);
    }
    note(progress, format!("Copying {label}..."));
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dest)
        .with_context(|| format!("Could not copy {} to {}", src.display(), dest.display()))?;
    Ok(true)
}

fn copy_selected_files(
    root: &Path,
    dest: &Path,
    selection: &ImportSelection,
    progress: Option<ImportProgress<'_>>,
) -> Result<(u64, Vec<String>)> {
    let mut files = 0u64;
    let mut groups = Vec::new();

    if selection.mods {
        if let Some(count) = copy_dir_group(&root.join("mods"), &dest.join("mods"), "mods", progress)?
        {
            files += count;
            if count > 0 {
                groups.push(format!("mods ({count})"));
            }
        }
    }
    if selection.config {
        if let Some(count) =
            copy_dir_group(&root.join("config"), &dest.join("config"), "config", progress)?
        {
            files += count;
            if count > 0 {
                groups.push(format!("config ({count})"));
            }
        }
    }
    if selection.saves {
        if let Some(count) =
            copy_dir_group(&root.join("saves"), &dest.join("saves"), "saves", progress)?
        {
            files += count;
            if count > 0 {
                groups.push(format!("saves ({count} files)"));
            }
        }
    }
    if selection.resource_packs {
        if let Some(count) = copy_dir_group(
            &root.join("resourcepacks"),
            &dest.join("resourcepacks"),
            "resourcepacks",
            progress,
        )? {
            files += count;
            if count > 0 {
                groups.push(format!("resourcepacks ({count})"));
            }
        }
    }
    if selection.shader_packs {
        if let Some(count) = copy_dir_group(
            &root.join("shaderpacks"),
            &dest.join("shaderpacks"),
            "shaderpacks",
            progress,
        )? {
            files += count;
            if count > 0 {
                groups.push(format!("shaderpacks ({count})"));
            }
        }
    }
    if selection.scripts {
        for directory in SCRIPT_DIRS {
            if let Some(count) = copy_dir_group(
                &root.join(directory),
                &dest.join(directory),
                directory,
                progress,
            )? {
                files += count;
                if count > 0 {
                    groups.push(format!("{directory} ({count})"));
                }
            }
        }
    }
    if selection.options {
        let mut copied_any = false;
        for file in OPTION_FILES {
            if copy_file_group(
                &root.join(file),
                &dest.join(file),
                file,
                progress,
            )? {
                files += 1;
                copied_any = true;
            }
        }
        if copied_any {
            groups.push("options".to_owned());
        }
    }
    if selection.servers {
        let mut copied_any = false;
        for file in SERVER_FILES {
            if copy_file_group(
                &root.join(file),
                &dest.join(file),
                file,
                progress,
            )? {
                files += 1;
                copied_any = true;
            }
        }
        if copied_any {
            groups.push("server list".to_owned());
        }
    }
    Ok((files, groups))
}

/// Check an instance folder and report the version, loader, and files found.
pub fn detect_folder(path: &Path) -> Result<ImportPlan> {
    let source = path.to_path_buf();
    let metadata = fs::metadata(&source)
        .with_context(|| format!("Folder not found: {}", source.display()))?;
    if !metadata.is_dir() {
        bail!(
            "{} is not a folder. Choose a folder here, or choose a modpack file on the modpack card.",
            source.display()
        );
    }
    let root = find_content_root(&source);
    let paths = metadata_paths(&source, &root);
    let mut detected = Detected::default();

    // 1. CurseForge app instance metadata.
    for base in &paths {
        let file = base.join("minecraftinstance.json");
        if let Some(value) = read_json(&file) {
            if let Some(candidate) = candidate_curseforge_app(&value) {
                detected.apply(candidate, "minecraftinstance.json");
                break;
            }
        }
    }

    // 2. Modrinth App profile metadata.
    for base in &paths {
        let file = base.join("profile.json");
        if let Some(value) = read_json(&file) {
            if let Some(candidate) = candidate_modrinth_profile(&value) {
                detected.apply(candidate, "profile.json");
                break;
            }
        }
    }

    // 3. Prism Launcher / MultiMC metadata.
    let cfg_name = paths
        .iter()
        .find_map(|base| read_instance_cfg_name(&base.join("instance.cfg")));
    for base in &paths {
        let file = base.join("mmc-pack.json");
        if let Some(value) = read_json(&file) {
            if let Some(candidate) = candidate_mmc_pack(&value, cfg_name.clone()) {
                detected.apply(candidate, "mmc-pack.json");
                break;
            }
        }
    }
    if detected.name.is_none() {
        if let Some(name) = cfg_name {
            detected.name = Some(name);
            detected.notes.push("Read the instance name from instance.cfg.".to_owned());
        }
    }

    // 4. Extracted CurseForge or Modrinth pack metadata.
    for base in &paths {
        let file = base.join("manifest.json");
        if let Some(value) = read_json(&file) {
            if let Some(candidate) = candidate_curseforge_manifest(&value) {
                detected.apply(candidate, "manifest.json");
                break;
            }
        }
    }
    for base in &paths {
        let file = base.join("modrinth.index.json");
        if let Some(value) = read_json(&file) {
            if let Some(candidate) = candidate_modrinth_index(&value) {
                detected.apply(candidate, "modrinth.index.json");
                break;
            }
        }
    }

    // 5. Version profiles under versions/<name>/<name>.json.
    if detected.mc_version.is_none() || detected.loader.is_none() {
        if let Some(candidate) = candidate_versions(&root) {
            detected.apply(candidate, "versions/");
        }
    }

    // 6. Mod jars in mods/ (loader and Minecraft version hints).
    let mods_dir = root.join("mods");
    let scan = scan_mods(&mods_dir);
    let explicit_loader = detected.loader;
    if detected.loader.is_none() {
        if let Some(loader) = scan.dominant_loader() {
            detected.loader = Some(loader);
            detected.notes.push(format!(
                "Loader was detected from the mods in mods/ ({}).",
                loader.short()
            ));
        }
    }
    if scan.kinds_present() > 1 {
        detected.notes.push(
            "This folder has more than one kind of mod jar (for example Fabric and Forge). Check the loader before you import."
                .to_owned(),
        );
    }
    if let (Some(explicit), Some(from_mods)) = (explicit_loader, scan.dominant_loader()) {
        let compatible = explicit == from_mods
            || (explicit == Loader::Quilt && from_mods == Loader::Fabric);
        if explicit != Loader::Vanilla && !compatible {
            detected.notes.push(format!(
                "The instance metadata says {}, but mods/ looks like {} mods.",
                explicit.short(),
                from_mods.short()
            ));
        }
    }
    if detected.mc_version.is_none() {
        if let Some(version) = scan.version.clone() {
            detected.mc_version = Some(version);
            detected.notes.push(
                "Minecraft version was guessed from the mods in mods/. Check it before you import."
                    .to_owned(),
            );
        }
    }

    // 7. Folder name if it is a Minecraft version (for example `instances/1.20.1`).
    if detected.mc_version.is_none() {
        if let Some(folder_name) = source.file_name().and_then(|name| name.to_str()) {
            if looks_like_version(folder_name) {
                detected.mc_version = Some(folder_name.to_owned());
                detected.notes.push(format!(
                    "Used the folder name `{folder_name}` as the Minecraft version."
                ));
            }
        }
    }

    // Loader fallback: a folder with no mod jars and no loader data is vanilla.
    let loader = match detected.loader {
        Some(loader) => Some(loader),
        None if scan.total() == 0 => Some(Loader::Vanilla),
        None => {
            detected.notes.push(
                "The mod loader could not be detected from mods/. Choose it above.".to_owned(),
            );
            None
        }
    };
    let loader_version = if loader == Some(Loader::Vanilla) {
        None
    } else {
        detected.loader_version
    };

    let name = detected.name.unwrap_or_else(|| {
        let source_name = source
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if matches!(source_name, ".minecraft" | "minecraft") {
            source
                .parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .unwrap_or("Imported instance")
                .to_owned()
        } else if source_name.is_empty() {
            "Imported instance".to_owned()
        } else {
            source_name.to_owned()
        }
    });

    let config_files = count_files_recursive(&root.join("config"));
    let script_files: usize = SCRIPT_DIRS
        .iter()
        .map(|directory| count_files_recursive(&root.join(directory)))
        .sum();
    let has_options = OPTION_FILES.iter().any(|file| root.join(file).is_file());
    let has_servers = SERVER_FILES.iter().any(|file| root.join(file).is_file());

    Ok(ImportPlan {
        kind: ImportKind::Folder,
        source,
        root: root.clone(),
        name,
        mc_version: detected.mc_version,
        loader,
        loader_version,
        pack_version: detected.pack_version,
        mod_count: count_mod_jars(&mods_dir),
        config_files,
        saves: count_world_dirs(&root.join("saves")),
        resource_packs: count_pack_entries(&root.join("resourcepacks")),
        shader_packs: count_pack_entries(&root.join("shaderpacks")),
        script_files,
        has_options,
        has_servers,
        pack_files: 0,
        override_files: 0,
        notes: detected.notes,
    })
}

/// Import a folder into a specific imported-instances root (used by tests).
pub fn import_folder_in(
    imported_dir: &Path,
    source: &Path,
    options: &FolderOptions,
    progress: Option<ImportProgress<'_>>,
) -> Result<ImportedInstance> {
    let plan = detect_folder(source)?;
    if !plan.has_folder_files() {
        bail!(
            "No Minecraft files were found in {}. Choose the .minecraft folder or the instance folder that holds mods, config, saves, or options.txt.",
            plan.root.display()
        );
    }
    let name = options.name.trim();
    if name.is_empty() {
        bail!("Enter a name for the imported instance.");
    }
    let mc_version = clean_mc_version(&options.mc_version)?;
    let loader_version = match options.loader {
        Loader::Vanilla => None,
        _ => validate_loader_version(options.loader_version.as_deref().unwrap_or(""))?,
    };
    if !options.selection.any() {
        bail!("Choose at least one file group to import.");
    }

    let id = unique_instance_id(imported_dir, name);
    let dir = imported_dir.join(&id);
    fs::create_dir_all(&dir).with_context(|| format!("Could not create {}", dir.display()))?;
    let result = (|| -> Result<ImportedInstance> {
        let (files, groups) = copy_selected_files(&plan.root, &dir, &options.selection, progress)?;
        if files == 0 {
            bail!("None of the chosen file groups contain files in this folder.");
        }
        let meta = InstanceMeta {
            name: name.to_owned(),
            mc_version,
            loader: options.loader,
            loader_version,
            source: ImportKind::Folder.label().to_owned(),
            source_path: plan.source.display().to_string(),
            pack_version: None,
            imported_at: unix_now(),
            imported: groups,
        };
        save_meta(&dir, &meta)?;
        note(
            progress,
            format!("Imported {files} file(s) into {}", dir.display()),
        );
        Ok(ImportedInstance {
            id,
            dir: dir.clone(),
            meta,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

/// Import an instance folder into the Noir data folder.
pub fn import_folder(
    source: &Path,
    options: &FolderOptions,
    progress: Option<ImportProgress<'_>>,
) -> Result<ImportedInstance> {
    import_folder_in(&imported_root(), source, options, progress)
}

// ---------------------------------------------------------------------------
// Modpack archives
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
struct MrpackIndex {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "versionId")]
    version_id: String,
    #[serde(default)]
    dependencies: HashMap<String, Value>,
    #[serde(default)]
    files: Vec<MrpackFile>,
}

#[derive(Debug, Clone, Deserialize)]
struct MrpackFile {
    path: String,
    #[serde(default)]
    hashes: HashMap<String, String>,
    #[serde(default)]
    env: Option<MrpackEnv>,
    #[serde(default)]
    downloads: Vec<String>,
    #[serde(default, rename = "fileSize")]
    file_size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
struct MrpackEnv {
    #[serde(default)]
    client: Option<String>,
}

impl MrpackFile {
    fn client_required(&self) -> bool {
        self.env
            .as_ref()
            .and_then(|env| env.client.as_deref())
            != Some("unsupported")
    }
}

#[derive(Debug, Clone, Deserialize)]
struct CfPackManifest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    minecraft: CfPackMinecraft,
    #[serde(default)]
    files: Vec<CfPackFile>,
    #[serde(default)]
    overrides: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct CfPackMinecraft {
    #[serde(default)]
    version: String,
    #[serde(default, rename = "modLoaders")]
    mod_loaders: Vec<CfPackLoader>,
}

#[derive(Debug, Clone, Deserialize)]
struct CfPackLoader {
    #[serde(default)]
    id: String,
    #[serde(default)]
    primary: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
struct CfPackFile {
    #[serde(default, rename = "projectID")]
    project_id: u32,
    #[serde(default, rename = "fileID")]
    file_id: u32,
    #[serde(default = "yes")]
    required: bool,
}

fn parse_mrpack_index(text: &str) -> Result<MrpackIndex> {
    let index: MrpackIndex =
        serde_json::from_str(text).context("modrinth.index.json is not valid JSON")?;
    let mc_version = index
        .dependencies
        .get("minecraft")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if mc_version.is_none() {
        bail!("The Modrinth modpack does not name a Minecraft version.");
    }
    Ok(index)
}

fn mrpack_loader(index: &MrpackIndex) -> Result<(Loader, Option<String>)> {
    for (key, loader) in [
        ("fabric-loader", Loader::Fabric),
        ("quilt-loader", Loader::Quilt),
        ("neoforge", Loader::NeoForge),
        ("forge", Loader::Forge),
    ] {
        if let Some(version) = index
            .dependencies
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let parsed = validate_loader_version(version).with_context(|| {
                format!("The Modrinth modpack has an invalid {key} version `{version}`.")
            })?;
            return Ok((loader, parsed));
        }
    }
    Ok((Loader::Vanilla, None))
}

fn parse_cf_manifest(text: &str) -> Result<CfPackManifest> {
    let manifest: CfPackManifest =
        serde_json::from_str(text).context("manifest.json is not valid JSON")?;
    if manifest.minecraft.version.trim().is_empty() {
        bail!("The CurseForge modpack manifest does not name a Minecraft version.");
    }
    Ok(manifest)
}

fn cf_pack_loader(manifest: &CfPackManifest) -> (Loader, Option<String>) {
    let chosen = manifest
        .minecraft
        .mod_loaders
        .iter()
        .find(|loader| loader.primary)
        .or_else(|| manifest.minecraft.mod_loaders.first());
    match chosen.and_then(|loader| parse_loader(&loader.id)) {
        Some((loader, version)) => (loader, version),
        None => (Loader::Vanilla, None),
    }
}

fn open_archive(path: &Path) -> Result<ZipArchive<File>> {
    let metadata = fs::metadata(path)
        .with_context(|| format!("File not found: {}", path.display()))?;
    if !metadata.is_file() {
        bail!(
            "{} is not a file. Choose a modpack file here, or choose a folder on the folder card.",
            path.display()
        );
    }
    let file = File::open(path).with_context(|| format!("Could not open {}", path.display()))?;
    ZipArchive::new(file).with_context(|| format!("{} is not a valid zip or .mrpack file", path.display()))
}

fn normalize_zip_name(name: &str) -> String {
    let normalized = name.replace('\\', "/");
    normalized
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_owned()
}

/// Find `file_name` at the root of the zip or inside one wrapper folder.
/// Returns `(entry name in the archive, wrapper prefix such as `pack/` or empty)`.
fn locate_zip_entry(archive: &mut ZipArchive<File>, file_name: &str) -> Option<(String, String)> {
    let mut best: Option<(usize, String, String)> = None;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let original = entry.name().to_owned();
        let normalized = normalize_zip_name(&original);
        if normalized.contains("__MACOSX/") {
            continue;
        }
        let matched = normalized == file_name
            || normalized
                .strip_suffix(file_name)
                .is_some_and(|prefix| prefix.ends_with('/'));
        if !matched {
            continue;
        }
        let prefix = normalized[..normalized.len() - file_name.len()].to_owned();
        let depth = prefix.matches('/').count();
        if best
            .as_ref()
            .map_or(true, |(best_depth, _, _)| depth < *best_depth)
        {
            best = Some((depth, original.clone(), prefix));
        }
    }
    best.map(|(_, entry, prefix)| (entry, prefix))
}

fn read_archive_text(archive: &mut ZipArchive<File>, entry_name: &str) -> Result<String> {
    let entry = archive
        .by_name(entry_name)
        .with_context(|| format!("Could not read {entry_name} in the modpack"))?;
    let mut text = String::new();
    entry
        .take(4 * 1024 * 1024)
        .read_to_string(&mut text)
        .with_context(|| format!("Could not read {entry_name} in the modpack"))?;
    Ok(text)
}

fn count_override_entries(archive: &mut ZipArchive<File>, wrap: &str) -> usize {
    let bases = [
        format!("{wrap}overrides/"),
        format!("{wrap}client-overrides/"),
    ];
    let mut count = 0;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let normalized = normalize_zip_name(entry.name());
        if bases.iter().any(|base| normalized.starts_with(base.as_str())) {
            count += 1;
        }
    }
    count
}

fn safe_relative_path(raw: &str) -> Option<PathBuf> {
    let normalized = raw.trim().replace('\\', "/");
    if normalized.is_empty() || normalized.starts_with('/') {
        return None;
    }
    let mut path = PathBuf::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return None;
        }
        if part.contains(':') || part.chars().any(char::is_control) {
            return None;
        }
        path.push(part);
    }
    if path.as_os_str().is_empty() {
        return None;
    }
    Some(path)
}

/// Check a modpack file (`.mrpack` or CurseForge `.zip`) before importing it.
pub fn detect_archive(path: &Path) -> Result<ImportPlan> {
    let source = path.to_path_buf();
    let mut archive = open_archive(&source)?;

    if let Some((entry_name, wrap)) = locate_zip_entry(&mut archive, "modrinth.index.json") {
        let text = read_archive_text(&mut archive, &entry_name)?;
        let index = parse_mrpack_index(&text)?;
        let (loader, loader_version) = mrpack_loader(&index)?;
        let mc_version = index
            .dependencies
            .get("minecraft")
            .and_then(Value::as_str)
            .map(|value| value.trim().to_owned());
        let client_files = index.files.iter().filter(|file| file.client_required()).count();
        let override_files = count_override_entries(&mut archive, &wrap);
        let fallback_name = source
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Modrinth modpack")
            .to_owned();
        let name = if index.name.trim().is_empty() {
            fallback_name
        } else {
            index.name.trim().to_owned()
        };
        let mut notes = vec![format!(
            "{client_files} pack file(s) to download with hash checks; {override_files} override file(s)."
        )];
        if loader == Loader::Vanilla {
            notes.push("This pack does not name a mod loader, so it will import as Vanilla.".to_owned());
        }
        return Ok(ImportPlan {
            kind: ImportKind::Modrinth,
            source,
            root: path.to_path_buf(),
            name,
            mc_version,
            loader: Some(loader),
            loader_version,
            pack_version: Some(index.version_id).filter(|value| !value.trim().is_empty()),
            mod_count: 0,
            config_files: 0,
            saves: 0,
            resource_packs: 0,
            shader_packs: 0,
            script_files: 0,
            has_options: false,
            has_servers: false,
            pack_files: client_files,
            override_files,
            notes,
        });
    }

    if let Some((entry_name, wrap)) = locate_zip_entry(&mut archive, "manifest.json") {
        let text = read_archive_text(&mut archive, &entry_name)?;
        if let Ok(manifest) = parse_cf_manifest(&text) {
            let (loader, loader_version) = cf_pack_loader(&manifest);
            let required = manifest
                .files
                .iter()
                .filter(|file| file.required && file.project_id != 0 && file.file_id != 0)
                .count();
            let override_files = count_override_entries(&mut archive, &wrap);
            let fallback_name = source
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("CurseForge modpack")
                .to_owned();
            let name = if manifest.name.trim().is_empty() {
                fallback_name
            } else {
                manifest.name.trim().to_owned()
            };
            let mut notes = vec![format!(
                "{required} CurseForge file(s) to download; {override_files} override file(s)."
            )];
            if loader == Loader::Vanilla {
                notes.push("This pack does not name a mod loader, so it will import as Vanilla.".to_owned());
            }
            if !curseforge::has_key() {
                notes.push(format!(
                    "CurseForge modpacks need a free CurseForge API key. Add it in Settings (get one at {}).",
                    curseforge::KEY_URL
                ));
            }
            return Ok(ImportPlan {
                kind: ImportKind::CurseForge,
                source,
                root: path.to_path_buf(),
                name,
                mc_version: Some(manifest.minecraft.version.trim().to_owned()),
                loader: Some(loader),
                loader_version,
                pack_version: Some(manifest.version).filter(|value| !value.trim().is_empty()),
                mod_count: 0,
                config_files: 0,
                saves: 0,
                resource_packs: 0,
                shader_packs: 0,
                script_files: 0,
                has_options: false,
                has_servers: false,
                pack_files: required,
                override_files,
                notes,
            });
        }
    }

    bail!(
        "{} is not a Modrinth modpack (.mrpack) or a CurseForge modpack zip. It needs modrinth.index.json or a CurseForge manifest.json.",
        source.display()
    )
}

fn extract_override_dirs(
    archive: &mut ZipArchive<File>,
    wrap: &str,
    override_dir: &str,
    dest: &Path,
    progress: Option<ImportProgress<'_>>,
) -> Result<usize> {
    let override_dir = override_dir.trim().trim_matches('/');
    let override_dir = if override_dir.is_empty() {
        "overrides"
    } else {
        override_dir
    };
    if safe_relative_path(override_dir).is_none() {
        bail!("The modpack has an unsafe overrides folder `{override_dir}`.");
    }
    let mut bases = vec![format!("{wrap}{override_dir}/")];
    let client_overrides = format!("{wrap}client-overrides/");
    if !bases.contains(&client_overrides) {
        bases.push(client_overrides);
    }
    let mut extracted = 0usize;
    for base in bases {
        for index in 0..archive.len() {
            let (raw_name, is_dir) = {
                let entry = archive.by_index(index)?;
                (entry.name().to_owned(), entry.is_dir())
            };
            if is_dir {
                continue;
            }
            let normalized = normalize_zip_name(&raw_name);
            let Some(relative_raw) = normalized.strip_prefix(&base) else {
                continue;
            };
            let Some(relative) = safe_relative_path(relative_raw) else {
                bail!("The modpack has an unsafe file path: {raw_name}");
            };
            let output = dest.join(&relative);
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut entry = archive.by_index(index)?;
            let mut out = File::create(&output)
                .with_context(|| format!("Could not create {}", output.display()))?;
            io::copy(&mut entry, &mut out)
                .with_context(|| format!("Could not extract {}", output.display()))?;
            extracted += 1;
        }
    }
    if extracted > 0 {
        note(progress, format!("Extracted {extracted} override file(s)."));
    }
    Ok(extracted)
}

fn import_mrpack(
    archive: &mut ZipArchive<File>,
    client: &Client,
    dir: &Path,
    progress: Option<ImportProgress<'_>>,
) -> Result<usize> {
    let (entry_name, wrap) = locate_zip_entry(archive, "modrinth.index.json")
        .context("The Modrinth modpack has no modrinth.index.json.")?;
    let text = read_archive_text(archive, &entry_name)?;
    let index = parse_mrpack_index(&text)?;
    let files: Vec<&MrpackFile> = index
        .files
        .iter()
        .filter(|file| file.client_required())
        .collect();
    let total = files.len();
    let mut downloaded = 0usize;
    for (position, file) in files.iter().enumerate() {
        let relative = safe_relative_path(&file.path)
            .with_context(|| format!("The modpack lists an unsafe file path `{}`.", file.path))?;
        let dest = dir.join(&relative);
        note(
            progress,
            format!("Downloading pack files ({}/{total}): {}", position + 1, file.path),
        );
        let checksums = Checksums {
            sha1: file
                .hashes
                .get("sha1")
                .map(String::as_str)
                .filter(|value| !value.is_empty()),
            sha512: file
                .hashes
                .get("sha512")
                .map(String::as_str)
                .filter(|value| !value.is_empty()),
            size: file.file_size.filter(|size| *size > 0),
            quick_skip: false,
        };
        let mut last_error: Option<String> = None;
        let mut ok = false;
        for url in &file.downloads {
            let url = url.trim();
            if url.is_empty() {
                continue;
            }
            match minecraft::ensure_download(client, url, &dest, checksums.clone()) {
                Ok(_) => {
                    ok = true;
                    break;
                }
                Err(error) => last_error = Some(format!("{error:#}")),
            }
        }
        if !ok {
            let detail = last_error.unwrap_or_else(|| "the modpack lists no download URL".to_owned());
            bail!("Could not download {}: {detail}", file.path);
        }
        downloaded += 1;
    }
    extract_override_dirs(archive, &wrap, "overrides", dir, progress)?;
    Ok(downloaded)
}

fn find_curseforge_value(client: &Client, url: &str, key: &str) -> Result<String> {
    let mut request = client.get(url).header("Accept", "application/json");
    if !key.is_empty() {
        request = request.header("x-api-key", key);
    }
    let response = request
        .send()
        .with_context(|| "Could not reach CurseForge")?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!(
            "CurseForge request failed (HTTP {}): {}",
            status.as_u16(),
            text.trim().chars().take(160).collect::<String>()
        );
    }
    Ok(text)
}

fn import_cf_pack(
    archive: &mut ZipArchive<File>,
    client: &Client,
    dir: &Path,
    progress: Option<ImportProgress<'_>>,
    api_base: &str,
    check_key: bool,
) -> Result<usize> {
    let api_key = if check_key {
        curseforge::api_key().context("CurseForge API key is missing.")?
    } else {
        String::new()
    };
    let (entry_name, wrap) = locate_zip_entry(archive, "manifest.json")
        .context("The CurseForge modpack has no manifest.json.")?;
    let text = read_archive_text(archive, &entry_name)?;
    let manifest = parse_cf_manifest(&text)?;
    let required: Vec<&CfPackFile> = manifest
        .files
        .iter()
        .filter(|file| file.required && file.project_id != 0 && file.file_id != 0)
        .collect();
    let optional = manifest
        .files
        .iter()
        .filter(|file| !file.required && file.project_id != 0 && file.file_id != 0)
        .count();
    if optional > 0 {
        note(
            progress,
            format!("Skipping {optional} optional CurseForge file(s)."),
        );
    }
    let total = required.len();
    let mods_dir = dir.join("mods");
    fs::create_dir_all(&mods_dir)?;
    let mut downloaded = 0usize;
    for (position, packed) in required.iter().enumerate() {
        note(
            progress,
            format!(
                "Downloading CurseForge files ({}/{total}): mod {} file {}",
                position + 1,
                packed.project_id,
                packed.file_id
            ),
        );
        let file_text = find_curseforge_value(
            client,
            &format!(
                "{api_base}/mods/{}/files/{}",
                packed.project_id, packed.file_id
            ),
            &api_key,
        )?;
        let parsed: Value = serde_json::from_str(&file_text)
            .context("CurseForge returned bad file JSON while importing the modpack")?;
        let file_value = parsed
            .get("data")
            .cloned()
            .context("CurseForge returned no file data while importing the modpack")?;
        let file: curseforge::CfFile = serde_json::from_value(file_value)
            .context("CurseForge returned an unexpected file record while importing the modpack")?;
        let filename = crate::mods::safe_jar_filename(&file.file_name)?;
        let dest = mods_dir.join(filename);
        let checksums = Checksums {
            sha1: file.sha1(),
            sha512: None,
            size: (file.file_length > 0).then_some(file.file_length),
            quick_skip: false,
        };
        let first_url = curseforge::file_download_url(&file);
        let mut last_error =
            match minecraft::ensure_download(client, &first_url, &dest, checksums.clone()) {
            Ok(_) => None,
            Err(error) => Some(format!("{error:#}")),
        };
        if last_error.is_some() {
            let url_text = find_curseforge_value(
                client,
                &format!(
                    "{api_base}/mods/{}/files/{}/download-url",
                    packed.project_id, packed.file_id
                ),
                &api_key,
            )?;
            let url_value: Value = serde_json::from_str(&url_text)
                .context("CurseForge returned a bad download URL response")?;
            if let Some(api_url) = url_value.get("data").and_then(Value::as_str) {
                if !api_url.trim().is_empty() && api_url != first_url {
                    match minecraft::ensure_download(client, api_url, &dest, checksums.clone()) {
                        Ok(_) => last_error = None,
                        Err(error) => last_error = Some(format!("{error:#}")),
                    }
                }
            }
        }
        if let Some(error) = last_error {
            bail!(
                "Could not download CurseForge mod {} file {}: {error}",
                packed.project_id,
                packed.file_id
            );
        }
        downloaded += 1;
    }
    extract_override_dirs(archive, &wrap, &manifest.overrides, dir, progress)?;
    Ok(downloaded)
}

/// Import a modpack into a specific imported-instances root (used by tests).
pub fn import_archive_in(
    imported_dir: &Path,
    client: &Client,
    path: &Path,
    name_override: Option<&str>,
    progress: Option<ImportProgress<'_>>,
) -> Result<ImportedInstance> {
    import_archive_in_impl(
        imported_dir,
        client,
        path,
        name_override,
        progress,
        curseforge::API_BASE,
        true,
    )
}

fn import_archive_in_impl(
    imported_dir: &Path,
    client: &Client,
    path: &Path,
    name_override: Option<&str>,
    progress: Option<ImportProgress<'_>>,
    cf_api_base: &str,
    check_cf_key: bool,
) -> Result<ImportedInstance> {
    let plan = detect_archive(path)?;
    let name = name_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(plan.name.trim());
    if name.is_empty() {
        bail!("Enter a name for the imported modpack.");
    }
    let mc_version = plan
        .mc_version
        .clone()
        .context("The modpack does not name a Minecraft version.")?;
    let mc_version = clean_mc_version(&mc_version)?;
    let loader = plan.loader.unwrap_or(Loader::Vanilla);
    if plan.kind == ImportKind::CurseForge && check_cf_key && !curseforge::has_key() {
        bail!(
            "CurseForge modpacks need a free CurseForge API key. Get one at {}, then add it in Settings > CurseForge API key. You can also install the pack in another launcher and import its instance folder instead.",
            curseforge::KEY_URL
        );
    }
    let loader_version = if loader == Loader::Vanilla {
        None
    } else {
        validate_loader_version(plan.loader_version.as_deref().unwrap_or(""))?
    };

    let id = unique_instance_id(imported_dir, name);
    let dir = imported_dir.join(&id);
    fs::create_dir_all(&dir).with_context(|| format!("Could not create {}", dir.display()))?;
    let result = (|| -> Result<ImportedInstance> {
        let mut archive = open_archive(path)?;
        let downloaded = match plan.kind {
            ImportKind::Modrinth => import_mrpack(&mut archive, client, &dir, progress)?,
            ImportKind::CurseForge => {
                import_cf_pack(&mut archive, client, &dir, progress, cf_api_base, check_cf_key)?
            }
            ImportKind::Folder => unreachable!(),
        };
        let mods = count_mod_jars(&dir.join("mods"));
        let meta = InstanceMeta {
            name: name.to_owned(),
            mc_version,
            loader,
            loader_version,
            source: plan.kind.label().to_owned(),
            source_path: path.display().to_string(),
            pack_version: plan.pack_version.clone(),
            imported_at: unix_now(),
            imported: vec![
                format!("{downloaded} downloaded file(s)"),
                format!("{mods} mod(s)"),
            ],
        };
        save_meta(&dir, &meta)?;
        note(
            progress,
            format!("Imported modpack `{}` into {}", meta.name, dir.display()),
        );
        Ok(ImportedInstance {
            id,
            dir: dir.clone(),
            meta,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

/// Import a modpack file into the Noir data folder.
pub fn import_archive(
    client: &Client,
    path: &Path,
    name_override: Option<&str>,
    progress: Option<ImportProgress<'_>>,
) -> Result<ImportedInstance> {
    import_archive_in(
        &imported_root(),
        client,
        path,
        name_override,
        progress,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha512};
    use std::io::Write;
    use std::net::{SocketAddr, TcpListener};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn temp_root(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "noir-instances-test-{tag}-{}-{stamp}",
            std::process::id()
        ))
    }

    fn write(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let file = File::create(path).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        for (name, bytes) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
    }

    fn jar_with(path: &Path, metadata_name: &str, metadata: &[u8]) {
        make_zip(path, &[(metadata_name, metadata)]);
    }

    #[test]
    fn detects_curseforge_app_folder_and_imports_selected_files() {
        let root = temp_root("cf-folder");
        let source = root.join("My Forge Pack");
        write(
            &source.join("minecraftinstance.json"),
            br#"{"name":"My Forge Pack","gameVersion":"1.20.1","baseModLoader":{"name":"forge-47.2.0"}}"#,
        );
        jar_with(&source.join("mods/jei.jar"), "META-INF/mods.toml", b"modLoader=\"javafml\"");
        write(&source.join("mods/old.jar.disabled"), b"disabled");
        write(&source.join("config/jei.cfg"), b"config");
        write(&source.join("saves/World/level.dat"), b"level");
        write(&source.join("saves/World2/level.dat"), b"level");
        write(&source.join("resourcepacks/Cool.zip"), b"pack");
        write(&source.join("shaderpacks/Shiny.zip"), b"shader");
        write(&source.join("kubejs/startup.js"), b"script");
        write(&source.join("options.txt"), b"version:3465\n");
        write(&source.join("servers.dat"), b"servers");

        let plan = detect_folder(&source).unwrap();
        assert_eq!(plan.kind, ImportKind::Folder);
        assert_eq!(plan.name, "My Forge Pack");
        assert_eq!(plan.mc_version.as_deref(), Some("1.20.1"));
        assert_eq!(plan.loader, Some(Loader::Forge));
        assert_eq!(plan.loader_version.as_deref(), Some("47.2.0"));
        assert_eq!(plan.mod_count, 2);
        assert_eq!(plan.config_files, 1);
        assert_eq!(plan.saves, 2);
        assert_eq!(plan.resource_packs, 1);
        assert_eq!(plan.shader_packs, 1);
        assert_eq!(plan.script_files, 1);
        assert!(plan.has_options);
        assert!(plan.has_servers);

        let imported_root = root.join("instances");
        let options = FolderOptions {
            name: "My Forge Pack".to_owned(),
            mc_version: "1.20.1".to_owned(),
            loader: Loader::Forge,
            loader_version: Some("47.2.0".to_owned()),
            selection: ImportSelection::default(),
        };
        let imported = import_folder_in(&imported_root, &source, &options, None).unwrap();
        assert_eq!(imported.id, "my-forge-pack");
        assert_eq!(imported.meta.name, "My Forge Pack");
        assert_eq!(imported.meta.loader, Loader::Forge);
        assert_eq!(imported.meta.loader_version.as_deref(), Some("47.2.0"));
        assert_eq!(imported.mod_count(), 2);
        assert!(imported.dir.join("mods/jei.jar").is_file());
        assert!(imported.dir.join("mods/old.jar.disabled").is_file());
        assert!(imported.dir.join("config/jei.cfg").is_file());
        assert!(imported.dir.join("saves/World/level.dat").is_file());
        assert!(imported.dir.join("saves/World2/level.dat").is_file());
        assert!(imported.dir.join("resourcepacks/Cool.zip").is_file());
        assert!(imported.dir.join("shaderpacks/Shiny.zip").is_file());
        assert!(imported.dir.join("kubejs/startup.js").is_file());
        assert!(imported.dir.join("options.txt").is_file());
        assert!(imported.dir.join("servers.dat").is_file());
        assert!(imported.dir.join(META_FILE).is_file());

        let loaded = load_imported_instance_in(&imported_root, "my-forge-pack")
            .unwrap()
            .unwrap();
        assert_eq!(loaded.meta, imported.meta);
        let listed = load_imported_instances_in(&imported_root);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "my-forge-pack");

        // A second import with the same name gets its own folder and copies only the chosen groups.
        let mut selection = ImportSelection::default();
        selection.config = false;
        selection.saves = false;
        selection.resource_packs = false;
        selection.shader_packs = false;
        selection.scripts = false;
        selection.options = false;
        selection.servers = false;
        let second = import_folder_in(
            &imported_root,
            &source,
            &FolderOptions {
                name: "My Forge Pack".to_owned(),
                mc_version: "1.20.1".to_owned(),
                loader: Loader::Forge,
                loader_version: Some("47.2.0".to_owned()),
                selection,
            },
            None,
        )
        .unwrap();
        assert_eq!(second.id, "my-forge-pack-2");
        assert!(second.dir.join("mods/jei.jar").is_file());
        assert!(!second.dir.join("config").exists());
        assert!(!second.dir.join("saves").exists());
        assert!(!second.dir.join("options.txt").exists());

        // The source folder is untouched.
        assert!(source.join("mods/jei.jar").is_file());
        assert!(source.join("config/jei.cfg").is_file());

        delete_imported_instance_in(&imported_root, "my-forge-pack-2").unwrap();
        assert!(!second.dir.exists());
        assert!(load_imported_instance_in(&imported_root, "my-forge-pack-2")
            .unwrap()
            .is_none());
        assert!(delete_imported_instance_in(&imported_root, "../outside").is_err());
        assert!(load_imported_instance_in(&imported_root, "../outside").is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn detects_prism_layout_in_dot_minecraft_subfolder() {
        let root = temp_root("prism");
        let instance = root.join("Prism Pack");
        write(
            &instance.join("mmc-pack.json"),
            br#"{"components":[
                {"uid":"net.minecraft","version":"1.21.4"},
                {"uid":"net.fabricmc.fabric-loader","version":"0.16.9"},
                {"uid":"org.lwjgl3","version":"3.3.3"}
            ]}"#,
        );
        write(&instance.join("instance.cfg"), b"InstanceType=OneSix\nname=Prism Pack\n");
        jar_with(
            &instance.join(".minecraft/mods/sodium.jar"),
            "fabric.mod.json",
            br#"{"schemaVersion":1,"id":"sodium","depends":{"minecraft":">=1.21.4"}}"#,
        );
        write(&instance.join(".minecraft/options.txt"), b"version:3955\n");

        let plan = detect_folder(&instance).unwrap();
        assert_eq!(plan.root, instance.join(".minecraft"));
        assert_eq!(plan.name, "Prism Pack");
        assert_eq!(plan.mc_version.as_deref(), Some("1.21.4"));
        assert_eq!(plan.loader, Some(Loader::Fabric));
        assert_eq!(plan.loader_version.as_deref(), Some("0.16.9"));
        assert_eq!(plan.mod_count, 1);
        assert!(plan.has_options);
        assert!(plan.notes.iter().any(|note| note.contains("mmc-pack.json")));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn detects_modrinth_profile_and_quilt_and_neoforge_metadata() {
        let root = temp_root("profiles");

        let modrinth = root.join("Modrinth Pack");
        write(
            &modrinth.join("profile.json"),
            br#"{"name":"Modrinth Pack","game_version":"1.21.1","loader":"fabric","loader_version":"0.16.10"}"#,
        );
        write(&modrinth.join("options.txt"), b"version:3955\n");
        let plan = detect_folder(&modrinth).unwrap();
        assert_eq!(plan.name, "Modrinth Pack");
        assert_eq!(plan.mc_version.as_deref(), Some("1.21.1"));
        assert_eq!(plan.loader, Some(Loader::Fabric));
        assert_eq!(plan.loader_version.as_deref(), Some("0.16.10"));

        let quilt = root.join("Quilt Pack");
        write(
            &quilt.join("mmc-pack.json"),
            br#"{"components":[
                {"uid":"net.minecraft","version":"1.20.4"},
                {"uid":"org.quiltmc.quilt-loader","version":"0.27.1"}
            ]}"#,
        );
        write(&quilt.join(".minecraft/mods/q.jar"), b"not a valid jar");
        let plan = detect_folder(&quilt).unwrap();
        assert_eq!(plan.mc_version.as_deref(), Some("1.20.4"));
        assert_eq!(plan.loader, Some(Loader::Quilt));
        assert_eq!(plan.loader_version.as_deref(), Some("0.27.1"));

        let neoforge = root.join("Neo Pack");
        write(
            &neoforge.join("minecraftinstance.json"),
            br#"{"name":"Neo Pack","gameVersion":"1.21.4","baseModLoader":{"name":"neoforge-21.4.120"}}"#,
        );
        write(&neoforge.join("options.txt"), b"version:4189\n");
        let plan = detect_folder(&neoforge).unwrap();
        assert_eq!(plan.mc_version.as_deref(), Some("1.21.4"));
        assert_eq!(plan.loader, Some(Loader::NeoForge));
        assert_eq!(plan.loader_version.as_deref(), Some("21.4.120"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn guesses_version_and_loader_from_mod_jars_when_metadata_is_missing() {
        let root = temp_root("mod-scan");
        let folder = root.join("Unknown Pack");
        jar_with(
            &folder.join("mods/a.jar"),
            "fabric.mod.json",
            br#"{"schemaVersion":1,"id":"a","depends":{"minecraft":">=1.20.1"}}"#,
        );
        jar_with(
            &folder.join("mods/b.jar"),
            "fabric.mod.json",
            br#"{"schemaVersion":1,"id":"b","depends":{"minecraft":"~1.20.4"}}"#,
        );
        make_zip(
            &folder.join("mods/c.jar"),
            &[
                ("fabric.mod.json", br#"{"schemaVersion":1,"id":"c","depends":{"minecraft":[">=1.19.2","<1.21"]}}"#.as_slice()),
            ],
        );
        let plan = detect_folder(&folder).unwrap();
        assert_eq!(plan.loader, Some(Loader::Fabric));
        assert_eq!(plan.mc_version.as_deref(), Some("1.20.4"));
        assert!(plan
            .notes
            .iter()
            .any(|note| note.contains("guessed from the mods")));

        // A plain options.txt folder with no mods and no metadata defaults to Vanilla.
        let vanilla = root.join("Vanilla");
        write(&vanilla.join("options.txt"), b"version:3465\n");
        let plan = detect_folder(&vanilla).unwrap();
        assert_eq!(plan.loader, Some(Loader::Vanilla));
        assert_eq!(plan.mc_version, None);
        assert_eq!(plan.name, "Vanilla");
        assert!(plan.has_folder_files());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn detects_versions_profiles_and_folder_named_after_a_version() {
        let root = temp_root("versions");
        let game = root.join(".minecraft");
        write(&game.join("versions/1.20.1/1.20.1.json"), b"{\"id\":\"1.20.1\"}");
        write(
            &game.join("versions/fabric-loader-0.15.11-1.20.1/fabric-loader-0.15.11-1.20.1.json"),
            br#"{"id":"fabric-loader-0.15.11-1.20.1","inheritsFrom":"1.20.1","mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient"}"#,
        );
        write(&game.join("options.txt"), b"version:3465\n");
        let plan = detect_folder(&game).unwrap();
        assert_eq!(plan.mc_version.as_deref(), Some("1.20.1"));
        assert_eq!(plan.loader, Some(Loader::Fabric));
        assert_eq!(plan.loader_version.as_deref(), Some("0.15.11"));

        let version_folder = root.join("1.19.2");
        write(&version_folder.join("options.txt"), b"version:3120\n");
        let plan = detect_folder(&version_folder).unwrap();
        assert_eq!(plan.mc_version.as_deref(), Some("1.19.2"));
        assert_eq!(plan.name, "1.19.2");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn folder_import_rejects_empty_folders_bad_versions_and_bad_paths() {
        let root = temp_root("bad-folder");
        let empty = root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        let imported_root = root.join("imported");
        let options = FolderOptions {
            name: "Empty".to_owned(),
            mc_version: "1.20.1".to_owned(),
            loader: Loader::Vanilla,
            loader_version: None,
            selection: ImportSelection::default(),
        };
        let error = import_folder_in(&imported_root, &empty, &options, None).unwrap_err();
        assert!(error.to_string().contains("No Minecraft files were found"));
        assert!(!imported_root.join("empty").exists());

        let folder = root.join("Pack");
        write(&folder.join("options.txt"), b"version:3465\n");
        let mut bad = options.clone();
        bad.name = "Pack".to_owned();
        bad.mc_version = "../1.20.1".to_owned();
        let error = import_folder_in(&imported_root, &folder, &bad, None).unwrap_err();
        assert!(error.to_string().contains("not a valid Minecraft version"));
        bad.mc_version = "1.20.1".to_owned();
        bad.loader = Loader::Forge;
        bad.loader_version = Some("47.2.0/../../x".to_owned());
        let error = import_folder_in(&imported_root, &folder, &bad, None).unwrap_err();
        assert!(error.to_string().contains("not a valid loader version"));
        bad.loader_version = None;
        bad.selection = ImportSelection {
            mods: false,
            config: false,
            saves: false,
            resource_packs: false,
            shader_packs: false,
            scripts: false,
            options: false,
            servers: false,
        };
        let error = import_folder_in(&imported_root, &folder, &bad, None).unwrap_err();
        assert!(error.to_string().contains("at least one file group"));
        assert!(detect_folder(&root.join("missing")).is_err());

        assert_eq!(slugify("My Cool Pack!"), "my-cool-pack");
        assert_eq!(slugify("!!!"), "instance");
        assert_eq!(slugify("1.20.1"), "1-20-1");
        fs::remove_dir_all(&root).unwrap();
    }

    /// Read a full HTTP request head. Answering before the head is complete can
    /// make Windows reset the connection while unread request bytes are pending.
    fn read_request_head(stream: &mut std::net::TcpStream) -> Option<String> {
        let mut data = Vec::new();
        let mut buffer = [0u8; 1024];
        loop {
            match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    data.extend_from_slice(&buffer[..read]);
                    if data.windows(4).any(|window| window == b"\r\n\r\n")
                        || data.len() > 64 * 1024
                    {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        if data.is_empty() {
            None
        } else {
            Some(String::from_utf8_lossy(&data).into_owned())
        }
    }

    struct TestServer {
        addr: SocketAddr,
        requests: Arc<AtomicUsize>,
        stop: Arc<AtomicBool>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl TestServer {
        fn start(body: Vec<u8>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let requests = Arc::new(AtomicUsize::new(0));
            let stop = Arc::new(AtomicBool::new(false));
            let requests_thread = requests.clone();
            let stop_thread = stop.clone();
            let handle = thread::spawn(move || {
                while !stop_thread.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                            if read_request_head(&mut stream).is_none() {
                                continue;
                            }
                            requests_thread.fetch_add(1, Ordering::SeqCst);
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(&body);
                            let _ = stream.flush();
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                addr,
                requests,
                stop,
                handle: Some(handle),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("http://{}{}", self.addr, path)
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    #[test]
    fn imports_mrpack_files_with_hash_checks_and_overrides() {
        let root = temp_root("mrpack");
        let payload = b"fake mod jar bytes for the mrpack test".to_vec();
        let payload_sha512 = hex::encode(Sha512::digest(&payload));
        let server = TestServer::start(payload.clone());
        let client = Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let pack_path = root.join("test.mrpack");
        let index = serde_json::json!({
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": "2.1.0",
            "name": "Test MR Pack",
            "dependencies": {
                "minecraft": "1.21.4",
                "fabric-loader": "0.16.9"
            },
            "files": [
                {
                    "path": "mods/example-mod.jar",
                    "hashes": {"sha512": payload_sha512},
                    "env": {"client": "required", "server": "unsupported"},
                    "downloads": [server.url("/files/example-mod.jar")],
                    "fileSize": payload.len()
                },
                {
                    "path": "mods/server-only.jar",
                    "hashes": {"sha512": payload_sha512},
                    "env": {"client": "unsupported", "server": "required"},
                    "downloads": [server.url("/files/server-only.jar")]
                }
            ]
        });
        let index_text = serde_json::to_vec(&index).unwrap();
        make_zip(
            &pack_path,
            &[
                ("modrinth.index.json", index_text.as_slice()),
                ("overrides/config/test.cfg", b"from overrides"),
                ("client-overrides/config/test.cfg", b"from client overrides"),
                ("overrides/options.txt", b"version:4189\n"),
            ],
        );

        let plan = detect_archive(&pack_path).unwrap();
        assert_eq!(plan.kind, ImportKind::Modrinth);
        assert_eq!(plan.name, "Test MR Pack");
        assert_eq!(plan.mc_version.as_deref(), Some("1.21.4"));
        assert_eq!(plan.loader, Some(Loader::Fabric));
        assert_eq!(plan.loader_version.as_deref(), Some("0.16.9"));
        assert_eq!(plan.pack_version.as_deref(), Some("2.1.0"));
        assert_eq!(plan.pack_files, 1);
        assert_eq!(plan.override_files, 3);

        let imported_root = root.join("instances");
        let imported = import_archive_in(&imported_root, &client, &pack_path, None, None).unwrap();
        assert_eq!(imported.id, "test-mr-pack");
        assert_eq!(imported.meta.name, "Test MR Pack");
        assert_eq!(imported.meta.mc_version, "1.21.4");
        assert_eq!(imported.meta.loader, Loader::Fabric);
        assert_eq!(imported.meta.loader_version.as_deref(), Some("0.16.9"));
        assert_eq!(imported.meta.pack_version.as_deref(), Some("2.1.0"));
        assert_eq!(imported.meta.source, "Modrinth modpack");
        assert_eq!(
            fs::read(imported.dir.join("mods/example-mod.jar")).unwrap(),
            payload
        );
        assert!(!imported.dir.join("mods/server-only.jar").exists());
        assert_eq!(
            fs::read_to_string(imported.dir.join("config/test.cfg")).unwrap(),
            "from client overrides"
        );
        assert!(imported.dir.join("options.txt").is_file());
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);

        let name_override =
            import_archive_in(&imported_root, &client, &pack_path, Some("Renamed Pack"), None)
                .unwrap();
        assert_eq!(name_override.id, "renamed-pack");
        assert_eq!(name_override.meta.name, "Renamed Pack");
        assert_eq!(server.requests.load(Ordering::SeqCst), 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mrpack_hash_mismatch_and_unsafe_paths_are_rejected_and_cleaned_up() {
        let root = temp_root("mrpack-bad");
        let payload = b"tampered payload".to_vec();
        let server = TestServer::start(payload);
        let client = Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let imported_root = root.join("instances");

        let bad_hash_pack = root.join("bad-hash.mrpack");
        let index = serde_json::json!({
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": "1.0",
            "name": "Bad Hash",
            "dependencies": {"minecraft": "1.21.4", "fabric-loader": "0.16.9"},
            "files": [{
                "path": "mods/bad.jar",
                "hashes": {"sha512": "00".repeat(64)},
                "downloads": [server.url("/bad.jar")]
            }]
        });
        let index_text = serde_json::to_vec(&index).unwrap();
        make_zip(
            &bad_hash_pack,
            &[("modrinth.index.json", index_text.as_slice())],
        );
        let error =
            import_archive_in(&imported_root, &client, &bad_hash_pack, None, None).unwrap_err();
        assert!(format!("{error:#}").contains("hash check"));
        assert!(!imported_root.join("bad-hash").exists());
        assert!(load_imported_instances_in(&imported_root).is_empty());

        let escape_pack = root.join("escape.mrpack");
        let index = serde_json::json!({
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": "1.0",
            "name": "Escape",
            "dependencies": {"minecraft": "1.21.4"},
            "files": [{
                "path": "../outside.jar",
                "hashes": {"sha512": "00".repeat(64)},
                "downloads": [server.url("/x.jar")]
            }]
        });
        let index_text = serde_json::to_vec(&index).unwrap();
        make_zip(&escape_pack, &[("modrinth.index.json", index_text.as_slice())]);
        let error = import_archive_in(&imported_root, &client, &escape_pack, None, None).unwrap_err();
        assert!(format!("{error:#}").contains("unsafe file path"));
        assert!(!imported_root.join("escape").exists());

        let bad_overrides = root.join("bad-overrides.mrpack");
        let index = serde_json::json!({
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": "1.0",
            "name": "Bad Overrides",
            "dependencies": {"minecraft": "1.21.4"},
            "files": []
        });
        let index_text = serde_json::to_vec(&index).unwrap();
        make_zip(
            &bad_overrides,
            &[
                ("modrinth.index.json", index_text.as_slice()),
                ("overrides/../evil.txt", b"nope"),
            ],
        );
        let error =
            import_archive_in(&imported_root, &client, &bad_overrides, None, None).unwrap_err();
        assert!(format!("{error:#}").contains("unsafe file path"));
        assert!(!imported_root.join("bad-overrides").exists());

        let zip_pack = root.join("plain.zip");
        make_zip(&zip_pack, &[("readme.txt", b"not a modpack")]);
        assert!(detect_archive(&zip_pack).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn detects_curseforge_modpack_zip_and_parses_manifest() {
        let root = temp_root("cf-zip");
        let manifest = serde_json::json!({
            "manifestType": "minecraftModpack",
            "manifestVersion": 1,
            "name": "RLCraft Test",
            "version": "2.9.3",
            "minecraft": {
                "version": "1.12.2",
                "modLoaders": [
                    {"id": "forge-14.23.5.2860", "primary": true}
                ]
            },
            "files": [
                {"projectID": 123, "fileID": 456, "required": true},
                {"projectID": 124, "fileID": 457, "required": false}
            ],
            "overrides": "overrides"
        });
        let manifest_text = serde_json::to_vec(&manifest).unwrap();
        let pack = root.join("rlcraft.zip");
        make_zip(
            &pack,
            &[
                ("manifest.json", manifest_text.as_slice()),
                ("overrides/config/forge.cfg", b"cfg"),
                ("overrides/options.txt", b"version:1343\n"),
                ("overrides/mods/mod.jar", b"jar"),
            ],
        );
        let plan = detect_archive(&pack).unwrap();
        assert_eq!(plan.kind, ImportKind::CurseForge);
        assert_eq!(plan.name, "RLCraft Test");
        assert_eq!(plan.mc_version.as_deref(), Some("1.12.2"));
        assert_eq!(plan.loader, Some(Loader::Forge));
        assert_eq!(plan.loader_version.as_deref(), Some("14.23.5.2860"));
        assert_eq!(plan.pack_version.as_deref(), Some("2.9.3"));
        assert_eq!(plan.pack_files, 1);
        assert_eq!(plan.override_files, 3);
        assert_eq!(cf_pack_loader(&parse_cf_manifest(&String::from_utf8(manifest_text).unwrap()).unwrap()), (Loader::Forge, Some("14.23.5.2860".to_owned())));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rejects_invalid_modpack_loader_versions() {
        let root = temp_root("bad-loader-version");
        let pack = root.join("bad.mrpack");
        let index = serde_json::json!({
            "formatVersion": 1,
            "game": "minecraft",
            "versionId": "1.0.0",
            "name": "Bad Loader Pack",
            "dependencies": {
                "minecraft": "1.20.1",
                "fabric-loader": "bad lv!"
            },
            "files": []
        });
        let text = index.to_string();
        make_zip(&pack, &[("modrinth.index.json", text.as_bytes())]);
        let error = detect_archive(&pack).unwrap_err().to_string();
        assert!(error.contains("invalid fabric-loader version"), "{error}");
        let client = Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let imported_root = root.join("instances");
        let error = import_archive_in(&imported_root, &client, &pack, None, None)
            .unwrap_err()
            .to_string();
        assert!(error.contains("invalid fabric-loader version"), "{error}");
        assert!(!imported_root.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn imports_curseforge_modpack_with_manifest_downloads_and_overrides() {
        let root = temp_root("cf-pack");
        let payload = b"fake curseforge mod jar bytes for the pack test".to_vec();
        let payload_sha1 = hex::encode(sha1::Sha1::digest(&payload));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let payload_thread = payload.clone();
        let base_thread = base.clone();
        let handle = thread::spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                match listener.accept() {
                                            Ok((mut stream, _)) => {
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                            let Some(request) = read_request_head(&mut stream) else {
                                continue;
                            };
                            let path = request
                                .lines()
                                .next()
                                .and_then(|line| line.split_whitespace().nth(1))
                                .unwrap_or("/");
                        let (status, content_type, body): (&str, &str, Vec<u8>) =
                            if path.starts_with("/mods/123/files/456") {
                                let json = serde_json::json!({
                                    "data": {
                                        "id": 456,
                                        "modId": 123,
                                        "fileName": "jei.jar",
                                        "fileLength": payload_thread.len(),
                                        "downloadUrl": format!("{base_thread}/download/jei.jar"),
                                        "hashes": [{"value": payload_sha1, "algo": 1}]
                                    }
                                })
                                .to_string();
                                ("200 OK", "application/json", json.into_bytes())
                            } else if path == "/download/jei.jar" {
                                ("200 OK", "application/octet-stream", payload_thread.clone())
                            } else {
                                ("404 Not Found", "text/plain", b"not found".to_vec())
                            };
                        let header = format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&body);
                        let _ = stream.flush();
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        let manifest = serde_json::json!({
            "minecraft": {
                "version": "1.20.1",
                "modLoaders": [{"id": "forge-47.2.0", "primary": true}]
            },
            "manifestType": "minecraftModpack",
            "manifestVersion": 1,
            "name": "CF Download Test",
            "version": "1.0.0",
            "files": [
                {"projectID": 123, "fileID": 456, "required": true},
                {"projectID": 124, "fileID": 457, "required": false}
            ],
            "overrides": "overrides"
        });
        let manifest_text = manifest.to_string();
        let pack = root.join("cf-pack.zip");
        make_zip(
            &pack,
            &[
                ("manifest.json", manifest_text.as_bytes()),
                ("overrides/config/forge.cfg", b"cfg"),
                ("overrides/options.txt", b"version:3465\n"),
            ],
        );
        let client = Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let imported_root = root.join("instances");
        let imported = import_archive_in_impl(
            &imported_root,
            &client,
            &pack,
            Some("CF Test"),
            None,
            &base,
            false,
        )
        .unwrap();
        stop.store(true, Ordering::SeqCst);
        handle.join().unwrap();
        assert_eq!(imported.id, "cf-test");
        assert_eq!(imported.meta.source, "CurseForge modpack");
        assert_eq!(imported.meta.mc_version, "1.20.1");
        assert_eq!(imported.meta.loader, Loader::Forge);
        assert_eq!(imported.meta.loader_version.as_deref(), Some("47.2.0"));
        assert_eq!(fs::read(imported.dir.join("mods/jei.jar")).unwrap(), payload);
        assert_eq!(
            fs::read_to_string(imported.dir.join("config/forge.cfg")).unwrap(),
            "cfg"
        );
        assert!(imported.dir.join("options.txt").is_file());
        assert_eq!(imported.mod_count(), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn metadata_round_trip_and_id_validation() {
        let root = temp_root("meta");
        let dir = root.join("pack-id");
        let meta = InstanceMeta {
            name: "Pack Name".to_owned(),
            mc_version: "1.20.1".to_owned(),
            loader: Loader::NeoForge,
            loader_version: Some("47.1.100".to_owned()),
            source: "Instance folder".to_owned(),
            source_path: "/tmp/source".to_owned(),
            pack_version: None,
            imported_at: 123,
            imported: vec!["mods (3)".to_owned()],
        };
        save_meta(&dir, &meta).unwrap();
        let loaded = load_imported_instance_in(&root, "pack-id").unwrap().unwrap();
        assert_eq!(loaded.meta, meta);
        assert_eq!(loaded.loader_display(), "NeoForge 47.1.100");
        assert!(load_imported_instances_in(&root).len() == 1);
        assert!(load_imported_instance_in(&root, "missing").unwrap().is_none());
        assert!(load_imported_instance_in(&root, "bad/id").is_err());
        assert!(load_imported_instance_in(&root, "..").is_err());
        assert!(load_imported_instance_in(&root, "").is_err());

        // A folder without metadata is ignored in the list.
        fs::create_dir_all(root.join("stray")).unwrap();
        assert_eq!(load_imported_instances_in(&root).len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }
}

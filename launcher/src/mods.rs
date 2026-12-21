//! Modrinth mod browser, mod manager, mod profiles, and the FPS mod set.
//! Files come from the mod authors' own CDN.

use crate::config;
use crate::minecraft::{ensure_download, Checksums};
use anyhow::{bail, Context, Result};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Version of every embedded Noir mod jar (menu, HUD, FPS presets, cosmetics).
/// The jars are our own code, built from `mod/` with `mod/builds.txt`.
pub const BUNDLED_MOD_VERSION: &str = "0.4.0";

/// One embedded Noir mod jar and the Minecraft release versions it loads on.
pub struct BundledMod {
    pub filename: &'static str,
    pub mc_versions: &'static [&'static str],
    pub bytes: &'static [u8],
}

/// Every embedded Noir mod build: one jar per Minecraft era. The launcher
/// installs the jar for the chosen Minecraft version and removes the other copies.
pub const BUNDLED_MODS: &[BundledMod] = &[
    BundledMod {
        filename: "noir-client-0.4.0+mc1.14.4.jar",
        mc_versions: &["1.14", "1.14.1", "1.14.2", "1.14.3", "1.14.4"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.14.4.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.15.2.jar",
        mc_versions: &["1.15", "1.15.1", "1.15.2"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.15.2.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.16.5.jar",
        mc_versions: &["1.16", "1.16.1", "1.16.2", "1.16.3", "1.16.4", "1.16.5"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.16.5.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.17.1.jar",
        mc_versions: &["1.17", "1.17.1"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.17.1.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.18.2.jar",
        mc_versions: &["1.18", "1.18.1", "1.18.2"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.18.2.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.19.2.jar",
        mc_versions: &["1.19", "1.19.1", "1.19.2"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.19.2.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.19.4.jar",
        mc_versions: &["1.19.3", "1.19.4"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.19.4.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.20.1.jar",
        mc_versions: &["1.20", "1.20.1"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.20.1.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.20.4.jar",
        mc_versions: &["1.20.2", "1.20.3", "1.20.4"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.20.4.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.20.6.jar",
        mc_versions: &["1.20.5", "1.20.6"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.20.6.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.21.1.jar",
        mc_versions: &["1.21", "1.21.1"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.21.1.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.21.3.jar",
        mc_versions: &["1.21.2", "1.21.3"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.21.3.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.21.4.jar",
        mc_versions: &["1.21.4"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.21.4.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.21.5.jar",
        mc_versions: &["1.21.5"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.21.5.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.21.8.jar",
        mc_versions: &["1.21.6", "1.21.7", "1.21.8"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.21.8.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.21.10.jar",
        mc_versions: &["1.21.9", "1.21.10"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.21.10.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc1.21.11.jar",
        mc_versions: &["1.21.11"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc1.21.11.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc26.1.2.jar",
        mc_versions: &["26.1", "26.1.1", "26.1.2"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc26.1.2.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc26.2.jar",
        mc_versions: &["26.2"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc26.2.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc26.3.jar",
        mc_versions: &["26.3"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc26.3.jar"),
    },
    BundledMod {
        filename: "noir-client-0.4.0+mc26.4.1.jar",
        mc_versions: &["26.4", "26.4.1"],
        bytes: include_bytes!("../assets/noir-mods/noir-client-0.4.0+mc26.4.1.jar"),
    },
];

/// The embedded Noir mod build for this Minecraft version, if one exists.
pub fn bundled_mod_for(mc_version: &str) -> Option<&'static BundledMod> {
    let wanted = mc_version.trim();
    BUNDLED_MODS
        .iter()
        .find(|build| build.mc_versions.contains(&wanted))
}

/// True when an embedded Noir mod build exists for this Minecraft version.
pub fn bundled_mod_supports(mc_version: &str) -> bool {
    bundled_mod_for(mc_version).is_some()
}

/// True for file names used by older or current copies of the embedded Noir mod.
pub fn is_bundled_mod_name(filename: &str) -> bool {
    filename.starts_with("noir-client-") && filename.ends_with(".jar")
}

/// Delete any bundled Noir mod copy in `mods/` except `keep`. Older launcher
/// versions wrote other names; two copies of the same mod stop Fabric from starting.
fn remove_old_bundled_mods(mods_dir: &Path, keep: Option<&str>) {
    let Ok(entries) = fs::read_dir(mods_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if keep == Some(name.as_str()) {
            continue;
        }
        let base = name.strip_suffix(".disabled").unwrap_or(&name);
        if is_bundled_mod_name(base) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Remove every copy of the embedded Noir mod from `mods/`.
pub fn remove_bundled_mod(game_dir: &Path) {
    remove_old_bundled_mods(&game_dir.join("mods"), None);
}

/// Write an embedded Noir mod build into `mods/` if it is missing or different.
pub fn install_bundled_mod(game_dir: &Path, build: &BundledMod) -> Result<ModInstall> {
    let mods_dir = game_dir.join("mods");
    fs::create_dir_all(&mods_dir).with_context(|| format!("Could not create {}", mods_dir.display()))?;
    remove_old_bundled_mods(&mods_dir, Some(build.filename));
    let dest = mods_dir.join(build.filename);
    let downloaded = match fs::read(&dest) {
        Ok(existing) if existing == build.bytes => false,
        _ => {
            let tmp = dest.with_extension("jar.tmp");
            fs::write(&tmp, build.bytes).with_context(|| format!("Could not write {}", tmp.display()))?;
            fs::rename(&tmp, &dest)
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

/// Extra load-time and FPS mods taken from OneClient's performance set
/// (the Polyfrost/OneLauncher bundle metadata): C2ME, ScalableLux, Async
/// Logger, Gnetum, Ixeris, and ModernFix. C2ME and Async Logger cut startup
/// waits, ScalableLux and Gnetum speed up chunk light and rendering, Ixeris
/// trims wasted work, and ModernFix speeds up mod loading. Each one is skipped
/// when it has no build for this Minecraft version.
pub const ONECLIENT_PERF_MODS: &[&str] = &[
    "c2me-fabric",
    "scalablelux",
    "asynclogger",
    "gnetum",
    "ixeris",
    "modernfix",
];

#[derive(Debug, Clone)]
pub struct ModInstall {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    pub downloaded: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModFileInfo {
    pub url: String,
    pub filename: String,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub hashes: HashMap<String, String>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectVersion {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version_number: String,
    #[serde(default)]
    pub version_type: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub date_published: String,
    #[serde(default)]
    pub files: Vec<ModFileInfo>,
}

impl ProjectVersion {
    pub fn primary_file(&self) -> Option<&ModFileInfo> {
        self.files
            .iter()
            .find(|file| file.primary)
            .or_else(|| self.files.first())
    }
}

#[derive(Debug, Deserialize)]
struct ModrinthProject {
    #[serde(default)]
    title: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModSearchHit {
    pub project_id: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub follows: u64,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub versions: Vec<String>,
    #[serde(default)]
    pub project_type: String,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    hits: Vec<ModSearchHit>,
}

/// Categories offered in the Mods browser. `all` means no category filter.
pub const MOD_CATEGORIES: &[&str] = &[
    "all",
    "optimization",
    "utility",
    "management",
    "gameplay",
    "decoration",
    "library",
    "worldgen",
    "equipment",
    "magic",
    "technology",
    "adventure",
    "mobs",
    "storage",
    "transportation",
];

/// Display label for a Modrinth category key.
pub fn category_label(key: &str) -> String {
    match key {
        "all" => "All categories".to_owned(),
        "optimization" => "Optimization".to_owned(),
        "utility" => "Utility".to_owned(),
        "management" => "Management".to_owned(),
        "gameplay" => "Gameplay".to_owned(),
        "decoration" => "Decoration".to_owned(),
        "library" => "Library".to_owned(),
        "worldgen" => "World Gen".to_owned(),
        "equipment" => "Equipment".to_owned(),
        "magic" => "Magic".to_owned(),
        "technology" => "Technology".to_owned(),
        "adventure" => "Adventure".to_owned(),
        "mobs" => "Mobs".to_owned(),
        "storage" => "Storage".to_owned(),
        "transportation" => "Transportation".to_owned(),
        other => other.to_owned(),
    }
}

/// Sort options offered in the Mods browser.
pub const MOD_SORTS: &[(&str, &str)] = &[
    ("relevance", "Relevance"),
    ("downloads", "Downloads"),
    ("newest", "Newest"),
    ("updated", "Updated"),
    ("follows", "Followers"),
];

/// Search Modrinth for mods that match a loader, a Minecraft version, and a category.
/// `loader` is `fabric`, `quilt`, `forge`, or `neoforge`.
pub fn search_mods(
    client: &Client,
    query: &str,
    mc_version: &str,
    loader: &str,
    category: &str,
    sort: &str,
) -> Result<Vec<ModSearchHit>> {
    let loader = match loader.trim().to_ascii_lowercase().as_str() {
        "fabric" => "fabric",
        "quilt" => "quilt",
        "forge" => "forge",
        "neoforge" => "neoforge",
        other => bail!("Unknown mod loader `{other}`. Use fabric, quilt, forge, or neoforge."),
    };
    let sort = if MOD_SORTS.iter().any(|(key, _)| *key == sort) {
        sort
    } else {
        "relevance"
    };
    let category = if MOD_CATEGORIES.contains(&category) {
        category
    } else {
        "all"
    };
    let mut facets: Vec<String> = vec![
        "[\"project_type:mod\"]".to_owned(),
        format!("[\"categories:{loader}\"]"),
    ];
    if !mc_version.trim().is_empty() {
        facets.push(format!("[\"versions:{}\"]", mc_version.trim()));
    }
    if category != "all" {
        facets.push(format!("[\"categories:{category}\"]"));
    }
    let facets = format!("[{}]", facets.join(","));

    let response = client
        .get("https://api.modrinth.com/v2/search")
        .query(&[
            ("query", query.trim()),
            ("facets", facets.as_str()),
            ("index", sort),
            ("limit", "20"),
            ("offset", "0"),
        ])
        .send()
        .context("Modrinth search request failed")?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!(
            "Modrinth returned HTTP {}: {}",
            status.as_u16(),
            text.trim().chars().take(160).collect::<String>()
        );
    }
    let parsed: SearchResponse =
        serde_json::from_str(&text).context("Modrinth returned bad search JSON")?;
    Ok(parsed.hits)
}

/// List the files Modrinth has for a project, newest first, for the given version and loader.
pub fn list_project_versions(
    client: &Client,
    project_id: &str,
    mc_version: &str,
    loader: &str,
) -> Result<Vec<ProjectVersion>> {
    let loader = match loader.trim().to_ascii_lowercase().as_str() {
        "fabric" => "fabric",
        "quilt" => "quilt",
        "forge" => "forge",
        "neoforge" => "neoforge",
        other => bail!("Unknown mod loader `{other}`. Use fabric, quilt, forge, or neoforge."),
    };
    let project_id = project_id.trim();
    if project_id.is_empty()
        || !project_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!("Invalid Modrinth project id `{project_id}`.");
    }
    let loaders = format!("[\"{loader}\"]");
    let game_versions = format!("[\"{}\"]", mc_version.trim());
    let response = client
        .get(format!("https://api.modrinth.com/v2/project/{project_id}/version"))
        .query(&[
            ("loaders", loaders.as_str()),
            ("game_versions", game_versions.as_str()),
        ])
        .send()
        .with_context(|| format!("Modrinth request failed for {project_id}"))?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!(
            "Modrinth returned HTTP {} for {project_id}: {}",
            status.as_u16(),
            text.trim().chars().take(160).collect::<String>()
        );
    }
    let versions: Vec<ProjectVersion> = serde_json::from_str(&text)
        .with_context(|| format!("Modrinth returned bad version JSON for {project_id}"))?;
    Ok(versions)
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

/// Check that a file name from a remote API is a plain `.jar` name.
pub(crate) fn safe_jar_filename(filename: &str) -> Result<&str> {
    let filename = filename.trim();
    if filename.is_empty()
        || !filename.to_ascii_lowercase().ends_with(".jar")
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.starts_with('.')
        || filename.chars().any(|c| c.is_control())
    {
        bail!("Unsafe mod file name `{filename}`.");
    }
    Ok(filename)
}

fn install_modrinth_file(
    client: &Client,
    mods_dir: &Path,
    slug: &str,
    display_name: &str,
    version: &ProjectVersion,
) -> Result<ModInstall> {
    let file = version
        .primary_file()
        .with_context(|| format!("No downloadable file for {slug}"))?;
    let filename = safe_jar_filename(&file.filename)?;
    let sha512 = file
        .hashes
        .get("sha512")
        .map(String::as_str)
        .filter(|hash| !hash.is_empty())
        .with_context(|| format!("Modrinth gave no sha512 hash for {slug}"))?;
    let dest = mods_dir.join(filename);
    // If the mod was turned off, turn it back on when a new file is installed.
    let disabled = mods_dir.join(format!("{filename}.disabled"));
    let _ = fs::remove_file(disabled);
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
    let display = if version.name.trim().is_empty() {
        if display_name.trim().is_empty() {
            slug.to_owned()
        } else {
            display_name.to_owned()
        }
    } else {
        version.name.clone()
    };
    Ok(ModInstall {
        slug: slug.to_owned(),
        name: display,
        version: version.version_number.clone(),
        path: dest,
        downloaded,
    })
}

/// Download the newest Fabric build of each mod that has one for this game version.
/// A mod with no build for the version (or a failed download) is skipped so the
/// launch still works on every Minecraft version Fabric supports. The mods are
/// checked and downloaded together so a launch waits for one round of requests
/// instead of one round for each mod.
pub fn install_fps_mods(
    client: &Client,
    game_dir: &Path,
    mc_version: &str,
) -> Result<Vec<ModInstall>> {
    let mods_dir = game_dir.join("mods");
    fs::create_dir_all(&mods_dir).with_context(|| format!("Could not create {}", mods_dir.display()))?;

    let mut slugs: Vec<&str> = FPS_MODS.to_vec();
    slugs.extend_from_slice(ONECLIENT_PERF_MODS);
    Ok(install_in_parallel(
        client,
        &mods_dir,
        &slugs,
        mc_version,
        "fabric",
    ))
}

/// Install every mod that has a matching build, in parallel. Each worker owns
/// its own output slot and writes only its own files, so no lock is held while
/// the network is in use. Results keep the order of `slugs`.
fn install_in_parallel(
    client: &Client,
    mods_dir: &Path,
    slugs: &[&str],
    mc_version: &str,
    loader_name: &str,
) -> Vec<ModInstall> {
    let slots: Vec<Mutex<Option<ModInstall>>> = slugs.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for (slug, slot) in slugs.iter().zip(slots.iter()) {
            scope.spawn(move || {
                if let Ok(Some(install)) =
                    install_optional(client, mods_dir, slug, mc_version, loader_name)
                {
                    *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(install);
                }
            });
        }
    });
    slots
        .into_iter()
        .filter_map(|slot| slot.into_inner().ok().flatten())
        .collect()
}

/// Optional FPS mods that have Forge and NeoForge builds on Modrinth.
pub const FORGE_FPS_MODS: &[&str] = &[
    "ferrite-core",
    "entityculling",
    "immediatelyfast",
    "modernfix",
];

/// First working renderer mod for Forge and NeoForge (Sodium, then Embeddium).
pub const FORGE_RENDER_MODS: &[&str] = &["sodium", "embeddium"];

/// Best-effort FPS mods for Forge and NeoForge. A mod that has no build for
/// this Minecraft version or loader is skipped so the launch still works.
pub fn install_fps_mods_for(
    client: &Client,
    game_dir: &Path,
    mc_version: &str,
    loader: crate::loader::Loader,
) -> Result<Vec<ModInstall>> {
    let Some(loader_name) = loader.modrinth() else {
        return Ok(Vec::new());
    };
    let mods_dir = game_dir.join("mods");
    fs::create_dir_all(&mods_dir).with_context(|| format!("Could not create {}", mods_dir.display()))?;
    let mut installed = install_in_parallel(
        client,
        &mods_dir,
        FORGE_FPS_MODS,
        mc_version,
        loader_name,
    );

    for slug in FORGE_RENDER_MODS {
        if let Ok(Some(install)) = install_optional(client, &mods_dir, slug, mc_version, loader_name) {
            installed.push(install);
            break;
        }
    }

    Ok(installed)
}

/// Install one Modrinth mod when a matching build exists; `Ok(None)` when it does not.
fn install_optional(
    client: &Client,
    mods_dir: &Path,
    slug: &str,
    mc_version: &str,
    loader_name: &str,
) -> Result<Option<ModInstall>> {
    let versions = match list_project_versions(client, slug, mc_version, loader_name) {
        Ok(versions) => versions,
        Err(_) => return Ok(None),
    };
    let Some(version) = versions.first() else {
        return Ok(None);
    };
    let title = project_title(client, slug).unwrap_or_else(|| slug.to_owned());
    install_modrinth_file(client, mods_dir, slug, &title, version).map(Some)
}

// ---------------------------------------------------------------------------
// Installed mods and metadata
// ---------------------------------------------------------------------------

/// Information saved for each mod this launcher installed (Modrinth or CurseForge).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub(crate) struct ModMeta {
    #[serde(default)]
    pub(crate) project_id: String,
    #[serde(default)]
    pub(crate) slug: String,
    #[serde(default)]
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) version_number: String,
    #[serde(default)]
    pub(crate) version_id: String,
    /// `modrinth` or `curseforge`.
    #[serde(default)]
    pub(crate) source: String,
}

fn metadata_path(game_dir: &Path) -> PathBuf {
    game_dir.join("noir-mods.json")
}

pub(crate) fn load_meta(game_dir: &Path) -> HashMap<String, ModMeta> {
    fs::read_to_string(metadata_path(game_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub(crate) fn save_meta(game_dir: &Path, meta: &HashMap<String, ModMeta>) -> Result<()> {
    let path = metadata_path(game_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut text = serde_json::to_string_pretty(meta)?;
    text.push('\n');
    fs::write(&path, text).with_context(|| format!("Could not write {}", path.display()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledMod {
    /// File name of the jar when it is enabled (for example `sodium-0.6.jar`).
    pub filename: String,
    pub enabled: bool,
    pub size: u64,
    pub title: String,
    pub project_id: String,
    pub version_number: String,
}

fn strip_disabled(filename: &str) -> (&str, bool) {
    match filename.strip_suffix(".disabled") {
        Some(base) => (base, false),
        None => (filename, true),
    }
}

pub(crate) fn mod_file_path(mods_dir: &Path, filename: &str, enabled: bool) -> PathBuf {
    if enabled {
        mods_dir.join(filename)
    } else {
        mods_dir.join(format!("{filename}.disabled"))
    }
}

/// List the mods in `<game_dir>/mods`. Disabled mods end in `.jar.disabled`.
pub fn installed_mods(game_dir: &Path) -> Result<Vec<InstalledMod>> {
    let mods_dir = game_dir.join("mods");
    let mut out = Vec::new();
    let entries = match fs::read_dir(&mods_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(error) => return Err(error).with_context(|| format!("Could not read {}", mods_dir.display())),
    };
    let meta = load_meta(game_dir);
    for entry in entries.flatten() {
        let raw = entry.file_name().to_string_lossy().into_owned();
        let (filename, enabled) = strip_disabled(&raw);
        if !filename.to_ascii_lowercase().ends_with(".jar") || !raw.ends_with(".disabled") && !enabled {
            continue;
        }
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let info = meta.get(filename);
        let title = if is_bundled_mod_name(filename) {
            "Noir Client (built in)".to_owned()
        } else if let Some(info) = info {
            if !info.title.trim().is_empty() {
                info.title.clone()
            } else {
                filename.to_owned()
            }
        } else {
            filename.to_owned()
        };
        out.push(InstalledMod {
            filename: filename.to_owned(),
            enabled,
            size,
            title,
            project_id: info.map(|i| i.project_id.clone()).unwrap_or_default(),
            version_number: info.map(|i| i.version_number.clone()).unwrap_or_default(),
        });
    }
    out.sort_by(|a, b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));
    Ok(out)
}

/// Enable or disable a mod by renaming it between `.jar` and `.jar.disabled`.
pub fn set_mod_enabled(game_dir: &Path, filename: &str, enabled: bool) -> Result<()> {
    let filename = safe_jar_filename(filename)?;
    let mods_dir = game_dir.join("mods");
    let from = mod_file_path(&mods_dir, filename, !enabled);
    let to = mod_file_path(&mods_dir, filename, enabled);
    if from == to || !from.is_file() {
        return Ok(());
    }
    if to.exists() {
        bail!("Both {} and its other state exist.", to.display());
    }
    fs::rename(&from, &to)
        .with_context(|| format!("Could not move {} to {}", from.display(), to.display()))
}

/// Delete an installed mod (enabled or disabled) and its metadata.
pub fn remove_mod(game_dir: &Path, filename: &str) -> Result<()> {
    let filename = safe_jar_filename(filename)?;
    if is_bundled_mod_name(filename) {
        bail!("The built-in Noir Client mod cannot be removed.");
    }
    let mods_dir = game_dir.join("mods");
    for enabled in [true, false] {
        let path = mod_file_path(&mods_dir, filename, enabled);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("Could not remove {}", path.display())),
        }
    }
    let mut meta = load_meta(game_dir);
    if meta.remove(filename).is_some() {
        save_meta(game_dir, &meta)?;
    }
    Ok(())
}

/// Copy a local `.jar` file into `<game_dir>/mods`.
pub fn add_local_mod(game_dir: &Path, source: &Path) -> Result<InstalledMod> {
    let raw_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .context("The mod file name is not valid text.")?;
    let filename = safe_jar_filename(raw_name)?.to_owned();
    if !source.is_file() {
        bail!("Mod file not found: {}", source.display());
    }
    let mods_dir = game_dir.join("mods");
    fs::create_dir_all(&mods_dir).with_context(|| format!("Could not create {}", mods_dir.display()))?;
    let dest = mods_dir.join(&filename);
    if source != dest {
        let _ = fs::remove_file(mod_file_path(&mods_dir, &filename, false));
        fs::copy(source, &dest)
            .with_context(|| format!("Could not copy {} into the mods folder", source.display()))?;
    }
    let size = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    Ok(InstalledMod {
        filename: filename.clone(),
        enabled: true,
        size,
        title: filename,
        project_id: String::new(),
        version_number: String::new(),
    })
}

/// Install the chosen Modrinth version into an instance, replacing older copies
/// of the same project that this launcher installed before.
pub fn install_project_version(
    client: &Client,
    game_dir: &Path,
    project_id: &str,
    slug: &str,
    title: &str,
    version: &ProjectVersion,
) -> Result<ModInstall> {
    let mods_dir = game_dir.join("mods");
    fs::create_dir_all(&mods_dir).with_context(|| format!("Could not create {}", mods_dir.display()))?;
    let new_file = version
        .primary_file()
        .with_context(|| format!("No downloadable file for {slug}"))?;
    let new_name = safe_jar_filename(&new_file.filename)?;

    let mut meta = load_meta(game_dir);
    let old_names: Vec<String> = meta
        .iter()
        .filter(|(filename, info)| {
            info.project_id == project_id && filename.as_str() != new_name
        })
        .map(|(filename, _)| filename.clone())
        .collect();
    for old in &old_names {
        for enabled in [true, false] {
            let _ = fs::remove_file(mod_file_path(&mods_dir, old, enabled));
        }
        meta.remove(old);
    }

    let install = install_modrinth_file(client, &mods_dir, slug, title, version)?;
    let installed_name = install
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(new_name)
        .to_owned();
    meta.insert(
        installed_name,
        ModMeta {
            project_id: project_id.to_owned(),
            slug: slug.to_owned(),
            title: title.to_owned(),
            version_number: version.version_number.clone(),
            version_id: version.id.clone(),
            source: "modrinth".to_owned(),
        },
    );
    save_meta(game_dir, &meta)?;
    Ok(install)
}

/// Install the newest Fabric build of a Modrinth project (slug or project id).
pub fn install_latest(
    client: &Client,
    game_dir: &Path,
    project: &str,
    mc_version: &str,
    loader: &str,
) -> Result<ModInstall> {
    let project = project.trim();
    let versions = list_project_versions(client, project, mc_version, loader)?;
    let version = versions.first().with_context(|| {
        format!(
            "No {loader} build of {project} is available for Minecraft {mc_version}"
        )
    })?;
    let title = project_title(client, project).unwrap_or_else(|| project.to_owned());
    let project_id = if version.project_id.is_empty() {
        project
    } else {
        version.project_id.as_str()
    };
    install_project_version(client, game_dir, project_id, project, &title, version)
}

fn sha512_hex(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("Could not read {}", path.display()))?;
    let digest = Sha512::digest(&bytes);
    Ok(hex::encode(digest))
}

#[derive(Debug, Deserialize)]
struct UpdateHit {
    #[serde(default)]
    project_id: String,
    #[serde(default)]
    version_number: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    files: Vec<ModFileInfo>,
}

/// True when a Modrinth update supports this instance's Minecraft version and loader.
/// The update endpoint returns the newest file of a project without a version filter,
/// so a newer file for another Minecraft version must be ignored.
fn update_matches(hit: &UpdateHit, mc_version: &str, loader: crate::loader::Loader) -> bool {
    let Some(loader_name) = loader.modrinth() else {
        return false;
    };
    let game_ok = hit
        .game_versions
        .iter()
        .any(|version| version == mc_version.trim());
    let loader_ok = hit.loaders.iter().any(|name| {
        name == loader_name || (loader_name == "quilt" && name == "fabric")
    });
    game_ok && loader_ok
}

/// Ask Modrinth for newer files of the installed mods that match this Minecraft
/// version and loader. Returns the updated mods.
pub fn update_all_mods(
    client: &Client,
    game_dir: &Path,
    mc_version: &str,
    loader: crate::loader::Loader,
) -> Result<Vec<ModInstall>> {
    let mods_dir = game_dir.join("mods");
    let installed = installed_mods(game_dir)?;
    let mut by_hash: HashMap<String, InstalledMod> = HashMap::new();
    for item in &installed {
        if is_bundled_mod_name(&item.filename) {
            continue;
        }
        let path = mod_file_path(&mods_dir, &item.filename, item.enabled);
        if let Ok(hash) = sha512_hex(&path) {
            by_hash.insert(hash, item.clone());
        }
    }
    if by_hash.is_empty() {
        return Ok(Vec::new());
    }
    let hashes: Vec<&String> = by_hash.keys().collect();
    let body = serde_json::json!({ "hashes": hashes, "algorithm": "sha512" });
    let response = client
        .post("https://api.modrinth.com/v2/version_files/update")
        .json(&body)
        .send()
        .context("Modrinth update request failed")?;
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if !status.is_success() {
        bail!(
            "Modrinth returned HTTP {} for the update check: {}",
            status.as_u16(),
            text.trim().chars().take(160).collect::<String>()
        );
    }
    let updates: HashMap<String, UpdateHit> =
        serde_json::from_str(&text).context("Modrinth returned bad update JSON")?;

    let mut meta = load_meta(game_dir);
    let mut updated = Vec::new();
    for (hash, hit) in updates {
        let Some(old) = by_hash.get(&hash) else {
            continue;
        };
        if !update_matches(&hit, mc_version, loader) {
            continue;
        }
        let Some(file) = hit.files.iter().find(|file| file.primary).or_else(|| hit.files.first()) else {
            continue;
        };
        let Ok(new_name) = safe_jar_filename(&file.filename) else {
            continue;
        };
        if new_name == old.filename {
            continue;
        }
        let old_path = mod_file_path(&mods_dir, &old.filename, old.enabled);
        let _ = fs::remove_file(&old_path);
        let old_meta = meta.remove(&old.filename).unwrap_or_default();
        let slug = if old_meta.slug.is_empty() {
            old_meta.project_id.clone()
        } else {
            old_meta.slug.clone()
        };
        let title = if old_meta.title.is_empty() {
            old.filename.clone()
        } else {
            old_meta.title.clone()
        };
        let sha512 = file
            .hashes
            .get("sha512")
            .map(String::as_str)
            .unwrap_or_default()
            .to_owned();
        let dest = mods_dir.join(new_name);
        let downloaded = ensure_download(
            client,
            &file.url,
            &dest,
            Checksums {
                sha1: None,
                sha512: (!sha512.is_empty()).then_some(sha512.as_str()),
                size: file.size,
                quick_skip: false,
            },
        )?;
        if !old.enabled {
            let _ = set_mod_enabled(game_dir, new_name, false);
        }
        meta.insert(
            new_name.to_owned(),
            ModMeta {
                project_id: if old_meta.project_id.is_empty() {
                    hit.project_id.clone()
                } else {
                    old_meta.project_id.clone()
                },
                slug,
                title: title.clone(),
                version_number: hit.version_number.clone(),
                version_id: hit.id.clone(),
                source: "modrinth".to_owned(),
            },
        );
        updated.push(ModInstall {
            slug: old_meta.slug,
            name: title,
            version: hit.version_number,
            path: dest,
            downloaded,
        });
    }
    if !updated.is_empty() {
        save_meta(game_dir, &meta)?;
    }
    Ok(updated)
}

// ---------------------------------------------------------------------------
// Mod profiles (share and switch mod sets)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct ModProfile {
    pub name: String,
    /// File names that are turned off in this profile.
    #[serde(default)]
    pub disabled: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct ModProfiles {
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub profiles: Vec<ModProfile>,
}

pub fn profiles_path() -> PathBuf {
    config::noir_root().join("mod-profiles.json")
}

pub fn load_profiles() -> ModProfiles {
    fs::read_to_string(profiles_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_profiles(profiles: &ModProfiles) -> Result<()> {
    let path = profiles_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut text = serde_json::to_string_pretty(profiles)?;
    text.push('\n');
    fs::write(&path, text).with_context(|| format!("Could not write {}", path.display()))
}

/// Add a profile or replace the one with the same name.
pub fn create_profile(profiles: &mut ModProfiles, name: &str, disabled: Vec<String>) -> Result<()> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        bail!("Profile name must be 1 to 40 characters.");
    }
    if name.chars().any(|c| c.is_control()) {
        bail!("Profile name has invalid characters.");
    }
    if let Some(existing) = profiles.profiles.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name)) {
        existing.disabled = disabled;
    } else {
        profiles.profiles.push(ModProfile {
            name: name.to_owned(),
            disabled,
        });
    }
    Ok(())
}

pub fn delete_profile(profiles: &mut ModProfiles, name: &str) {
    profiles.profiles.retain(|p| p.name != name);
    if profiles.active.as_deref() == Some(name) {
        profiles.active = None;
    }
}

/// Turn mods on or off in `<game_dir>/mods` so they match the named profile.
/// Returns how many files were renamed.
pub fn apply_profile(game_dir: &Path, profiles: &mut ModProfiles, name: &str) -> Result<usize> {
    let profile = profiles
        .profiles
        .iter()
        .find(|p| p.name == name)
        .cloned()
        .with_context(|| format!("Profile `{name}` was not found."))?;
    let mut changed = 0usize;
    for item in installed_mods(game_dir)? {
        let desired = !profile.disabled.contains(&item.filename);
        if item.enabled != desired {
            set_mod_enabled(game_dir, &item.filename, desired)?;
            changed += 1;
        }
    }
    profiles.active = Some(profile.name);
    Ok(changed)
}

/// Turn a profile into a share code for other Noir users.
pub fn export_profile_code(profile: &ModProfile) -> String {
    let bytes = serde_json::to_vec(profile).unwrap_or_default();
    format!("noir1:{}", hex::encode(bytes))
}

/// Read a share code made by `export_profile_code`.
pub fn import_profile_code(code: &str) -> Result<ModProfile> {
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let hex_part = compact
        .strip_prefix("noir1:")
        .context("This is not a Noir mod profile code.")?;
    let bytes = hex::decode(hex_part).context("The mod profile code is damaged.")?;
    let profile: ModProfile =
        serde_json::from_slice(&bytes).context("The mod profile code is damaged.")?;
    if profile.name.trim().is_empty() || profile.name.chars().count() > 40 {
        bail!("The mod profile code has a bad name.");
    }
    let mut disabled: HashSet<String> = HashSet::new();
    let clean: Vec<String> = profile
        .disabled
        .into_iter()
        .filter(|name| !name.contains('/') && !name.contains('\\') && !name.contains(".."))
        .filter(|name| disabled.insert(name.clone()))
        .collect();
    Ok(ModProfile {
        name: profile.name.trim().to_owned(),
        disabled: clean,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("noir-mods-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("mods")).unwrap();
        dir
    }

    #[test]
    fn bundled_mod_table_matches_mod_builds_file() {
        let mut table: HashMap<String, Vec<&str>> = HashMap::new();
        for line in include_str!("../../mod/builds.txt").lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts.len(), 7, "bad builds.txt row: {line}");
            let filename = format!("noir-client-{BUNDLED_MOD_VERSION}+mc{}.jar", parts[0]);
            table.insert(filename, parts[6].split(',').collect());
        }
        assert_eq!(table.len(), BUNDLED_MODS.len());
        let mut seen = HashSet::new();
        for build in BUNDLED_MODS {
            let versions = table
                .get(build.filename)
                .unwrap_or_else(|| panic!("{} is not in mod/builds.txt", build.filename));
            assert_eq!(
                &build.mc_versions, versions,
                "{} covers other Minecraft versions than builds.txt",
                build.filename
            );
            for version in build.mc_versions {
                assert!(seen.insert(*version), "{version} is in two mod builds");
            }
        }
        assert_eq!(seen.len(), 50);
        for version in ["1.19", "1.19.2", "1.21.9", "1.21.10", "1.21.11", "26.1", "26.4.1"] {
            assert!(bundled_mod_supports(version), "{version} should have a mod build");
        }
    }

    #[test]
    fn bundled_mod_covers_every_fabric_release() {
        let mut seen = HashSet::new();
        for build in BUNDLED_MODS {
            assert!(is_bundled_mod_name(build.filename), "{}", build.filename);
            assert!(build.bytes.starts_with(b"PK"), "{} is not a jar", build.filename);
            for version in build.mc_versions {
                assert!(seen.insert(*version), "{version} is in two mod builds");
            }
        }
        // Fabric Loader supports these 50 Minecraft releases (1.14 up to 26.4.1).
        assert_eq!(seen.len(), 50);
        for version in [
            "1.14", "1.14.4", "1.15.2", "1.16.5", "1.17.1", "1.18.2", "1.19.2", "1.19.4", "1.20.1",
            "1.20.4", "1.20.6", "1.21.1", "1.21.3", "1.21.4", "1.21.5", "1.21.8", "1.21.10", "1.21.11",
            "26.1.2", "26.2", "26.3", "26.4.1",
        ] {
            assert!(bundled_mod_supports(version), "{version} should have a mod build");
        }
        assert!(bundled_mod_supports(" 1.21.4 "));
        assert!(!bundled_mod_supports("1.13.2"));
        assert!(!bundled_mod_supports("1.8.9"));
        assert!(!bundled_mod_supports("26.5"));
        assert!(is_bundled_mod_name("noir-client-0.2.0.jar"));
        assert!(is_bundled_mod_name("noir-client-0.4.0+mc1.21.4.jar"));
        assert!(!is_bundled_mod_name("sodium-0.6.jar"));
    }

    #[test]
    fn old_bundled_mod_copies_are_removed() {
        let dir = temp_dir("bundled");
        let mods = dir.join("mods");
        fs::write(mods.join("noir-client-0.1.0.jar"), b"old").unwrap();
        fs::write(mods.join("noir-client-0.2.0.jar.disabled"), b"off").unwrap();
        fs::write(mods.join("noir-client-0.4.0+mc1.20.1.jar"), b"other").unwrap();
        fs::write(mods.join("sodium.jar"), b"keep").unwrap();
        let build = bundled_mod_for("1.21.4").unwrap();
        let install = install_bundled_mod(&dir, build).unwrap();
        assert_eq!(install.path, mods.join(build.filename));
        assert!(mods.join(build.filename).is_file());
        assert!(!mods.join("noir-client-0.1.0.jar").exists());
        assert!(!mods.join("noir-client-0.2.0.jar.disabled").exists());
        assert!(!mods.join("noir-client-0.4.0+mc1.20.1.jar").exists());
        assert!(mods.join("sodium.jar").is_file());
        assert!(!install_bundled_mod(&dir, build).unwrap().downloaded);

        remove_bundled_mod(&dir);
        assert!(!mods.join(build.filename).exists());
        assert!(mods.join("sodium.jar").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mod_updates_require_matching_version_and_loader() {
        let hit = |game_versions: &[&str], loaders: &[&str]| UpdateHit {
            project_id: "AANobbMI".into(),
            version_number: "0.6.0".into(),
            id: "v1".into(),
            game_versions: game_versions.iter().map(|v| (*v).to_owned()).collect(),
            loaders: loaders.iter().map(|l| (*l).to_owned()).collect(),
            files: Vec::new(),
        };
        let fabric = crate::loader::Loader::Fabric;
        let quilt = crate::loader::Loader::Quilt;
        let forge = crate::loader::Loader::Forge;
        assert!(update_matches(&hit(&["1.21.4"], &["fabric"]), "1.21.4", fabric));
        assert!(!update_matches(&hit(&["1.20.1"], &["fabric"]), "1.21.4", fabric));
        assert!(!update_matches(&hit(&["1.21.4"], &["forge"]), "1.21.4", fabric));
        assert!(update_matches(&hit(&["1.21.4"], &["fabric"]), "1.21.4", quilt));
        assert!(update_matches(&hit(&["1.21.4"], &["neoforge"]), "1.21.4", forge) == false);
        assert!(update_matches(&hit(&["1.21.4"], &["neoforge"]), "1.21.4", crate::loader::Loader::NeoForge));
        assert!(!update_matches(&hit(&[], &["fabric"]), "1.21.4", fabric));
        assert!(!update_matches(&hit(&["1.21.4"], &["fabric"]), "1.21.4", crate::loader::Loader::Vanilla));
    }

    #[test]
    fn unsafe_mod_file_names_are_rejected() {
        assert!(safe_jar_filename("sodium-0.6.jar").is_ok());
        for bad in ["", "mod.zip", "../evil.jar", "a/b.jar", "a\\b.jar", ".hidden.jar", "mod.jar.exe"] {
            assert!(safe_jar_filename(bad).is_err(), "`{bad}` should fail");
        }
    }

    #[test]
    fn fabric_auto_mods_include_the_oneclient_performance_picks() {
        let mut seen = HashSet::new();
        let auto: Vec<&str> = FPS_MODS
            .iter()
            .chain(ONECLIENT_PERF_MODS.iter())
            .copied()
            .collect();
        for slug in &auto {
            assert!(seen.insert(*slug), "{slug} is listed twice");
            assert!(
                slug.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{slug} is not a Modrinth slug"
            );
        }
        for slug in [
            "fabric-api",
            "sodium",
            "c2me-fabric",
            "scalablelux",
            "asynclogger",
            "gnetum",
            "ixeris",
            "modernfix",
        ] {
            assert!(auto.contains(&slug), "{slug} should be installed on Fabric");
        }
        // ModernFix is already on the Forge list; the Fabric-only picks stay on Fabric.
        for slug in ["c2me-fabric", "scalablelux", "asynclogger", "gnetum", "ixeris"] {
            assert!(!FORGE_FPS_MODS.contains(&slug), "{slug} is not a Forge auto mod");
        }
        assert!(FORGE_FPS_MODS.contains(&"modernfix"));
        assert_eq!(ONECLIENT_PERF_MODS.len(), 6);
    }

    #[test]
    fn disabling_renames_and_remove_cleans_up() {
        let dir = temp_dir("toggle");
        fs::write(dir.join("mods").join("example-1.0.jar"), b"jar").unwrap();
        set_mod_enabled(&dir, "example-1.0.jar", false).unwrap();
        assert!(dir.join("mods").join("example-1.0.jar.disabled").is_file());
        let list = installed_mods(&dir).unwrap();
        assert_eq!(list.len(), 1);
        assert!(!list[0].enabled);
        assert_eq!(list[0].filename, "example-1.0.jar");
        set_mod_enabled(&dir, "example-1.0.jar", true).unwrap();
        assert!(dir.join("mods").join("example-1.0.jar").is_file());
        assert!(remove_mod(&dir, "example-1.0.jar").is_ok());
        assert!(installed_mods(&dir).unwrap().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn profiles_apply_and_round_trip_through_share_codes() {
        let dir = temp_dir("profile");
        for name in ["a.jar", "b.jar"] {
            fs::write(dir.join("mods").join(name), b"jar").unwrap();
        }
        let mut profiles = ModProfiles::default();
        create_profile(&mut profiles, "PvP", vec!["b.jar".into()]).unwrap();
        let changed = apply_profile(&dir, &mut profiles, "PvP").unwrap();
        assert_eq!(changed, 1);
        assert_eq!(profiles.active.as_deref(), Some("PvP"));
        assert!(dir.join("mods").join("a.jar").is_file());
        assert!(dir.join("mods").join("b.jar.disabled").is_file());

        let profile = profiles.profiles[0].clone();
        let code = export_profile_code(&profile);
        assert!(code.starts_with("noir1:"));
        assert_eq!(import_profile_code(&format!("  {code}\n")).unwrap(), profile);
        assert!(import_profile_code("noir1:zz").is_err());
        assert!(import_profile_code("not-a-code").is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}

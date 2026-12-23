//! Desktop window for the Noir launcher (eframe / egui).
//!
//! The window wraps the same library code the `noir` CLI uses. It has a
//! Feather-style layout: a slim sidebar, a Home hero with the big Play button,
//! a Versions page with every Minecraft version from Mojang, plus cosmetics,
//! servers, and settings pages.

use crate::actions;
use crate::api::{self, ServerInfo};
use crate::config::{self, Account, Cosmetic, CosmeticsFile};
use crate::curseforge::{self, CfFile, CfMod};
use crate::instances::{self, FolderOptions, ImportKind, ImportPlan, ImportSelection, ImportedInstance};
use crate::loader::Loader;
use crate::minecraft::{self, VersionEntry};
use crate::mods::{self, InstalledMod, ModProfiles, ModSearchHit, ProjectVersion};
use crate::server::{self, LocalServerConfig, LocalServerProcess, ServerSnapshot};
use crate::skins::{self, Cape, SkinLibrary};
use crate::starfield::Starfield;
use image::RgbaImage;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, TextStyle, Vec2,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const BG: Color32 = Color32::from_rgb(8, 8, 15);
const PANEL: Color32 = Color32::from_rgb(13, 13, 24);
// Translucent fills let the star background show through the window while text
// stays readable. Values are premultiplied RGBA.
const SIDEBAR_BG: Color32 = Color32::from_rgba_premultiplied(7, 7, 13, 214);
const CARD: Color32 = Color32::from_rgba_premultiplied(18, 18, 32, 226);
const CARD_HOVER: Color32 = Color32::from_rgba_premultiplied(28, 28, 50, 236);
const CARD_HI: Color32 = Color32::from_rgba_premultiplied(29, 25, 60, 240);
const HERO_BG: Color32 = Color32::from_rgba_premultiplied(11, 10, 25, 195);
const BACKGROUND_VEIL: Color32 = Color32::from_rgba_premultiplied(3, 3, 6, 100);
const INPUT_BG: Color32 = Color32::from_rgb(10, 10, 20);
const BORDER: Color32 = Color32::from_rgb(40, 40, 70);
const TEXT: Color32 = Color32::from_rgb(240, 240, 250);
const MUTED: Color32 = Color32::from_rgb(140, 142, 170);
const ACCENT: Color32 = Color32::from_rgb(124, 92, 255);
const ACCENT_HOVER: Color32 = Color32::from_rgb(148, 120, 255);
const CYAN: Color32 = Color32::from_rgb(56, 214, 255);
const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const WHITE: Color32 = Color32::from_rgb(255, 255, 255);

/// Start the desktop launcher window. Blocks until the window closes.
pub fn run() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Noir Launcher")
        .with_app_id("noir-launcher")
        .with_inner_size([1120.0, 720.0])
        .with_min_inner_size([900.0, 620.0]);
    let icon = app_icon();
    if let Some(icon) = &icon {
        viewport = viewport.with_icon(Arc::new(icon.clone()));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Noir Launcher",
        options,
        Box::new(|cc| Ok(Box::new(NoirApp::new(cc)))),
    )
}

// ---------------------------------------------------------------------------
// Saved settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Prefs {
    #[serde(default = "default_username")]
    username: String,
    #[serde(default = "default_memory")]
    memory: String,
    #[serde(default)]
    server: String,
    #[serde(default)]
    api_url: String,
    #[serde(default = "default_version")]
    version: String,
    /// Imported instance id under `instances/imported`. Empty uses the per-version instance.
    #[serde(default)]
    instance_id: String,
    #[serde(default = "default_fabric")]
    fabric: bool,
    /// Mod loader key: fabric, quilt, forge, neoforge, or vanilla. Empty uses `fabric`.
    #[serde(default)]
    loader: String,
    /// Extra JVM arguments, split on spaces (for example `-XX:+UseG1GC`).
    #[serde(default)]
    jvm_args: String,
    /// Game window width; 0 means the Minecraft default.
    #[serde(default)]
    window_width: u32,
    /// Game window height; 0 means the Minecraft default.
    #[serde(default)]
    window_height: u32,
    /// Check Modrinth for mod updates before launch.
    #[serde(default = "default_true")]
    mod_auto_update: bool,
    /// Show the launch log card on Home.
    #[serde(default = "default_true")]
    show_log: bool,
    /// Add extra launcher log lines and pass `-Dnoir.debug=true` to Java.
    #[serde(default)]
    debug_mode: bool,
    /// FPS preset for new instances: balanced, max, or off.
    #[serde(default = "default_fps_preset")]
    fps_preset: String,
    /// Add the optimized G1GC Java flags to every launch.
    #[serde(default = "default_true")]
    optimize_jvm: bool,
}

fn default_true() -> bool {
    true
}

fn default_fps_preset() -> String {
    "balanced".to_owned()
}

fn default_username() -> String {
    "Player".to_owned()
}

fn default_memory() -> String {
    "2G".to_owned()
}

fn default_version() -> String {
    config::DEFAULT_MC_VERSION.to_owned()
}

fn default_fabric() -> bool {
    true
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            username: default_username(),
            memory: default_memory(),
            server: String::new(),
            api_url: String::new(),
            version: default_version(),
            instance_id: String::new(),
            fabric: default_fabric(),
            loader: String::new(),
            jvm_args: String::new(),
            window_width: 0,
            window_height: 0,
            mod_auto_update: true,
            show_log: true,
            debug_mode: false,
            fps_preset: default_fps_preset(),
            optimize_jvm: true,
        }
    }
}

fn prefs_path() -> PathBuf {
    config::noir_root().join("launcher.json")
}

fn load_prefs() -> Prefs {
    let path = prefs_path();
    match fs::read_to_string(&path) {
        Ok(text) => {
            let mut prefs: Prefs = serde_json::from_str(&text).unwrap_or_default();
            if prefs.version.trim().is_empty() {
                prefs.version = default_version();
            }
            prefs
        }
        Err(_) => Prefs::default(),
    }
}

fn save_prefs(prefs: &Prefs) {
    let path = prefs_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut text) = serde_json::to_string_pretty(prefs) {
        text.push('\n');
        let _ = fs::write(&path, text);
    }
}

fn api_base(prefs: &Prefs, account: Option<&Account>) -> String {
    let raw = prefs.api_url.trim();
    if !raw.is_empty() {
        return raw.trim_end_matches('/').to_owned();
    }
    if let Some(value) = std::env::var("NOIR_API_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return value.trim().trim_end_matches('/').to_owned();
    }
    if let Some(url) = account
        .and_then(|account| account.api_url.as_deref())
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        return url.trim_end_matches('/').to_owned();
    }
    config::DEFAULT_API_URL.to_owned()
}

// ---------------------------------------------------------------------------
// Version list helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VersionFilter {
    All,
    Release,
    Snapshot,
    Beta,
    Alpha,
}

impl VersionFilter {
    const ALL: [VersionFilter; 5] = [
        VersionFilter::All,
        VersionFilter::Release,
        VersionFilter::Snapshot,
        VersionFilter::Beta,
        VersionFilter::Alpha,
    ];

    fn label(self) -> &'static str {
        match self {
            VersionFilter::All => "All",
            VersionFilter::Release => "Releases",
            VersionFilter::Snapshot => "Snapshots",
            VersionFilter::Beta => "Old beta",
            VersionFilter::Alpha => "Old alpha",
        }
    }

    fn matches(self, version_type: &str) -> bool {
        match self {
            VersionFilter::All => true,
            VersionFilter::Release => version_type == "release",
            VersionFilter::Snapshot => version_type == "snapshot",
            VersionFilter::Beta => version_type == "old_beta",
            VersionFilter::Alpha => version_type == "old_alpha",
        }
    }
}

fn filter_versions<'a>(
    versions: &'a [VersionEntry],
    filter: VersionFilter,
    search: &str,
) -> Vec<&'a VersionEntry> {
    let query = search.trim().to_ascii_lowercase();
    versions
        .iter()
        .filter(|version| filter.matches(&version.version_type))
        .filter(|version| query.is_empty() || version.id.to_ascii_lowercase().contains(&query))
        .collect()
}

fn version_type_label(version_type: &str) -> &'static str {
    match version_type {
        "release" => "Release",
        "snapshot" => "Snapshot",
        "old_beta" => "Old beta",
        "old_alpha" => "Old alpha",
        _ => "Version",
    }
}

fn version_type_color(version_type: &str) -> Color32 {
    match version_type {
        "release" => GREEN,
        "snapshot" => AMBER,
        "old_beta" => CYAN,
        _ => MUTED,
    }
}

/// Loader chosen in Prefs. Older files that only have `fabric` still work.
fn active_loader(prefs: &Prefs) -> Loader {
    match Loader::parse(&prefs.loader) {
        Some(loader) => loader,
        None if prefs.fabric => Loader::Fabric,
        None => Loader::Vanilla,
    }
}

fn set_loader(prefs: &mut Prefs, loader: Loader) {
    prefs.loader = loader.key().to_owned();
    prefs.fabric = loader.supports_mods();
    // Changing the loader switches away from an imported instance to the normal version instance.
    prefs.instance_id.clear();
}

/// Short loader label for the chosen version, for example `Fabric 0.20.1 + mods`.
fn loader_label(loader: Loader) -> String {
    match loader {
        Loader::Fabric => format!("Fabric {} + mods", config::DEFAULT_FABRIC_LOADER),
        Loader::Quilt => "Quilt Loader + mods".to_owned(),
        Loader::Forge => "Forge".to_owned(),
        Loader::NeoForge => "NeoForge".to_owned(),
        Loader::Vanilla => "Vanilla".to_owned(),
    }
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    Versions,
    Instances,
    AddMods,
    Mods,
    Skins,
    Cosmetics,
    Servers,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModsTab {
    Installed,
    Profiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServersView {
    Hosted,
    Local,
}

/// Form fields for a new local server on this PC.
struct LocalForm {
    name: String,
    version: String,
    port: String,
    memory: String,
    slots: String,
    motd: String,
    online_mode: bool,
    eula: bool,
}

impl LocalForm {
    fn new(version: &str) -> Self {
        Self {
            name: String::new(),
            version: version.to_owned(),
            port: "25565".to_owned(),
            memory: "2G".to_owned(),
            slots: "10".to_owned(),
            motd: "A Noir local server".to_owned(),
            online_mode: false,
            eula: false,
        }
    }
}

enum LaunchMsg {
    Log(String),
    Running,
    Finished(Result<(), String>),
}

enum LinkMsg {
    Code {
        user_code: String,
        verification_uri: String,
    },
    Finished(Result<Account, String>),
}

enum ImportMsg {
    Log(String),
    Finished(Result<ImportedInstance, String>),
}

type CosmeticsResult = Result<CosmeticsFile, String>;
type ServersResult = Result<Vec<ServerInfo>, String>;
type VersionsResult = Result<Vec<VersionEntry>, String>;
type ModSearchResult = Result<Vec<ModSearchHit>, String>;
type CfSearchResult = Result<Vec<CfMod>, String>;
type CfFilesResult = Result<Vec<CfFile>, String>;
type ModVersionsResult = Result<Vec<ProjectVersion>, String>;
type ModInstallResult = Result<String, String>;
type SkinResult = Result<String, String>;
type CapesResult = Result<Vec<Cape>, String>;
type LocalCreateResult = Result<String, String>;

struct NoirApp {
    tab: Tab,
    prefs: Prefs,
    saved_prefs: Prefs,
    account: Option<Account>,

    launching: bool,
    game_running: bool,
    launch_rx: Option<Receiver<LaunchMsg>>,
    launch_log: Vec<String>,
    launch_error: Option<String>,

    link_rx: Option<Receiver<LinkMsg>>,
    link_cancel: Option<Arc<AtomicBool>>,
    link_code: Option<(String, String)>,
    link_error: Option<String>,

    cosmetics_rx: Option<Receiver<CosmeticsResult>>,
    cosmetics_loading: bool,
    cosmetics: Option<CosmeticsFile>,
    cosmetics_error: Option<String>,

    servers_rx: Option<Receiver<ServersResult>>,
    servers_loading: bool,
    servers_loaded: bool,
    servers: Vec<ServerInfo>,
    servers_error: Option<String>,

    version_filter: VersionFilter,
    version_search: String,
    versions_rx: Option<Receiver<VersionsResult>>,
    versions_loading: bool,
    versions_loaded: bool,
    versions: Vec<VersionEntry>,
    versions_error: Option<String>,

    // Mods page.
    mods_tab: ModsTab,
    mod_search: String,
    mod_category: String,
    mod_sort: String,
    mod_results: Vec<ModSearchHit>,
    mod_results_error: Option<String>,
    mod_search_rx: Option<Receiver<ModSearchResult>>,
    mod_searching: bool,
    mod_searched: bool,
    mod_results_version: String,
    open_project: Option<String>,
    mod_versions: Vec<ProjectVersion>,
    mod_versions_loading: bool,
    mod_versions_error: Option<String>,
    mod_versions_rx: Option<Receiver<ModVersionsResult>>,
    mod_install_rx: Option<Receiver<ModInstallResult>>,
    mod_installing: Option<String>,
    mod_message: Option<(String, bool)>,
    mods_installed: Vec<InstalledMod>,
    mods_installed_error: Option<String>,
    mod_local_path: String,
    profiles: ModProfiles,
    profile_name: String,
    profile_code_in: String,
    // CurseForge browser.
    mod_curseforge: bool,
    cf_results: Vec<CfMod>,
    cf_results_error: Option<String>,
    cf_search_rx: Option<Receiver<CfSearchResult>>,
    cf_searching: bool,
    cf_searched: bool,
    cf_open_mod: Option<u32>,
    cf_files: Vec<CfFile>,
    cf_files_loading: bool,
    cf_files_error: Option<String>,
    cf_files_rx: Option<Receiver<CfFilesResult>>,
    cf_key_input: String,
    cf_key_message: Option<(String, bool)>,
    settings_message: Option<(String, bool)>,

    // Skins page.
    skin_library: SkinLibrary,
    skin_player_input: String,
    skin_name_input: String,
    skin_model: String,
    skin_file_path: String,
    skin_preview_id: Option<String>,
    skin_texture: Option<RgbaImage>,
    skin_busy: bool,
    skin_rx: Option<Receiver<SkinResult>>,
    skin_message: Option<(String, bool)>,
    capes: Vec<Cape>,
    capes_rx: Option<Receiver<CapesResult>>,
    capes_loading: bool,
    capes_error: Option<String>,
    capes_loaded: bool,
    capes_message: Option<(String, bool)>,

    // Servers page: hosted plus local PC servers.
    servers_view: ServersView,
    local_servers: Vec<LocalServerConfig>,
    local_form: LocalForm,
    local_create_rx: Option<Receiver<LocalCreateResult>>,
    local_creating: bool,
    local_message: Option<(String, bool)>,
    local_process: Option<LocalServerProcess>,
    local_pending_delete: Option<String>,
    local_console: String,

    // Instances & modpacks page.
    imported_instances: Vec<ImportedInstance>,
    instance_folder_input: String,
    instance_folder_plan: Option<ImportPlan>,
    instance_folder_error: Option<String>,
    instance_name_edit: String,
    instance_version_edit: String,
    instance_loader_edit: Loader,
    instance_loader_version_edit: String,
    /// True when the folder holds mods but no loader was detected.
    instance_loader_required: bool,
    instance_selection: ImportSelection,
    modpack_input: String,
    modpack_plan: Option<ImportPlan>,
    modpack_error: Option<String>,
    modpack_name_edit: String,
    import_rx: Option<Receiver<ImportMsg>>,
    import_busy: Option<String>,
    import_progress: String,
    instance_message: Option<(String, bool)>,
    instance_pending_delete: Option<String>,
    /// Animated star sky painted behind the whole window.
    sky: Option<Starfield>,
    /// NOIR CLIENT wordmark shown at the top of the sidebar.
    logo: Option<egui::TextureHandle>,
}

impl NoirApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);
        let sky = Some(Starfield::new(&cc.egui_ctx));
        let logo = load_logo_texture(&cc.egui_ctx);
        let mut prefs = load_prefs();
        let imported_instances = instances::load_imported_instances();
        if !prefs.instance_id.trim().is_empty()
            && !imported_instances
                .iter()
                .any(|item| item.id == prefs.instance_id.trim())
        {
            // The instance folder was removed outside the launcher. Fall back to the normal version.
            prefs.instance_id.clear();
        }
        let account = config::load_account().ok().flatten();
        Self {
            tab: Tab::Home,
            saved_prefs: prefs.clone(),
            local_form: LocalForm::new(&prefs.version),
            prefs,
            account,
            launching: false,
            game_running: false,
            launch_rx: None,
            launch_log: Vec::new(),
            launch_error: None,
            link_rx: None,
            link_cancel: None,
            link_code: None,
            link_error: None,
            cosmetics_rx: None,
            cosmetics_loading: false,
            cosmetics: None,
            cosmetics_error: None,
            servers_rx: None,
            servers_loading: false,
            servers_loaded: false,
            servers: Vec::new(),
            servers_error: None,
            version_filter: VersionFilter::All,
            version_search: String::new(),
            versions_rx: None,
            versions_loading: false,
            versions_loaded: false,
            versions: Vec::new(),
            versions_error: None,
            mods_tab: ModsTab::Installed,
            mod_search: String::new(),
            mod_category: "all".to_owned(),
            mod_sort: "relevance".to_owned(),
            mod_results: Vec::new(),
            mod_results_error: None,
            mod_search_rx: None,
            mod_searching: false,
            mod_searched: false,
            mod_results_version: String::new(),
            open_project: None,
            mod_versions: Vec::new(),
            mod_versions_loading: false,
            mod_versions_error: None,
            mod_versions_rx: None,
            mod_install_rx: None,
            mod_installing: None,
            mod_message: None,
            mods_installed: Vec::new(),
            mods_installed_error: None,
            mod_local_path: String::new(),
            profiles: mods::load_profiles(),
            profile_name: String::new(),
            profile_code_in: String::new(),
            mod_curseforge: false,
            cf_results: Vec::new(),
            cf_results_error: None,
            cf_search_rx: None,
            cf_searching: false,
            cf_searched: false,
            cf_open_mod: None,
            cf_files: Vec::new(),
            cf_files_loading: false,
            cf_files_error: None,
            cf_files_rx: None,
            cf_key_input: String::new(),
            cf_key_message: None,
            settings_message: None,
            skin_library: skins::load_library(),
            skin_player_input: String::new(),
            skin_name_input: String::new(),
            skin_model: "auto".to_owned(),
            skin_file_path: String::new(),
            skin_preview_id: None,
            skin_texture: None,
            skin_busy: false,
            skin_rx: None,
            skin_message: None,
            capes: Vec::new(),
            capes_rx: None,
            capes_loading: false,
            capes_error: None,
            capes_loaded: false,
            capes_message: None,
            servers_view: ServersView::Hosted,
            local_servers: Vec::new(),
            local_create_rx: None,
            local_creating: false,
            local_message: None,
            local_process: None,
            local_pending_delete: None,
            local_console: String::new(),
            imported_instances,
            instance_folder_input: String::new(),
            instance_folder_plan: None,
            instance_folder_error: None,
            instance_name_edit: String::new(),
            instance_version_edit: String::new(),
            instance_loader_edit: Loader::Fabric,
            instance_loader_version_edit: String::new(),
            instance_loader_required: false,
            instance_selection: ImportSelection::default(),
            modpack_input: String::new(),
            modpack_plan: None,
            modpack_error: None,
            modpack_name_edit: String::new(),
            import_rx: None,
            import_busy: None,
            import_progress: String::new(),
            instance_message: None,
            instance_pending_delete: None,
            sky,
            logo,
        }
    }

    fn busy(&self) -> bool {
        self.launch_rx.is_some()
            || self.link_rx.is_some()
            || self.cosmetics_rx.is_some()
            || self.servers_rx.is_some()
            || self.versions_rx.is_some()
            || self.mod_search_rx.is_some()
            || self.cf_search_rx.is_some()
            || self.cf_files_rx.is_some()
            || self.mod_versions_rx.is_some()
            || self.mod_install_rx.is_some()
            || self.skin_rx.is_some()
            || self.capes_rx.is_some()
            || self.local_create_rx.is_some()
            || self.local_process.as_ref().is_some_and(|p| p.is_running())
            || self.import_rx.is_some()
    }

    /// The selected imported instance, if one is active.
    fn selected_imported(&self) -> Option<ImportedInstance> {
        let id = self.prefs.instance_id.trim();
        if id.is_empty() {
            return None;
        }
        if let Some(found) = self.imported_instances.iter().find(|item| item.id == id) {
            return Some(found.clone());
        }
        instances::load_imported_instance(id).ok().flatten()
    }

    /// Folder that holds the active game files: an imported instance or the per-version folder.
    fn active_game_dir(&self) -> PathBuf {
        self.selected_imported()
            .map(|instance| instance.dir)
            .unwrap_or_else(|| config::instance_dir(&self.prefs.version))
    }

    /// Make an imported instance active and sync the saved version and loader to it.
    fn apply_imported_selection(&mut self, id: &str) -> bool {
        let Ok(Some(instance)) = instances::load_imported_instance(id) else {
            return false;
        };
        set_loader(&mut self.prefs, instance.meta.loader);
        self.prefs.version = instance.meta.mc_version.clone();
        self.prefs.instance_id = instance.id.clone();
        self.mods_installed.clear();
        self.mods_installed_error = None;
        self.mod_message = None;
        if let Some(existing) = self
            .imported_instances
            .iter_mut()
            .find(|item| item.id == instance.id)
        {
            *existing = instance;
        } else {
            self.imported_instances.push(instance);
            self.imported_instances.sort_by(|a, b| {
                a.meta
                    .name
                    .to_lowercase()
                    .cmp(&b.meta.name.to_lowercase())
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
        true
    }

    fn select_imported(&mut self, id: &str) -> bool {
        self.apply_imported_selection(id)
    }

    fn reset_account_data(&mut self) {
        self.cosmetics = None;
        self.cosmetics_error = None;
        self.cosmetics_loading = false;
        self.cosmetics_rx = None;
        self.servers.clear();
        self.servers_error = None;
        self.servers_loading = false;
        self.servers_loaded = false;
        self.servers_rx = None;
    }

    fn poll_channels(&mut self, ctx: &egui::Context) {
        // Game launch messages.
        let mut launch_done = false;
        if let Some(rx) = &self.launch_rx {
            loop {
                match rx.try_recv() {
                    Ok(LaunchMsg::Log(line)) => push_log(&mut self.launch_log, line),
                    Ok(LaunchMsg::Running) => {
                        self.launching = false;
                        self.game_running = true;
                    }
                    Ok(LaunchMsg::Finished(result)) => {
                        self.launching = false;
                        self.game_running = false;
                        if let Err(message) = result {
                            push_log(&mut self.launch_log, format!("Error: {message}"));
                            self.launch_error = Some(message);
                        }
                        launch_done = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.launching = false;
                        self.game_running = false;
                        launch_done = true;
                        break;
                    }
                }
            }
        }
        if launch_done {
            self.launch_rx = None;
        }

        // Account link messages.
        let mut link_done = false;
        let mut linked: Option<Account> = None;
        let mut link_error: Option<String> = None;
        if let Some(rx) = &self.link_rx {
            loop {
                match rx.try_recv() {
                    Ok(LinkMsg::Code {
                        user_code,
                        verification_uri,
                    }) => self.link_code = Some((user_code, verification_uri)),
                    Ok(LinkMsg::Finished(result)) => {
                        link_done = true;
                        self.link_code = None;
                        match result {
                            Ok(account) => match config::save_account(&account) {
                                Ok(()) => linked = Some(account),
                                Err(error) => {
                                    link_error = Some(format!(
                                        "Linked, but the account file could not be saved: {error:#}"
                                    ))
                                }
                            },
                            Err(message) if message == "Login cancelled." => {}
                            Err(message) => link_error = Some(message),
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        link_done = true;
                        self.link_code = None;
                        break;
                    }
                }
            }
        }
        if link_done {
            self.link_rx = None;
            self.link_cancel = None;
        }
        if let Some(message) = link_error {
            self.link_error = Some(message);
        }
        if let Some(account) = linked {
            self.account = Some(account);
            self.link_error = None;
            self.reset_account_data();
            self.fetch_cosmetics(ctx);
            self.fetch_servers(ctx);
        }

        // Cosmetics messages.
        let mut cosmetics_result: Option<CosmeticsResult> = None;
        if let Some(rx) = &self.cosmetics_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => cosmetics_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if cosmetics_result.is_none() {
                            cosmetics_result = Some(Err(
                                "The cosmetics request stopped unexpectedly.".to_owned()
                            ));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = cosmetics_result {
            self.cosmetics_rx = None;
            self.cosmetics_loading = false;
            match result {
                Ok(data) => {
                    self.cosmetics = Some(data);
                    self.cosmetics_error = None;
                }
                Err(message) => self.cosmetics_error = Some(message),
            }
        }

        // Server list messages.
        let mut servers_result: Option<ServersResult> = None;
        if let Some(rx) = &self.servers_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => servers_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if servers_result.is_none() {
                            servers_result = Some(Err(
                                "The server list request stopped unexpectedly.".to_owned()
                            ));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = servers_result {
            self.servers_rx = None;
            self.servers_loading = false;
            match result {
                Ok(list) => {
                    self.servers = list;
                    self.servers_error = None;
                    self.servers_loaded = true;
                }
                Err(message) => {
                    self.servers_error = Some(message);
                    self.servers_loaded = false;
                }
            }
        }

        // Minecraft version list messages.
        let mut versions_result: Option<VersionsResult> = None;
        if let Some(rx) = &self.versions_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => versions_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if versions_result.is_none() {
                            versions_result = Some(Err(
                                "The version list request stopped unexpectedly.".to_owned()
                            ));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = versions_result {
            self.versions_rx = None;
            self.versions_loading = false;
            match result {
                Ok(list) => {
                    self.versions = list;
                    self.versions_error = None;
                    self.versions_loaded = true;
                }
                Err(message) => {
                    self.versions_error = Some(message);
                    self.versions_loaded = false;
                }
            }
        }

        // Modrinth search messages.
        let mut search_result: Option<ModSearchResult> = None;
        if let Some(rx) = &self.mod_search_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => search_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if search_result.is_none() {
                            search_result =
                                Some(Err("The Modrinth search stopped unexpectedly.".to_owned()));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = search_result {
            self.mod_search_rx = None;
            self.mod_searching = false;
            match result {
                Ok(list) => {
                    self.mod_results = list;
                    self.mod_results_error = None;
                    self.mod_searched = true;
                    self.mod_results_version = self.prefs.version.clone();
                }
                Err(message) => {
                    self.mod_results_error = Some(message);
                    self.mod_searched = true;
                }
            }
        }

        // Mod version list messages.
        let mut mod_versions_result: Option<ModVersionsResult> = None;
        if let Some(rx) = &self.mod_versions_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => mod_versions_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if mod_versions_result.is_none() {
                            mod_versions_result =
                                Some(Err("The version list stopped unexpectedly.".to_owned()));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = mod_versions_result {
            self.mod_versions_rx = None;
            self.mod_versions_loading = false;
            match result {
                Ok(list) => {
                    self.mod_versions = list;
                    self.mod_versions_error = None;
                }
                Err(message) => self.mod_versions_error = Some(message),
            }
        }

        // CurseForge search messages.
        let mut cf_search_result: Option<CfSearchResult> = None;
        if let Some(rx) = &self.cf_search_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => cf_search_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if cf_search_result.is_none() {
                            cf_search_result = Some(Err(
                                "The CurseForge search stopped unexpectedly.".to_owned()
                            ));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = cf_search_result {
            self.cf_search_rx = None;
            self.cf_searching = false;
            self.cf_searched = true;
            match result {
                Ok(list) => {
                    self.cf_results = list;
                    self.cf_results_error = None;
                }
                Err(message) => self.cf_results_error = Some(message),
            }
        }

        // CurseForge file list messages.
        let mut cf_files_result: Option<CfFilesResult> = None;
        if let Some(rx) = &self.cf_files_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => cf_files_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if cf_files_result.is_none() {
                            cf_files_result = Some(Err(
                                "The CurseForge file list stopped unexpectedly.".to_owned()
                            ));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = cf_files_result {
            self.cf_files_rx = None;
            self.cf_files_loading = false;
            match result {
                Ok(list) => {
                    self.cf_files = list;
                    self.cf_files_error = None;
                }
                Err(message) => self.cf_files_error = Some(message),
            }
        }

        // Mod install messages.
        let mut install_result: Option<ModInstallResult> = None;
        if let Some(rx) = &self.mod_install_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => install_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if install_result.is_none() {
                            install_result =
                                Some(Err("The mod install stopped unexpectedly.".to_owned()));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = install_result {
            self.mod_install_rx = None;
            self.mod_installing = None;
            match result {
                Ok(message) => self.mod_message = Some((message, false)),
                Err(message) => self.mod_message = Some((message, true)),
            }
        }

        // Skin job messages.
        let mut skin_result: Option<SkinResult> = None;
        if let Some(rx) = &self.skin_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => skin_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if skin_result.is_none() {
                            skin_result =
                                Some(Err("The skin action stopped unexpectedly.".to_owned()));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = skin_result {
            self.skin_rx = None;
            self.skin_busy = false;
            self.skin_library = skins::load_library();
            self.skin_texture = None;
            if let Some(id) = &self.skin_preview_id {
                if !self.skin_library.skins.iter().any(|skin| &skin.id == id) {
                    self.skin_preview_id = None;
                }
            }
            match result {
                Ok(message) => self.skin_message = Some((message, false)),
                Err(message) => self.skin_message = Some((message, true)),
            }
        }

        // Cape messages.
        let mut capes_result: Option<CapesResult> = None;
        if let Some(rx) = &self.capes_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => capes_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if capes_result.is_none() {
                            capes_result =
                                Some(Err("The cape request stopped unexpectedly.".to_owned()));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = capes_result {
            self.capes_rx = None;
            self.capes_loading = false;
            match result {
                Ok(list) => {
                    self.capes = list;
                    self.capes_error = None;
                    self.capes_loaded = true;
                    self.capes_message = Some(("Cape list updated.".to_owned(), false));
                }
                Err(message) => {
                    self.capes_error = Some(message);
                    self.capes_loaded = false;
                }
            }
        }

        // Local server create messages.
        let mut local_result: Option<LocalCreateResult> = None;
        if let Some(rx) = &self.local_create_rx {
            loop {
                match rx.try_recv() {
                    Ok(result) => local_result = Some(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if local_result.is_none() {
                            local_result =
                                Some(Err("Creating the server stopped unexpectedly.".to_owned()));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = local_result {
            self.local_create_rx = None;
            self.local_creating = false;
            match result {
                Ok(message) => {
                    self.local_message = Some((message, false));
                    self.local_servers = server::list_local_servers();
                }
                Err(message) => self.local_message = Some((message, true)),
            }
        }

        // Instance and modpack import messages.
        let mut import_result: Option<Result<ImportedInstance, String>> = None;
        if let Some(rx) = &self.import_rx {
            loop {
                match rx.try_recv() {
                    Ok(ImportMsg::Log(line)) => self.import_progress = line,
                    Ok(ImportMsg::Finished(result)) => {
                        import_result = Some(result);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if import_result.is_none() {
                            import_result = Some(Err(
                                "The import stopped unexpectedly. Check the source folder or file and try again."
                                    .to_owned(),
                            ));
                        }
                        break;
                    }
                }
            }
        }
        if let Some(result) = import_result {
            self.import_rx = None;
            self.import_busy = None;
            self.import_progress.clear();
            match result {
                Ok(instance) => {
                    self.imported_instances = instances::load_imported_instances();
                    self.apply_imported_selection(&instance.id);
                    self.instance_message = Some((
                        format!(
                            "Imported `{}` (Minecraft {} · {}). It is now the selected instance. Press PLAY on Home to start it.",
                            instance.meta.name,
                            instance.meta.mc_version,
                            instance.loader_display()
                        ),
                        false,
                    ));
                    self.instance_folder_plan = None;
                    self.instance_folder_input.clear();
                    self.instance_folder_error = None;
                    self.instance_loader_required = false;
                    self.modpack_plan = None;
                    self.modpack_input.clear();
                    self.modpack_error = None;
                    self.modpack_name_edit.clear();
                    self.instance_pending_delete = None;
                }
                Err(message) => self.instance_message = Some((message, true)),
            }
        }
    }

    // -----------------------------------------------------------------------
    // Background actions
    // -----------------------------------------------------------------------

    fn fetch_versions(&mut self, ctx: &egui::Context) {
        if self.versions_loading {
            return;
        }
        self.versions_loading = true;
        self.versions_error = None;
        let (tx, rx) = mpsc::channel();
        self.versions_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = config::build_http_client(Duration::from_secs(30))
                .and_then(|client| minecraft::list_versions(&client))
                .map_err(err_text);
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn fetch_cosmetics(&mut self, ctx: &egui::Context) {
        if self.cosmetics_loading {
            return;
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        self.cosmetics_loading = true;
        self.cosmetics_error = None;
        let api_url = api_base(&self.prefs, Some(&account));
        let (tx, rx) = mpsc::channel();
        self.cosmetics_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = config::build_http_client(Duration::from_secs(30))
                .and_then(|client| api::sync_cosmetics(&client, &api_url, &account))
                .map_err(err_text);
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn fetch_servers(&mut self, ctx: &egui::Context) {
        if self.servers_loading {
            return;
        }
        let Some(account) = self.account.clone() else {
            return;
        };
        self.servers_loading = true;
        self.servers_error = None;
        let api_url = api_base(&self.prefs, Some(&account));
        let (tx, rx) = mpsc::channel();
        self.servers_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = config::build_http_client(Duration::from_secs(30))
                .and_then(|client| api::fetch_servers(&client, &api_url, &account))
                .map_err(err_text);
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn begin_link(&mut self, ctx: &egui::Context) {
        if self.link_rx.is_some() {
            return;
        }
        self.link_error = None;
        self.link_code = None;
        let api_url = api_base(&self.prefs, self.account.as_ref());
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        self.link_rx = Some(rx);
        self.link_cancel = Some(cancel.clone());
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<Account, String> {
                let client = config::build_http_client(Duration::from_secs(30)).map_err(err_text)?;
                let start = api::start_device_login(&client, &api_url).map_err(err_text)?;
                if tx
                    .send(LinkMsg::Code {
                        user_code: start.user_code.clone(),
                        verification_uri: start.verification_uri.clone(),
                    })
                    .is_err()
                {
                    return Err("Login cancelled.".to_owned());
                }
                repaint.request_repaint();
                api::open_browser(&start.verification_uri);

                let expires_in = start.expires_in.unwrap_or(600).max(1);
                let deadline = Instant::now() + Duration::from_secs(expires_in);
                let mut interval = Duration::from_secs(start.interval.unwrap_or(5).max(1));
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Login cancelled.".to_owned());
                    }
                    if Instant::now() >= deadline {
                        return Err("The login code expired. Start again.".to_owned());
                    }
                    thread::sleep(interval);
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Login cancelled.".to_owned());
                    }
                    match api::poll_device_login(&client, &api_url, &start.device_code)
                        .map_err(err_text)?
                    {
                        api::DevicePoll::Approved(account) => return Ok(account),
                        api::DevicePoll::Pending { interval: next, slow_down } => {
                            if slow_down {
                                interval = Duration::from_secs(
                                    next.unwrap_or(interval.as_secs() + 1).max(1),
                                );
                            } else if let Some(next) = next {
                                interval = Duration::from_secs(next.max(1));
                            }
                        }
                    }
                }
            })();
            let _ = tx.send(LinkMsg::Finished(result));
            repaint.request_repaint();
        });
    }

    fn cancel_link(&mut self) {
        if let Some(cancel) = &self.link_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.link_rx = None;
        self.link_cancel = None;
        self.link_code = None;
        self.link_error = None;
    }

    fn launch_game(&mut self, ctx: &egui::Context) {
        if self.launching || self.game_running {
            return;
        }
        let imported = if self.prefs.instance_id.trim().is_empty() {
            None
        } else {
            let id = self.prefs.instance_id.trim().to_owned();
            match instances::load_imported_instance(&id) {
                Ok(Some(instance)) => Some(instance),
                Ok(None) => {
                    let message = format!(
                        "The selected imported instance `{id}` was not found. Open Instances and choose one, or choose a version on Versions."
                    );
                    self.launch_error = Some(message.clone());
                    self.launch_log.clear();
                    push_log(&mut self.launch_log, format!("Error: {message}"));
                    return;
                }
                Err(error) => {
                    let message = format!("Could not read imported instance `{id}`: {error:#}");
                    self.launch_error = Some(message.clone());
                    self.launch_log.clear();
                    push_log(&mut self.launch_log, format!("Error: {message}"));
                    return;
                }
            }
        };
        let username = self.prefs.username.trim().to_owned();
        if let Err(error) = actions::validate_username(&username) {
            let message = error.to_string();
            self.launch_error = Some(message.clone());
            self.launch_log.clear();
            push_log(&mut self.launch_log, format!("Error: {message}"));
            return;
        }
        if let Err(error) = config::parse_memory(&self.prefs.memory) {
            let message = error.to_string();
            self.launch_error = Some(message.clone());
            self.launch_log.clear();
            push_log(&mut self.launch_log, format!("Error: {message}"));
            return;
        }
        let server = self.prefs.server.trim().to_owned();
        if !server.is_empty() && !is_server_address(&server) {
            let message = "Server address must look like host:port, for example play.example.com:25565.";
            self.launch_error = Some(message.to_owned());
            self.launch_log.clear();
            push_log(&mut self.launch_log, format!("Error: {message}"));
            return;
        }
        let version = imported
            .as_ref()
            .map(|instance| instance.meta.mc_version.clone())
            .unwrap_or_else(|| self.prefs.version.trim().to_owned());
        if version.is_empty() {
            let message = "Choose a Minecraft version first.";
            self.launch_error = Some(message.to_owned());
            self.launch_log.clear();
            push_log(&mut self.launch_log, format!("Error: {message}"));
            return;
        }
        let loader = imported
            .as_ref()
            .map(|instance| instance.meta.loader)
            .unwrap_or_else(|| active_loader(&self.prefs));
        let loader_version = imported
            .as_ref()
            .and_then(|instance| instance.meta.loader_version.clone());
        let game_dir = imported
            .as_ref()
            .map(|instance| instance.dir.clone())
            .unwrap_or_else(|| config::instance_dir(&version));
        let imported_name = imported.as_ref().map(|instance| instance.meta.name.clone());
        // Imported instances keep their own mods and do not get the automatic FPS mods.
        let loader_text = match &imported {
            Some(instance) => instance.loader_display(),
            None => loader_label(loader),
        };
        let is_imported = imported.is_some();
        let mod_setup = if is_imported {
            minecraft::ModSetup::BundledOnly
        } else if loader.supports_mods() {
            minecraft::ModSetup::Default
        } else {
            minecraft::ModSetup::None
        };

        self.launching = true;
        self.launch_error = None;
        self.launch_log.clear();
        push_log(
            &mut self.launch_log,
            match &imported_name {
                Some(name) => format!(
                    "Preparing Minecraft {version} with {loader_text} for instance `{name}`..."
                ),
                None => format!("Preparing Minecraft {version} with {loader_text}..."),
            },
        );

        let prefs = self.prefs.clone();
        let account = self.account.clone();
        let (tx, rx) = mpsc::channel();
        self.launch_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let repaint_log = repaint.clone();
            let log_tx = tx.clone();
            let log = move |line: &str| {
                let _ = log_tx.send(LaunchMsg::Log(line.to_owned()));
                repaint_log.request_repaint();
            };
            let run = || -> Result<(), String> {
                let memory = config::parse_memory(&prefs.memory).map_err(err_text)?;
                fs::create_dir_all(&game_dir)
                    .map_err(|error| format!("Could not create {}: {error}", game_dir.display()))?;
                log(&format!("Instance folder: {}", game_dir.display()));

                // Refresh the cosmetic file before launch when this computer is linked.
                if let Some(account) = &account {
                    let api_url = api_base(&prefs, Some(account));
                    let synced = config::build_http_client(Duration::from_secs(30))
                        .and_then(|client| api::sync_cosmetics(&client, &api_url, account))
                        .and_then(|data| config::write_cosmetics_file(&game_dir, &data));
                    match synced {
                        Ok(path) => log(&format!("Cosmetics synced to {}", path.display())),
                        Err(error) => log(&format!(
                            "Warning: cosmetic sync failed ({error:#}). The game will still start."
                        )),
                    }
                }

                let server = prefs.server.trim();
                let server = if server.is_empty() { None } else { Some(server) };
                let username = prefs.username.trim();
                let auth = actions::resolve_auth(if username.is_empty() { None } else { Some(username) })
                    .map_err(err_text)?;
                if auth.user_type == "legacy" {
                    log(&format!(
                        "Using offline development account `{}` (local play only).",
                        auth.player_name
                    ));
                } else {
                    log("Using Minecraft access token from NOIR_MC_ACCESS_TOKEN.");
                }

                let client = config::build_http_client(Duration::from_secs(180)).map_err(err_text)?;
                if prefs.debug_mode {
                    log(&format!(
                        "Debug: game folder {}, memory {memory}, loader {loader_text}",
                        game_dir.display()
                    ));
                }
                if !is_imported && loader.supports_mods() && prefs.mod_auto_update {
                    match mods::update_all_mods(&client, &game_dir, &version, loader) {
                        Ok(updates) if updates.is_empty() => {
                            if prefs.debug_mode {
                                log("Mod update check: all Modrinth mods are up to date.");
                            }
                        }
                        Ok(updates) => {
                            for item in &updates {
                                log(&format!("Updated mod {} to {}", item.name, item.version));
                            }
                        }
                        Err(error) => log(&format!(
                            "Warning: mod update check failed ({error:#}). Continuing."
                        )),
                    }
                }
                let mut extra_args: Vec<String> = prefs
                    .jvm_args
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect();
                if prefs.debug_mode {
                    extra_args.push("-Dnoir.debug=true".to_owned());
                }
                let window = if prefs.window_width >= 320 && prefs.window_height >= 240 {
                    Some((prefs.window_width, prefs.window_height))
                } else {
                    None
                };
                let tuning = crate::optimize::LaunchOptimization {
                    jvm: prefs.optimize_jvm,
                    fps_preset: crate::optimize::FpsPreset::parse(&prefs.fps_preset)
                        .unwrap_or(crate::optimize::FpsPreset::Balanced),
                };
                let plan = minecraft::prepare(
                    &client,
                    &game_dir,
                    &version,
                    loader,
                    loader_version.as_deref(),
                    mod_setup,
                    &auth,
                    &memory,
                    server,
                    &extra_args,
                    window,
                    tuning,
                    Some(&log),
                )
                .map_err(err_text)?;
                log(&format!("Game folder: {}", plan.game_dir.display()));
                log(&format!(
                    "Classpath: {} entries, {} mods installed",
                    plan.classpath_entries, plan.mods_installed
                ));
                let required_java = minecraft::required_java_for(&version);
                match &plan.java {
                    Some(java) => log(&format!("Java: {}", java.display())),
                    None => log(&format!(
                        "Java {required_java}: not found and automatic install failed"
                    )),
                }
                if plan.java.is_none() {
                    return Err(format!(
                        "Java {required_java} was not found and could not be downloaded. Check your internet connection, or install Java {required_java} and set JAVA_HOME, then press Play again."
                    ));
                }
                if let Some(address) = server {
                    log(&format!("Joining {address} when the game starts."));
                }
                log("Starting Minecraft... the game window opens when the game is ready.");
                let _ = tx.send(LaunchMsg::Running);
                repaint.request_repaint();
                let code = minecraft::run(&plan).map_err(err_text)?;
                if code != 0 {
                    return Err(format!("Minecraft exited with code {code}."));
                }
                log("Minecraft closed.");
                Ok(())
            };
            let result = run();
            let _ = tx.send(LaunchMsg::Finished(result));
            repaint.request_repaint();
        });
    }

    /// Check every game file for the chosen version again and download missing or
    /// damaged ones. Uses the same background channel as Play, without starting Java.
    fn repair_game(&mut self, ctx: &egui::Context) {
        if self.launching || self.game_running {
            return;
        }
        let imported = if self.prefs.instance_id.trim().is_empty() {
            None
        } else {
            let id = self.prefs.instance_id.trim().to_owned();
            match instances::load_imported_instance(&id) {
                Ok(Some(found)) => Some(found),
                Ok(None) => {
                    self.launch_error = Some(format!(
                        "The selected imported instance `{id}` was not found. Open Instances and choose one, or choose a version on Versions."
                    ));
                    return;
                }
                Err(error) => {
                    self.launch_error = Some(format!("Could not read imported instance: {error:#}"));
                    return;
                }
            }
        };
        let version = imported
            .as_ref()
            .map(|instance| instance.meta.mc_version.clone())
            .unwrap_or_else(|| self.prefs.version.trim().to_owned());
        if version.is_empty() {
            self.launch_error = Some("Choose a Minecraft version first.".to_owned());
            return;
        }
        let memory = match config::parse_memory(&self.prefs.memory) {
            Ok(memory) => memory,
            Err(error) => {
                self.launch_error = Some(error.to_string());
                return;
            }
        };
        let loader = imported
            .as_ref()
            .map(|instance| instance.meta.loader)
            .unwrap_or_else(|| active_loader(&self.prefs));
        let loader_version = imported
            .as_ref()
            .and_then(|instance| instance.meta.loader_version.clone());
        let game_dir = imported
            .as_ref()
            .map(|instance| instance.dir.clone())
            .unwrap_or_else(|| config::instance_dir(&version));
        let is_imported = imported.is_some();
        let mod_setup = if is_imported {
            minecraft::ModSetup::None
        } else if loader.supports_mods() {
            minecraft::ModSetup::Default
        } else {
            minecraft::ModSetup::None
        };
        let loader_text = match &imported {
            Some(instance) => instance.loader_display(),
            None => loader_label(loader),
        };
        let prefs = self.prefs.clone();
        self.launching = true;
        self.launch_error = None;
        self.launch_log.clear();
        push_log(
            &mut self.launch_log,
            format!("Repairing Minecraft {version} files ({loader_text}),"),
        );
        let (tx, rx) = mpsc::channel();
        self.launch_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let repaint_log = repaint.clone();
            let log_tx = tx.clone();
            let log = move |line: &str| {
                let _ = log_tx.send(LaunchMsg::Log(line.to_owned()));
                repaint_log.request_repaint();
            };
            let result = (|| -> Result<(), String> {
                fs::create_dir_all(&game_dir)
                    .map_err(|error| format!("Could not create {}: {error}", game_dir.display()))?;
                minecraft::clear_natives(&game_dir);
                let username = prefs.username.trim();
                let auth = actions::resolve_auth(if username.is_empty() { None } else { Some(username) })
                    .map_err(err_text)?;
                let client = config::build_http_client(Duration::from_secs(180)).map_err(err_text)?;
                let plan = minecraft::prepare(
                    &client,
                    &game_dir,
                    &version,
                    loader,
                    loader_version.as_deref(),
                    mod_setup,
                    &auth,
                    &memory,
                    None,
                    &[],
                    None,
                    crate::optimize::LaunchOptimization {
                        jvm: prefs.optimize_jvm,
                        fps_preset: crate::optimize::FpsPreset::parse(&prefs.fps_preset)
                            .unwrap_or(crate::optimize::FpsPreset::Balanced),
                    },
                    Some(&log),
                )
                .map_err(err_text)?;
                log(&format!(
                    "Repair finished: {} classpath entries, {} mods installed.",
                    plan.classpath_entries, plan.mods_installed
                ));
                Ok(())
            })();
            let _ = tx.send(LaunchMsg::Finished(result));
            repaint.request_repaint();
        });
    }

    fn start_mod_search(&mut self, ctx: &egui::Context) {
        if self.mod_searching {
            return;
        }
        let loader = active_loader(&self.prefs);
        let Some(loader_name) = loader.modrinth() else {
            self.mod_results_error = Some(
                "Choose Fabric, Quilt, Forge, or NeoForge first. Mods need a mod loader.".to_owned(),
            );
            self.mod_searched = true;
            return;
        };
        self.mod_searching = true;
        self.mod_results_error = None;
        let version = self.prefs.version.clone();
        self.mod_results_version = version.clone();
        let query = self.mod_search.clone();
        let category = self.mod_category.clone();
        let sort = self.mod_sort.clone();
        let (tx, rx) = mpsc::channel();
        self.mod_search_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = config::build_http_client(Duration::from_secs(30))
                .and_then(|client| {
                    mods::search_mods(&client, &query, &version, loader_name, &category, &sort)
                })
                .map_err(err_text);
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn open_mod_project(&mut self, ctx: &egui::Context, project_id: &str) {
        if self.open_project.as_deref() == Some(project_id) {
            self.open_project = None;
            return;
        }
        let Some(loader_name) = active_loader(&self.prefs).modrinth() else {
            return;
        };
        self.open_project = Some(project_id.to_owned());
        self.mod_versions.clear();
        self.mod_versions_error = None;
        self.mod_versions_loading = true;
        let project = project_id.to_owned();
        let version = self.prefs.version.clone();
        let (tx, rx) = mpsc::channel();
        self.mod_versions_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = config::build_http_client(Duration::from_secs(30))
                .and_then(|client| {
                    mods::list_project_versions(&client, &project, &version, loader_name)
                })
                .map_err(err_text);
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn install_mod(
        &mut self,
        ctx: &egui::Context,
        project_id: String,
        slug: String,
        title: String,
        version: ProjectVersion,
    ) {
        if self.mod_install_rx.is_some() {
            return;
        }
        self.mod_installing = Some(format!("{title} {}", version.version_number));
        self.mod_message = None;
        let version_number = version.version_number.clone();
        let dir = self.active_game_dir();
        let (tx, rx) = mpsc::channel();
        self.mod_install_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                fs::create_dir_all(&dir)
                    .map_err(|error| format!("Could not create {}: {error}", dir.display()))?;
                let client = config::build_http_client(Duration::from_secs(180)).map_err(err_text)?;
                let install = mods::install_project_version(
                    &client,
                    &dir,
                    &project_id,
                    &slug,
                    &title,
                    &version,
                )
                .map_err(err_text)?;
                Ok(format!(
                    "Installed {} {} ({}). Press PLAY to use it.",
                    title,
                    version_number,
                    install.path.display()
                ))
            })();
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn install_latest_mod(&mut self, ctx: &egui::Context, slug: String, title: String) {
        if self.mod_install_rx.is_some() {
            return;
        }
        let Some(loader_name) = active_loader(&self.prefs).modrinth() else {
            return;
        };
        self.mod_installing = Some(format!("{title} (latest)"));
        self.mod_message = None;
        let dir = self.active_game_dir();
        let mc_version = self.prefs.version.clone();
        let (tx, rx) = mpsc::channel();
        self.mod_install_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                fs::create_dir_all(&dir)
                    .map_err(|error| format!("Could not create {}: {error}", dir.display()))?;
                let client = config::build_http_client(Duration::from_secs(180)).map_err(err_text)?;
                let install = mods::install_latest(&client, &dir, &slug, &mc_version, loader_name)
                    .map_err(err_text)?;
                Ok(format!(
                    "Installed {} {}. Press PLAY to use it.",
                    install.name, install.version
                ))
            })();
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn start_cf_search(&mut self, ctx: &egui::Context) {
        if self.cf_searching {
            return;
        }
        let loader = active_loader(&self.prefs);
        let Some(loader_name) = loader.modrinth() else {
            self.cf_results_error = Some(
                "Choose Fabric, Quilt, Forge, or NeoForge first. Mods need a mod loader.".to_owned(),
            );
            self.cf_searched = true;
            return;
        };
        self.cf_searching = true;
        self.cf_results_error = None;
        let version = self.prefs.version.clone();
        let query = self.mod_search.clone();
        let category = self.mod_category.clone();
        let sort = self.mod_sort.clone();
        let (tx, rx) = mpsc::channel();
        self.cf_search_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = if curseforge::has_key() {
                config::build_http_client(Duration::from_secs(30))
                    .and_then(|client| {
                        curseforge::search_mods(
                            &client,
                            &query,
                            &version,
                            loader_name,
                            &category,
                            &sort,
                        )
                    })
                    .map_err(err_text)
            } else {
                Err(format!(
                    "CurseForge needs a free API key. Open Settings > CurseForge API key to paste one. Get a key at {}.",
                    curseforge::KEY_URL
                ))
            };
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn open_cf_mod(&mut self, ctx: &egui::Context, mod_id: u32) {
        if self.cf_open_mod == Some(mod_id) {
            self.cf_open_mod = None;
            return;
        }
        let Some(loader_name) = active_loader(&self.prefs).modrinth() else {
            return;
        };
        self.cf_open_mod = Some(mod_id);
        self.cf_files.clear();
        self.cf_files_error = None;
        self.cf_files_loading = true;
        let version = self.prefs.version.clone();
        let (tx, rx) = mpsc::channel();
        self.cf_files_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = config::build_http_client(Duration::from_secs(30))
                .and_then(|client| curseforge::list_files(&client, mod_id, &version, loader_name))
                .map_err(err_text);
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn install_cf_mod(&mut self, ctx: &egui::Context, cf_mod: CfMod, file: Option<CfFile>) {
        if self.mod_install_rx.is_some() {
            return;
        }
        let Some(loader_name) = active_loader(&self.prefs).modrinth() else {
            return;
        };
        let label = match &file {
            Some(file) => format!("{} {}", cf_mod.name, file.display_name),
            None => format!("{} (latest)", cf_mod.name),
        };
        self.mod_installing = Some(label);
        self.mod_message = None;
        let dir = self.active_game_dir();
        let mc_version = self.prefs.version.clone();
        let (tx, rx) = mpsc::channel();
        self.mod_install_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                fs::create_dir_all(&dir)
                    .map_err(|error| format!("Could not create {}: {error}", dir.display()))?;
                let client = config::build_http_client(Duration::from_secs(180)).map_err(err_text)?;
                let install = match file {
                    Some(file) => curseforge::install_file(&client, &dir, &cf_mod, &file),
                    None => curseforge::install_latest(&client, &dir, cf_mod.id, &mc_version, loader_name),
                }
                .map_err(err_text)?;
                Ok(format!(
                    "Installed {} {}. Press PLAY to use it.",
                    install.name, install.version
                ))
            })();
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn update_mods_now(&mut self, ctx: &egui::Context) {
        if self.mod_install_rx.is_some() {
            return;
        }
        self.mod_installing = Some("Modrinth update check".to_owned());
        self.mod_message = None;
        let dir = self.active_game_dir();
        let version = self.prefs.version.clone();
        let loader = active_loader(&self.prefs);
        let (tx, rx) = mpsc::channel();
        self.mod_install_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                let client = config::build_http_client(Duration::from_secs(180)).map_err(err_text)?;
                let updates = mods::update_all_mods(&client, &dir, &version, loader).map_err(err_text)?;
                if updates.is_empty() {
                    Ok("All Modrinth mods are up to date.".to_owned())
                } else {
                    let names: Vec<String> = updates
                        .iter()
                        .map(|item| format!("{} {}", item.name, item.version))
                        .collect();
                    Ok(format!("Updated: {}", names.join(", ")))
                }
            })();
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn spawn_skin_job<F>(&mut self, ctx: &egui::Context, job: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        if self.skin_rx.is_some() {
            return;
        }
        self.skin_busy = true;
        self.skin_message = None;
        let (tx, rx) = mpsc::channel();
        self.skin_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = job();
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn fetch_capes(&mut self, ctx: &egui::Context, equip: Option<Option<String>>) {
        if self.capes_rx.is_some() {
            return;
        }
        self.capes_loading = true;
        self.capes_error = None;
        let (tx, rx) = mpsc::channel();
        self.capes_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<Vec<Cape>, String> {
                let client = config::build_http_client(Duration::from_secs(30)).map_err(err_text)?;
                if let Some(cape) = equip {
                    skins::equip_cape(&client, cape.as_deref()).map_err(err_text)?;
                }
                skins::list_capes(&client).map_err(err_text)
            })();
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn create_local_server_from_form(&mut self, ctx: &egui::Context) {
        if self.local_creating {
            return;
        }
        if !self.local_form.eula {
            self.local_message =
                Some(("Tick the Minecraft EULA box first (https://aka.ms/MinecraftEula).".to_owned(), true));
            return;
        }
        let port: u16 = match self.local_form.port.trim().parse() {
            Ok(port) if port > 0 => port,
            _ => {
                self.local_message = Some(("Port must be a number from 1 to 65535.".to_owned(), true));
                return;
            }
        };
        let slots: u32 = match self.local_form.slots.trim().parse() {
            Ok(slots) if (1..=100).contains(&slots) => slots,
            _ => {
                self.local_message =
                    Some(("Player slots must be a number from 1 to 100.".to_owned(), true));
                return;
            }
        };
        let config_value = LocalServerConfig {
            name: self.local_form.name.trim().to_owned(),
            version: self.local_form.version.trim().to_owned(),
            port,
            memory: self.local_form.memory.clone(),
            max_players: slots,
            motd: self.local_form.motd.trim().to_owned(),
            online_mode: self.local_form.online_mode,
        };
        if let Err(error) = server::validate_config(&config_value) {
            self.local_message = Some((error.to_string(), true));
            return;
        }
        self.local_creating = true;
        self.local_message = None;
        let (tx, rx) = mpsc::channel();
        self.local_create_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                let client = config::build_http_client(Duration::from_secs(180)).map_err(err_text)?;
                let dir = server::create_local_server(&client, &config_value, None).map_err(err_text)?;
                Ok(format!(
                    "Created `{}` in {}. Join address: 127.0.0.1:{}. Press Start to run it.",
                    config_value.name,
                    dir.display(),
                    config_value.port
                ))
            })();
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn join_server(&mut self, address: &str, ctx: &egui::Context) {
        self.prefs.server = address.to_owned();
        self.tab = Tab::Home;
        if !self.launching && !self.game_running {
            self.launch_game(ctx);
        }
    }

    // -----------------------------------------------------------------------
    // Sidebar
    // -----------------------------------------------------------------------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        draw_brand(ui, self.logo.as_ref());
        ui.add_space(22.0);
        ui.label(
            RichText::new("MENU")
                .strong()
                .size(10.0)
                .color(MUTED),
        );
        ui.add_space(4.0);
        for (tab, icon, label) in [
            (Tab::Home, NavIcon::Home, "Home"),
            (Tab::Versions, NavIcon::Versions, "Versions"),
            (Tab::Instances, NavIcon::Instances, "Instances"),
            (Tab::AddMods, NavIcon::AddMods, "Add Mods"),
            (Tab::Mods, NavIcon::Mods, "Mods"),
            (Tab::Skins, NavIcon::Skins, "Skins"),
            (Tab::Cosmetics, NavIcon::Cosmetics, "Cosmetics"),
            (Tab::Servers, NavIcon::Servers, "Servers"),
            (Tab::Settings, NavIcon::Settings, "Settings"),
        ] {
            if nav_button(ui, icon, label, self.tab == tab) {
                self.tab = tab;
            }
            ui.add_space(4.0);
        }

        let summary = match self.selected_imported() {
            Some(instance) => format!(
                "{} · {}",
                truncate(&instance.meta.name, 16),
                instance.meta.mc_version
            ),
            None => format!(
                "Minecraft {} · {}",
                self.prefs.version,
                active_loader(&self.prefs).short()
            ),
        };
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.label(
                RichText::new(format!("Noir Launcher v{}", env!("CARGO_PKG_VERSION")))
                    .size(11.0)
                    .color(MUTED),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(summary).size(11.5).color(MUTED));
            ui.add_space(10.0);
            let label = match &self.account {
                Some(account) => config::account_label(account),
                None => self.prefs.username.clone(),
            };
            let sub = if self.account.is_some() {
                "Linked account"
            } else {
                "Not linked"
            };
            if account_card(ui, &label, sub, self.account.is_some()) {
                self.tab = Tab::Settings;
            }
        });
    }

    // -----------------------------------------------------------------------
    // Top bar
    // -----------------------------------------------------------------------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let title = match self.tab {
                Tab::Home => "Home",
                Tab::Versions => "Versions",
                Tab::Instances => "Instances",
                Tab::AddMods => "Add Mods",
                Tab::Mods => "Mods",
                Tab::Skins => "Skins",
                Tab::Cosmetics => "Cosmetics",
                Tab::Servers => "Servers",
                Tab::Settings => "Settings",
            };
            ui.label(RichText::new(title).size(15.0).strong().color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = match &self.account {
                    Some(account) => config::account_label(account),
                    None => self.prefs.username.clone(),
                };
                let sub = if self.account.is_some() {
                    "LINKED"
                } else {
                    "OFFLINE"
                };
                if account_chip(ui, &label, sub, self.account.is_some()) {
                    self.tab = Tab::Settings;
                }
            });
        });
    }

    // -----------------------------------------------------------------------
    // Home page
    // -----------------------------------------------------------------------

    fn play_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.hero(ui, ctx);
        ui.add_space(16.0);

        let mut open_versions = false;
        let mut open_instances = false;
        let selected_instance = self.selected_imported();
        ui.columns(3, |cols| {
            card(&mut cols[0], |ui| {
                if let Some(instance) = &selected_instance {
                    section_label(ui, "SELECTED INSTANCE");
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(truncate(&instance.meta.name, 26))
                            .size(21.0)
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Minecraft {} · {}",
                            instance.meta.mc_version,
                            instance.loader_display()
                        ))
                        .size(12.5)
                        .color(MUTED),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Imported from {}. Its own mods, configs, and saves are used.",
                            instance.meta.source.to_lowercase()
                        ))
                        .size(11.5)
                        .color(MUTED),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if secondary_button(ui, "Manage instances") {
                            open_instances = true;
                        }
                        if secondary_button(ui, "Choose version") {
                            open_versions = true;
                        }
                    });
                } else {
                    section_label(ui, "GAME VERSION");
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(&self.prefs.version)
                            .size(22.0)
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Needs Java {} or newer",
                            minecraft::required_java_for(&self.prefs.version)
                        ))
                        .size(12.0)
                        .color(MUTED),
                    );
                    ui.add_space(8.0);
                    let current = active_loader(&self.prefs);
                    egui::ComboBox::from_id_salt("home_loader")
                        .selected_text(current.label())
                        .width(242.0)
                        .show_ui(ui, |ui| {
                            for option in Loader::ALL {
                                if ui
                                    .selectable_label(current == option, option.label())
                                    .clicked()
                                    && current != option
                                {
                                    set_loader(&mut self.prefs, option);
                                }
                            }
                        });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Fabric, Quilt, Forge, and NeoForge install from their official sources. Add mods on the Add Mods page.")
                            .size(11.5)
                            .color(MUTED),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if secondary_button(ui, "Choose version") {
                            open_versions = true;
                        }
                        if secondary_button(ui, "Import instance") {
                            open_instances = true;
                        }
                    });
                }
            });

            card(&mut cols[1], |ui| {
                section_label(ui, "JOIN SERVER");
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.prefs.server)
                        .hint_text("play.example.com:25565")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Optional. The game joins this server when it starts.")
                        .size(11.5)
                        .color(MUTED),
                );
                ui.add_space(22.0);
                ui.label(
                    RichText::new("Leave it empty to open the Minecraft main menu.")
                        .size(11.5)
                        .color(MUTED),
                );
            });

            card(&mut cols[2], |ui| {
                section_label(ui, "LAUNCH OPTIONS");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Username").color(MUTED).size(13.0));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.prefs.username)
                            .hint_text("Player")
                            .desired_width(110.0)
                            .char_limit(16),
                    );
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Memory").color(MUTED).size(13.0));
                    egui::ComboBox::from_id_salt("memory")
                        .selected_text(self.prefs.memory.clone())
                        .width(84.0)
                        .show_ui(ui, |ui| {
                            for option in ["1G", "2G", "3G", "4G", "6G", "8G"] {
                                ui.selectable_value(
                                    &mut self.prefs.memory,
                                    option.to_owned(),
                                    option,
                                );
                            }
                        });
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Offline development account. Online servers need a Microsoft login.")
                        .size(11.5)
                        .color(MUTED),
                );
            });
        });

        if open_versions {
            self.tab = Tab::Versions;
        }
        if open_instances {
            self.tab = Tab::Instances;
        }

        let mut copy_log = false;
        let mut open_folder = false;
        if let Some(error) = self.launch_error.clone() {
            ui.add_space(14.0);
            egui::Frame::new()
                .fill(Color32::from_rgb(46, 22, 28))
                .corner_radius(14)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(120, 50, 60)))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new("Minecraft did not start").strong().size(15.0).color(RED));
                    ui.label(RichText::new(error).size(13.0).color(TEXT));
                    ui.add_space(6.0);
                    ui.label(RichText::new("What to try").strong().size(12.5).color(TEXT));
                    for tip in launch_error_tips(&self.prefs.version) {
                        ui.label(RichText::new(format!("- {tip}")).size(12.5).color(MUTED));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if small_button(ui, "Copy log") {
                            copy_log = true;
                        }
                        if small_button(ui, "Open game folder") {
                            open_folder = true;
                        }
                    });
                });
        }
        if copy_log {
            let mut text = self.launch_log.join("\n");
            if let Some(error) = &self.launch_error {
                if !text.contains(error.as_str()) {
                    text.push_str(&format!("\nError: {error}"));
                }
            }
            ui.ctx().copy_text(text);
        }
        if open_folder {
            open_path(&self.active_game_dir());
        }

        ui.add_space(14.0);
        if self.prefs.show_log || self.launching || self.game_running {
            let mut clear = false;
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    section_label(ui, "LAUNCH LOG");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !self.launching && !self.game_running && !self.launch_log.is_empty() {
                            if small_button(ui, "Clear") {
                                clear = true;
                            }
                        }
                    });
                });
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(INPUT_BG)
                    .corner_radius(12)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .max_height(150.0)
                            .auto_shrink([false, false])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                if self.launch_log.is_empty() {
                                    ui.label(
                                        RichText::new(
                                            "Ready. Press PLAY to install the game files and start Minecraft.",
                                        )
                                        .size(12.5)
                                        .color(MUTED),
                                    );
                                } else {
                                    for line in &self.launch_log {
                                        let color = if line.starts_with("Error:") {
                                            RED
                                        } else if line.starts_with("Warning:") {
                                            AMBER
                                        } else {
                                            TEXT
                                        };
                                        ui.label(RichText::new(line).monospace().size(12.5).color(color));
                                    }
                                }
                            });
                    });
            });
            if clear {
                self.launch_log.clear();
                self.launch_error = None;
            }
        }
    }

    /// The big banner with the Play button, like the home screen of a modern launcher.
    fn hero(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let width = ui.available_width();
        let height = 232.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let compact = rect.width() < 760.0;

        let painter = ui.painter_at(rect);
        painter.rect_filled(
            rect,
            CornerRadius::same(22),
            HERO_BG,
        );
        painter.circle_filled(
            rect.right_top() + Vec2::new(-30.0, -30.0),
            190.0,
            Color32::from_rgba_unmultiplied(124, 92, 255, 70),
        );
        painter.circle_filled(
            rect.right_top() + Vec2::new(-230.0, 40.0),
            120.0,
            Color32::from_rgba_unmultiplied(56, 214, 255, 34),
        );
        painter.circle_filled(
            rect.left_bottom() + Vec2::new(-40.0, 70.0),
            160.0,
            Color32::from_rgba_unmultiplied(244, 114, 182, 26),
        );
        // Small pixel blocks, a nod to Minecraft.
        for (dx, dy, size, alpha) in [
            (70.0_f32, 26.0_f32, 16.0_f32, 26u8),
            (92.0, 50.0, 12.0, 20),
            (54.0, 62.0, 10.0, 18),
            (112.0, 28.0, 10.0, 16),
        ] {
            let block = Rect::from_min_size(
                rect.right_top() + Vec2::new(-dx - 200.0, dy),
                Vec2::splat(size),
            );
            painter.rect_filled(
                block,
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
            );
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(22),
            Stroke::new(1.0_f32, BORDER),
            egui::StrokeKind::Inside,
        );

        // Left text.
        let left = rect.left() + 28.0;
        painter.text(
            Pos2::new(left, rect.top() + 34.0),
            Align2::LEFT_TOP,
            "NOIR CLIENT",
            FontId::proportional(12.0),
            CYAN,
        );
        painter.text(
            Pos2::new(left, rect.top() + 56.0),
            Align2::LEFT_TOP,
            "Minecraft, made yours.",
            FontId::proportional(if compact { 29.0 } else { 38.0 }),
            TEXT,
        );
        let loader = active_loader(&self.prefs);
        let selected_instance = self.selected_imported();
        let line = match &selected_instance {
            Some(instance) => format!(
                "{} · Minecraft {} · {}",
                truncate(&instance.meta.name, 24),
                instance.meta.mc_version,
                instance.loader_display()
            ),
            None => format!("{} · {}", self.prefs.version, loader_label(loader)),
        };
        painter.text(
            Pos2::new(left, rect.top() + if compact { 102.0 } else { 112.0 }),
            Align2::LEFT_TOP,
            line,
            FontId::proportional(14.0),
            MUTED,
        );

        // Feature pills.
        let mut pill_x = left;
        let pill_y = rect.top() + if compact { 144.0 } else { 154.0 };
        let mut chips: Vec<(String, Color32)> = Vec::new();
        if selected_instance.is_some() {
            chips.push(("INSTANCE".to_owned(), CYAN));
        }
        chips.push((
            version_type_for_pill(&self.prefs.version),
            ACCENT_HOVER,
        ));
        if loader.installs_fps_mods() && selected_instance.is_none() {
            chips.push(("MODS".to_owned(), GREEN));
            chips.push(("COSMETICS".to_owned(), CYAN));
        } else if loader.supports_mods() {
            chips.push((loader.short().to_uppercase(), ACCENT_HOVER));
            chips.push(("MODS".to_owned(), GREEN));
            chips.push(("COSMETICS".to_owned(), CYAN));
        } else {
            chips.push(("VANILLA".to_owned(), MUTED));
        }
        for (text, color) in chips {
            pill_x += paint_pill(&painter, Pos2::new(pill_x, pill_y), &text, color) + 8.0;
        }

        // Play button.
        let (label, enabled) = if self.launching {
            ("LAUNCHING...", false)
        } else if self.game_running {
            ("RUNNING", false)
        } else {
            ("PLAY", true)
        };
        let play_w = if compact { 220.0 } else { 300.0 };
        let play_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 28.0 - play_w, rect.top() + 54.0),
            Vec2::new(play_w, 76.0),
        );
        let play_response = ui.interact(
            play_rect,
            ui.make_persistent_id("hero_play"),
            if enabled { Sense::click() } else { Sense::hover() },
        );
        let hovered = enabled && play_response.hovered();
        let fill = if !enabled {
            CARD_HOVER
        } else if hovered {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        let painter = ui.painter_at(rect);
        painter.rect_filled(play_rect, CornerRadius::same(18), fill);
        if enabled {
            // Soft top highlight for a glossy look.
            let top = Rect::from_min_size(play_rect.min + Vec2::new(3.0, 3.0), Vec2::new(play_rect.width() - 6.0, 30.0));
            painter.rect_filled(
                top,
                CornerRadius::same(15),
                Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            );
        }
        let text_color = if enabled { WHITE } else { MUTED };
        painter.text(
            play_rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(25.0),
            text_color,
        );
        if label == "PLAY" {
            let tri_x = play_rect.center().x - 54.0;
            let tri = vec![
                Pos2::new(tri_x, play_rect.center().y - 9.0),
                Pos2::new(tri_x, play_rect.center().y + 9.0),
                Pos2::new(tri_x + 14.0, play_rect.center().y),
            ];
            painter.add(egui::Shape::convex_polygon(tri, WHITE, Stroke::NONE));
        }
        painter.text(
            Pos2::new(play_rect.center().x, play_rect.bottom() + 12.0),
            Align2::CENTER_TOP,
            match &selected_instance {
                Some(instance) => format!(
                    "{} · {}",
                    truncate(&instance.meta.name, 22),
                    instance.loader_display()
                ),
                None => format!("Minecraft {} · {}", self.prefs.version, loader.short()),
            },
            FontId::proportional(12.5),
            MUTED,
        );

        let change_rect = Rect::from_center_size(
            Pos2::new(play_rect.center().x, play_rect.bottom() + 52.0),
            Vec2::new(130.0, 24.0),
        );
        let change_response = ui.interact(
            change_rect,
            ui.make_persistent_id("hero_change_version"),
            Sense::click(),
        );
        painter.text(
            change_rect.center(),
            Align2::CENTER_CENTER,
            "Change version",
            FontId::proportional(12.5),
            if change_response.hovered() {
                TEXT
            } else {
                ACCENT_HOVER
            },
        );

        if play_response.hovered() || change_response.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if enabled && play_response.clicked() {
            self.launch_game(ctx);
        }
        if change_response.clicked() {
            self.tab = Tab::Versions;
        }
    }

    // -----------------------------------------------------------------------
    // Versions page
    // -----------------------------------------------------------------------

    fn versions_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(
            ui,
            "Versions",
            "Every Minecraft version from Mojang: releases, snapshots, old beta and old alpha.",
        );

        let mut new_filter: Option<VersionFilter> = None;
        ui.horizontal(|ui| {
            for filter in VersionFilter::ALL {
                if chip_button(ui, filter.label(), self.version_filter == filter) {
                    new_filter = Some(filter);
                }
                ui.add_space(2.0);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.version_search)
                        .hint_text("Search versions")
                        .desired_width(180.0),
                );
            });
        });
        if let Some(filter) = new_filter {
            self.version_filter = filter;
        }
        ui.add_space(12.0);

        let selected = self.prefs.version.clone();
        let selected_loader = active_loader(&self.prefs);
        let mut refresh = false;
        let mut play_now = false;
        let busy = self.launching || self.game_running;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    section_label(ui, "SELECTED VERSION");
                    ui.label(RichText::new(&selected).size(24.0).strong().color(TEXT));
                    ui.label(
                        RichText::new(format!(
                            "Java {} or newer · {}",
                            minecraft::required_java_for(&selected),
                            loader_label(selected_loader)
                        ))
                        .size(12.5)
                        .color(MUTED),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, "Refresh list") {
                        refresh = true;
                    }
                    if primary_button_enabled(ui, "Play this version", !busy) {
                        play_now = true;
                    }
                });
            });
        });
        ui.add_space(12.0);

        if self.versions_loading && self.versions.is_empty() {
            loading(ui, "Loading the Minecraft version list from Mojang...");
        } else if let Some(error) = self.versions_error.clone() {
            card(ui, |ui| {
                ui.label(
                    RichText::new("Could not load the version list")
                        .strong()
                        .color(RED),
                );
                ui.label(RichText::new(error).size(13.0).color(MUTED));
                ui.add_space(6.0);
                if secondary_button(ui, "Try again") {
                    refresh = true;
                }
            });
        } else {
            let list = filter_versions(&self.versions, self.version_filter, &self.version_search);
            if list.is_empty() {
                card(ui, |ui| {
                    ui.label(RichText::new("No versions match your search.").color(MUTED));
                });
            } else {
                let spacing = 12.0;
                let cell_width = ((ui.available_width() - spacing) / 2.0).max(180.0);
                let mut chosen: Option<String> = None;
                egui::Grid::new("versions_grid")
                    .num_columns(2)
                    .spacing([spacing, 10.0])
                    .show(ui, |ui| {
                        for (index, version) in list.iter().enumerate() {
                            let is_selected = version.id == self.prefs.version;
                            if version_card(ui, version, is_selected, cell_width) {
                                chosen = Some(version.id.clone());
                            }
                            if index % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                if let Some(id) = chosen {
                    self.prefs.version = id;
                    self.prefs.instance_id.clear();
                }
            }
        }

        if refresh {
            self.fetch_versions(ctx);
        }
        if play_now {
            self.tab = Tab::Home;
            self.launch_game(ctx);
        }
    }

    // -----------------------------------------------------------------------
    // Cosmetics page
    // -----------------------------------------------------------------------

    fn cosmetics_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(
            ui,
            "Cosmetics",
            "Cosmetics you own. Equip or buy more in the web panel.",
        );

        if self.account.is_none() {
            if empty_state(
                ui,
                "No account linked",
                "Link your Noir account to load your cosmetics.",
                "Go to Settings",
            ) {
                self.tab = Tab::Settings;
            }
            return;
        }

        if let Some(error) = self.cosmetics_error.clone() {
            let mut retry = false;
            card(ui, |ui| {
                ui.label(RichText::new("Could not load cosmetics").strong().color(RED));
                ui.label(RichText::new(error).size(13.0).color(MUTED));
                ui.add_space(6.0);
                if secondary_button(ui, "Try again") {
                    retry = true;
                }
            });
            if retry {
                self.fetch_cosmetics(ctx);
            }
            return;
        }

        if self.cosmetics_loading && self.cosmetics.is_none() {
            loading(ui, "Loading your cosmetics...");
            return;
        }

        let mut refresh = false;
        let mut open_panel = false;

        if let Some(data) = &self.cosmetics {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        section_label(ui, "EQUIPPED");
                        let equipped = data
                            .equipped
                            .as_deref()
                            .and_then(|id| data.cosmetics.iter().find(|item| item.id == id))
                            .map(|item| item.name.clone())
                            .unwrap_or_else(|| "Nothing equipped".to_owned());
                        ui.label(RichText::new(equipped).size(18.0).strong().color(TEXT));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_button(ui, "Refresh") {
                            refresh = true;
                        }
                        if secondary_button(ui, "Open web panel") {
                            open_panel = true;
                        }
                    });
                });
            });
            ui.add_space(14.0);

            if data.cosmetics.is_empty() {
                if empty_state(
                    ui,
                    "No cosmetics yet",
                    "Buy your first cosmetic in the web panel, then press Refresh.",
                    "Open web panel",
                ) {
                    open_panel = true;
                }
            } else {
                let spacing = 14.0;
                let inner_width = ((ui.available_width() - spacing) / 2.0 - 32.0).max(170.0);
                egui::Grid::new("cosmetics_grid")
                    .num_columns(2)
                    .spacing([spacing, spacing])
                    .show(ui, |ui| {
                        for (index, item) in data.cosmetics.iter().enumerate() {
                            cosmetic_cell(
                                ui,
                                item,
                                data.equipped.as_deref() == Some(item.id.as_str()),
                                inner_width,
                            );
                            if index % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
            }
        }

        if refresh {
            self.fetch_cosmetics(ctx);
        }
        if open_panel {
            api::open_browser(&api_base(&self.prefs, self.account.as_ref()));
        }
    }

    // -----------------------------------------------------------------------
    // Servers page
    // -----------------------------------------------------------------------

    fn servers_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(
            ui,
            "Servers",
            "Hosted servers on your Noir account, or a Minecraft server that runs on this PC.",
        );

        ui.horizontal(|ui| {
            if chip_button(ui, "Noir hosted", self.servers_view == ServersView::Hosted) {
                self.servers_view = ServersView::Hosted;
            }
            ui.add_space(2.0);
            if chip_button(ui, "This PC (local)", self.servers_view == ServersView::Local) {
                self.servers_view = ServersView::Local;
                self.local_servers = server::list_local_servers();
            }
        });
        ui.add_space(14.0);

        if self.servers_view == ServersView::Local {
            self.local_servers_page(ui, ctx);
            return;
        }

        if self.account.is_none() {
            if empty_state(
                ui,
                "No account linked",
                "Link your Noir account to see your servers.",
                "Go to Settings",
            ) {
                self.tab = Tab::Settings;
            }
            return;
        }

        if let Some(error) = self.servers_error.clone() {
            let mut retry = false;
            card(ui, |ui| {
                ui.label(RichText::new("Could not load servers").strong().color(RED));
                ui.label(RichText::new(error).size(13.0).color(MUTED));
                ui.add_space(6.0);
                if secondary_button(ui, "Try again") {
                    retry = true;
                }
            });
            if retry {
                self.fetch_servers(ctx);
            }
            return;
        }

        if !self.servers_loaded && self.servers_loading {
            loading(ui, "Loading your servers...");
            return;
        }

        let mut refresh = false;
        let mut open_panel = false;
        let mut join: Option<String> = None;
        let busy = self.launching || self.game_running;
        let loading_now = self.servers_loading;

        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    section_label(ui, "HOSTED SERVERS");
                    ui.label(
                        RichText::new(format!("{} server(s)", self.servers.len()))
                            .size(17.0)
                            .strong()
                            .color(TEXT),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if loading_now {
                        ui.add(egui::Spinner::new().size(14.0));
                    } else if secondary_button(ui, "Refresh") {
                        refresh = true;
                    }
                    if secondary_button(ui, "Open web panel") {
                        open_panel = true;
                    }
                });
            });
        });
        ui.add_space(14.0);

        if self.servers.is_empty() {
            if empty_state(
                ui,
                "No servers yet",
                "Create a Minecraft server in the web panel. It appears here when it is ready.",
                "Open web panel",
            ) {
                open_panel = true;
            }
        } else {
            for server in &self.servers {
                server_card(ui, server, &mut join, busy);
                ui.add_space(10.0);
            }
        }

        if refresh {
            self.fetch_servers(ctx);
        }
        if open_panel {
            api::open_browser(&api_base(&self.prefs, self.account.as_ref()));
        }
        if let Some(address) = join {
            self.join_server(&address, ctx);
        }
    }

    // -----------------------------------------------------------------------
    // Mods page
    // -----------------------------------------------------------------------

    fn sync_installed_mods(&mut self) {
        let dir = self.active_game_dir();
        match mods::installed_mods(&dir) {
            Ok(list) => {
                self.mods_installed = list;
                self.mods_installed_error = None;
            }
            Err(error) => self.mods_installed_error = Some(err_text(error)),
        }
    }

    fn mods_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(
            ui,
            "Mods",
            "Manage the mods installed in this Minecraft version and save mod profiles. To add new mods, open the Add Mods page.",
        );
        self.sync_installed_mods();

        let mut open_add = false;
        ui.horizontal(|ui| {
            if primary_button(ui, "Add Mods") {
                open_add = true;
            }
            ui.add_space(2.0);
            let installed_label = format!("Installed ({})", self.mods_installed.len());
            if chip_button(ui, &installed_label, self.mods_tab == ModsTab::Installed) {
                self.mods_tab = ModsTab::Installed;
            }
            ui.add_space(2.0);
            if chip_button(ui, "Profiles", self.mods_tab == ModsTab::Profiles) {
                self.mods_tab = ModsTab::Profiles;
            }
        });
        if open_add {
            self.tab = Tab::AddMods;
            return;
        }
        ui.add_space(12.0);
        self.mod_notice(ui);

        match self.mods_tab {
            ModsTab::Installed => self.mods_installed_tab(ui, ctx),
            ModsTab::Profiles => self.mods_profiles_tab(ui, ctx),
        }
    }

    fn mod_notice(&mut self, ui: &mut egui::Ui) {
        if let Some((message, is_error)) = self.mod_message.clone() {
            card(ui, |ui| {
                ui.label(
                    RichText::new(message)
                        .size(13.0)
                        .color(if is_error { RED } else { GREEN }),
                );
            });
            ui.add_space(10.0);
        }
        if let Some(busy) = self.mod_installing.clone() {
            loading(ui, &format!("Working on {busy}..."));
            ui.add_space(10.0);
        }
    }

    // -----------------------------------------------------------------------
    // Instances and modpacks page
    // -----------------------------------------------------------------------

    fn check_instance_folder(&mut self) {
        self.instance_folder_plan = None;
        self.instance_folder_error = None;
        let raw = self.instance_folder_input.trim().to_owned();
        if raw.is_empty() {
            self.instance_folder_error = Some("Choose an instance folder first.".to_owned());
            return;
        }
        match instances::detect_folder(&PathBuf::from(&raw)) {
            Ok(plan) => {
                self.instance_name_edit = plan.name.clone();
                self.instance_version_edit = plan.mc_version.clone().unwrap_or_default();
                self.instance_loader_edit = plan.loader.unwrap_or(Loader::Vanilla);
                self.instance_loader_version_edit = plan.loader_version.clone().unwrap_or_default();
                self.instance_loader_required = plan.loader.is_none() && plan.mod_count > 0;
                self.instance_selection = ImportSelection::default();
                if self.instance_loader_required {
                    self.instance_folder_error = Some(format!(
                        "No mod loader was detected, but this folder has {} mod(s). Choose the loader for them (Fabric, Quilt, Forge, or NeoForge), or turn off Mods.",
                        plan.mod_count
                    ));
                } else if !plan.has_folder_files() {
                    self.instance_folder_error = Some(format!(
                        "No Minecraft files were found in {}. Choose the .minecraft folder or the instance folder that holds mods, config, saves, or options.txt.",
                        plan.root.display()
                    ));
                }
                self.instance_folder_plan = Some(plan);
            }
            Err(error) => {
                self.instance_loader_required = false;
                self.instance_folder_error = Some(err_text(error));
            }
        }
    }

    /// Pick a loader for a folder import; a version detected for another loader is cleared.
    fn pick_instance_loader(&mut self, option: Loader) {
        if self.instance_loader_edit == option {
            return;
        }
        self.instance_loader_edit = option;
        self.instance_loader_version_edit.clear();
        // Mods with no detected loader still need a real loader. Picking Vanilla again
        // restores that rule, so the import button stays off while Mods is checked.
        let mods_need_loader = self
            .instance_folder_plan
            .as_ref()
            .is_some_and(|plan| plan.loader.is_none() && plan.mod_count > 0);
        self.instance_loader_required = mods_need_loader && option == Loader::Vanilla;
        let error_about_loader = self
            .instance_folder_error
            .as_deref()
            .is_some_and(|message| message.starts_with("No mod loader was detected"));
        if self.instance_loader_required {
            if !error_about_loader {
                if let Some(plan) = &self.instance_folder_plan {
                    self.instance_folder_error = Some(format!(
                        "No mod loader was detected, but this folder has {} mod(s). Choose the loader for them (Fabric, Quilt, Forge, or NeoForge), or turn off Mods.",
                        plan.mod_count
                    ));
                }
            }
        } else if error_about_loader {
            self.instance_folder_error = None;
        }
    }

    fn check_modpack(&mut self) {
        self.modpack_plan = None;
        self.modpack_error = None;
        let raw = self.modpack_input.trim().to_owned();
        if raw.is_empty() {
            self.modpack_error = Some("Choose a modpack file (.mrpack or .zip) first.".to_owned());
            return;
        }
        match instances::detect_archive(&PathBuf::from(&raw)) {
            Ok(plan) => {
                self.modpack_name_edit = plan.name.clone();
                self.modpack_plan = Some(plan);
            }
            Err(error) => self.modpack_error = Some(err_text(error)),
        }
    }

    fn start_import_folder(&mut self, ctx: &egui::Context) {
        if self.import_rx.is_some() {
            return;
        }
        let Some(plan) = self.instance_folder_plan.clone() else {
            return;
        };
        if self.instance_loader_required && self.instance_selection.mods {
            self.instance_message = Some((
                "No mod loader was detected for this folder. Choose Fabric, Quilt, Forge, or NeoForge, or turn off Mods before import."
                    .to_owned(),
                true,
            ));
            return;
        }
        let options = FolderOptions {
            name: self.instance_name_edit.trim().to_owned(),
            mc_version: self.instance_version_edit.trim().to_owned(),
            loader: self.instance_loader_edit,
            loader_version: Some(self.instance_loader_version_edit.trim().to_owned())
                .filter(|value| !value.is_empty()),
            selection: self.instance_selection.clone(),
        };
        self.instance_message = None;
        self.instance_pending_delete = None;
        self.import_busy = Some(format!("Importing folder {}", plan.source.display()));
        self.import_progress = "Copying files...".to_owned();
        let (tx, rx) = mpsc::channel();
        self.import_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let log_tx = tx.clone();
            let log_repaint = repaint.clone();
            let log = move |line: &str| {
                let _ = log_tx.send(ImportMsg::Log(line.to_owned()));
                log_repaint.request_repaint();
            };
            let result = instances::import_folder(&plan.source, &options, Some(&log)).map_err(err_text);
            let _ = tx.send(ImportMsg::Finished(result));
            repaint.request_repaint();
        });
    }

    fn start_import_modpack(&mut self, ctx: &egui::Context) {
        if self.import_rx.is_some() {
            return;
        }
        let Some(plan) = self.modpack_plan.clone() else {
            return;
        };
        let name = self.modpack_name_edit.trim().to_owned();
        if name.is_empty() {
            self.instance_message = Some(("Enter a name for the imported modpack.".to_owned(), true));
            return;
        }
        if plan.kind == ImportKind::CurseForge && !curseforge::has_key() {
            self.instance_message = Some((
                format!(
                    "CurseForge modpacks need a free CurseForge API key. Add it in Settings first (get one at {}).",
                    curseforge::KEY_URL
                ),
                true,
            ));
            return;
        }
        self.instance_message = None;
        self.instance_pending_delete = None;
        self.import_busy = Some(format!("Importing modpack {}", plan.source.display()));
        self.import_progress = "Opening modpack...".to_owned();
        let (tx, rx) = mpsc::channel();
        self.import_rx = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let log_tx = tx.clone();
            let log_repaint = repaint.clone();
            let log = move |line: &str| {
                let _ = log_tx.send(ImportMsg::Log(line.to_owned()));
                log_repaint.request_repaint();
            };
            let result = (|| -> Result<ImportedInstance, String> {
                let client =
                    config::build_http_client(Duration::from_secs(180)).map_err(err_text)?;
                instances::import_archive(&client, &plan.source, Some(name.as_str()), Some(&log))
                    .map_err(err_text)
            })();
            let _ = tx.send(ImportMsg::Finished(result));
            repaint.request_repaint();
        });
    }

    fn instances_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(
            ui,
            "Instances & modpacks",
            "Import an existing Minecraft instance folder or a modpack file. Imported instances keep their own Minecraft version, loader, mods, configs, and saves, and the source folder is not changed.",
        );

        let mut open_settings = false;
        if let Some((message, is_error)) = self.instance_message.clone() {
            card(ui, |ui| {
                ui.label(
                    RichText::new(message)
                        .size(13.0)
                        .color(if is_error { RED } else { GREEN }),
                );
                if is_error {
                    ui.label(
                        RichText::new("Check the path, the Minecraft version and loader, and your internet connection or CurseForge key, then try again.")
                            .size(12.0)
                            .color(MUTED),
                    );
                }
            });
            ui.add_space(12.0);
        }
        if let Some(busy) = self.import_busy.clone() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.0));
                    ui.label(RichText::new(busy).size(13.5).strong().color(TEXT));
                });
                if !self.import_progress.is_empty() {
                    ui.label(RichText::new(&self.import_progress).size(12.0).color(MUTED));
                }
            });
            ui.add_space(12.0);
        }

        // Folder import card.
        let mut choose_folder = false;
        let mut check_folder = false;
        let mut import_folder_now = false;
        let folder_plan = self.instance_folder_plan.clone();
        card(ui, |ui| {
            section_label(ui, "ADD A MINECRAFT INSTANCE");
            ui.label(
                RichText::new("Choose a .minecraft folder or a launcher instance folder (Prism, MultiMC, CurseForge, Modrinth, or another launcher). The launcher reads mods, config, saves, options, and launcher metadata to find the Minecraft version and loader.")
                    .size(12.5)
                    .color(MUTED),
            );
            ui.add_space(6.0);
            let mut plan_valid = folder_plan.is_some();
            ui.horizontal(|ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.instance_folder_input)
                        .hint_text("Path to the Minecraft instance folder")
                        .desired_width(380.0),
                );
                if response.changed() {
                    self.instance_folder_plan = None;
                    self.instance_folder_error = None;
                    self.instance_loader_required = false;
                    plan_valid = false;
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    check_folder = true;
                }
                if secondary_button(ui, "Choose folder") {
                    choose_folder = true;
                }
                if secondary_button(ui, "Check folder") {
                    check_folder = true;
                }
            });
            if let Some(error) = &self.instance_folder_error {
                ui.add_space(4.0);
                ui.label(RichText::new(error).size(12.5).color(RED));
            }
            if plan_valid {
                if let Some(plan) = &folder_plan {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("Found Minecraft files in {}", plan.root.display()))
                            .size(12.0)
                            .color(CYAN),
                    );
                    for note in &plan.notes {
                        ui.label(RichText::new(format!("- {note}")).size(11.5).color(MUTED));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Name").color(MUTED).size(13.0));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.instance_name_edit)
                                .hint_text("Instance name")
                                .desired_width(220.0),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Minecraft version").color(MUTED).size(13.0));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.instance_version_edit)
                                .hint_text("1.20.1")
                                .desired_width(100.0),
                        );
                        ui.add_space(6.0);
                        ui.label(RichText::new("Loader").color(MUTED).size(13.0));
                        let current = self.instance_loader_edit;
                        egui::ComboBox::from_id_salt("import_loader")
                            .selected_text(current.short())
                            .width(110.0)
                            .show_ui(ui, |ui| {
                                for option in Loader::ALL {
                                    if ui
                                        .selectable_label(current == option, option.label())
                                        .clicked()
                                    {
                                        self.pick_instance_loader(option);
                                    }
                                }
                            });
                        if current != Loader::Vanilla {
                            ui.label(RichText::new("Loader version").color(MUTED).size(13.0));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.instance_loader_version_edit)
                                    .hint_text("newest if empty")
                                    .desired_width(120.0),
                            );
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new("Files to import").size(12.0).strong().color(TEXT));
                    if plan.has_folder_files() {
                        ui.horizontal_wrapped(|ui| {
                            if plan.mod_count > 0 {
                                ui.checkbox(
                                    &mut self.instance_selection.mods,
                                    format!("Mods ({})", plan.mod_count),
                                );
                            }
                            if plan.config_files > 0 {
                                ui.checkbox(
                                    &mut self.instance_selection.config,
                                    format!("Configs ({})", plan.config_files),
                                );
                            }
                            if plan.saves > 0 {
                                ui.checkbox(
                                    &mut self.instance_selection.saves,
                                    format!("Worlds ({})", plan.saves),
                                );
                            }
                            if plan.resource_packs > 0 {
                                ui.checkbox(
                                    &mut self.instance_selection.resource_packs,
                                    format!("Resource packs ({})", plan.resource_packs),
                                );
                            }
                            if plan.shader_packs > 0 {
                                ui.checkbox(
                                    &mut self.instance_selection.shader_packs,
                                    format!("Shader packs ({})", plan.shader_packs),
                                );
                            }
                            if plan.script_files > 0 {
                                ui.checkbox(
                                    &mut self.instance_selection.scripts,
                                    format!("Scripts & custom configs ({})", plan.script_files),
                                );
                            }
                            if plan.has_options {
                                ui.checkbox(&mut self.instance_selection.options, "Options & key binds");
                            }
                            if plan.has_servers {
                                ui.checkbox(&mut self.instance_selection.servers, "Server list");
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new("No mods, configs, saves, options, or other importable files were found.")
                                .size(12.0)
                                .color(AMBER),
                        );
                    }
                    ui.label(
                        RichText::new("Libraries, game files, logs, crash reports, and screenshots are not copied. Imported files are copied into a new folder; the source stays as it is.")
                            .size(11.5)
                            .color(MUTED),
                    );
                    ui.add_space(4.0);
                    let can_import = plan.has_folder_files()
                        && !self.instance_name_edit.trim().is_empty()
                        && !self.instance_version_edit.trim().is_empty()
                        && self.instance_selection.any()
                        && !(self.instance_loader_required && self.instance_selection.mods)
                        && self.import_rx.is_none();
                    if primary_button_enabled(ui, "Import instance", can_import) {
                        import_folder_now = true;
                    }
                }
            }
        });
        ui.add_space(12.0);

        // Modpack import card.
        let mut choose_file = false;
        let mut check_file = false;
        let mut import_modpack_now = false;
        let modpack_plan = self.modpack_plan.clone();
        card(ui, |ui| {
            section_label(ui, "ADD A MODPACK FILE");
            ui.label(
                RichText::new("Choose a Modrinth modpack (.mrpack) or a CurseForge modpack zip. Modrinth files download from their official links and pass SHA-512 or SHA-1 checks. CurseForge zips need a free API key.")
                    .size(12.5)
                    .color(MUTED),
            );
            ui.add_space(6.0);
            let mut plan_valid = modpack_plan.is_some();
            ui.horizontal(|ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.modpack_input)
                        .hint_text("Path to a .mrpack or CurseForge .zip file")
                        .desired_width(380.0),
                );
                if response.changed() {
                    self.modpack_plan = None;
                    self.modpack_error = None;
                    plan_valid = false;
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    check_file = true;
                }
                if secondary_button(ui, "Choose file") {
                    choose_file = true;
                }
                if secondary_button(ui, "Check file") {
                    check_file = true;
                }
            });
            if let Some(error) = &self.modpack_error {
                ui.add_space(4.0);
                ui.label(RichText::new(error).size(12.5).color(RED));
            }
            if plan_valid {
                if let Some(plan) = &modpack_plan {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("{}: {}", plan.kind.label(), plan.name))
                                .size(14.0)
                                .strong()
                                .color(TEXT),
                        );
                        if let Some(version) = &plan.pack_version {
                            pill(ui, version, ACCENT_HOVER);
                        }
                    });
                    ui.label(
                        RichText::new(format!(
                            "Minecraft {} · {} · {} file(s) to download · {} override file(s)",
                            plan.mc_version.clone().unwrap_or_else(|| "unknown".to_owned()),
                            match (plan.loader.unwrap_or(Loader::Vanilla), plan.loader_version.as_deref()) {
                                (Loader::Vanilla, _) => "Vanilla".to_owned(),
                                (loader, Some(version)) => format!("{} {version}", loader.short()),
                                (loader, None) => loader.short().to_owned(),
                            },
                            plan.pack_files,
                            plan.override_files
                        ))
                        .size(12.5)
                        .color(MUTED),
                    );
                    for note in &plan.notes {
                        ui.label(RichText::new(format!("- {note}")).size(11.5).color(MUTED));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Name").color(MUTED).size(13.0));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.modpack_name_edit)
                                .hint_text("Modpack instance name")
                                .desired_width(240.0),
                        );
                    });
                    let needs_key = plan.kind == ImportKind::CurseForge && !curseforge::has_key();
                    if needs_key {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "A free CurseForge API key is needed to download this pack. Get one at {} and save it in Settings.",
                                curseforge::KEY_URL
                            ))
                            .size(12.0)
                            .color(AMBER),
                        );
                        if secondary_button(ui, "Open Settings") {
                            open_settings = true;
                        }
                    }
                    ui.add_space(4.0);
                    let has_content = plan.pack_files + plan.override_files > 0;
                    let can_import = has_content
                        && !self.modpack_name_edit.trim().is_empty()
                        && self.import_rx.is_none()
                        && !needs_key;
                    if primary_button_enabled(ui, "Import modpack", can_import) {
                        import_modpack_now = true;
                    }
                    if !has_content {
                        ui.label(
                            RichText::new("This modpack has no files to download and no overrides.")
                                .size(12.0)
                                .color(AMBER),
                        );
                    }
                }
            }
        });
        ui.add_space(12.0);

        // Imported instance list.
        let mut refresh_instances = false;
        let mut use_default = false;
        let mut select_action: Option<String> = None;
        let mut mods_action: Option<String> = None;
        let mut open_dir_action: Option<String> = None;
        let mut request_delete: Option<String> = None;
        let mut cancel_delete = false;
        let has_imported = !self.imported_instances.is_empty();
        let selected_id = self.prefs.instance_id.clone();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section_label(ui, "IMPORTED INSTANCES");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, "Refresh") {
                        refresh_instances = true;
                    }
                    if !selected_id.is_empty() && secondary_button(ui, "Use normal version") {
                        use_default = true;
                    }
                });
            });
            if !has_imported {
                ui.label(
                    RichText::new("No imported instances yet. Choose a Minecraft instance folder or a modpack file above.")
                        .size(13.0)
                        .color(MUTED),
                );
            } else {
                ui.label(
                    RichText::new("Select an imported instance to play it, manage its mods, open its folder, or delete its copied files (the source folder stays).")
                        .size(12.0)
                        .color(MUTED),
                );
            }
        });
        for instance in self.imported_instances.clone() {
            let active = selected_id == instance.id;
            let pending = self.instance_pending_delete.as_deref() == Some(instance.id.as_str());
            let mod_count = instance.mod_count();
            let meta_line = format!(
                "Minecraft {} · {} · {} mod(s) · {}",
                instance.meta.mc_version,
                instance.loader_display(),
                mod_count,
                instance.meta.source
            );
            let pack_line = instance.meta.pack_version.as_ref().map(|version| format!("Pack version {version}"));
            let imported_line = if instance.meta.imported.is_empty() {
                None
            } else {
                Some(format!("Imported: {}", instance.meta.imported.join(", ")))
            };
            let id = instance.id.clone();
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&instance.meta.name)
                                    .size(15.5)
                                    .strong()
                                    .color(TEXT),
                            );
                            if active {
                                pill(ui, "SELECTED", GREEN);
                            }
                            pill(ui, instance.meta.loader.short(), ACCENT_HOVER);
                        });
                        ui.label(RichText::new(meta_line).size(12.5).color(MUTED));
                        if let Some(line) = &pack_line {
                            ui.label(RichText::new(line).size(11.5).color(MUTED));
                        }
                        if let Some(line) = &imported_line {
                            ui.label(RichText::new(line).size(11.5).color(MUTED));
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(instance.dir.display().to_string())
                                    .monospace()
                                    .size(11.5)
                                    .color(MUTED),
                            )
                            .truncate(),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pending {
                            if small_button(ui, "Confirm delete") {
                                request_delete = Some(id.clone());
                            }
                            if small_button(ui, "Cancel") {
                                cancel_delete = true;
                            }
                        } else {
                            if small_button(ui, "Delete") {
                                request_delete = Some(id.clone());
                            }
                            if small_button(ui, "Open folder") {
                                open_dir_action = Some(id.clone());
                            }
                            if small_button(ui, "Mods") {
                                mods_action = Some(id.clone());
                            }
                            if active {
                                primary_button_enabled(ui, "Selected", false);
                            } else if primary_button(ui, "Use") {
                                select_action = Some(id.clone());
                            }
                        }
                    });
                });
            });
        }

        if refresh_instances {
            self.imported_instances = instances::load_imported_instances();
        }
        if use_default {
            self.prefs.instance_id.clear();
            self.mods_installed.clear();
            self.mods_installed_error = None;
            self.instance_message = Some((
                "Using the normal per-version instance. Choose an imported instance to switch back.".to_owned(),
                false,
            ));
        }
        if cancel_delete {
            self.instance_pending_delete = None;
        }
        if let Some(id) = request_delete {
            if self.instance_pending_delete.as_deref() == Some(id.as_str()) {
                let is_active = self.prefs.instance_id == id;
                if is_active && (self.launching || self.game_running) {
                    self.instance_message = Some((
                        "Close Minecraft before you delete the active imported instance.".to_owned(),
                        true,
                    ));
                    self.instance_pending_delete = None;
                } else {
                    match instances::delete_imported_instance(&id) {
                        Ok(()) => {
                            if is_active {
                                self.prefs.instance_id.clear();
                                self.mods_installed.clear();
                                self.mods_installed_error = None;
                            }
                            self.imported_instances = instances::load_imported_instances();
                            self.instance_pending_delete = None;
                            self.instance_message = Some((
                                format!("Deleted imported instance `{id}` and its copied files."),
                                false,
                            ));
                        }
                        Err(error) => {
                            self.instance_message = Some((err_text(error), true));
                            self.instance_pending_delete = None;
                        }
                    }
                }
            } else {
                self.instance_pending_delete = Some(id);
            }
        }

        let by_id = |instances: &[ImportedInstance], id: &str| -> Option<ImportedInstance> {
            instances.iter().find(|item| item.id == id).cloned()
        };
        if let Some(id) = select_action {
            let label = by_id(&self.imported_instances, &id)
                .map(|instance| instance.meta.name)
                .unwrap_or_else(|| id.clone());
            if self.select_imported(&id) {
                self.instance_message = Some((
                    format!("Selected `{label}`. Press PLAY on Home to start it."),
                    false,
                ));
                self.tab = Tab::Home;
            }
        }
        if let Some(id) = mods_action {
            if self.select_imported(&id) {
                self.mods_tab = ModsTab::Installed;
                self.tab = Tab::Mods;
            }
        }
        if let Some(id) = open_dir_action {
            if let Some(instance) = by_id(&self.imported_instances, &id) {
                open_path(&instance.dir);
            }
        }

        if choose_folder {
            match pick_dialog(PickKind::Folder) {
                Ok(Some(path)) => {
                    self.instance_folder_input = path.display().to_string();
                    self.instance_message = None;
                    self.check_instance_folder();
                }
                Ok(None) => {}
                Err(error) => {
                    self.instance_folder_error = Some(format!(
                        "Could not open the folder picker ({error}). Type the folder path in the box instead."
                    ));
                }
            }
        }
        if check_folder {
            self.instance_message = None;
            self.check_instance_folder();
        }
        if choose_file {
            match pick_dialog(PickKind::File) {
                Ok(Some(path)) => {
                    self.modpack_input = path.display().to_string();
                    self.instance_message = None;
                    self.check_modpack();
                }
                Ok(None) => {}
                Err(error) => {
                    self.modpack_error = Some(format!(
                        "Could not open the file picker ({error}). Type the modpack path in the box instead."
                    ));
                }
            }
        }
        if check_file {
            self.instance_message = None;
            self.check_modpack();
        }
        if import_folder_now {
            self.start_import_folder(ctx);
        }
        if import_modpack_now {
            self.start_import_modpack(ctx);
        }
        if open_settings {
            self.tab = Tab::Settings;
        }
    }

    fn add_mods_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let loader = active_loader(&self.prefs);
        heading(
            ui,
            "Add Mods",
            &format!(
                "Choose a mod site and a category. Shows {} mods for Minecraft {}. Mods install into the instance of your selected version.",
                loader.short(),
                self.prefs.version
            ),
        );
        if !loader.supports_mods() {
            card(ui, |ui| {
                ui.label(
                    RichText::new("Choose a mod loader first")
                        .strong()
                        .size(15.0)
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(
                        "Mods need Fabric, Quilt, Forge, or NeoForge. Choose a loader on Home or in Settings, then come back to add mods from Modrinth or CurseForge.",
                    )
                    .size(12.5)
                    .color(MUTED),
                );
            });
            return;
        }
        self.mod_notice(ui);

        let mut do_search = false;
        let mut switched_source = false;
        card(ui, |ui| {
            section_label(ui, "MOD SITE");
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if site_card(
                    ui,
                    "Modrinth",
                    "Open mod library. No account needed.",
                    !self.mod_curseforge,
                ) && self.mod_curseforge
                {
                    self.mod_curseforge = false;
                    switched_source = true;
                }
                ui.add_space(6.0);
                if site_card(
                    ui,
                    "CurseForge",
                    "Needs a free API key. Many Forge mods.",
                    self.mod_curseforge,
                ) && !self.mod_curseforge
                {
                    self.mod_curseforge = true;
                    switched_source = true;
                }
            });
            ui.add_space(8.0);
            section_label(ui, "SEARCH");
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.mod_search)
                        .hint_text(if self.mod_curseforge {
                            "Search CurseForge, for example jei"
                        } else {
                            "Search Modrinth, for example sodium"
                        })
                        .desired_width(240.0),
                );
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    do_search = true;
                }
                let sort_label = mods::MOD_SORTS
                    .iter()
                    .find(|(key, _)| *key == self.mod_sort)
                    .map(|(_, label)| *label)
                    .unwrap_or("Relevance");
                egui::ComboBox::from_id_salt("mod_sort")
                    .selected_text(format!("Sort: {sort_label}"))
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for (key, label) in mods::MOD_SORTS {
                            if ui
                                .selectable_value(&mut self.mod_sort, (*key).to_owned(), *label)
                                .clicked()
                            {
                                do_search = true;
                            }
                        }
                    });
                if primary_button_enabled(ui, "Search", !self.mod_searching && !self.cf_searching) {
                    do_search = true;
                }
            });
        });
        if switched_source {
            self.open_project = None;
            self.cf_open_mod = None;
            do_search = true;
        }
        if do_search {
            if self.mod_curseforge {
                self.start_cf_search(ctx);
            } else {
                self.start_mod_search(ctx);
            }
        }
        ui.add_space(12.0);

        let mut switched_category = false;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(190.0);
                card(ui, |ui| {
                    section_label(ui, "CATEGORIES");
                    ui.add_space(4.0);
                    for category in mods::MOD_CATEGORIES {
                        let label = mods::category_label(category);
                        if category_button(ui, &label, self.mod_category == *category)
                            && self.mod_category != *category
                        {
                            self.mod_category = (*category).to_owned();
                            switched_category = true;
                        }
                        ui.add_space(2.0);
                    }
                });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                if self.mod_curseforge {
                    self.cf_browse_results(ui, ctx);
                } else {
                    self.modrinth_browse_results(ui, ctx);
                }
            });
        });
        if switched_category {
            self.open_project = None;
            self.cf_open_mod = None;
            if self.mod_curseforge {
                self.start_cf_search(ctx);
            } else {
                self.start_mod_search(ctx);
            }
        }
    }

    fn modrinth_browse_results(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.mod_searching && self.mod_results.is_empty() {
            loading(ui, "Searching Modrinth...");
            return;
        }
        if let Some(error) = self.mod_results_error.clone() {
            let mut retry = false;
            card(ui, |ui| {
                ui.label(RichText::new("Could not search Modrinth").strong().color(RED));
                ui.label(RichText::new(error).size(13.0).color(MUTED));
                ui.add_space(6.0);
                if secondary_button(ui, "Try again") {
                    retry = true;
                }
            });
            if retry {
                self.start_mod_search(ctx);
            }
            return;
        }
        if self.mod_results.is_empty() {
            card(ui, |ui| {
                ui.label(
                    RichText::new("No mods found. Change the search words, category, or sort.")
                        .size(13.0)
                        .color(MUTED),
                );
            });
            return;
        }

        let mut open_project: Option<String> = None;
        let mut install_latest: Option<(String, String)> = None;
        let mut install_version: Option<(String, String, String, ProjectVersion)> = None;
        let mut open_modrinth: Option<String> = None;
        let busy_install = self.mod_install_rx.is_some();
        let installing = self.mod_installing.clone();
        for hit in &self.mod_results {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&hit.title).size(17.0).strong().color(TEXT));
                        ui.label(
                            RichText::new(format!(
                                "{} · {} · {} downloads",
                                hit.slug,
                                hit.author,
                                format_count(hit.downloads)
                            ))
                            .size(12.0)
                            .color(MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small_button(ui, "Modrinth page") {
                            open_modrinth = Some(hit.slug.clone());
                        }
                        if primary_button_enabled(ui, "Install latest", !busy_install) {
                            install_latest = Some((hit.slug.clone(), hit.title.clone()));
                        }
                        let label = if self.open_project.as_deref() == Some(hit.project_id.as_str()) {
                            "Hide versions"
                        } else {
                            "Versions"
                        };
                        if secondary_button(ui, label) {
                            open_project = Some(hit.project_id.clone());
                        }
                    });
                });
                ui.add_space(4.0);
                ui.label(RichText::new(truncate(&hit.description, 190)).size(12.5).color(TEXT));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for category in hit.categories.iter().take(5) {
                        pill(ui, &category.to_uppercase(), ACCENT_HOVER);
                    }
                    if let Some(latest) = hit.versions.first() {
                        ui.label(
                            RichText::new(format!("Newest game version: {latest}"))
                                .size(11.5)
                                .color(MUTED),
                        );
                    }
                });
                if self.open_project.as_deref() == Some(hit.project_id.as_str()) {
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(INPUT_BG)
                        .corner_radius(12)
                        .stroke(Stroke::new(1.0_f32, BORDER))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if self.mod_versions_loading {
                                ui.horizontal(|ui| {
                                    ui.add(egui::Spinner::new().size(14.0));
                                    ui.label(
                                        RichText::new("Loading versions for your Minecraft version...")
                                            .size(12.5)
                                            .color(MUTED),
                                    );
                                });
                            } else if let Some(error) = self.mod_versions_error.clone() {
                                ui.label(RichText::new(error).size(12.5).color(RED));
                            } else if self.mod_versions.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "No {} build is available for Minecraft {} yet.",
                                        active_loader(&self.prefs).short(),
                                        self.prefs.version
                                    ))
                                    .size(12.5)
                                    .color(MUTED),
                                );
                            } else {
                                for version in &self.mod_versions {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}  {}",
                                                    version.version_number, version.name
                                                ))
                                                .size(13.0)
                                                .strong()
                                                .color(TEXT),
                                            );
                                            let date = version
                                                .date_published
                                                .get(..10)
                                                .unwrap_or(&version.date_published);
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} · {} · {} · {}",
                                                    if version.version_type.is_empty() {
                                                        "release"
                                                    } else {
                                                        version.version_type.as_str()
                                                    },
                                                    format_count(version.downloads),
                                                    date,
                                                    version
                                                        .game_versions
                                                        .iter()
                                                        .take(3)
                                                        .cloned()
                                                        .collect::<Vec<_>>()
                                                        .join(", ")
                                                ))
                                                .size(11.5)
                                                .color(MUTED),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let this_one = installing.as_deref()
                                                == Some(
                                                    format!(
                                                        "{} {}",
                                                        hit.title, version.version_number
                                                    )
                                                    .as_str(),
                                                );
                                            let label = if this_one { "Installing..." } else { "Install" };
                                            if primary_button_enabled(ui, label, !busy_install) {
                                                install_version = Some((
                                                    hit.project_id.clone(),
                                                    hit.slug.clone(),
                                                    hit.title.clone(),
                                                    version.clone(),
                                                ));
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                }
                            }
                        });
                }
            });
            ui.add_space(10.0);
        }
        if let Some(url) = open_modrinth {
            api::open_browser(&format!("https://modrinth.com/mod/{url}"));
        }
        if let Some(project) = open_project {
            self.open_mod_project(ctx, &project);
        }
        if let Some((slug, title)) = install_latest {
            self.install_latest_mod(ctx, slug, title);
        }
        if let Some((project_id, slug, title, version)) = install_version {
            self.install_mod(ctx, project_id, slug, title, version);
        }
    }

    fn cf_browse_results(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.cf_searching && self.cf_results.is_empty() {
            loading(ui, "Searching CurseForge...");
            return;
        }
        if let Some(error) = self.cf_results_error.clone() {
            let mut retry = false;
            let mut open_key_page = false;
            card(ui, |ui| {
                ui.label(
                    RichText::new("Could not search CurseForge")
                        .strong()
                        .color(RED),
                );
                ui.label(RichText::new(error).size(13.0).color(MUTED));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, "Try again") {
                        retry = true;
                    }
                    if small_button(ui, "Get API key") {
                        open_key_page = true;
                    }
                });
            });
            if retry {
                self.start_cf_search(ctx);
            }
            if open_key_page {
                api::open_browser(curseforge::KEY_URL);
            }
            return;
        }
        if !self.cf_searched && !self.cf_searching {
            card(ui, |ui| {
                ui.label(
                    RichText::new("Press Search to browse CurseForge mods.")
                        .size(13.0)
                        .color(MUTED),
                );
            });
            return;
        }
        if self.cf_results.is_empty() {
            card(ui, |ui| {
                ui.label(
                    RichText::new(
                        "No CurseForge mods found. Change the search words, sort, loader, or Minecraft version.",
                    )
                    .size(13.0)
                    .color(MUTED),
                );
            });
            return;
        }

        let mut open_mod: Option<u32> = None;
        let mut install_latest: Option<CfMod> = None;
        let mut install_file: Option<(CfMod, CfFile)> = None;
        let mut open_page: Option<String> = None;
        let busy = self.mod_install_rx.is_some();
        let installing = self.mod_installing.clone();
        for hit in self.cf_results.clone() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&hit.name).size(17.0).strong().color(TEXT));
                        let slug = if hit.slug.trim().is_empty() {
                            format!("cf-{}", hit.id)
                        } else {
                            hit.slug.clone()
                        };
                        let author = hit.author_names();
                        let meta = if author.is_empty() {
                            format!("{} · {} downloads", slug, format_count(hit.download_count))
                        } else {
                            format!(
                                "{} · {} · {} downloads",
                                slug,
                                author,
                                format_count(hit.download_count)
                            )
                        };
                        ui.label(RichText::new(meta).size(12.0).color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small_button(ui, "CurseForge page") {
                            open_page = Some(format!(
                                "https://www.curseforge.com/minecraft/mc-mods/{}",
                                hit.slug
                            ));
                        }
                        if primary_button_enabled(ui, "Install latest", !busy) {
                            install_latest = Some(hit.clone());
                        }
                        let label = if self.cf_open_mod == Some(hit.id) {
                            "Hide files"
                        } else {
                            "Files"
                        };
                        if secondary_button(ui, label) {
                            open_mod = Some(hit.id);
                        }
                    });
                });
                ui.add_space(4.0);
                ui.label(RichText::new(truncate(&hit.summary, 190)).size(12.5).color(TEXT));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for category in hit.categories.iter().take(5) {
                        let name = category.name.trim();
                        if !name.is_empty() {
                            pill(ui, &name.to_uppercase(), ACCENT_HOVER);
                        }
                    }
                });
                if self.cf_open_mod == Some(hit.id) {
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(INPUT_BG)
                        .corner_radius(12)
                        .stroke(Stroke::new(1.0_f32, BORDER))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if self.cf_files_loading {
                                ui.horizontal(|ui| {
                                    ui.add(egui::Spinner::new().size(14.0));
                                    ui.label(
                                        RichText::new("Loading CurseForge files for your loader and version...")
                                            .size(12.5)
                                            .color(MUTED),
                                    );
                                });
                            } else if let Some(error) = self.cf_files_error.clone() {
                                ui.label(RichText::new(error).size(12.5).color(RED));
                            } else if self.cf_files.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "No CurseForge files match this loader and Minecraft version.",
                                    )
                                    .size(12.5)
                                    .color(MUTED),
                                );
                            } else {
                                for file in self.cf_files.clone() {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            let title = if file.display_name.trim().is_empty() {
                                                file.file_name.clone()
                                            } else {
                                                file.display_name.clone()
                                            };
                                            ui.label(
                                                RichText::new(format!("{}  {}", title, file.file_name))
                                                    .size(13.0)
                                                    .strong()
                                                    .color(TEXT),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} · {} downloads · {} KB · {}",
                                                    file.release_label(),
                                                    format_count(file.download_count),
                                                    file.file_length / 1024,
                                                    file.game_versions
                                                        .iter()
                                                        .take(3)
                                                        .cloned()
                                                        .collect::<Vec<_>>()
                                                        .join(", ")
                                                ))
                                                .size(11.5)
                                                .color(MUTED),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let this_one = installing.as_deref()
                                                == Some(
                                                    format!(
                                                        "{} {}",
                                                        hit.name, file.display_name
                                                    )
                                                    .as_str(),
                                                );
                                            let label = if this_one {
                                                "Installing..."
                                            } else {
                                                "Install"
                                            };
                                            if primary_button_enabled(ui, label, !busy) {
                                                install_file = Some((hit.clone(), file.clone()));
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                }
                            }
                        });
                }
            });
            ui.add_space(10.0);
        }
        if let Some(url) = open_page {
            api::open_browser(&url);
        }
        if let Some(id) = open_mod {
            self.open_cf_mod(ctx, id);
        }
        if let Some(hit) = install_latest {
            self.install_cf_mod(ctx, hit, None);
        }
        if let Some((hit, file)) = install_file {
            self.install_cf_mod(ctx, hit, Some(file));
        }
    }

    fn mods_installed_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let instance = self.active_game_dir();
        let imported_active = self.selected_imported().is_some();
        let mut toggle: Option<(String, bool)> = None;
        let mut remove: Option<String> = None;
        let mut add_local = false;
        let mut update_all = false;

        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    section_label(ui, "INSTANCE MODS");
                    ui.label(
                        RichText::new(format!(
                            "Minecraft {} · {}",
                            self.prefs.version,
                            instance.display()
                        ))
                        .size(13.0)
                        .strong()
                        .color(TEXT),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, "Update from Modrinth") {
                        update_all = true;
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.mod_local_path)
                        .hint_text("Path to a .jar file, for example C:\\Downloads\\mod.jar")
                        .desired_width(360.0),
                );
                if secondary_button(ui, "Add own mod") {
                    add_local = true;
                }
            });
            ui.label(
                RichText::new(
                    "Enable, disable, add, or remove mods for this Minecraft version. Disabled mods are renamed to .jar.disabled.",
                )
                .size(12.0)
                .color(MUTED),
            );
        });
        ui.add_space(12.0);

        if let Some(error) = self.mods_installed_error.clone() {
            card(ui, |ui| {
                ui.label(RichText::new(error).size(13.0).color(RED));
            });
            return;
        }
        if self.mods_installed.is_empty() {
            let empty_text = if imported_active {
                "No mods in this imported instance yet. Add your own .jar above, or open the Add Mods page to install mods from Modrinth or CurseForge."
            } else {
                "No mods in this instance yet. Press PLAY with Fabric or Quilt to install the automatic mods, or open the Add Mods page to install mods from Modrinth or CurseForge."
            };
            card(ui, |ui| {
                ui.label(RichText::new(empty_text).size(13.0).color(MUTED));
            });
        } else {
            for item in &self.mods_installed {
                let bundled = mods::is_bundled_mod_name(&item.filename);
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&item.title)
                                        .size(14.5)
                                        .strong()
                                        .color(if item.enabled { TEXT } else { MUTED }),
                                );
                                pill(
                                    ui,
                                    if item.enabled { "ENABLED" } else { "DISABLED" },
                                    if item.enabled { GREEN } else { MUTED },
                                );
                                if !item.version_number.is_empty() {
                                    pill(ui, &item.version_number, ACCENT_HOVER);
                                }
                            });
                            ui.label(
                                RichText::new(format!(
                                    "{} · {} KB",
                                    item.filename,
                                    item.size / 1024
                                ))
                                .monospace()
                                .size(11.5)
                                .color(MUTED),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if !bundled && small_button(ui, "Remove") {
                                remove = Some(item.filename.clone());
                            }
                            let label = if item.enabled { "Disable" } else { "Enable" };
                            if small_button(ui, label) {
                                toggle = Some((item.filename.clone(), !item.enabled));
                            }
                        });
                    });
                });
                ui.add_space(8.0);
            }
        }

        if add_local {
            let path = PathBuf::from(self.mod_local_path.trim());
            if path.as_os_str().is_empty() {
                self.mod_message = Some(("Enter the path of a .jar file first.".to_owned(), true));
            } else {
                match mods::add_local_mod(&instance, &path) {
                    Ok(item) => {
                        self.mod_message =
                            Some((format!("Added {} to the instance.", item.filename), false));
                        self.mod_local_path.clear();
                    }
                    Err(error) => self.mod_message = Some((err_text(error), true)),
                }
            }
        }
        if update_all {
            self.update_mods_now(ctx);
        }
        if let Some((filename, enabled)) = toggle {
            match mods::set_mod_enabled(&instance, &filename, enabled) {
                Ok(()) => {
                    self.mod_message = Some((
                        format!(
                            "{} {}.",
                            filename,
                            if enabled { "enabled" } else { "disabled" }
                        ),
                        false,
                    ))
                }
                Err(error) => self.mod_message = Some((err_text(error), true)),
            }
        }
        if let Some(filename) = remove {
            match mods::remove_mod(&instance, &filename) {
                Ok(()) => self.mod_message = Some((format!("Removed {filename}."), false)),
                Err(error) => self.mod_message = Some((err_text(error), true)),
            }
        }
    }

    fn mods_profiles_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let instance = self.active_game_dir();
        let mut save_profile = false;
        let mut import_code = false;
        let mut apply: Option<String> = None;
        let mut delete: Option<String> = None;
        let mut copied: Option<String> = None;

        card(ui, |ui| {
            section_label(ui, "SAVE CURRENT MOD SET AS PROFILE");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.profile_name)
                        .hint_text("Profile name, for example PvP")
                        .desired_width(260.0),
                );
                if primary_button(ui, "Save profile") {
                    save_profile = true;
                }
            });
            ui.label(
                RichText::new(
                    "A profile remembers which mods are turned off in this instance. Apply it later to switch sets in one click.",
                )
                .size(12.0)
                .color(MUTED),
            );
        });
        ui.add_space(12.0);
        card(ui, |ui| {
            section_label(ui, "IMPORT A SHARED PROFILE CODE");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.profile_code_in)
                        .hint_text("noir1:...")
                        .desired_width(360.0),
                );
                if secondary_button(ui, "Import") {
                    import_code = true;
                }
            });
        });
        ui.add_space(12.0);

        if self.profiles.profiles.is_empty() {
            card(ui, |ui| {
                ui.label(
                    RichText::new(
                        "No mod profiles yet. Create one from the mods that are on right now.",
                    )
                    .size(13.0)
                    .color(MUTED),
                );
            });
        } else {
            for profile in &self.profiles.profiles {
                let active = self.profiles.active.as_deref() == Some(profile.name.as_str());
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&profile.name).size(15.5).strong().color(TEXT));
                                if active {
                                    pill(ui, "ACTIVE", GREEN);
                                }
                            });
                            ui.label(
                                RichText::new(format!("{} mod(s) turned off", profile.disabled.len()))
                                    .size(12.0)
                                    .color(MUTED),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if small_button(ui, "Delete") {
                                delete = Some(profile.name.clone());
                            }
                            if small_button(ui, "Copy code") {
                                copied = Some(profile.name.clone());
                            }
                            if primary_button(ui, "Apply") {
                                apply = Some(profile.name.clone());
                            }
                        });
                    });
                });
                ui.add_space(8.0);
            }
        }

        if save_profile {
            let name = self.profile_name.trim().to_owned();
            let disabled: Vec<String> = self
                .mods_installed
                .iter()
                .filter(|item| !item.enabled)
                .map(|item| item.filename.clone())
                .collect();
            match mods::create_profile(&mut self.profiles, &name, disabled) {
                Ok(()) => match mods::save_profiles(&self.profiles) {
                    Ok(()) => {
                        self.mod_message = Some((format!("Saved profile `{name}`."), false));
                        self.profile_name.clear();
                    }
                    Err(error) => self.mod_message = Some((err_text(error), true)),
                },
                Err(error) => self.mod_message = Some((error.to_string(), true)),
            }
        }
        if import_code {
            match mods::import_profile_code(&self.profile_code_in) {
                Ok(profile) => {
                    let disabled = profile.disabled.clone();
                    let name = profile.name.clone();
                    match mods::create_profile(&mut self.profiles, &name, disabled)
                        .and_then(|()| mods::save_profiles(&self.profiles))
                    {
                        Ok(()) => {
                            self.mod_message = Some((format!("Imported profile `{name}`."), false));
                            self.profile_code_in.clear();
                        }
                        Err(error) => self.mod_message = Some((err_text(error), true)),
                    }
                }
                Err(error) => self.mod_message = Some((err_text(error), true)),
            }
        }
        if let Some(name) = apply {
            match mods::apply_profile(&instance, &mut self.profiles, &name) {
                Ok(changed) => {
                    let saved = mods::save_profiles(&self.profiles);
                    self.mod_message = Some((
                        format!("Applied `{name}`: {changed} mod file(s) changed."),
                        saved.is_err(),
                    ));
                }
                Err(error) => self.mod_message = Some((err_text(error), true)),
            }
        }
        if let Some(name) = copied {
            if let Some(profile) = self.profiles.profiles.iter().find(|p| p.name == name) {
                ctx.copy_text(mods::export_profile_code(profile));
                self.mod_message = Some((
                    format!("Copied the share code for `{name}` to the clipboard."),
                    false,
                ));
            }
        }
        if let Some(name) = delete {
            mods::delete_profile(&mut self.profiles, &name);
            match mods::save_profiles(&self.profiles) {
                Ok(()) => self.mod_message = Some((format!("Deleted profile `{name}`."), false)),
                Err(error) => self.mod_message = Some((err_text(error), true)),
            }
        }
    }

    // -----------------------------------------------------------------------
    // Skins page
    // -----------------------------------------------------------------------

    fn sync_skin_preview(&mut self) {
        if self.skin_preview_id.is_none() {
            self.skin_preview_id = self
                .skin_library
                .active
                .clone()
                .or_else(|| self.skin_library.skins.first().map(|skin| skin.id.clone()));
            self.skin_texture = None;
        }
        let Some(id) = self.skin_preview_id.clone() else {
            self.skin_texture = None;
            return;
        };
        let Some(entry) = self.skin_library.skins.iter().find(|skin| skin.id == id) else {
            self.skin_preview_id = self.skin_library.skins.first().map(|skin| skin.id.clone());
            self.skin_texture = None;
            return;
        };
        if self.skin_texture.is_none() {
            self.skin_texture = skins::load_texture(entry).ok();
        }
    }

    fn skins_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(
            ui,
            "Skins",
            "Save skins, preview them, and change your Minecraft skin or cape.",
        );
        self.sync_skin_preview();
        let mut add_by_player = false;
        let mut add_by_file = false;

        card(ui, |ui| {
            section_label(ui, "ADD SKIN BY PLAYER NAME");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.skin_player_input)
                        .hint_text("Minecraft player name")
                        .desired_width(180.0)
                        .char_limit(16),
                );
                model_combo(ui, "skin_model_player", &mut self.skin_model);
                if primary_button_enabled(ui, "Add skin", !self.skin_busy) {
                    add_by_player = true;
                }
            });
            ui.label(
                RichText::new("Downloads that player's current skin from Mojang and saves it here.")
                    .size(12.0)
                    .color(MUTED),
            );
        });
        ui.add_space(10.0);
        card(ui, |ui| {
            section_label(ui, "ADD SKIN FROM A PNG FILE");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.skin_file_path)
                        .hint_text("Path to a 64x64 skin PNG")
                        .desired_width(280.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.skin_name_input)
                        .hint_text("Name (optional)")
                        .desired_width(130.0),
                );
                model_combo(ui, "skin_model_file", &mut self.skin_model);
                if secondary_button(ui, "Add file") {
                    add_by_file = true;
                }
            });
            ui.label(
                RichText::new(
                    "Classic is the normal 4-pixel arm model. Slim is the 3-pixel arm model. Auto uses the PNG source.",
                )
                .size(12.0)
                .color(MUTED),
            );
        });
        if self.skin_busy {
            ui.add_space(10.0);
            loading(ui, "Working on the skin...");
        }
        if let Some((message, is_error)) = self.skin_message.clone() {
            ui.add_space(10.0);
            card(ui, |ui| {
                ui.label(
                    RichText::new(message)
                        .size(13.0)
                        .color(if is_error { RED } else { GREEN }),
                );
            });
        }
        ui.add_space(12.0);

        let mut select: Option<String> = None;
        let mut set_active: Option<String> = None;
        let mut apply_skin: Option<String> = None;
        let mut delete_skin: Option<String> = None;
        let selected = self.skin_preview_id.clone();
        card(ui, |ui| {
            section_label(ui, "SKIN LIBRARY");
            ui.add_space(6.0);
            if self.skin_library.skins.is_empty() {
                ui.label(
                    RichText::new("No skins saved yet. Add one by player name or from a PNG file above.")
                        .size(13.0)
                        .color(MUTED),
                );
            } else {
                ui.horizontal(|ui| {
                    let is_slim = selected
                        .as_deref()
                        .and_then(|id| self.skin_library.skins.iter().find(|skin| skin.id == id))
                        .map(|skin| skin.model == "slim")
                        .unwrap_or(false);
                    if let Some(texture) = &self.skin_texture {
                        egui::Frame::new()
                            .fill(INPUT_BG)
                            .corner_radius(12)
                            .stroke(Stroke::new(1.0_f32, BORDER))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                paint_skin_body(ui, texture, 176.0, is_slim);
                            });
                    } else {
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(100.0, 176.0), Sense::hover());
                        ui.painter().rect_filled(rect, CornerRadius::same(12), INPUT_BG);
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "No preview",
                            FontId::proportional(12.0),
                            MUTED,
                        );
                    }
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        if let Some(entry) = selected
                            .as_deref()
                            .and_then(|id| self.skin_library.skins.iter().find(|skin| skin.id == id))
                        {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&entry.name).size(20.0).strong().color(TEXT));
                                pill(ui, &entry.model.to_uppercase(), ACCENT_HOVER);
                                if self.skin_library.active.as_deref() == Some(entry.id.as_str()) {
                                    pill(ui, "ACTIVE", GREEN);
                                }
                            });
                            ui.label(
                                RichText::new(format!("Saved as {} · {}", entry.id, entry.source))
                                    .size(12.0)
                                    .color(MUTED),
                            );
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if primary_button(ui, "Apply to Minecraft account") {
                                    apply_skin = Some(entry.id.clone());
                                }
                                if secondary_button(ui, "Set active") {
                                    set_active = Some(entry.id.clone());
                                }
                                if secondary_button(ui, "Delete") {
                                    delete_skin = Some(entry.id.clone());
                                }
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(
                                    "Apply uploads the skin to the Minecraft account in NOIR_MC_ACCESS_TOKEN. Offline accounts cannot change the online skin.",
                                )
                                .size(11.5)
                                .color(MUTED),
                            );
                        }
                    });
                });
                ui.add_space(10.0);
                for entry in &self.skin_library.skins {
                    let is_selected = selected.as_deref() == Some(entry.id.as_str());
                    ui.horizontal(|ui| {
                        let label = format!("{}  [{}]  {}", entry.name, entry.model, entry.source);
                        if ui
                            .selectable_label(
                                is_selected,
                                RichText::new(label)
                                    .size(13.0)
                                    .color(if is_selected { TEXT } else { MUTED }),
                            )
                            .clicked()
                        {
                            select = Some(entry.id.clone());
                        }
                        if self.skin_library.active.as_deref() == Some(entry.id.as_str()) {
                            pill(ui, "ACTIVE", GREEN);
                        }
                    });
                }
            }
        });

        ui.add_space(12.0);
        let has_token = skins::token_from_env().ok().flatten().is_some();
        let mut refresh_capes = false;
        let mut equip_cape: Option<Option<String>> = None;
        card(ui, |ui| {
            section_label(ui, "CAPES");
            ui.add_space(4.0);
            if !has_token {
                ui.label(
                    RichText::new(
                        "Capes need a real Minecraft account. Set NOIR_MC_ACCESS_TOKEN and NOIR_MC_UUID, then open this page again.",
                    )
                    .size(13.0)
                    .color(MUTED),
                );
            } else {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Capes owned by your Minecraft account:")
                            .size(13.0)
                            .color(TEXT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_button(ui, "Refresh") {
                            refresh_capes = true;
                        }
                    });
                });
                if self.capes_loading {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0));
                        ui.label(RichText::new("Loading capes...").size(12.5).color(MUTED));
                    });
                }
                if let Some(error) = self.capes_error.clone() {
                    ui.label(RichText::new(error).size(12.5).color(RED));
                }
                if let Some((message, is_error)) = self.capes_message.clone() {
                    ui.label(
                        RichText::new(message)
                            .size(12.5)
                            .color(if is_error { RED } else { GREEN }),
                    );
                }
                if self.capes_loaded && self.capes.is_empty() && self.capes_error.is_none() {
                    ui.label(RichText::new("This account has no capes.").size(13.0).color(MUTED));
                }
                let any_active = self
                    .capes
                    .iter()
                    .any(|cape| cape.state.eq_ignore_ascii_case("ACTIVE"));
                for cape in &self.capes {
                    let active = cape.state.eq_ignore_ascii_case("ACTIVE");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&cape.name).size(13.5).strong().color(TEXT));
                        if !cape.alias.is_empty() {
                            ui.label(RichText::new(format!("({})", cape.alias)).size(12.0).color(MUTED));
                        }
                        pill(ui, if active { "EQUIPPED" } else { "OWNED" }, if active { GREEN } else { MUTED });
                        if !active && small_button(ui, "Equip") {
                            equip_cape = Some(Some(cape.id.clone()));
                        }
                    });
                }
                if any_active && small_button(ui, "Remove cape") {
                    equip_cape = Some(None);
                }
            }
        });

        if let Some(id) = select {
            self.skin_preview_id = Some(id);
            self.skin_texture = None;
        }
        if let Some(id) = set_active {
            match skins::set_active(&mut self.skin_library, &id) {
                Ok(()) => self.skin_message = Some((format!("Active skin is now `{id}`."), false)),
                Err(error) => self.skin_message = Some((err_text(error), true)),
            }
        }
        if let Some(id) = delete_skin {
            let mut library = self.skin_library.clone();
            match skins::remove_skin(&mut library, &id) {
                Ok(()) => {
                    self.skin_library = library;
                    self.skin_message =
                        Some(("Skin removed from the library.".to_owned(), false));
                    if self.skin_preview_id.as_deref() == Some(id.as_str()) {
                        self.skin_preview_id = None;
                        self.skin_texture = None;
                    }
                }
                Err(error) => self.skin_message = Some((err_text(error), true)),
            }
        }
        if let Some(id) = apply_skin {
            self.spawn_skin_job(ctx, move || {
                let library = skins::load_library();
                let entry = library
                    .skins
                    .iter()
                    .find(|skin| skin.id == id)
                    .cloned()
                    .ok_or_else(|| "That skin is no longer in the library.".to_owned())?;
                let client = config::build_http_client(Duration::from_secs(60)).map_err(err_text)?;
                skins::apply_skin(&client, &entry).map_err(err_text)
            });
        }
        if add_by_player {
            let username = self.skin_player_input.trim().to_owned();
            let model = self.skin_model.clone();
            if username.is_empty() {
                self.skin_message = Some(("Enter a player name first.".to_owned(), true));
            } else {
                self.spawn_skin_job(ctx, move || {
                    let mut library = skins::load_library();
                    let client = config::build_http_client(Duration::from_secs(30)).map_err(err_text)?;
                    let entry = skins::fetch_skin_by_name(&client, &mut library, &username, &model)
                        .map_err(err_text)?;
                    Ok(format!(
                        "Saved skin `{}` ({}) from {}.",
                        entry.name, entry.model, entry.source
                    ))
                });
            }
        }
        if add_by_file {
            let path = PathBuf::from(self.skin_file_path.trim());
            let name = self.skin_name_input.trim().to_owned();
            let model = self.skin_model.clone();
            if path.as_os_str().is_empty() {
                self.skin_message = Some(("Enter the path of a PNG file first.".to_owned(), true));
            } else {
                self.spawn_skin_job(ctx, move || {
                    let mut library = skins::load_library();
                    let entry = skins::add_skin_from_file(
                        &mut library,
                        &path,
                        if name.is_empty() { None } else { Some(name.as_str()) },
                        &model,
                    )
                    .map_err(err_text)?;
                    Ok(format!(
                        "Saved skin `{}` ({}) as {}.",
                        entry.name, entry.model, entry.id
                    ))
                });
            }
        }
        if refresh_capes {
            self.fetch_capes(ctx, None);
        }
        if let Some(action) = equip_cape {
            self.fetch_capes(ctx, Some(action));
        }
    }

    // -----------------------------------------------------------------------
    // Local servers page (This PC)
    // -----------------------------------------------------------------------

    fn local_servers_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut create = false;
        card(ui, |ui| {
            section_label(ui, "CREATE A SERVER ON THIS PC");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Name").size(13.0).color(MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.local_form.name)
                        .hint_text("Friday Night")
                        .desired_width(140.0),
                );
                ui.label(RichText::new("Version").size(13.0).color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.local_form.version).desired_width(84.0));
                ui.label(RichText::new("Port").size(13.0).color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.local_form.port).desired_width(60.0));
                ui.label(RichText::new("Memory").size(13.0).color(MUTED));
                egui::ComboBox::from_id_salt("local_memory")
                    .selected_text(self.local_form.memory.clone())
                    .width(66.0)
                    .show_ui(ui, |ui| {
                        for option in ["1G", "2G", "3G", "4G", "6G", "8G"] {
                            ui.selectable_value(&mut self.local_form.memory, option.to_owned(), option);
                        }
                    });
                ui.label(RichText::new("Slots").size(13.0).color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.local_form.slots).desired_width(42.0));
                ui.label(RichText::new("MOTD").size(13.0).color(MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.local_form.motd)
                        .desired_width(180.0)
                        .char_limit(59),
                );
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.local_form.online_mode,
                    RichText::new("Online mode (only real Minecraft accounts can join)")
                        .size(12.5)
                        .color(TEXT),
                );
                ui.checkbox(
                    &mut self.local_form.eula,
                    RichText::new("I accept the Minecraft EULA").size(12.5).color(TEXT),
                );
                if small_link(ui, "Open EULA") {
                    api::open_browser("https://aka.ms/MinecraftEula");
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary_button_enabled(ui, "Create server", !self.local_creating) {
                    create = true;
                }
                if self.local_creating {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(
                        RichText::new("Downloading the server jar and checking Java...")
                            .size(12.5)
                            .color(MUTED),
                    );
                }
            });
            ui.add_space(2.0);
            ui.label(
                RichText::new(
                    "The official Mojang server jar downloads on first create. A server runs while the launcher stays open. Online mode is off by default because offline launcher accounts cannot join online-mode servers.",
                )
                .size(11.5)
                .color(MUTED),
            );
        });
        ui.add_space(12.0);
        if let Some((message, is_error)) = self.local_message.clone() {
            card(ui, |ui| {
                ui.label(
                    RichText::new(message)
                        .size(13.0)
                        .color(if is_error { RED } else { GREEN }),
                );
            });
            ui.add_space(10.0);
        }
        if create {
            self.create_local_server_from_form(ctx);
        }

        self.local_servers = server::list_local_servers();
        if self.local_servers.is_empty() {
            card(ui, |ui| {
                ui.label(
                    RichText::new("No local servers yet. Fill in the form above and press Create server.")
                        .size(13.0)
                        .color(MUTED),
                );
            });
            return;
        }

        let mut start: Option<LocalServerConfig> = None;
        let mut stop = false;
        let mut send_command = false;
        let mut join: Option<String> = None;
        let mut delete: Option<String> = None;
        let mut open_folder: Option<PathBuf> = None;
        let busy = self.launching || self.game_running;
        let snapshot: Option<ServerSnapshot> = self.local_process.as_ref().map(|p| p.snapshot());
        let running_name: Option<String> = self
            .local_process
            .as_ref()
            .filter(|p| p.is_running())
            .map(|p| p.config.name.clone());

        for cfg in &self.local_servers {
            let is_running_here = running_name
                .as_deref()
                .map(|name| name.eq_ignore_ascii_case(&cfg.name))
                .unwrap_or(false);
            let this_proc = self
                .local_process
                .as_ref()
                .map(|p| p.config.name.eq_ignore_ascii_case(&cfg.name))
                .unwrap_or(false);
            let deleting = self.local_pending_delete.as_deref() == Some(cfg.name.as_str());
            let address = format!("127.0.0.1:{}", cfg.port);
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&cfg.name).size(17.0).strong().color(TEXT));
                            if is_running_here {
                                pill(ui, "RUNNING", GREEN);
                            } else {
                                pill(ui, "STOPPED", MUTED);
                            }
                            pill(ui, &format!("MINECRAFT {}", cfg.version), ACCENT_HOVER);
                        });
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&address)
                                    .monospace()
                                    .size(13.0)
                                    .strong()
                                    .color(CYAN),
                            );
                            if small_button(ui, "Copy") {
                                ui.ctx().copy_text(address.clone());
                            }
                        });
                        ui.label(
                            RichText::new(format!(
                                "{} · {} slots · {} · {}",
                                cfg.memory,
                                cfg.max_players,
                                if cfg.online_mode { "online mode" } else { "offline friendly" },
                                cfg.motd
                            ))
                            .size(12.0)
                            .color(MUTED),
                        );
                        if is_running_here {
                            if let Some(snap) = &snapshot {
                                let state = if snap.ready {
                                    format!("Ready · {} player(s) online", snap.players)
                                } else {
                                    "Starting...".to_owned()
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{state} · up {}s",
                                        snap.uptime_secs.unwrap_or(0)
                                    ))
                                    .size(12.0)
                                    .color(GREEN),
                                );
                            }
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !this_proc {
                            let label = if deleting { "Confirm delete" } else { "Delete" };
                            if small_button(ui, label) {
                                delete = Some(cfg.name.clone());
                            }
                        }
                        if small_button(ui, "Open folder") {
                            if let Ok(dir) = server::server_dir(&cfg.name) {
                                open_folder = Some(dir);
                            }
                        }
                        if is_running_here {
                            let ready = snapshot.as_ref().is_some_and(|snap| snap.ready);
                            if primary_button_enabled(ui, "Join", ready && !busy) {
                                join = Some(address.clone());
                            }
                            if secondary_button(ui, "Stop") {
                                stop = true;
                            }
                        } else {
                            if !this_proc {
                                let can_start = running_name.is_none() && !self.local_creating;
                                if primary_button_enabled(ui, "Start", can_start) {
                                    start = Some(cfg.clone());
                                }
                            }
                        }
                    });
                });
                if this_proc {
                    if let Some(snap) = &snapshot {
                        ui.add_space(8.0);
                        egui::Frame::new()
                            .fill(INPUT_BG)
                            .corner_radius(12)
                            .stroke(Stroke::new(1.0_f32, BORDER))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                egui::ScrollArea::vertical()
                                    .max_height(170.0)
                                    .auto_shrink([false, false])
                                    .stick_to_bottom(true)
                                    .id_salt(("local_log", &cfg.name))
                                    .show(ui, |ui| {
                                        if snap.log.is_empty() {
                                            ui.label(
                                                RichText::new("No server output yet.")
                                                    .size(12.0)
                                                    .color(MUTED),
                                            );
                                        }
                                        for line in &snap.log {
                                            let color = if line.contains("ERROR") || line.contains("Error") {
                                                RED
                                            } else if line.starts_with("[Noir]") {
                                                CYAN
                                            } else {
                                                TEXT
                                            };
                                            ui.label(RichText::new(line).monospace().size(12.0).color(color));
                                        }
                                    });
                            });
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let input = ui.add(
                            egui::TextEdit::singleline(&mut self.local_console)
                                .hint_text("Server command, for example list or say hello")
                                .desired_width(360.0),
                        );
                        if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            send_command = true;
                        }
                        if secondary_button(ui, "Send") {
                            send_command = true;
                        }
                    });
                }
            });
            ui.add_space(10.0);
        }

        if let Some(dir) = open_folder {
            open_path(&dir);
        }
        if let Some(cfg) = start {
            let busy_other = self.local_process.as_ref().is_some_and(|p| p.is_running());
            if busy_other {
                self.local_message = Some(("Stop the running local server first.".to_owned(), true));
            } else {
                self.local_process = None;
                match LocalServerProcess::new(cfg.clone()) {
                    Ok(mut process) => match process.start() {
                        Ok(()) => {
                            self.local_message = Some((
                                format!(
                                    "Started `{}`. It listens on 127.0.0.1:{}. Press Join when it says Ready.",
                                    cfg.name, cfg.port
                                ),
                                false,
                            ));
                            self.local_process = Some(process);
                        }
                        Err(error) => self.local_message = Some((err_text(error), true)),
                    },
                    Err(error) => self.local_message = Some((err_text(error), true)),
                }
            }
        }
        if stop {
            if let Some(process) = &mut self.local_process {
                let name = process.config.name.clone();
                process.stop();
                self.local_process = None;
                self.local_message = Some((format!("Stopped `{name}`."), false));
            }
        }
        if send_command {
            let command = std::mem::take(&mut self.local_console);
            if let Some(process) = &self.local_process {
                if let Err(error) = process.send_command(&command) {
                    self.local_message = Some((err_text(error), true));
                }
            }
        }
        if let Some(name) = delete {
            if self.local_process.is_some() {
                self.local_message = Some(("Stop this server before deleting it.".to_owned(), true));
            } else if self.local_pending_delete.as_deref() == Some(name.as_str()) {
                self.local_pending_delete = None;
                match server::delete_local_server(&name) {
                    Ok(()) => {
                        self.local_message =
                            Some((format!("Deleted `{name}` and its world."), false));
                        self.local_servers = server::list_local_servers();
                    }
                    Err(error) => self.local_message = Some((err_text(error), true)),
                }
            } else {
                self.local_pending_delete = Some(name.clone());
                self.local_message = Some((
                    format!("Press Confirm delete to remove `{name}` and its world for good."),
                    false,
                ));
            }
        }
        if let Some(address) = join {
            self.join_server(&address, ctx);
        }
    }

    // -----------------------------------------------------------------------
    // Settings page
    // -----------------------------------------------------------------------

    fn account_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(
            ui,
            "Settings",
            "Link the launcher to your Noir account, set the web panel address, and see where files live.",
        );
        let selected_instance = self.selected_imported();

        let mut do_start_link = false;
        let mut do_cancel_link = false;
        let mut do_sign_out = false;
        let mut do_open_page = false;
        let mut open_url: Option<String> = None;
        let mut do_sync_now = false;
        let mut do_repair = false;
        let mut do_apply_fps = false;
        let mut do_save_cf_key = false;
        let mut do_clear_cf_key = false;
        let mut do_open_key_page = false;

        card(ui, |ui| {
            section_label(ui, "LAUNCHER LINK");
            ui.add_space(4.0);
            if let Some(account) = &self.account {
                ui.label(
                    RichText::new(format!("Linked as {}", config::account_label(account)))
                        .size(17.0)
                        .strong()
                        .color(GREEN),
                );
                ui.label(
                    RichText::new(format!("Server: {}", api_base(&self.prefs, Some(account))))
                        .size(12.5)
                        .color(MUTED),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, "Sync cosmetics now") {
                        do_sync_now = true;
                    }
                    if secondary_button(ui, "Sign out") {
                        do_sign_out = true;
                    }
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "Sign out removes the saved token from this computer. It does not delete your Noir account.",
                    )
                    .size(12.0)
                    .color(MUTED),
                );
            } else if let Some((code, _url)) = &self.link_code {
                ui.label(
                    RichText::new("Enter this code on the Noir web panel:")
                        .size(13.5)
                        .color(MUTED),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(code)
                            .size(34.0)
                            .strong()
                            .monospace()
                            .color(CYAN),
                    );
                    ui.add_space(8.0);
                    if small_button(ui, "Copy code") {
                        ui.ctx().copy_text(code.clone());
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, "Open page again") {
                        do_open_page = true;
                        open_url = Some(_url.clone());
                    }
                    if secondary_button(ui, "Cancel") {
                        do_cancel_link = true;
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(
                        RichText::new("Waiting for approval. This window updates by itself.")
                            .size(12.5)
                            .color(MUTED),
                    );
                });
            } else if self.link_rx.is_some() {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(RichText::new("Contacting the Noir API...").size(13.5).color(MUTED));
                });
            } else {
                if primary_button(ui, "Link account") {
                    do_start_link = true;
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "This opens the web panel in your browser. Sign in and approve the code shown here.",
                    )
                    .size(12.5)
                    .color(MUTED),
                );
            }
            if let Some(error) = &self.link_error {
                ui.add_space(6.0);
                ui.label(RichText::new(error).size(13.0).color(RED));
            }
        });

        ui.add_space(14.0);

        let mut open_versions = false;
        card(ui, |ui| {
            section_label(ui, "GAME");
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Version").color(MUTED).size(13.0));
                ui.label(
                    RichText::new(&self.prefs.version)
                        .strong()
                        .size(15.0)
                        .color(TEXT),
                );
                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new("Change").size(12.0).color(TEXT))
                            .fill(CARD_HOVER)
                            .stroke(Stroke::new(1.0_f32, BORDER))
                            .corner_radius(8)
                            .min_size(Vec2::new(0.0, 24.0)),
                    )
                    .clicked()
                {
                    open_versions = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Loader").color(MUTED).size(13.0));
                let current = active_loader(&self.prefs);
                egui::ComboBox::from_id_salt("settings_loader")
                    .selected_text(loader_label(current))
                    .width(230.0)
                    .show_ui(ui, |ui| {
                        for option in Loader::ALL {
                            if ui.selectable_label(current == option, option.label()).clicked()
                                && current != option
                            {
                                set_loader(&mut self.prefs, option);
                            }
                        }
                    });
            });
            if let Some(instance) = &selected_instance {
                ui.label(
                    RichText::new(format!(
                        "Imported instance active: {}. Changing the version or loader switches to the normal per-version instance.",
                        instance.meta.name
                    ))
                    .size(11.5)
                    .color(CYAN),
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Window size").color(MUTED).size(13.0));
                ui.add(egui::DragValue::new(&mut self.prefs.window_width).range(0..=7680).speed(10.0));
                ui.label(RichText::new("x").color(MUTED).size(13.0));
                ui.add(egui::DragValue::new(&mut self.prefs.window_height).range(0..=4320).speed(10.0));
                ui.label(RichText::new("(0 x 0 = game default)").size(11.5).color(MUTED));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("JVM arguments").color(MUTED).size(13.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.prefs.jvm_args)
                        .hint_text("-XX:+UseG1GC -XX:MaxGCPauseMillis=50")
                        .desired_width(360.0),
                );
            });
            ui.add_space(6.0);
            ui.checkbox(
                &mut self.prefs.mod_auto_update,
                RichText::new("Check Modrinth for mod updates before launch").size(13.0).color(TEXT),
            );
            ui.checkbox(
                &mut self.prefs.show_log,
                RichText::new("Show the launch log on Home").size(13.0).color(TEXT),
            );
            ui.checkbox(
                &mut self.prefs.debug_mode,
                RichText::new("Debug mode (extra log lines and -Dnoir.debug=true)").size(13.0).color(TEXT),
            );
            ui.add_space(10.0);
            ui.label(RichText::new("PERFORMANCE").size(11.5).strong().color(MUTED));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("FPS preset for new versions").color(MUTED).size(13.0));
                let current = crate::optimize::FpsPreset::parse(&self.prefs.fps_preset)
                    .unwrap_or(crate::optimize::FpsPreset::Balanced);
                egui::ComboBox::from_id_salt("settings_fps_preset")
                    .selected_text(current.label())
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        for option in crate::optimize::FpsPreset::ALL {
                            if ui.selectable_label(current == option, option.label()).clicked() {
                                self.prefs.fps_preset = option.key().to_owned();
                            }
                        }
                    });
                if secondary_button(ui, "Apply to this instance") {
                    do_apply_fps = true;
                }
            });
            ui.checkbox(
                &mut self.prefs.optimize_jvm,
                RichText::new("Optimized Java flags (G1GC tuning, works on Java 8 to 25)").size(13.0).color(TEXT),
            );
            ui.label(
                RichText::new("The preset is written to options.txt for new versions and for Apply. Key binds, FOV, and sensitivity stay. Java flags apply to every launch.")
                    .size(12.0)
                    .color(MUTED),
            );
            if let Some((message, is_error)) = &self.settings_message {
                ui.label(
                    RichText::new(message)
                        .size(12.5)
                        .color(if *is_error { RED } else { GREEN }),
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if secondary_button(ui, "Repair game files") {
                    do_repair = true;
                }
                ui.label(
                    RichText::new("Checks every game file for this version and downloads missing or damaged ones again.")
                        .size(12.0)
                        .color(MUTED),
                );
            });
        });
        if open_versions {
            self.tab = Tab::Versions;
        }

        ui.add_space(14.0);

        card(ui, |ui| {
            section_label(ui, "WEB PANEL URL");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.prefs.api_url)
                        .hint_text(config::DEFAULT_API_URL)
                        .desired_width(360.0),
                );
                if secondary_button(ui, "Use default") {
                    self.prefs.api_url.clear();
                }
            });
            ui.label(
                RichText::new(
                    "Where the Noir web panel and API run. Leave empty to use NOIR_API_URL, the saved login URL, or http://localhost:3000.",
                )
                .size(12.0)
                .color(MUTED),
            );
        });

        ui.add_space(14.0);

        card(ui, |ui| {
            section_label(ui, "CURSEFORGE API KEY");
            ui.add_space(4.0);
            let (state, color) = if curseforge::key_from_env() {
                (
                    "CurseForge key: using CURSEFORGE_API_KEY from the environment.".to_owned(),
                    GREEN,
                )
            } else if curseforge::has_key() {
                (
                    format!(
                        "CurseForge key: saved at {}.",
                        curseforge::key_file_path().display()
                    ),
                    GREEN,
                )
            } else {
                (
                    "CurseForge key: not set. Browsing and installing from CurseForge needs a free API key."
                        .to_owned(),
                    MUTED,
                )
            };
            ui.label(RichText::new(state).size(12.5).color(color));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.cf_key_input)
                        .password(true)
                        .hint_text("Paste your CurseForge API key")
                        .desired_width(320.0),
                );
                if secondary_button(ui, "Save key") {
                    do_save_cf_key = true;
                }
                if secondary_button(ui, "Clear key") {
                    do_clear_cf_key = true;
                }
                if small_button(ui, "Get free key") {
                    do_open_key_page = true;
                }
            });
            ui.label(
                RichText::new(
                    "Create a key at console.curseforge.com. The key stays on this computer in curseforge.key and is never shown in logs.",
                )
                .size(12.0)
                .color(MUTED),
            );
            if let Some((message, is_error)) = &self.cf_key_message {
                ui.label(
                    RichText::new(message)
                        .size(12.5)
                        .color(if *is_error { RED } else { GREEN }),
                );
            }
        });

        ui.add_space(14.0);

        card(ui, |ui| {
            section_label(ui, "THIS COMPUTER");
            path_row(
                ui,
                "Instances folder",
                &config::noir_root().join("instances").display().to_string(),
            );
            let active_dir = self.active_game_dir();
            path_row(ui, "Active instance", &active_dir.display().to_string());
            path_row(
                ui,
                "Cosmetic config",
                &config::cosmetics_path(&active_dir).display().to_string(),
            );
            path_row(ui, "Account file", &config::account_path().display().to_string());
            ui.label(
                RichText::new("Each Minecraft version gets its own folder, and imported instances live under instances/imported. Set NOIR_HOME to move everything.")
                    .size(12.0)
                    .color(MUTED),
            );
        });

        if do_start_link {
            self.begin_link(ctx);
        }
        if do_cancel_link {
            self.cancel_link();
        }
        if do_open_page {
            if let Some(url) = open_url {
                api::open_browser(&url);
            }
        }
        if do_sign_out {
            match config::clear_account() {
                Ok(()) => {
                    self.account = None;
                    self.link_code = None;
                    self.link_error = None;
                    self.reset_account_data();
                }
                Err(error) => {
                    self.link_error = Some(format!("Could not sign out: {error:#}"));
                }
            }
        }
        if do_sync_now {
            self.tab = Tab::Cosmetics;
            self.cosmetics = None;
            self.cosmetics_error = None;
            self.fetch_cosmetics(ctx);
        }
        if do_save_cf_key {
            match curseforge::save_key(&self.cf_key_input) {
                Ok(()) => {
                    self.cf_key_input.clear();
                    self.cf_key_message =
                        Some(("CurseForge API key saved.".to_owned(), false));
                }
                Err(error) => self.cf_key_message = Some((error.to_string(), true)),
            }
        }
        if do_clear_cf_key {
            match curseforge::clear_key() {
                Ok(()) => {
                    self.cf_key_message =
                        Some(("Saved CurseForge API key removed.".to_owned(), false));
                }
                Err(error) => self.cf_key_message = Some((error.to_string(), true)),
            }
        }
        if do_open_key_page {
            api::open_browser(curseforge::KEY_URL);
        }
        if do_repair {
            self.repair_game(ctx);
            self.tab = Tab::Home;
        }
        if do_apply_fps {
            let version = self.prefs.version.trim().to_owned();
            let preset = crate::optimize::FpsPreset::parse(&self.prefs.fps_preset)
                .unwrap_or(crate::optimize::FpsPreset::Balanced);
            if version.is_empty() {
                self.settings_message = Some(("Choose a Minecraft version first.".to_owned(), true));
            } else {
                let game_dir = self.active_game_dir();
                match crate::optimize::apply_options_preset(&game_dir, &version, preset) {
                    Ok(path) => {
                        self.settings_message = Some((
                            format!("Wrote {} preset to {}", preset.label(), path.display()),
                            false,
                        ));
                    }
                    Err(error) => self.settings_message = Some((err_text(error), true)),
                }
            }
        }
    }
}

impl eframe::App for NoirApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}

impl NoirApp {
    /// Draw one frame. Kept separate from `eframe::App` so tests can run it headless.
    fn ui(&mut self, ctx: &egui::Context) {
        paint_background(ctx, self.sky.as_ref());
        self.poll_channels(ctx);

        if self.prefs != self.saved_prefs {
            save_prefs(&self.prefs);
            self.saved_prefs = self.prefs.clone();
        }

        // Load the Minecraft version list once.
        if !self.versions_loaded && !self.versions_loading && self.versions_error.is_none() {
            self.fetch_versions(ctx);
        }

        // Load account data the first time its page is opened.
        if self.account.is_some() {
            match self.tab {
                Tab::Cosmetics
                    if self.cosmetics.is_none()
                        && !self.cosmetics_loading
                        && self.cosmetics_error.is_none() =>
                {
                    self.fetch_cosmetics(ctx);
                }
                Tab::Servers
                    if !self.servers_loaded
                        && !self.servers_loading
                        && self.servers_error.is_none() =>
                {
                    self.fetch_servers(ctx);
                }
                _ => {}
            }
        }

        if self.tab == Tab::AddMods
            && !self.mod_curseforge
            && !self.mod_searching
            && active_loader(&self.prefs).supports_mods()
            && (!self.mod_searched || self.mod_results_version != self.prefs.version)
        {
            self.start_mod_search(ctx);
        }
        if self.tab == Tab::Skins {
            self.sync_skin_preview();
            if !self.capes_loaded
                && !self.capes_loading
                && self.capes_error.is_none()
                && skins::token_from_env().ok().flatten().is_some()
            {
                self.fetch_capes(ctx, None);
            }
        }

        egui::SidePanel::left("sidebar")
            .exact_width(224.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR_BG)
                    .inner_margin(Margin::symmetric(16, 18)),
            )
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::TRANSPARENT).inner_margin(Margin::symmetric(26, 18)))
            .show(ctx, |ui| {
                self.top_bar(ui);
                ui.add_space(10.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Home => self.play_page(ui, ctx),
                        Tab::Versions => self.versions_page(ui, ctx),
                        Tab::Instances => self.instances_page(ui, ctx),
                        Tab::AddMods => self.add_mods_page(ui, ctx),
                        Tab::Mods => self.mods_page(ui, ctx),
                        Tab::Skins => self.skins_page(ui, ctx),
                        Tab::Cosmetics => self.cosmetics_page(ui, ctx),
                        Tab::Servers => self.servers_page(ui, ctx),
                        Tab::Settings => self.account_page(ui, ctx),
                    });
            });

        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.sky.is_some() {
            if let Some(delay) = sky_repaint_delay(ctx) {
                ctx.request_repaint_after(delay);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Styling
// ---------------------------------------------------------------------------

fn configure_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = INPUT_BG;
    visuals.faint_bg_color = CARD;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_corner_radius = CornerRadius::same(16);
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.selection.bg_fill = Color32::from_rgb(70, 54, 140);
    visuals.selection.stroke = Stroke::new(1.0_f32, TEXT);

    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(10);

    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);

    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.bg_fill = CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);

    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.bg_fill = Color32::from_rgb(46, 38, 92);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(46, 38, 92);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.corner_radius = CornerRadius::same(10);

    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.bg_fill = CARD;
    visuals.widgets.open.weak_bg_fill = CARD;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.open.corner_radius = CornerRadius::same(10);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    style.spacing.interact_size.y = 30.0;
    style.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(14.5));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(26.0));
    ctx.set_style(style);
}

/// Client icon (256 x 256 PNG with rounded corners), compiled into the app.
const ICON_PNG: &[u8] = include_bytes!("../assets/noir-icon.png");

/// Decode an embedded PNG into 8-bit RGBA pixels.
fn decode_png(png: &[u8]) -> Option<image::RgbaImage> {
    Some(image::load_from_memory(png).ok()?.to_rgba8())
}

/// Decode the client icon for the window title bar and taskbar.
fn app_icon() -> Option<egui::IconData> {
    let image = decode_png(ICON_PNG)?;
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

/// Sidebar wordmark (NOIR CLIENT, 768 x 160 PNG with a clear background).
const LOGO_PNG: &[u8] = include_bytes!("../assets/noir-logo.png");

/// Decode the sidebar wordmark into a texture.
fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let image = decode_png(LOGO_PNG)?;
    let size = [image.width() as usize, image.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(ctx.load_texture("noir-logo", pixels, egui::TextureOptions::LINEAR))
}

/// How soon the sky asks for its next frame. Smooth while the window is
/// focused, slow in the background, and stopped while it is minimized.
fn sky_repaint_delay(ctx: &egui::Context) -> Option<Duration> {
    ctx.input(|input| {
        if input.viewport().minimized == Some(true) {
            None
        } else if input.focused {
            Some(Duration::from_millis(33))
        } else {
            Some(Duration::from_millis(200))
        }
    })
}

/// Paint the animated star sky behind the whole window.
fn paint_background(ctx: &egui::Context, sky: Option<&Starfield>) {
    let rect = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::background());
    match sky {
        Some(sky) => {
            sky.paint(&painter, rect);
            // A soft dark veil keeps text easy to read over bright stars.
            painter.rect_filled(rect, CornerRadius::ZERO, BACKGROUND_VEIL);
        }
        None => {
            painter.rect_filled(rect, CornerRadius::ZERO, BG);
        }
    }
}

/// NOIR CLIENT wordmark at the top of the sidebar. Falls back to plain text
/// (headless tests, or if the picture does not decode).
fn draw_brand(ui: &mut egui::Ui, logo: Option<&egui::TextureHandle>) {
    let width = ui.available_width();
    if let Some(logo) = logo {
        let size = logo.size_vec2();
        let height = if size.x > 0.0 {
            width * size.y / size.x
        } else {
            40.0
        };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        ui.painter().image(
            logo.id(),
            rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            WHITE,
        );
        return;
    }
    ui.vertical(|ui| {
        ui.label(RichText::new("NOIR").strong().size(20.0).color(TEXT));
        ui.label(RichText::new("CLIENT").strong().size(10.0).color(CYAN));
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavIcon {
    Home,
    Versions,
    Instances,
    AddMods,
    Mods,
    Skins,
    Cosmetics,
    Servers,
    Settings,
}

fn draw_nav_icon(painter: &egui::Painter, c: Pos2, color: Color32, icon: NavIcon) {
    let s = Stroke::new(1.8_f32, color);
    match icon {
        NavIcon::Home => {
            let roof = vec![
                c + Vec2::new(-7.5, -1.0),
                c + Vec2::new(0.0, -7.5),
                c + Vec2::new(7.5, -1.0),
            ];
            painter.add(egui::Shape::line(roof, s));
            painter.rect_stroke(
                Rect::from_min_size(c + Vec2::new(-5.5, -1.0), Vec2::new(11.0, 8.5)),
                CornerRadius::same(1),
                s,
                egui::StrokeKind::Middle,
            );
        }
        NavIcon::Versions => {
            for (dx, dy) in [(-5.0, -5.0), (5.0, -5.0), (-5.0, 5.0), (5.0, 5.0)] {
                painter.rect_stroke(
                    Rect::from_center_size(c + Vec2::new(dx, dy), Vec2::new(6.5, 6.5)),
                    CornerRadius::same(1),
                    s,
                    egui::StrokeKind::Middle,
                );
            }
        }
        NavIcon::Instances => {
            let folder = vec![
                c + Vec2::new(-7.5, -5.8),
                c + Vec2::new(-2.7, -5.8),
                c + Vec2::new(-1.7, -3.6),
                c + Vec2::new(7.5, -3.6),
                c + Vec2::new(7.5, 6.5),
                c + Vec2::new(-7.5, 6.5),
            ];
            painter.add(egui::Shape::closed_line(folder, s));
        }
        NavIcon::AddMods => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::new(14.0, 14.0)),
                CornerRadius::same(3),
                s,
                egui::StrokeKind::Middle,
            );
            painter.line_segment([c + Vec2::new(-4.5, 0.0), c + Vec2::new(4.5, 0.0)], s);
            painter.line_segment([c + Vec2::new(0.0, -4.5), c + Vec2::new(0.0, 4.5)], s);
        }
        NavIcon::Mods => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::new(13.0, 13.0)),
                CornerRadius::same(2),
                s,
                egui::StrokeKind::Middle,
            );
            painter.line_segment([c + Vec2::new(-6.5, -1.5), c + Vec2::new(6.5, -1.5)], s);
            painter.line_segment([c + Vec2::new(0.0, -1.5), c + Vec2::new(0.0, 6.5)], s);
        }
        NavIcon::Skins => {
            let pts = vec![
                c + Vec2::new(-7.0, -7.5),
                c + Vec2::new(-3.0, -7.5),
                c + Vec2::new(-2.0, -4.5),
                c + Vec2::new(2.0, -4.5),
                c + Vec2::new(3.0, -7.5),
                c + Vec2::new(7.0, -7.5),
                c + Vec2::new(8.5, -2.0),
                c + Vec2::new(5.0, 0.0),
                c + Vec2::new(5.0, 7.5),
                c + Vec2::new(-5.0, 7.5),
                c + Vec2::new(-5.0, 0.0),
                c + Vec2::new(-8.5, -2.0),
            ];
            painter.add(egui::Shape::closed_line(pts, s));
        }
        NavIcon::Cosmetics => {
            let pts = vec![
                c + Vec2::new(0.0, -8.0),
                c + Vec2::new(2.2, -2.2),
                c + Vec2::new(8.0, 0.0),
                c + Vec2::new(2.2, 2.2),
                c + Vec2::new(0.0, 8.0),
                c + Vec2::new(-2.2, 2.2),
                c + Vec2::new(-8.0, 0.0),
                c + Vec2::new(-2.2, -2.2),
            ];
            painter.add(egui::Shape::closed_line(pts, s));
        }
        NavIcon::Servers => {
            for dy in [-4.5, 4.5] {
                painter.rect_stroke(
                    Rect::from_center_size(c + Vec2::new(0.0, dy), Vec2::new(15.0, 6.5)),
                    CornerRadius::same(2),
                    s,
                    egui::StrokeKind::Middle,
                );
                painter.circle_filled(c + Vec2::new(-5.0, dy), 1.2, color);
            }
        }
        NavIcon::Settings => {
            for (index, dy) in [-5.0, 0.0, 5.0].iter().enumerate() {
                painter.line_segment([c + Vec2::new(-7.5, *dy), c + Vec2::new(7.5, *dy)], s);
                let knob_x = [-3.0, 3.0, 0.0][index];
                painter.circle_filled(c + Vec2::new(knob_x, *dy), 2.2, color);
            }
        }
    }
}

fn nav_button(ui: &mut egui::Ui, icon: NavIcon, label: &str, selected: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        CARD_HI
    } else if hovered {
        CARD
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), fill);
    if selected {
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 2.0, rect.center().y - 10.0),
            Vec2::new(3.0, 20.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), ACCENT);
    }
    let color = if selected {
        TEXT
    } else if hovered {
        TEXT
    } else {
        MUTED
    };
    let icon_center = Pos2::new(rect.left() + 24.0, rect.center().y);
    draw_nav_icon(painter, icon_center, if selected { ACCENT_HOVER } else { color }, icon);
    painter.text(
        Pos2::new(rect.left() + 46.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.clicked()
}

/// Small user card at the bottom of the sidebar.
fn account_card(ui: &mut egui::Ui, name: &str, sub: &str, linked: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::click());
    let fill = if response.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(14), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0_f32, BORDER),
        egui::StrokeKind::Inside,
    );
    let avatar = Pos2::new(rect.left() + 26.0, rect.center().y);
    painter.circle_filled(avatar, 16.0, if linked { ACCENT } else { CARD_HOVER });
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_ascii_uppercase().to_string())
        .unwrap_or_else(|| "N".to_owned());
    painter.text(
        avatar,
        Align2::CENTER_CENTER,
        initial,
        FontId::proportional(15.0),
        TEXT,
    );
    painter.text(
        Pos2::new(rect.left() + 50.0, rect.center().y - 8.0),
        Align2::LEFT_CENTER,
        truncate(name, 14),
        FontId::proportional(13.0),
        TEXT,
    );
    painter.text(
        Pos2::new(rect.left() + 50.0, rect.center().y + 9.0),
        Align2::LEFT_CENTER,
        sub,
        FontId::proportional(11.0),
        if linked { GREEN } else { MUTED },
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.clicked()
}

/// Compact account button in the top bar.
fn account_chip(ui: &mut egui::Ui, name: &str, sub: &str, linked: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(186.0, 40.0), Sense::click());
    let fill = if response.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(20), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(20),
        Stroke::new(1.0_f32, BORDER),
        egui::StrokeKind::Inside,
    );
    let avatar = Pos2::new(rect.left() + 20.0, rect.center().y);
    painter.circle_filled(avatar, 13.0, if linked { ACCENT } else { CARD_HOVER });
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_ascii_uppercase().to_string())
        .unwrap_or_else(|| "N".to_owned());
    painter.text(
        avatar,
        Align2::CENTER_CENTER,
        initial,
        FontId::proportional(12.0),
        TEXT,
    );
    painter.text(
        Pos2::new(rect.left() + 40.0, rect.center().y - 6.5),
        Align2::LEFT_CENTER,
        truncate(name, 13),
        FontId::proportional(12.5),
        TEXT,
    );
    painter.text(
        Pos2::new(rect.left() + 40.0, rect.center().y + 7.5),
        Align2::LEFT_CENTER,
        sub,
        FontId::proportional(9.5),
        if linked { GREEN } else { MUTED },
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.clicked()
}

fn paint_pill(painter: &egui::Painter, left_top: Pos2, text: &str, color: Color32) -> f32 {
    let font = FontId::proportional(10.5);
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let size = Vec2::new(galley.size().x + 18.0, 22.0);
    let rect = Rect::from_min_size(left_top, size);
    painter.rect_filled(
        rect,
        CornerRadius::same(11),
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 34),
    );
    let text_pos = Pos2::new(
        left_top.x + 9.0,
        left_top.y + (22.0 - galley.size().y) / 2.0,
    );
    painter.galley(text_pos, galley, color);
    size.x
}

/// Label for the first hero pill: `MINECRAFT 1.21.4`.
fn version_type_for_pill(version: &str) -> String {
    format!("MINECRAFT {}", version.to_ascii_uppercase())
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn heading(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(28.0).strong().color(TEXT));
    ui.add_space(2.0);
    ui.label(RichText::new(subtitle).size(14.0).color(MUTED));
    ui.add_space(16.0);
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(10.5).strong().color(MUTED));
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(16)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(text).size(14.0).strong().color(WHITE))
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(10),
    )
    .clicked()
}

fn primary_button_enabled(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    let button = egui::Button::new(
        RichText::new(text)
            .size(14.0)
            .strong()
            .color(if enabled { WHITE } else { MUTED }),
    )
    .fill(if enabled { ACCENT } else { CARD_HOVER })
    .stroke(Stroke::NONE)
    .corner_radius(10);
    ui.add_enabled(enabled, button).clicked()
}

fn secondary_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(text).size(14.0).color(TEXT))
            .fill(CARD_HOVER)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(10),
    )
    .clicked()
}

fn small_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(text).size(12.0).color(TEXT))
            .fill(CARD_HOVER)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(8)
            .min_size(Vec2::new(0.0, 24.0)),
    )
    .clicked()
}

/// Large selectable card for the mod site choice on the Add Mods page.
fn site_card(ui: &mut egui::Ui, title: &str, body: &str, selected: bool) -> bool {
    let width = ((ui.available_width() - 8.0) / 2.0).clamp(170.0, 300.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 64.0), Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        CARD_HI
    } else if hovered {
        CARD_HOVER
    } else {
        INPUT_BG
    };
    let stroke = if selected {
        Stroke::new(1.5_f32, ACCENT)
    } else if hovered {
        Stroke::new(1.0_f32, ACCENT_HOVER)
    } else {
        Stroke::new(1.0_f32, BORDER)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), fill);
    painter.rect_stroke(rect, CornerRadius::same(12), stroke, egui::StrokeKind::Inside);
    painter.text(
        Pos2::new(rect.left() + 14.0, rect.top() + 20.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(15.5),
        if selected { TEXT } else { TEXT },
    );
    painter.text(
        Pos2::new(rect.left() + 14.0, rect.top() + 43.0),
        Align2::LEFT_CENTER,
        truncate(body, 44),
        FontId::proportional(11.5),
        MUTED,
    );
    if selected {
        painter.circle_filled(
            Pos2::new(rect.right() - 15.0, rect.top() + 20.0),
            4.0,
            ACCENT_HOVER,
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.clicked()
}

/// One category row in the category list on the Add Mods page.
fn category_button(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 31.0), Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        CARD_HI
    } else if hovered {
        CARD_HOVER
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(9), fill);
    if selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(1.0_f32, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    let color = if selected || hovered { TEXT } else { MUTED };
    painter.text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        truncate(label, 20),
        FontId::proportional(13.0),
        color,
    );
    if selected {
        painter.circle_filled(
            Pos2::new(rect.right() - 13.0, rect.center().y),
            3.5,
            ACCENT_HOVER,
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.clicked()
}

/// Rounded filter chip for the Versions page.
fn chip_button(ui: &mut egui::Ui, text: &str, selected: bool) -> bool {
    let (fill, color) = if selected {
        (ACCENT, WHITE)
    } else {
        (CARD, MUTED)
    };
    ui.add(
        egui::Button::new(RichText::new(text).size(13.0).strong().color(color))
            .fill(fill)
            .stroke(if selected {
                Stroke::NONE
            } else {
                Stroke::new(1.0_f32, BORDER)
            })
            .corner_radius(16),
    )
    .clicked()
}

/// One clickable version row in the Versions grid.
fn version_card(ui: &mut egui::Ui, version: &VersionEntry, selected: bool, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 64.0), Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        CARD_HI
    } else if hovered {
        CARD_HOVER
    } else {
        CARD
    };
    let stroke = if selected {
        Stroke::new(1.5_f32, ACCENT)
    } else if hovered {
        Stroke::new(1.0_f32, ACCENT_HOVER)
    } else {
        Stroke::new(1.0_f32, BORDER)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(14), fill);
    painter.rect_stroke(rect, CornerRadius::same(14), stroke, egui::StrokeKind::Inside);

    painter.text(
        Pos2::new(rect.left() + 16.0, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        truncate(&version.id, 24),
        FontId::proportional(17.0),
        TEXT,
    );
    let type_color = version_type_color(&version.version_type);
    let dot = Pos2::new(rect.left() + 20.0, rect.center().y + 13.0);
    painter.circle_filled(dot, 3.0, type_color);
    painter.text(
        Pos2::new(rect.left() + 29.0, rect.center().y + 13.0),
        Align2::LEFT_CENTER,
        format!(
            "{} · Java {}",
            version_type_label(&version.version_type),
            minecraft::required_java_for(&version.id)
        ),
        FontId::proportional(11.5),
        MUTED,
    );
    let (status, status_color) = if selected {
        ("SELECTED", ACCENT_HOVER)
    } else if hovered {
        ("SELECT", TEXT)
    } else {
        ("SELECT", MUTED)
    };
    painter.text(
        Pos2::new(rect.right() - 16.0, rect.center().y),
        Align2::RIGHT_CENTER,
        status,
        FontId::proportional(11.5),
        status_color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.clicked()
}

fn loading(ui: &mut egui::Ui, text: &str) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(16.0));
            ui.label(RichText::new(text).size(13.5).color(MUTED));
        });
    });
}

fn empty_state(ui: &mut egui::Ui, title: &str, body: &str, button: &str) -> bool {
    let mut clicked = false;
    card(ui, |ui| {
        ui.add_space(8.0);
        ui.label(RichText::new(title).size(17.0).strong().color(TEXT));
        ui.label(RichText::new(body).size(13.5).color(MUTED));
        ui.add_space(8.0);
        if primary_button(ui, button) {
            clicked = true;
        }
        ui.add_space(8.0);
    });
    clicked
}

fn path_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.5).color(MUTED));
        ui.add(
            egui::Label::new(RichText::new(value).monospace().size(12.0).color(TEXT))
                .truncate(),
        );
    });
}

fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    let font = FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, color);
    let size = Vec2::new(galley.size().x + 14.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 36);
    ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
}

fn cosmetic_swatch(ui: &mut egui::Ui, style: &str, primary: Color32, secondary: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(46.0, 46.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), INPUT_BG);
    let center = rect.center();
    match style {
        "halo" => {
            painter.circle_stroke(center + Vec2::new(0.0, 2.0), 13.0, Stroke::new(4.0_f32, primary));
            painter.circle_filled(center + Vec2::new(0.0, -12.0), 2.5, secondary);
        }
        "crown" => {
            let points = vec![
                center + Vec2::new(-13.0, 9.0),
                center + Vec2::new(-14.0, -7.0),
                center + Vec2::new(-6.0, 1.0),
                center + Vec2::new(0.0, -13.0),
                center + Vec2::new(6.0, 1.0),
                center + Vec2::new(14.0, -7.0),
                center + Vec2::new(13.0, 9.0),
            ];
            painter.add(egui::Shape::closed_line(points, Stroke::new(3.0_f32, primary)));
            for tip in [
                Vec2::new(-14.0, -7.0),
                Vec2::new(0.0, -13.0),
                Vec2::new(14.0, -7.0),
            ] {
                painter.circle_filled(center + tip, 2.5, secondary);
            }
        }
        "wings" => {
            painter.circle_stroke(center + Vec2::new(-9.0, 0.0), 10.0, Stroke::new(3.0_f32, primary));
            painter.circle_stroke(center + Vec2::new(9.0, 0.0), 10.0, Stroke::new(3.0_f32, primary));
            painter.circle_filled(center, 3.0, secondary);
        }
        _ => {
            painter.circle_filled(center, 11.0, primary);
            painter.circle_stroke(center, 17.0, Stroke::new(2.0_f32, secondary));
        }
    }
}

fn cosmetic_cell(ui: &mut egui::Ui, item: &Cosmetic, equipped: bool, width: f32) {
    let primary = parse_hex(&item.primary, ACCENT);
    let secondary = parse_hex(&item.secondary, CYAN);
    egui::Frame::new()
        .fill(if equipped { CARD_HI } else { CARD })
        .corner_radius(16)
        .stroke(Stroke::new(1.0_f32, if equipped { ACCENT } else { BORDER }))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.set_min_height(46.0);
            ui.horizontal(|ui| {
                cosmetic_swatch(ui, &item.style, primary, secondary);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.add_space(2.0);
                    ui.label(RichText::new(&item.name).size(15.5).strong().color(TEXT));
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&item.style).size(12.0).color(MUTED));
                        if equipped {
                            pill(ui, "EQUIPPED", GREEN);
                        }
                    });
                });
            });
        });
}

fn server_card(ui: &mut egui::Ui, server: &ServerInfo, join: &mut Option<String>, busy: bool) {
    let status = server.status.to_lowercase();
    let (status_label, status_color, can_join) = match status.as_str() {
        "online" | "running" => ("ONLINE", GREEN, true),
        "starting" | "stopping" => ("STARTING", AMBER, false),
        "error" | "crashed" => ("ERROR", RED, false),
        _ => ("OFFLINE", MUTED, false),
    };
    let address = server.address.clone().unwrap_or_else(|| {
        server
            .port
            .map(|port| format!("localhost:{port}"))
            .unwrap_or_else(|| "-".to_owned())
    });
    let joinable = can_join && !busy;

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&server.name).size(17.0).strong().color(TEXT));
                    pill(ui, status_label, status_color);
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&address)
                            .monospace()
                            .size(13.0)
                            .strong()
                            .color(CYAN),
                    );
                    if small_button(ui, "Copy") {
                        ui.ctx().copy_text(address.clone());
                    }
                });
                let mut meta: Vec<String> = Vec::new();
                if let Some(version) = &server.version {
                    meta.push(format!("Minecraft {version}"));
                }
                if let Some(slots) = server.max_players {
                    meta.push(format!("{slots} slots"));
                }
                if let Some(memory) = server.memory_mb {
                    meta.push(format!("{memory} MB memory"));
                }
                if !meta.is_empty() {
                    ui.label(RichText::new(meta.join(" · ")).size(12.5).color(MUTED));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = egui::Button::new(
                    RichText::new("Join")
                        .size(14.0)
                        .strong()
                        .color(if joinable { WHITE } else { MUTED }),
                )
                .fill(if joinable { ACCENT } else { CARD_HOVER })
                .stroke(Stroke::NONE)
                .corner_radius(10)
                .min_size(Vec2::new(86.0, 36.0));
                if ui.add_enabled(joinable, button).clicked() {
                    *join = Some(address.clone());
                }
            });
        });
    });
}

// ---------------------------------------------------------------------------
// Mods, skins, and local server helpers
// ---------------------------------------------------------------------------

fn model_combo(ui: &mut egui::Ui, id: &str, model: &mut String) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(match model.as_str() {
            "classic" => "Classic",
            "slim" => "Slim",
            _ => "Auto model",
        })
        .width(104.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(model, "auto".to_owned(), "Auto model");
            ui.selectable_value(model, "classic".to_owned(), "Classic");
            ui.selectable_value(model, "slim".to_owned(), "Slim");
        });
}

fn small_link(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .size(12.0)
                .color(ACCENT_HOVER)
                .underline(),
        )
        .sense(Sense::click()),
    )
    .clicked()
}

fn format_count(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}k", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

/// Short hints shown under a launch error, like the error window of a modern launcher.
fn launch_error_tips(version: &str) -> Vec<String> {
    let java = minecraft::required_java_for(version);
    vec![
        format!(
            "Make sure Java {java} is installed. Press PLAY again and the launcher will download it, or install Java {java} and set JAVA_HOME."
        ),
        "Go to Settings and press Repair game files to check every game file and download missing or damaged ones again.".to_owned(),
        "Check your internet connection, then press PLAY again.".to_owned(),
        "Close other heavy programs, or choose a lower Memory value on Home if the computer runs out of memory.".to_owned(),
        "Use Copy log to share the error with someone who can help.".to_owned(),
    ]
}

#[derive(Clone, Copy)]
enum PickKind {
    Folder,
    File,
}

/// Open the native folder or file picker. Returns `Ok(None)` when the user cancels.
fn pick_dialog(kind: PickKind) -> std::result::Result<Option<PathBuf>, String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let body = match kind {
            PickKind::Folder => {
                "$d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Choose a Minecraft instance folder'; $d.ShowNewFolderButton = $false; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { [Console]::Out.Write($d.SelectedPath) }"
            }
            PickKind::File => {
                "$d = New-Object System.Windows.Forms.OpenFileDialog; $d.Title = 'Choose a modpack file'; $d.Filter = 'Modpacks (*.mrpack;*.zip)|*.mrpack;*.zip|All files (*.*)|*.*'; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { [Console]::Out.Write($d.FileName) }"
            }
        };
        let script = format!("Add-Type -AssemblyName System.Windows.Forms; {body}");
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-STA", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(if stderr.is_empty() {
                "PowerShell could not open the dialog".to_owned()
            } else {
                stderr
            });
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        return Ok(if path.is_empty() {
            None
        } else {
            Some(PathBuf::from(path))
        });
    }
    #[cfg(target_os = "macos")]
    {
        let script = match kind {
            PickKind::Folder => "POSIX path of (choose folder with prompt \"Choose a Minecraft instance folder\")",
            PickKind::File => "POSIX path of (choose file with prompt \"Choose a modpack file\")",
        };
        let output = std::process::Command::new("osascript")
            .args(["-e", script])
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("User canceled") || stderr.contains("-128") {
                return Ok(None);
            }
            return Err(stderr.trim().to_owned());
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        return Ok(if path.is_empty() {
            None
        } else {
            Some(PathBuf::from(path))
        });
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let (program, args): (&str, Vec<String>) = match kind {
            PickKind::Folder => (
                "zenity",
                vec![
                    "--file-selection".to_owned(),
                    "--directory".to_owned(),
                    "--title=Choose a Minecraft instance folder".to_owned(),
                ],
            ),
            PickKind::File => (
                "zenity",
                vec![
                    "--file-selection".to_owned(),
                    "--title=Choose a modpack file".to_owned(),
                    "--file-filter=Modpacks | *.mrpack *.zip".to_owned(),
                ],
            ),
        };
        let run = std::process::Command::new(program).args(&args).output();
        let output = match run {
            Ok(output) => output,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let kdialog_args: Vec<String> = match kind {
                    PickKind::Folder => vec![
                        "--getexistingdirectory".to_owned(),
                        ".".to_owned(),
                        "--title".to_owned(),
                        "Choose a Minecraft instance folder".to_owned(),
                    ],
                    PickKind::File => vec![
                        "--getopenfilename".to_owned(),
                        ".".to_owned(),
                        "*.mrpack *.zip|Modpack files".to_owned(),
                    ],
                };
                match std::process::Command::new("kdialog").args(&kdialog_args).output() {
                    Ok(output) => output,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        return Err(
                            "No native file dialog is available. Install zenity or kdialog, or type the path in the box."
                                .to_owned(),
                        );
                    }
                    Err(error) => return Err(error.to_string()),
                }
            }
            Err(error) => return Err(error.to_string()),
        };
        if !output.status.success() {
            return Ok(None);
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        return Ok(if path.is_empty() {
            None
        } else {
            Some(PathBuf::from(path))
        });
    }
    #[allow(unreachable_code)]
    {
        Err("No native file dialog is available. Type the path in the box instead.".to_owned())
    }
}

/// Open a folder in the system file manager.
fn open_path(path: &std::path::Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

fn paint_skin_region(
    painter: &egui::Painter,
    texture: &RgbaImage,
    origin: Pos2,
    scale: f32,
    tex_x: u32,
    tex_y: u32,
    width: u32,
    height: u32,
) {
    let (tex_w, tex_h) = (texture.width(), texture.height());
    if tex_x + width > tex_w || tex_y + height > tex_h {
        return;
    }
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = texture.get_pixel(tex_x + x, tex_y + y).0;
            if a < 16 {
                continue;
            }
            let rect = Rect::from_min_size(
                origin + Vec2::new(x as f32 * scale, y as f32 * scale),
                Vec2::splat(scale + 0.4),
            );
            painter.rect_filled(
                rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(r, g, b, a),
            );
        }
    }
}

/// Draw a flat, front-facing player preview from a 64x64 (or 64x32) skin texture.
fn paint_skin_body(ui: &mut egui::Ui, texture: &RgbaImage, height: f32, slim: bool) {
    let arm_w = if slim { 3u32 } else { 4u32 };
    let units_w = arm_w * 2 + 8;
    let scale = height / 32.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(units_w as f32 * scale, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let ox = |units: u32| rect.left() + units as f32 * scale;
    let oy = |units: u32| rect.top() + units as f32 * scale;
    // Right arm (left side of the picture).
    paint_skin_region(&painter, texture, Pos2::new(ox(0), oy(8)), scale, 44, 20, arm_w, 12);
    paint_skin_region(&painter, texture, Pos2::new(ox(0), oy(8)), scale, 44, 36, arm_w, 12);
    // Right leg.
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w), oy(20)), scale, 4, 20, 4, 12);
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w), oy(20)), scale, 4, 36, 4, 12);
    // Body.
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w), oy(8)), scale, 20, 20, 8, 12);
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w), oy(8)), scale, 20, 36, 8, 12);
    // Left leg.
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w + 4), oy(20)), scale, 20, 52, 4, 12);
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w + 4), oy(20)), scale, 4, 52, 4, 12);
    // Left arm.
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w + 8), oy(8)), scale, 36, 52, arm_w, 12);
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w + 8), oy(8)), scale, 52, 52, arm_w, 12);
    // Head.
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w), oy(0)), scale, 8, 8, 8, 8);
    paint_skin_region(&painter, texture, Pos2::new(ox(arm_w), oy(0)), scale, 40, 8, 8, 8);
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn err_text(error: anyhow::Error) -> String {
    format!("{error:#}")
}

fn push_log(log: &mut Vec<String>, line: String) {
    log.push(line);
    let overflow = log.len().saturating_sub(300);
    if overflow > 0 {
        log.drain(0..overflow);
    }
}

fn parse_hex(text: &str, fallback: Color32) -> Color32 {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&hex[0..2], 16),
            u8::from_str_radix(&hex[2..4], 16),
            u8::from_str_radix(&hex[4..6], 16),
        ) {
            return Color32::from_rgb(r, g, b);
        }
    }
    fallback
}

fn is_server_address(value: &str) -> bool {
    let Some((host, port)) = value.rsplit_once(':') else {
        return false;
    };
    !host.trim().is_empty()
        && !host.contains(char::is_whitespace)
        && port.parse::<u16>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_fall_back_on_bad_input() {
        assert_eq!(parse_hex("#FFD166", ACCENT), Color32::from_rgb(255, 209, 102));
        assert_eq!(parse_hex("22d3ee", ACCENT), Color32::from_rgb(34, 211, 238));
        assert_eq!(parse_hex("nope", ACCENT), ACCENT);
        assert_eq!(parse_hex("#12345", ACCENT), ACCENT);
    }

    #[test]
    fn server_address_needs_host_and_port() {
        assert!(is_server_address("play.example.com:25565"));
        assert!(is_server_address("127.0.0.1:25565"));
        assert!(!is_server_address("play.example.com"));
        assert!(!is_server_address(":25565"));
        assert!(!is_server_address("host:notaport"));
        assert!(!is_server_address("bad host:25565"));
    }

    #[test]
    fn log_keeps_only_recent_lines() {
        let mut log = Vec::new();
        for index in 0..350 {
            push_log(&mut log, format!("line {index}"));
        }
        assert_eq!(log.len(), 300);
        assert_eq!(log.first().unwrap(), "line 50");
        assert_eq!(log.last().unwrap(), "line 349");
    }

    #[test]
    fn prefs_round_trip_json() {
        let prefs = Prefs {
            username: "DevTester".into(),
            memory: "4G".into(),
            server: "play.example.com:25565".into(),
            api_url: "https://noir.example.com".into(),
            version: "1.8.9".into(),
            instance_id: "my-pack".into(),
            fabric: false,
            loader: "forge".into(),
            jvm_args: "-XX:+UseG1GC".into(),
            window_width: 1280,
            window_height: 720,
            mod_auto_update: false,
            show_log: false,
            debug_mode: true,
            fps_preset: "max".into(),
            optimize_jvm: false,
        };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert_eq!(prefs, back);
        let empty: Prefs = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.username, "Player");
        assert_eq!(empty.memory, "2G");
        assert_eq!(empty.version, config::DEFAULT_MC_VERSION);
        assert!(empty.instance_id.is_empty());
        assert!(empty.fabric);
        assert!(empty.loader.is_empty());
        assert_eq!(active_loader(&empty), Loader::Fabric);
        assert_eq!(empty.window_width, 0);
        assert!(empty.mod_auto_update);
        assert!(empty.show_log);
        assert!(!empty.debug_mode);
        assert!(empty.jvm_args.is_empty());
        assert_eq!(empty.fps_preset, "balanced");
        assert!(empty.optimize_jvm);
    }

    #[test]
    fn version_filters_group_by_type_and_search() {
        let versions = vec![
            VersionEntry {
                id: "1.21.4".into(),
                version_type: "release".into(),
                url: String::new(),
            },
            VersionEntry {
                id: "1.8.9".into(),
                version_type: "release".into(),
                url: String::new(),
            },
            VersionEntry {
                id: "24w14a".into(),
                version_type: "snapshot".into(),
                url: String::new(),
            },
            VersionEntry {
                id: "b1.7.3".into(),
                version_type: "old_beta".into(),
                url: String::new(),
            },
            VersionEntry {
                id: "a1.2.6".into(),
                version_type: "old_alpha".into(),
                url: String::new(),
            },
        ];
        let ids = |filter, search: &str| -> Vec<String> {
            filter_versions(&versions, filter, search)
                .into_iter()
                .map(|v| v.id.clone())
                .collect()
        };
        assert_eq!(ids(VersionFilter::All, "").len(), 5);
        assert_eq!(ids(VersionFilter::Release, ""), vec!["1.21.4", "1.8.9"]);
        assert_eq!(ids(VersionFilter::Snapshot, ""), vec!["24w14a"]);
        assert_eq!(ids(VersionFilter::Beta, ""), vec!["b1.7.3"]);
        assert_eq!(ids(VersionFilter::Alpha, ""), vec!["a1.2.6"]);
        assert_eq!(ids(VersionFilter::All, "1.8"), vec!["1.8.9"]);
        assert_eq!(ids(VersionFilter::Release, "24w"), Vec::<String>::new());
        assert_eq!(ids(VersionFilter::All, "B1.7"), vec!["b1.7.3"]);
    }

    #[test]
    fn long_labels_are_shortened() {
        assert_eq!(truncate("1.21.4", 24), "1.21.4");
        let cut = truncate("abcdefghij", 5);
        assert_eq!(cut.chars().count(), 5);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn sky_paint_pacing_follows_window_focus() {
        let ctx = egui::Context::default();
        let delay_for = |focused: bool| -> Option<Duration> {
            let input = egui::RawInput {
                focused,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 720.0))),
                ..Default::default()
            };
            let mut delay = None;
            let _ = ctx.run(input, |ctx| delay = sky_repaint_delay(ctx));
            delay
        };
        assert_eq!(delay_for(true), Some(Duration::from_millis(33)));
        assert_eq!(delay_for(false), Some(Duration::from_millis(200)));
    }

    #[test]
    fn client_icon_is_valid_with_clear_corners() {
        let icon = app_icon().expect("client icon decodes");
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        let alpha = |x: usize, y: usize| icon.rgba[(y * 256 + x) * 4 + 3];
        assert!(alpha(0, 0) < 8 && alpha(255, 0) < 8, "top corners are clear");
        assert!(
            alpha(0, 255) < 8 && alpha(255, 255) < 8,
            "bottom corners are clear"
        );
        assert!(alpha(128, 128) > 200, "the center is solid");
        assert!(alpha(6, 128) > 200, "the middle of the left edge is solid");
        // The silver N has many bright pixels.
        let bright = icon
            .rgba
            .chunks_exact(4)
            .filter(|p| p[0] > 200 && p[1] > 200 && p[2] > 200 && p[3] > 200)
            .count();
        assert!(bright > 1000, "bright logo pixels: {bright}");
    }

    #[test]
    fn ico_holds_all_sizes_with_safe_frames() {
        const ICO: &[u8] = include_bytes!("../assets/noir-icon.ico");
        let u16_at = |bytes: &[u8], at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let u32_at = |bytes: &[u8], at: usize| {
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        assert_eq!(u16_at(ICO, 0), 0);
        assert_eq!(u16_at(ICO, 2), 1);
        let count = u16_at(ICO, 4) as usize;
        assert_eq!(count, 7);
        let mut sizes = Vec::new();
        for index in 0..count {
            let at = 6 + index * 16;
            let width = if ICO[at] == 0 { 256 } else { usize::from(ICO[at]) };
            let height = if ICO[at + 1] == 0 { 256 } else { usize::from(ICO[at + 1]) };
            assert_eq!(width, height);
            let bytes = u32_at(ICO, at + 8) as usize;
            let offset = u32_at(ICO, at + 12) as usize;
            assert!(offset + bytes <= ICO.len());
            let frame = &ICO[offset..offset + bytes];
            if width == 256 {
                assert!(frame.starts_with(b"\x89PNG\r\n\x1a\n"), "256 px frame is a PNG");
            } else {
                // Small sizes use a bitmap frame (BITMAPINFOHEADER) for older tools.
                assert_eq!(u32_at(frame, 0), 40);
                assert_eq!(u32_at(frame, 4) as usize, width);
                assert_eq!(u32_at(frame, 8) as usize, height * 2);
                assert_eq!(u16_at(frame, 14), 32);
            }
            sizes.push(width);
        }
        assert_eq!(sizes, vec![16, 24, 32, 48, 64, 128, 256]);
    }

    #[test]
    fn sidebar_wordmark_is_clear_and_wide() {
        let image = decode_png(LOGO_PNG).expect("wordmark decodes");
        let (width, height) = image.dimensions();
        assert_eq!((width, height), (768, 160));
        // Every edge and corner is clear, so the picture sits cleanly on the dark sidebar.
        for x in 0..width {
            assert_eq!(image.get_pixel(x, 0)[3], 0, "top edge {x}");
            assert_eq!(image.get_pixel(x, height - 1)[3], 0, "bottom edge {x}");
        }
        for y in 0..height {
            assert_eq!(image.get_pixel(0, y)[3], 0, "left edge {y}");
            assert_eq!(image.get_pixel(width - 1, y)[3], 0, "right edge {y}");
        }
        // The art stays inside a thin even margin, so no letter is clipped and the
        // N lines up with the menu column below.
        let mut min_x = width;
        let mut max_x = 0;
        let mut min_y = height;
        let mut max_y = 0;
        for (x, y, pixel) in image.enumerate_pixels() {
            if pixel[3] > 24 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        assert!(min_x >= 1 && min_y >= 1, "art starts inside: {min_x},{min_y}");
        assert!(
            max_x <= width - 2 && max_y <= height - 2,
            "art ends inside: {max_x},{max_y}"
        );
        assert!(min_x <= 4 && min_y <= 4, "art starts near the corner: {min_x},{min_y}");
        // Silver letters: many solid and bright pixels.
        let solid = image.pixels().filter(|p| p[3] > 200).count();
        let bright = image
            .pixels()
            .filter(|p| p[3] > 200 && p[0] > 180 && p[1] > 180 && p[2] > 180)
            .count();
        assert!(solid > 2000, "solid pixels: {solid}");
        assert!(bright > 500, "bright pixels: {bright}");
    }

    #[test]
    fn brand_paints_the_wordmark_across_the_sidebar() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let logo = load_logo_texture(&ctx).expect("wordmark texture");
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 720.0))),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::SidePanel::left("brand-test")
                .exact_width(224.0)
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(SIDEBAR_BG)
                        .inner_margin(Margin::symmetric(16, 18)),
                )
                .show(ctx, |ui| draw_brand(ui, Some(&logo)));
        });
        let mut images = Vec::new();
        for clipped in &output.shapes {
            collect_textured_rect(&clipped.shape, logo.id(), &mut images);
        }
        assert_eq!(images.len(), 1, "one wordmark picture");
        let rect = images[0];
        assert!((rect.width() - 192.0).abs() < 0.01, "width {}", rect.width());
        assert!((rect.height() - 40.0).abs() < 0.01, "height {}", rect.height());
        assert!((rect.left() - 16.0).abs() < 0.01, "left {}", rect.left());
        assert!((rect.top() - 18.0).abs() < 0.01, "top {}", rect.top());
    }

    fn collect_textured_rect(
        shape: &egui::epaint::Shape,
        texture: egui::TextureId,
        out: &mut Vec<Rect>,
    ) {
        match shape {
            egui::epaint::Shape::Mesh(mesh) => {
                if mesh.texture_id == texture {
                    let mut rect = Rect::NOTHING;
                    for vertex in &mesh.vertices {
                        rect.extend_with(vertex.pos);
                    }
                    out.push(rect);
                }
            }
            egui::epaint::Shape::Vec(shapes) => {
                for inner in shapes {
                    collect_textured_rect(inner, texture, out);
                }
            }
            _ => {}
        }
    }

    fn test_app(tab: Tab, account: Option<Account>) -> NoirApp {
        let prefs = Prefs::default();
        let mut app = NoirApp {
            tab,
            saved_prefs: prefs.clone(),
            local_form: LocalForm::new(&prefs.version),
            prefs,
            account,
            launching: false,
            game_running: false,
            launch_rx: None,
            launch_log: Vec::new(),
            launch_error: None,
            link_rx: None,
            link_cancel: None,
            link_code: None,
            link_error: None,
            cosmetics_rx: None,
            cosmetics_loading: false,
            cosmetics: None,
            cosmetics_error: None,
            servers_rx: None,
            servers_loading: false,
            servers_loaded: true,
            servers: Vec::new(),
            servers_error: None,
            version_filter: VersionFilter::All,
            version_search: String::new(),
            versions_rx: None,
            versions_loading: false,
            versions_loaded: true,
            versions: Vec::new(),
            versions_error: None,
            mods_tab: ModsTab::Installed,
            mod_search: String::new(),
            mod_category: "all".to_owned(),
            mod_sort: "relevance".to_owned(),
            mod_results: Vec::new(),
            mod_results_error: None,
            mod_search_rx: None,
            mod_searching: false,
            mod_searched: true,
            mod_results_version: String::new(),
            open_project: None,
            mod_versions: Vec::new(),
            mod_versions_loading: false,
            mod_versions_error: None,
            mod_versions_rx: None,
            mod_install_rx: None,
            mod_installing: None,
            mod_message: None,
            mods_installed: Vec::new(),
            mods_installed_error: None,
            mod_local_path: String::new(),
            profiles: ModProfiles::default(),
            profile_name: String::new(),
            profile_code_in: String::new(),
            mod_curseforge: false,
            cf_results: Vec::new(),
            cf_results_error: None,
            cf_search_rx: None,
            cf_searching: false,
            cf_searched: false,
            cf_open_mod: None,
            cf_files: Vec::new(),
            cf_files_loading: false,
            cf_files_error: None,
            cf_files_rx: None,
            cf_key_input: String::new(),
            cf_key_message: None,
            settings_message: None,
            skin_library: SkinLibrary::default(),
            skin_player_input: String::new(),
            skin_name_input: String::new(),
            skin_model: "auto".to_owned(),
            skin_file_path: String::new(),
            skin_preview_id: None,
            skin_texture: None,
            skin_busy: false,
            skin_rx: None,
            skin_message: None,
            capes: Vec::new(),
            capes_rx: None,
            capes_loading: false,
            capes_error: None,
            capes_loaded: true,
            capes_message: None,
            servers_view: ServersView::Hosted,
            local_servers: Vec::new(),
            local_create_rx: None,
            local_creating: false,
            local_message: None,
            local_process: None,
            local_pending_delete: None,
            local_console: String::new(),
            imported_instances: Vec::new(),
            instance_folder_input: String::new(),
            instance_folder_plan: None,
            instance_folder_error: None,
            instance_name_edit: String::new(),
            instance_version_edit: String::new(),
            instance_loader_edit: Loader::Fabric,
            instance_loader_version_edit: String::new(),
            instance_loader_required: false,
            instance_selection: ImportSelection::default(),
            modpack_input: String::new(),
            modpack_plan: None,
            modpack_error: None,
            modpack_name_edit: String::new(),
            import_rx: None,
            import_busy: None,
            import_progress: String::new(),
            instance_message: None,
            instance_pending_delete: None,
            sky: None,
            logo: None,
        };
        app.mod_results_version = app.prefs.version.clone();
        app
    }

    fn frame_text(app: &mut NoirApp, ctx: &egui::Context) -> String {
        // Tall viewport so scrolled pages below the fold are laid out for text checks.
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 1600.0))),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| app.ui(ctx));
        let mut text = String::new();
        for clipped in &output.shapes {
            collect_text(&clipped.shape, &mut text);
        }
        text
    }

    fn collect_text(shape: &egui::epaint::Shape, out: &mut String) {
        match shape {
            egui::epaint::Shape::Text(text_shape) => {
                out.push_str(text_shape.galley.text());
                out.push('\n');
            }
            egui::epaint::Shape::Vec(shapes) => {
                for inner in shapes {
                    collect_text(inner, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn loader_choice_drives_labels_and_compat_fabric_flag() {
        let mut prefs = Prefs::default();
        assert_eq!(active_loader(&prefs), Loader::Fabric);
        assert_eq!(loader_label(Loader::Forge), "Forge");
        assert_eq!(loader_label(Loader::Quilt), "Quilt Loader + mods");
        prefs.instance_id = "pack".into();
        set_loader(&mut prefs, Loader::NeoForge);
        assert_eq!(prefs.loader, "neoforge");
        assert!(prefs.fabric);
        assert!(prefs.instance_id.is_empty());
        assert_eq!(loader_label(active_loader(&prefs)), "NeoForge");
        set_loader(&mut prefs, Loader::Vanilla);
        assert_eq!(active_loader(&prefs), Loader::Vanilla);
        assert!(!prefs.fabric);
        prefs.loader = String::new();
        assert_eq!(active_loader(&prefs), Loader::Vanilla);
        prefs.fabric = true;
        assert_eq!(active_loader(&prefs), Loader::Fabric);
    }

    #[test]
    fn vanilla_add_mods_page_asks_for_a_loader() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = test_app(Tab::AddMods, None);
        set_loader(&mut app.prefs, Loader::Vanilla);
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("Choose a mod loader first"));
        assert!(!text.contains("No mods found"));
    }

    #[test]
    fn curseforge_source_renders_switch_and_prompt() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = test_app(Tab::AddMods, None);
        app.mod_curseforge = true;
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("MOD SITE"));
        assert!(text.contains("Modrinth"));
        assert!(text.contains("CurseForge"));
        assert!(text.contains("CATEGORIES"));
        assert!(text.contains("All categories"));
        assert!(text.contains("Optimization"));
        assert!(text.contains("Press Search to browse CurseForge mods."));
    }

    #[test]
    fn category_labels_are_readable() {
        assert_eq!(mods::category_label("all"), "All categories");
        assert_eq!(mods::category_label("worldgen"), "World Gen");
        assert_eq!(mods::category_label("optimization"), "Optimization");
        assert_eq!(mods::category_label("custom"), "custom");
    }

    #[test]
    fn version_page_shows_more_than_four_hundred_versions() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = test_app(Tab::Versions, None);
        app.versions = (0..450)
            .map(|index| VersionEntry {
                id: format!("1.0.{index}"),
                version_type: "release".into(),
                url: String::new(),
            })
            .collect();
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("1.0.449"));
        assert!(!text.contains("Showing 400"));
    }

    #[test]
    fn finished_background_requests_keep_their_result_after_channel_closes() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = test_app(Tab::Versions, None);
        app.versions_loaded = false;
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(vec![VersionEntry {
            id: "1.20.1".into(),
            version_type: "release".into(),
            url: String::new(),
        }]))
        .unwrap();
        drop(tx);
        app.versions_rx = Some(rx);
        app.versions_loading = true;
        app.mod_searched = false;
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Vec::new())).unwrap();
        drop(tx);
        app.mod_search_rx = Some(rx);
        app.mod_searching = true;
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Vec::new())).unwrap();
        drop(tx);
        app.cf_search_rx = Some(rx);
        app.cf_searching = true;

        app.poll_channels(&ctx);

        assert!(app.versions_error.is_none());
        assert!(app.versions_loaded);
        assert_eq!(app.versions.len(), 1);
        assert!(app.mod_results_error.is_none());
        assert!(app.mod_searched);
        assert!(app.cf_results_error.is_none());
    }

    fn sample_imported(name: &str, loader: Loader, loader_version: Option<&str>) -> ImportedInstance {
        ImportedInstance {
            id: "sample-pack".into(),
            dir: PathBuf::from("C:/Noir/instances/imported/sample-pack"),
            meta: instances::InstanceMeta {
                name: name.into(),
                mc_version: "1.20.1".into(),
                loader,
                loader_version: loader_version.map(str::to_owned),
                source: "CurseForge".into(),
                source_path: "C:/Packs/sample.zip".into(),
                pack_version: Some("2.4.0".into()),
                imported_at: 0,
                imported: vec!["mods".into(), "config".into()],
            },
        }
    }

    #[test]
    fn folder_preview_clears_old_loader_version_and_requires_loader_for_unknown_mods() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "noir-gui-import-test-{}-{stamp}",
            std::process::id()
        ));
        let forge = root.join("Forge Pack");
        fs::create_dir_all(forge.join("mods")).unwrap();
        fs::write(
            forge.join("minecraftinstance.json"),
            br#"{"name":"Forge Pack","gameVersion":"1.20.1","baseModLoader":{"name":"forge-47.2.0"}}"#,
        )
        .unwrap();
        fs::write(forge.join("mods/jei.jar"), b"not a real jar").unwrap();

        let mut app = test_app(Tab::Instances, None);
        app.instance_folder_input = forge.display().to_string();
        app.check_instance_folder();
        assert!(app.instance_folder_plan.is_some());
        assert_eq!(app.instance_loader_edit, Loader::Forge);
        assert_eq!(app.instance_loader_version_edit, "47.2.0");
        assert!(!app.instance_loader_required);
        app.pick_instance_loader(Loader::Fabric);
        assert_eq!(app.instance_loader_edit, Loader::Fabric);
        assert!(app.instance_loader_version_edit.is_empty());
        app.pick_instance_loader(Loader::Fabric);
        assert!(app.instance_loader_version_edit.is_empty());

        let unknown = root.join("Unknown Pack");
        fs::create_dir_all(unknown.join("mods")).unwrap();
        fs::write(unknown.join("mods/mystery.jar"), b"not a real jar").unwrap();
        app.instance_folder_input = unknown.display().to_string();
        app.check_instance_folder();
        assert!(app.instance_loader_required);
        assert_eq!(app.instance_loader_edit, Loader::Vanilla);
        assert!(app
            .instance_folder_error
            .as_deref()
            .unwrap()
            .contains("No mod loader was detected"));
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("No mod loader was detected"));

        app.instance_loader_required = true;
        app.pick_instance_loader(Loader::Fabric);
        assert!(!app.instance_loader_required);
        assert!(app.instance_folder_error.is_none());

        // Picking Vanilla again must not let mods with no detected loader pass.
        app.pick_instance_loader(Loader::Vanilla);
        assert!(app.instance_loader_required);
        assert!(app
            .instance_folder_error
            .as_deref()
            .unwrap()
            .contains("No mod loader was detected"));
        app.pick_instance_loader(Loader::Quilt);
        assert!(!app.instance_loader_required);
        assert!(app.instance_folder_error.is_none());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn imported_instance_card_renders_and_becomes_selected() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = test_app(Tab::Instances, None);
        app.imported_instances = vec![sample_imported("Better Adventure", Loader::Forge, Some("47.2.0"))];
        app.prefs.instance_id = "sample-pack".into();
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("Better Adventure"));
        assert!(text.contains("Minecraft 1.20.1 · Forge 47.2.0"));
        assert!(text.contains("Pack version 2.4.0"));
        assert!(text.contains("SELECTED"));
        assert!(text.contains("Use normal version"));
        assert!(text.contains("Open folder"));
        assert!(text.contains("Confirm delete") == false);

        app.instance_pending_delete = Some("sample-pack".into());
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("Confirm delete"));
        assert!(text.contains("Cancel"));
    }

    #[test]
    fn selected_imported_instance_cards_on_home_and_settings() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = test_app(Tab::Home, None);
        app.imported_instances = vec![sample_imported("Better Adventure", Loader::Forge, Some("47.2.0"))];
        app.prefs.instance_id = "sample-pack".into();
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("SELECTED INSTANCE"));
        assert!(text.contains("Better Adventure"));
        assert!(text.contains("Manage instances"));
        assert!(text.contains("INSTANCE"));

        app.tab = Tab::Settings;
        app.versions_loaded = true;
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("Imported instance active: Better Adventure"));
        assert!(text.contains("Apply to this instance"));
        assert!(text.contains("Active instance"));
    }

    #[test]
    fn every_tab_renders_without_an_account() {
        for tab in [
            Tab::Home,
            Tab::Versions,
            Tab::Instances,
            Tab::AddMods,
            Tab::Mods,
            Tab::Skins,
            Tab::Cosmetics,
            Tab::Servers,
            Tab::Settings,
        ] {
            let ctx = egui::Context::default();
            configure_style(&ctx);
            let mut app = test_app(tab, None);
            let _ = frame_text(&mut app, &ctx);
            let text = frame_text(&mut app, &ctx);
            assert!(text.contains("NOIR"), "sidebar missing on {tab:?} tab");
            assert!(text.contains("Settings"), "menu missing on {tab:?} tab");
            match tab {
                Tab::Home => {
                    assert!(text.contains("PLAY"));
                    assert!(text.contains("Username"));
                    assert!(text.contains("Choose version"));
                    assert!(text.contains("LAUNCH LOG"));
                    assert!(text.contains("Minecraft, made yours."));
                }
                Tab::Versions => {
                    assert!(text.contains("Versions"));
                    assert!(text.contains("All"));
                    assert!(text.contains("Releases"));
                    assert!(text.contains("Snapshots"));
                    assert!(text.contains("Java 21 or newer"));
                }
                Tab::Instances => {
                    assert!(text.contains("Instances & modpacks"));
                    assert!(text.contains("ADD A MINECRAFT INSTANCE"));
                    assert!(text.contains("ADD A MODPACK FILE"));
                    assert!(text.contains("IMPORTED INSTANCES"));
                    assert!(text.contains("No imported instances yet"));
                    assert!(text.contains("Choose folder"));
                    assert!(text.contains("Choose file"));
                }
                Tab::AddMods => {
                    assert!(text.contains("Add Mods"));
                    assert!(text.contains("MOD SITE"));
                    assert!(text.contains("Modrinth"));
                    assert!(text.contains("CurseForge"));
                    assert!(text.contains("CATEGORIES"));
                    assert!(text.contains("All categories"));
                    assert!(text.contains("Optimization"));
                    assert!(text.contains("No mods found"));
                }
                Tab::Mods => {
                    assert!(text.contains("Add Mods"));
                    assert!(text.contains("Installed"));
                    assert!(text.contains("Profiles"));
                    assert!(text.contains("INSTANCE MODS"));
                }
                Tab::Skins => {
                    assert!(text.contains("SKIN LIBRARY"));
                    assert!(text.contains("CAPES"));
                    assert!(text.contains("Add skin"));
                    assert!(text.contains("No skins saved yet"));
                }
                Tab::Cosmetics => {
                    assert!(text.contains("No account linked"));
                    assert!(text.contains("Go to Settings"));
                }
                Tab::Servers => {
                    assert!(text.contains("No account linked"));
                    assert!(text.contains("This PC (local)"));
                }
                Tab::Settings => {
                    assert!(text.contains("Link account"));
                    assert!(text.contains("WEB PANEL URL"));
                    assert!(text.contains("Not linked"));
                    assert!(text.contains("Repair game files"));
                    assert!(text.contains("Window size"));
                    assert!(text.contains("JVM arguments"));
                    assert!(text.contains("CURSEFORGE API KEY"));
                    assert!(text.contains("Forge"));
                }
            }
        }
    }

    #[test]
    fn local_servers_view_renders_create_form() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = test_app(Tab::Servers, None);
        app.servers_view = ServersView::Local;
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("CREATE A SERVER ON THIS PC"));
        assert!(text.contains("I accept the Minecraft EULA"));
        assert!(text.contains("Create server"));
        assert!(text.contains("No local servers yet"));
    }

    #[test]
    fn launch_tips_mention_java_repair_and_log() {
        let tips = launch_error_tips("1.8.9");
        assert!(tips.iter().any(|tip| tip.contains("Java 8")));
        assert!(tips.iter().any(|tip| tip.contains("Repair game files")));
        assert!(tips.iter().any(|tip| tip.contains("Copy log")));
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1500), "1.5k");
        assert_eq!(format_count(2_300_000), "2.3M");
    }

    #[test]
    fn version_page_lists_all_versions_and_marks_the_selected_one() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = test_app(Tab::Versions, None);
        app.versions = vec![
            VersionEntry {
                id: "1.21.4".into(),
                version_type: "release".into(),
                url: String::new(),
            },
            VersionEntry {
                id: "1.8.9".into(),
                version_type: "release".into(),
                url: String::new(),
            },
            VersionEntry {
                id: "b1.7.3".into(),
                version_type: "old_beta".into(),
                url: String::new(),
            },
        ];
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("1.21.4"));
        assert!(text.contains("1.8.9"));
        assert!(text.contains("b1.7.3"));
        assert!(text.contains("SELECTED"));
        assert!(text.contains("Java 8"));
        assert!(text.contains("Old beta"));
    }

    #[test]
    fn linked_pages_render_account_cosmetics_and_servers() {
        let account = Account {
            token: "test-token".into(),
            label: Some("Alex".into()),
            api_url: Some("http://127.0.0.1:9".into()),
            ..Default::default()
        };

        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut app = test_app(Tab::Settings, Some(account.clone()));
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("Linked as Alex"));
        assert!(text.contains("Sync cosmetics now"));
        assert!(text.contains("Sign out"));
        assert!(!text.contains("test-token"), "token must never be shown");

        let mut app = test_app(Tab::Cosmetics, Some(account.clone()));
        app.cosmetics = Some(CosmeticsFile {
            equipped: Some("nova-halo".into()),
            cosmetics: vec![
                Cosmetic {
                    id: "nova-halo".into(),
                    name: "Nova Halo".into(),
                    style: "halo".into(),
                    primary: "#FFD166".into(),
                    secondary: "#FFF4C2".into(),
                },
                Cosmetic {
                    id: "ember-wings".into(),
                    name: "Ember Wings".into(),
                    style: "wings".into(),
                    primary: "#FB7185".into(),
                    secondary: "#F97316".into(),
                },
            ],
        });
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("Nova Halo"));
        assert!(text.contains("Ember Wings"));
        assert!(text.contains("EQUIPPED"));
        assert!(text.contains("Open web panel"));

        let mut app = test_app(Tab::Servers, Some(account));
        app.servers = vec![
            ServerInfo {
                id: "srv1".into(),
                name: "Friday Night".into(),
                status: "online".into(),
                address: Some("play.example.com:25565".into()),
                port: Some(25565),
                version: Some("1.21.4".into()),
                memory_mb: Some(2048),
                max_players: Some(10),
            },
            ServerInfo {
                id: "srv2".into(),
                name: "Test World".into(),
                status: "stopped".into(),
                address: None,
                port: Some(25566),
                version: None,
                memory_mb: None,
                max_players: None,
            },
        ];
        let _ = frame_text(&mut app, &ctx);
        let text = frame_text(&mut app, &ctx);
        assert!(text.contains("Friday Night"));
        assert!(text.contains("ONLINE"));
        assert!(text.contains("play.example.com:25565"));
        assert!(text.contains("Join"));
        assert!(text.contains("Test World"));
        assert!(text.contains("OFFLINE"));
        assert!(text.contains("localhost:25566"));
    }

    #[test]
    fn api_base_pref_wins_over_account() {
        let mut prefs = Prefs::default();
        let account = Account {
            token: "t".into(),
            api_url: Some("https://saved.example".into()),
            ..Default::default()
        };
        let base = api_base(&prefs, Some(&account));
        assert!(base == "https://saved.example" || base.starts_with("http://localhost"));
        prefs.api_url = "https://custom.example/".into();
        assert_eq!(api_base(&prefs, Some(&account)), "https://custom.example");
    }
}

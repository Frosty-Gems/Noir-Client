//! Desktop window for the Noir launcher (eframe / egui).
//!
//! The window wraps the same library code the `noir` CLI uses. It has a
//! Feather-style layout: a slim sidebar, a Home hero with the big Play button,
//! a Versions page with every Minecraft version from Mojang, plus cosmetics,
//! servers, and settings pages.

use crate::actions;
use crate::api::{self, ServerInfo};
use crate::config::{self, Account, Cosmetic, CosmeticsFile};
use crate::minecraft::{self, VersionEntry};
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
const CARD: Color32 = Color32::from_rgb(20, 20, 36);
const CARD_HOVER: Color32 = Color32::from_rgb(30, 30, 54);
const CARD_HI: Color32 = Color32::from_rgb(31, 27, 64);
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
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Noir Launcher")
            .with_app_id("noir-launcher")
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([900.0, 620.0]),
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
    #[serde(default = "default_fabric")]
    fabric: bool,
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
            fabric: default_fabric(),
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

/// Short loader label for the chosen version, for example `Fabric 0.20.1 + FPS mods`.
fn loader_label(fabric: bool) -> String {
    if fabric {
        format!("Fabric {} + FPS mods", config::DEFAULT_FABRIC_LOADER)
    } else {
        "Vanilla".to_owned()
    }
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    Versions,
    Cosmetics,
    Servers,
    Settings,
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

type CosmeticsResult = Result<CosmeticsFile, String>;
type ServersResult = Result<Vec<ServerInfo>, String>;
type VersionsResult = Result<Vec<VersionEntry>, String>;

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
}

impl NoirApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);
        let prefs = load_prefs();
        let account = config::load_account().ok().flatten();
        Self {
            tab: Tab::Home,
            saved_prefs: prefs.clone(),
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
        }
    }

    fn busy(&self) -> bool {
        self.launch_rx.is_some()
            || self.link_rx.is_some()
            || self.cosmetics_rx.is_some()
            || self.servers_rx.is_some()
            || self.versions_rx.is_some()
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
                        cosmetics_result = Some(Err(
                            "The cosmetics request stopped unexpectedly.".to_owned()
                        ));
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
                        servers_result = Some(Err(
                            "The server list request stopped unexpectedly.".to_owned()
                        ));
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
                        versions_result = Some(Err(
                            "The version list request stopped unexpectedly.".to_owned()
                        ));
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
        let version = self.prefs.version.trim().to_owned();
        if version.is_empty() {
            let message = "Choose a Minecraft version first.";
            self.launch_error = Some(message.to_owned());
            self.launch_log.clear();
            push_log(&mut self.launch_log, format!("Error: {message}"));
            return;
        }
        let fabric = self.prefs.fabric;

        self.launching = true;
        self.launch_error = None;
        self.launch_log.clear();
        push_log(
            &mut self.launch_log,
            format!(
                "Preparing Minecraft {version} with {}...",
                loader_label(fabric)
            ),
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
                let game_dir = config::instance_dir(&version);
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
                let plan = minecraft::prepare(
                    &client,
                    &game_dir,
                    &version,
                    if fabric {
                        Some(config::DEFAULT_FABRIC_LOADER)
                    } else {
                        None
                    },
                    fabric,
                    &auth,
                    &memory,
                    server,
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
        ui.horizontal(|ui| {
            draw_logo(ui);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(RichText::new("NOIR").strong().size(20.0).color(TEXT));
                ui.label(RichText::new("CLIENT").strong().size(10.0).color(CYAN));
            });
        });
        ui.add_space(24.0);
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
            (Tab::Cosmetics, NavIcon::Cosmetics, "Cosmetics"),
            (Tab::Servers, NavIcon::Servers, "Servers"),
            (Tab::Settings, NavIcon::Settings, "Settings"),
        ] {
            if nav_button(ui, icon, label, self.tab == tab) {
                self.tab = tab;
            }
            ui.add_space(4.0);
        }

        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.label(
                RichText::new(format!("Noir Launcher v{}", env!("CARGO_PKG_VERSION")))
                    .size(11.0)
                    .color(MUTED),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Minecraft {} · {}",
                    self.prefs.version,
                    if self.prefs.fabric { "Fabric" } else { "Vanilla" }
                ))
                .size(11.5)
                .color(MUTED),
            );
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
        ui.columns(3, |cols| {
            card(&mut cols[0], |ui| {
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
                ui.checkbox(
                    &mut self.prefs.fabric,
                    RichText::new("Fabric + FPS mods").size(13.5).color(TEXT),
                );
                ui.label(
                    RichText::new("Fabric is added when it is available for the version.")
                        .size(11.5)
                        .color(MUTED),
                );
                ui.add_space(8.0);
                if secondary_button(ui, "Choose version") {
                    open_versions = true;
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

        if let Some(error) = self.launch_error.clone() {
            ui.add_space(14.0);
            egui::Frame::new()
                .fill(Color32::from_rgb(46, 22, 28))
                .corner_radius(14)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(120, 50, 60)))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new(error).size(13.0).color(RED));
                });
        }

        ui.add_space(14.0);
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

    /// The big banner with the Play button, like the home screen of a modern launcher.
    fn hero(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let width = ui.available_width();
        let height = 232.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let compact = rect.width() < 760.0;

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(22), Color32::from_rgb(24, 21, 52));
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
        let line = format!(
            "{} · {}",
            self.prefs.version,
            loader_label(self.prefs.fabric)
        );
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
        let mut chips: Vec<(String, Color32)> = vec![(
            version_type_for_pill(&self.prefs.version),
            ACCENT_HOVER,
        )];
        if self.prefs.fabric {
            chips.push(("FPS MODS".to_owned(), GREEN));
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
            format!(
                "Minecraft {} · {}",
                self.prefs.version,
                if self.prefs.fabric { "Fabric" } else { "Vanilla" }
            ),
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
                            loader_label(self.prefs.fabric)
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
                let total = list.len();
                let limit = 400usize;
                let shown = total.min(limit);
                let spacing = 12.0;
                let cell_width = ((ui.available_width() - spacing) / 2.0).max(180.0);
                let mut chosen: Option<String> = None;
                egui::Grid::new("versions_grid")
                    .num_columns(2)
                    .spacing([spacing, 10.0])
                    .show(ui, |ui| {
                        for (index, version) in list.iter().take(shown).enumerate() {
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
                }
                if total > shown {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "Showing {shown} of {total} versions. Use search to find the rest."
                        ))
                        .size(12.0)
                        .color(MUTED),
                    );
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
            "Minecraft servers on your Noir account. Start, stop and create servers in the web panel.",
        );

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
    // Settings page
    // -----------------------------------------------------------------------

    fn account_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(
            ui,
            "Settings",
            "Link the launcher to your Noir account, set the web panel address, and see where files live.",
        );

        let mut do_start_link = false;
        let mut do_cancel_link = false;
        let mut do_sign_out = false;
        let mut do_open_page = false;
        let mut open_url: Option<String> = None;
        let mut do_sync_now = false;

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
                let fabric = self.prefs.fabric;
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Change").size(12.0).color(TEXT),
                        )
                        .fill(CARD_HOVER)
                        .stroke(Stroke::new(1.0_f32, BORDER))
                        .corner_radius(8)
                        .min_size(Vec2::new(0.0, 24.0)),
                    )
                    .clicked()
                {
                    open_versions = true;
                }
                let _ = fabric;
            });
            ui.label(
                RichText::new(format!("Loader: {}", loader_label(self.prefs.fabric)))
                    .size(12.0)
                    .color(MUTED),
            );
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
            section_label(ui, "THIS COMPUTER");
            path_row(
                ui,
                "Instances folder",
                &config::noir_root().join("instances").display().to_string(),
            );
            let version_dir = config::instance_dir(&self.prefs.version);
            path_row(ui, "This version", &version_dir.display().to_string());
            path_row(
                ui,
                "Cosmetic config",
                &config::cosmetics_path(&version_dir).display().to_string(),
            );
            path_row(ui, "Account file", &config::account_path().display().to_string());
            ui.label(
                RichText::new("Each Minecraft version gets its own instance folder. Set NOIR_HOME to move everything.")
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

        egui::SidePanel::left("sidebar")
            .exact_width(224.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(16, 18)),
            )
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::symmetric(26, 18)))
            .show(ctx, |ui| {
                paint_backdrop(ui);
                self.top_bar(ui);
                ui.add_space(10.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Home => self.play_page(ui, ctx),
                        Tab::Versions => self.versions_page(ui, ctx),
                        Tab::Cosmetics => self.cosmetics_page(ui, ctx),
                        Tab::Servers => self.servers_page(ui, ctx),
                        Tab::Settings => self.account_page(ui, ctx),
                    });
            });

        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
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

fn paint_backdrop(ui: &egui::Ui) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, BG);
    painter.circle_filled(
        rect.right_top() + Vec2::new(-80.0, 40.0),
        280.0,
        Color32::from_rgba_unmultiplied(124, 92, 255, 16),
    );
    painter.circle_filled(
        rect.left_bottom() + Vec2::new(60.0, -50.0),
        260.0,
        Color32::from_rgba_unmultiplied(56, 214, 255, 10),
    );
}

fn draw_logo(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(40.0, 40.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(13), ACCENT);
    let top = Rect::from_min_size(
        rect.min + Vec2::new(3.0, 3.0),
        Vec2::new(rect.width() - 6.0, 15.0),
    );
    painter.rect_filled(
        top,
        CornerRadius::same(10),
        Color32::from_rgba_unmultiplied(255, 255, 255, 28),
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "N",
        FontId::proportional(24.0),
        WHITE,
    );
    painter.circle_filled(Pos2::new(rect.right() - 3.0, rect.top() + 3.0), 4.5, CYAN);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavIcon {
    Home,
    Versions,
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
            fabric: false,
        };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert_eq!(prefs, back);
        let empty: Prefs = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.username, "Player");
        assert_eq!(empty.memory, "2G");
        assert_eq!(empty.version, config::DEFAULT_MC_VERSION);
        assert!(empty.fabric);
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

    fn test_app(tab: Tab, account: Option<Account>) -> NoirApp {
        let prefs = Prefs::default();
        NoirApp {
            tab,
            saved_prefs: prefs.clone(),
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
        }
    }

    fn frame_text(app: &mut NoirApp, ctx: &egui::Context) -> String {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 720.0))),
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
    fn every_tab_renders_without_an_account() {
        for tab in [
            Tab::Home,
            Tab::Versions,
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
                Tab::Cosmetics => {
                    assert!(text.contains("No account linked"));
                    assert!(text.contains("Go to Settings"));
                }
                Tab::Servers => {
                    assert!(text.contains("No account linked"));
                }
                Tab::Settings => {
                    assert!(text.contains("Link account"));
                    assert!(text.contains("WEB PANEL URL"));
                    assert!(text.contains("Not linked"));
                }
            }
        }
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

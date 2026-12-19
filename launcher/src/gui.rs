//! Desktop window for the Noir launcher (eframe / egui).
//!
//! The window wraps the same library code the `noir` CLI uses: Play runs
//! Minecraft setup and launch in a background thread, the account page links
//! with the web panel through the device code flow, and the cosmetics and
//! servers pages read from the Noir API.

use crate::actions;
use crate::api::{self, ServerInfo};
use crate::config::{self, Account, Cosmetic, CosmeticsFile};
use crate::minecraft;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Margin, RichText, Sense,
    Stroke, TextStyle, Vec2,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const BG: Color32 = Color32::from_rgb(11, 10, 18);
const PANEL: Color32 = Color32::from_rgb(17, 15, 27);
const CARD: Color32 = Color32::from_rgb(25, 22, 40);
const CARD_HOVER: Color32 = Color32::from_rgb(35, 31, 56);
const INPUT_BG: Color32 = Color32::from_rgb(9, 8, 15);
const BORDER: Color32 = Color32::from_rgb(45, 40, 68);
const TEXT: Color32 = Color32::from_rgb(236, 234, 245);
const MUTED: Color32 = Color32::from_rgb(148, 143, 175);
const ACCENT: Color32 = Color32::from_rgb(139, 92, 246);
const ACCENT_HOVER: Color32 = Color32::from_rgb(158, 118, 252);
const CYAN: Color32 = Color32::from_rgb(34, 211, 238);
const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const RED: Color32 = Color32::from_rgb(248, 113, 113);

/// Start the desktop launcher window. Blocks until the window closes.
pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Noir Launcher")
            .with_app_id("noir-launcher")
            .with_inner_size([1020.0, 680.0])
            .with_min_inner_size([880.0, 600.0]),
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
}

fn default_username() -> String {
    "Player".to_owned()
}

fn default_memory() -> String {
    "2G".to_owned()
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            username: default_username(),
            memory: default_memory(),
            server: String::new(),
            api_url: String::new(),
        }
    }
}

fn prefs_path() -> PathBuf {
    config::noir_root().join("launcher.json")
}

fn load_prefs() -> Prefs {
    let path = prefs_path();
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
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
// App state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Play,
    Cosmetics,
    Servers,
    Account,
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
}

impl NoirApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_style(&cc.egui_ctx);
        let prefs = load_prefs();
        let account = config::load_account().ok().flatten();
        Self {
            tab: Tab::Play,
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
        }
    }

    fn busy(&self) -> bool {
        self.launch_rx.is_some()
            || self.link_rx.is_some()
            || self.cosmetics_rx.is_some()
            || self.servers_rx.is_some()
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
    }

    // -----------------------------------------------------------------------
    // Background actions
    // -----------------------------------------------------------------------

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

        self.launching = true;
        self.launch_error = None;
        self.launch_log.clear();
        push_log(
            &mut self.launch_log,
            format!(
                "Preparing Minecraft {} with Fabric and FPS mods...",
                config::DEFAULT_MC_VERSION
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
                let game_dir = config::game_dir(None);
                fs::create_dir_all(&game_dir)
                    .map_err(|error| format!("Could not create {}: {error}", game_dir.display()))?;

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
                    config::DEFAULT_MC_VERSION,
                    config::DEFAULT_FABRIC_LOADER,
                    true,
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
                match &plan.java {
                    Some(java) => log(&format!("Java: {}", java.display())),
                    None => log("Java: not found (install Java 21+ or set JAVA_HOME)"),
                }
                if plan.java.is_none() {
                    return Err(
                        "Java was not found. Install Java 21 or newer and set JAVA_HOME, then press Play again."
                            .to_owned(),
                    );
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
        self.tab = Tab::Play;
        if !self.launching && !self.game_running {
            self.launch_game(ctx);
        }
    }

    // -----------------------------------------------------------------------
    // Sidebar
    // -----------------------------------------------------------------------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            draw_logo(ui);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(RichText::new("NOIR").strong().size(18.0).color(TEXT));
                ui.label(RichText::new("LAUNCHER").strong().size(10.5).color(MUTED));
            });
        });
        ui.add_space(26.0);
        for (tab, label) in [
            (Tab::Play, "Play"),
            (Tab::Cosmetics, "Cosmetics"),
            (Tab::Servers, "Servers"),
            (Tab::Account, "Account"),
        ] {
            if nav_button(ui, label, self.tab == tab) {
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
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(CARD)
                .corner_radius(10)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    match &self.account {
                        Some(account) => {
                            ui.label(RichText::new("LINKED").strong().size(10.0).color(GREEN));
                            ui.label(
                                RichText::new(config::account_label(account))
                                    .size(13.5)
                                    .color(TEXT),
                            );
                        }
                        None => {
                            ui.label(RichText::new("NOT LINKED").strong().size(10.0).color(MUTED));
                            ui.label(
                                RichText::new("Link in Account to sync cosmetics and servers.")
                                    .size(12.0)
                                    .color(MUTED),
                            );
                        }
                    }
                });
        });
    }

    // -----------------------------------------------------------------------
    // Play page
    // -----------------------------------------------------------------------

    fn play_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(ui, "Play", "Minecraft 1.21.4 · Fabric · FPS mods included");

        card(ui, |ui| {
            section_label(ui, "MINECRAFT ACCOUNT");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Username").color(MUTED).size(13.5));
                ui.add(
                    egui::TextEdit::singleline(&mut self.prefs.username)
                        .hint_text("Player")
                        .desired_width(180.0)
                        .char_limit(16),
                );
            });
            ui.label(
                RichText::new(
                    "Offline development account. It can play single player and offline worlds. Online servers need a real Microsoft account login, which is not built yet.",
                )
                .size(12.0)
                .color(MUTED),
            );
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Memory").color(MUTED).size(13.5));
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
                ui.add_space(18.0);
                ui.label(RichText::new("Join server (optional)").color(MUTED).size(13.5));
                ui.add(
                    egui::TextEdit::singleline(&mut self.prefs.server)
                        .hint_text("play.example.com:25565")
                        .desired_width(220.0),
                );
            });
        });

        ui.add_space(14.0);

        let width = ui.available_width();
        let (label, enabled) = if self.launching {
            ("LAUNCHING...", false)
        } else if self.game_running {
            ("MINECRAFT IS RUNNING", false)
        } else {
            ("PLAY", true)
        };
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, 58.0), if enabled { Sense::click() } else { Sense::hover() });
        let hovered = enabled && response.hovered();
        {
            let painter = ui.painter();
            let fill = if !enabled {
                CARD
            } else if hovered {
                ACCENT_HOVER
            } else {
                ACCENT
            };
            painter.rect_filled(rect, CornerRadius::same(14), fill);
            if !enabled {
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(14),
                    Stroke::new(1.0_f32, BORDER),
                    egui::StrokeKind::Inside,
                );
            }
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(19.0),
                if enabled { Color32::WHITE } else { MUTED },
            );
        }
        if enabled {
            if hovered {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if response.clicked() {
                self.launch_game(ctx);
            }
        }

        if let Some(error) = &self.launch_error {
            ui.add_space(12.0);
            egui::Frame::new()
                .fill(Color32::from_rgb(46, 22, 28))
                .corner_radius(10)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(120, 50, 60)))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new(error).size(13.0).color(RED));
                });
        }

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section_label(ui, "LAUNCH LOG");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.launching && !self.game_running && !self.launch_log.is_empty() {
                        if small_button(ui, "Clear") {
                            self.launch_log.clear();
                            self.launch_error = None;
                        }
                    }
                });
            });
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(INPUT_BG)
                .corner_radius(10)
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
                                        "Ready. Press Play to install the game files and start Minecraft.",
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
                "Go to Account",
            ) {
                self.tab = Tab::Account;
            }
            return;
        }

        if let Some(error) = &self.cosmetics_error {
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
                "Go to Account",
            ) {
                self.tab = Tab::Account;
            }
            return;
        }

        if let Some(error) = &self.servers_error {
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
    // Account page
    // -----------------------------------------------------------------------

    fn account_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(
            ui,
            "Account",
            "Link the launcher to your Noir web account. The link turns on cosmetics sync and the server list.",
        );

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

        card(ui, |ui| {
            section_label(ui, "THIS COMPUTER");
            let game_dir = config::game_dir(None);
            path_row(ui, "Game folder", &game_dir.display().to_string());
            path_row(
                ui,
                "Cosmetic config",
                &config::cosmetics_path(&game_dir).display().to_string(),
            );
            path_row(ui, "Account file", &config::account_path().display().to_string());
            ui.label(
                RichText::new("The launcher keeps its files in one folder. Set NOIR_HOME to move it.")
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
            .exact_width(212.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(Margin::same(16)))
            .show(ctx, |ui| self.sidebar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(26)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Play => self.play_page(ui, ctx),
                        Tab::Cosmetics => self.cosmetics_page(ui, ctx),
                        Tab::Servers => self.servers_page(ui, ctx),
                        Tab::Account => self.account_page(ui, ctx),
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
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.selection.bg_fill = Color32::from_rgb(58, 46, 108);
    visuals.selection.stroke = Stroke::new(1.0_f32, TEXT);

    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.bg_fill = CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.bg_fill = Color32::from_rgb(42, 36, 74);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(42, 36, 74);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.bg_fill = CARD;
    visuals.widgets.open.weak_bg_fill = CARD;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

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

fn draw_logo(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(38.0, 38.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(11), ACCENT);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "N",
        FontId::proportional(23.0),
        Color32::WHITE,
    );
    painter.circle_filled(egui::pos2(rect.right() - 3.0, rect.top() + 3.0), 4.0, CYAN);
}

fn nav_button(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::click());
    let hovered = response.hovered();
    let fill = if selected {
        Color32::from_rgb(40, 32, 78)
    } else if hovered {
        CARD
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    if selected {
        let bar = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.center().y - 9.0),
            Vec2::new(3.0, 18.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), ACCENT);
    }
    painter.text(
        egui::pos2(rect.left() + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        if selected || hovered { TEXT } else { MUTED },
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.clicked()
}

fn heading(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(28.0).strong().color(TEXT));
    ui.add_space(2.0);
    ui.label(RichText::new(subtitle).size(14.0).color(MUTED));
    ui.add_space(18.0);
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).strong().color(MUTED));
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(14)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(text).size(14.0).strong().color(Color32::WHITE))
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(9),
    )
    .clicked()
}

fn secondary_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(text).size(14.0).color(TEXT))
            .fill(CARD_HOVER)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(9),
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
        egui::pos2(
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
        .fill(if equipped {
            Color32::from_rgb(32, 27, 56)
        } else {
            CARD
        })
        .corner_radius(14)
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
                        .color(if joinable { Color32::WHITE } else { MUTED }),
                )
                .fill(if joinable { ACCENT } else { CARD_HOVER })
                .stroke(Stroke::NONE)
                .corner_radius(9)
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
        };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert_eq!(prefs, back);
        let empty: Prefs = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.username, "Player");
        assert_eq!(empty.memory, "2G");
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
        }
    }

    fn frame_text(app: &mut NoirApp, ctx: &egui::Context) -> String {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1020.0, 680.0),
            )),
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
        for tab in [Tab::Play, Tab::Cosmetics, Tab::Servers, Tab::Account] {
            let ctx = egui::Context::default();
            configure_style(&ctx);
            let mut app = test_app(tab, None);
            let _ = frame_text(&mut app, &ctx);
            let text = frame_text(&mut app, &ctx);
            assert!(text.contains("NOIR"), "sidebar missing on {tab:?} tab");
            match tab {
                Tab::Play => {
                    assert!(text.contains("PLAY"));
                    assert!(text.contains("Username"));
                    assert!(text.contains("LAUNCH LOG"));
                }
                Tab::Cosmetics => {
                    assert!(text.contains("No account linked"));
                    assert!(text.contains("Go to Account"));
                }
                Tab::Servers => {
                    assert!(text.contains("Could not load") == false);
                    assert!(text.contains("No account linked"));
                }
                Tab::Account => {
                    assert!(text.contains("Link account"));
                    assert!(text.contains("WEB PANEL URL"));
                    assert!(text.contains("NOT LINKED"));
                }
            }
        }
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
        let mut app = test_app(Tab::Account, Some(account.clone()));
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

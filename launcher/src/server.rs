//! Local Minecraft servers that run on this computer (the "host on my PC" feature).
//!
//! Each server lives in `<noir root>/local-servers/<folder>` and uses the
//! official Mojang server jar for the chosen version.

use crate::config;
use crate::minecraft;
use anyhow::{bail, Context, Result};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn default_port() -> u16 {
    25565
}

fn default_memory() -> String {
    "2G".to_owned()
}

fn default_slots() -> u32 {
    10
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalServerConfig {
    pub name: String,
    pub version: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_memory")]
    pub memory: String,
    #[serde(default = "default_slots")]
    pub max_players: u32,
    #[serde(default)]
    pub motd: String,
    #[serde(default)]
    pub online_mode: bool,
}

impl LocalServerConfig {
    pub fn new(name: &str, version: &str) -> Self {
        Self {
            name: name.trim().to_owned(),
            version: version.trim().to_owned(),
            port: default_port(),
            memory: default_memory(),
            max_players: default_slots(),
            motd: "A Noir local server".to_owned(),
            online_mode: false,
        }
    }
}

pub fn local_servers_dir() -> PathBuf {
    config::noir_root().join("local-servers")
}

/// Turn a display name into a safe folder name, for example `Friday Night` -> `friday-night`.
pub fn folder_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 24 {
        bail!("Server name must be 1 to 24 characters.");
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_')
    {
        bail!("Server name may contain only letters, digits, spaces, hyphen, and underscore.");
    }
    let folder: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c == ' ' { '-' } else { c })
        .collect();
    if folder.trim_matches('-').is_empty() {
        bail!("Server name needs at least one letter or digit.");
    }
    Ok(folder)
}

pub fn server_dir(name: &str) -> Result<PathBuf> {
    Ok(local_servers_dir().join(folder_name(name)?))
}

pub fn validate_config(cfg: &LocalServerConfig) -> Result<()> {
    folder_name(&cfg.name)?;
    let version = cfg.version.trim();
    if version.is_empty() || version.contains('/') || version.contains('\\') || version.contains(char::is_whitespace) {
        bail!("Choose a Minecraft version for the server.");
    }
    if cfg.port == 0 {
        bail!("Server port must be between 1 and 65535.");
    }
    config::parse_memory(&cfg.memory)?;
    if cfg.max_players == 0 || cfg.max_players > 100 {
        bail!("Player slots must be between 1 and 100.");
    }
    if cfg.motd.chars().count() > 59 || cfg.motd.chars().any(|c| c.is_control()) {
        bail!("MOTD must be at most 59 characters and have no line breaks.");
    }
    Ok(())
}

pub fn list_local_servers() -> Vec<LocalServerConfig> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(local_servers_dir()) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path().join("server.json");
        if let Some(cfg) = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<LocalServerConfig>(&text).ok())
        {
            out.push(cfg);
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn save_config(dir: &Path, cfg: &LocalServerConfig) -> Result<()> {
    let mut text = serde_json::to_string_pretty(cfg)?;
    text.push('\n');
    fs::write(dir.join("server.json"), text)
        .with_context(|| format!("Could not write {}", dir.join("server.json").display()))
}

/// Build the `server.properties` text for a server.
pub fn properties_text(cfg: &LocalServerConfig) -> String {
    let motd: String = cfg
        .motd
        .chars()
        .map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '?' })
        .collect();
    format!(
        "#Minecraft server properties (Noir Launcher)\n\
         server-port={}\n\
         max-players={}\n\
         motd={}\n\
         level-name=world\n\
         online-mode={}\n\
         enable-status=true\n\
         spawn-protection=0\n\
         view-distance=10\n\
         difficulty=easy\n\
         gamemode=survival\n\
         pvp=true\n\
         white-list=false\n",
        cfg.port, cfg.max_players, motd, cfg.online_mode
    )
}

/// Create or update a local server folder: download the server jar, accept the
/// Minecraft EULA (the caller must ask the user first), write properties, and
/// make sure the needed Java runtime is present.
pub fn create_local_server(
    client: &Client,
    cfg: &LocalServerConfig,
    progress: Option<minecraft::Progress<'_>>,
) -> Result<PathBuf> {
    validate_config(cfg)?;
    let dir = server_dir(&cfg.name)?;
    fs::create_dir_all(&dir).with_context(|| format!("Could not create {}", dir.display()))?;
    let jar = dir.join("server.jar");
    minecraft::fetch_server_jar(client, cfg.version.trim(), &jar, progress)?;
    let required = minecraft::required_java_for(cfg.version.trim());
    minecraft::ensure_java_for(required, client, progress)?;
    fs::write(dir.join("eula.txt"), "eula=true\n")
        .with_context(|| format!("Could not write {}", dir.join("eula.txt").display()))?;
    fs::write(dir.join("server.properties"), properties_text(cfg))
        .with_context(|| format!("Could not write {}", dir.join("server.properties").display()))?;
    save_config(&dir, cfg)?;
    Ok(dir)
}

/// Delete a local server folder and everything in it.
pub fn delete_local_server(name: &str) -> Result<()> {
    let dir = server_dir(name)?;
    if !dir.is_dir() {
        bail!("Local server `{name}` was not found.");
    }
    fs::remove_dir_all(&dir).with_context(|| format!("Could not delete {}", dir.display()))
}

#[derive(Debug, Clone, Default)]
struct ServerState {
    running: bool,
    ready: bool,
    players: u32,
    exit_code: Option<i32>,
    started: Option<Instant>,
    log: Vec<String>,
}

/// A snapshot for the window: state plus recent console lines.
#[derive(Debug, Clone, Default)]
pub struct ServerSnapshot {
    pub running: bool,
    pub ready: bool,
    pub players: u32,
    pub exit_code: Option<i32>,
    pub uptime_secs: Option<u64>,
    pub log: Vec<String>,
}

fn push_line(state: &mut ServerState, line: String) {
    if line.contains("joined the game") {
        state.players = state.players.saturating_add(1);
    } else if line.contains("left the game") {
        state.players = state.players.saturating_sub(1);
    }
    if line.contains("Done (") && line.contains("For help, type") {
        state.ready = true;
    }
    state.log.push(line);
    let overflow = state.log.len().saturating_sub(400);
    if overflow > 0 {
        state.log.drain(0..overflow);
    }
}

fn kill_pid(pid: u32) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
}

/// A running (or stopped) local server owned by the launcher window.
pub struct LocalServerProcess {
    pub config: LocalServerConfig,
    pub dir: PathBuf,
    state: Arc<Mutex<ServerState>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    pid: Arc<Mutex<Option<u32>>>,
}

impl LocalServerProcess {
    pub fn new(config: LocalServerConfig) -> Result<Self> {
        let dir = server_dir(&config.name)?;
        Ok(Self {
            config,
            dir,
            state: Arc::new(Mutex::new(ServerState::default())),
            stdin: Arc::new(Mutex::new(None)),
            pid: Arc::new(Mutex::new(None)),
        })
    }

    pub fn address(&self) -> String {
        format!("127.0.0.1:{}", self.config.port)
    }

    pub fn is_running(&self) -> bool {
        self.state.lock().map(|s| s.running).unwrap_or(false)
    }

    pub fn snapshot(&self) -> ServerSnapshot {
        let Ok(state) = self.state.lock() else {
            return ServerSnapshot::default();
        };
        ServerSnapshot {
            running: state.running,
            ready: state.ready,
            players: state.players,
            exit_code: state.exit_code,
            uptime_secs: state
                .started
                .filter(|_| state.running)
                .map(|started| started.elapsed().as_secs()),
            log: state.log.clone(),
        }
    }

    /// Start `java -Xmx<memory> -jar server.jar nogui` in the server folder.
    pub fn start(&mut self) -> Result<()> {
        if self.is_running() {
            bail!("This server is already running.");
        }
        let jar = self.dir.join("server.jar");
        if !jar.is_file() {
            bail!("server.jar is missing. Create the server again to download it.");
        }
        let required = minecraft::required_java_for(&self.config.version);
        let java = minecraft::find_java_for(required).with_context(|| {
            format!(
                "Java {required} is needed for Minecraft {}. Press PLAY once to download it, or install Java {required}.",
                self.config.version
            )
        })?;
        let memory = config::parse_memory(&self.config.memory)?;
        // Refresh properties in case the user changed settings.
        let _ = fs::write(self.dir.join("server.properties"), properties_text(&self.config));

        let mut command = Command::new(&java);
        command
            .arg(format!("-Xmx{memory}"))
            .arg("-jar")
            .arg("server.jar")
            .arg("nogui")
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("Could not start Java at {}", java.display()))?;

        {
            let mut state = self.state.lock().unwrap();
            *state = ServerState {
                running: true,
                ready: false,
                players: 0,
                exit_code: None,
                started: Some(Instant::now()),
                log: Vec::new(),
            };
            push_line(
                &mut state,
                format!(
                    "[Noir] Starting Minecraft {} server `{}` on port {}...",
                    self.config.version, self.config.name, self.config.port
                ),
            );
        }
        *self.stdin.lock().unwrap() = child.stdin.take();
        *self.pid.lock().unwrap() = Some(child.id());

        if let Some(stdout) = child.stdout.take() {
            let state = self.state.clone();
            thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if let Ok(mut guard) = state.lock() {
                        push_line(&mut guard, line);
                    }
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let state = self.state.clone();
            thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if let Ok(mut guard) = state.lock() {
                        push_line(&mut guard, line);
                    }
                }
            });
        }

        let state = self.state.clone();
        thread::spawn(move || {
            let code = child.wait().ok().and_then(|status| status.code());
            if let Ok(mut guard) = state.lock() {
                guard.running = false;
                guard.exit_code = code;
                guard.started = None;
                let note = match code {
                    Some(code) => format!("[Noir] Server stopped (exit code {code})."),
                    None => "[Noir] Server stopped.".to_owned(),
                };
                push_line(&mut guard, note);
            }
        });
        Ok(())
    }

    /// Send one console command line to the server (for example `list` or `say hi`).
    pub fn send_command(&self, command: &str) -> Result<()> {
        let command = command.trim();
        if command.is_empty() {
            return Ok(());
        }
        let mut stdin = self.stdin.lock().unwrap();
        let Some(stdin) = stdin.as_mut() else {
            bail!("The server is not running.");
        };
        writeln!(stdin, "{command}").context("Could not write to the server console")?;
        stdin.flush().context("Could not write to the server console")
    }

    /// Stop the server: ask it to stop, then force it if it does not exit.
    pub fn stop(&mut self) {
        if !self.is_running() {
            return;
        }
        let _ = self.send_command("stop");
        for _ in 0..100 {
            if !self.is_running() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if self.is_running() {
            if let Some(pid) = *self.pid.lock().unwrap() {
                kill_pid(pid);
            }
            for _ in 0..30 {
                if !self.is_running() {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        *self.stdin.lock().unwrap() = None;
    }
}

impl Drop for LocalServerProcess {
    fn drop(&mut self) {
        if self.is_running() {
            let _ = self.send_command("stop");
            for _ in 0..15 {
                if !self.is_running() {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            if self.is_running() {
                if let Some(pid) = *self.pid.lock().unwrap() {
                    kill_pid(pid);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_are_safe_and_readable() {
        assert_eq!(folder_name("Friday Night").unwrap(), "friday-night");
        assert_eq!(folder_name("  My_Server-1 ").unwrap(), "my_server-1");
        for bad in ["", "   ", "a/b", "a\\b", "..", "bad!name", "this name is much too long to be valid"] {
            assert!(folder_name(bad).is_err(), "`{bad}` should fail");
        }
    }

    #[test]
    fn config_validation_checks_memory_slots_and_port() {
        let mut cfg = LocalServerConfig::new("Test", "1.21.4");
        assert!(validate_config(&cfg).is_ok());
        cfg.max_players = 0;
        assert!(validate_config(&cfg).is_err());
        cfg.max_players = 10;
        cfg.memory = "lots".into();
        assert!(validate_config(&cfg).is_err());
        cfg.memory = "2G".into();
        cfg.version = String::new();
        assert!(validate_config(&cfg).is_err());
    }

    #[test]
    fn properties_include_port_slots_motd_and_online_mode() {
        let mut cfg = LocalServerConfig::new("Test", "1.21.4");
        cfg.port = 25570;
        cfg.max_players = 12;
        cfg.motd = "Hello\nWorld".into();
        cfg.online_mode = true;
        let text = properties_text(&LocalServerConfig {
            motd: "Hello World".into(),
            ..cfg
        });
        assert!(text.contains("server-port=25570"));
        assert!(text.contains("max-players=12"));
        assert!(text.contains("motd=Hello World"));
        assert!(text.contains("online-mode=true"));
        assert!(text.contains("level-name=world"));
    }

    #[test]
    fn console_lines_update_ready_and_player_count() {
        let mut state = ServerState::default();
        push_line(&mut state, "[Server thread/INFO]: Done (3.512s)! For help, type \"help\"".into());
        assert!(state.ready);
        push_line(&mut state, "[Server thread/INFO]: Alex joined the game".into());
        push_line(&mut state, "[Server thread/INFO]: Sam joined the game".into());
        assert_eq!(state.players, 2);
        push_line(&mut state, "[Server thread/INFO]: Alex left the game".into());
        assert_eq!(state.players, 1);
        push_line(&mut state, "[Server thread/INFO]: Ghost left the game".into());
        assert_eq!(state.players, 0);
    }
}

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use noir_launcher::{actions, api, config, curseforge, loader::Loader, minecraft, mods, optimize, server, skins};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(
    name = "noir",
    version,
    about = "Noir Client launcher: any Minecraft version, Fabric, mods, skins, cosmetics, servers, and hosted servers"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Set up Minecraft with a mod loader and start the game
    Play(PlayArgs),
    /// Link this computer to a Noir web account
    Login(LoginArgs),
    /// Download owned cosmetics and write the mod config
    Cosmetics(CosmeticsArgs),
    /// List your hosted Noir servers
    Servers(ServersArgs),
    /// Browse, install, and update mods from Modrinth or CurseForge
    Mods(ModsArgs),
    /// Manage the skin library and skins/capes on a Minecraft account
    Skins(SkinsArgs),
    /// Create and manage Minecraft servers on this computer
    Host(HostArgs),
    /// Show local setup and account status
    Status(StatusArgs),
}

#[derive(Debug, Args)]
struct PlayArgs {
    /// Offline development username (1-16 letters, digits, underscore)
    #[arg(long)]
    username: Option<String>,
    /// Java heap size, for example 2G or 4096M
    #[arg(long, default_value = "2G")]
    memory: String,
    /// Join this server after launch (HOST:PORT)
    #[arg(long)]
    server: Option<String>,
    /// Do not download or install mods
    #[arg(long)]
    skip_mods: bool,
    /// Download and print the launch command without starting Java
    #[arg(long)]
    prepare_only: bool,
    /// Minecraft version (any version in Mojang's manifest)
    #[arg(long, default_value = config::DEFAULT_MC_VERSION)]
    version: String,
    /// Mod loader: fabric, quilt, forge, neoforge, or vanilla
    #[arg(long, default_value = "fabric")]
    loader: String,
    /// Start vanilla without a mod loader or mods
    #[arg(long)]
    vanilla: bool,
    /// Game directory (default: <noir root>/instances/<version>)
    #[arg(long)]
    game_dir: Option<PathBuf>,
    /// FPS preset for a new options.txt: balanced, max, or off
    #[arg(long, default_value = "balanced")]
    fps_preset: String,
    /// Do not add the optimized G1GC Java flags
    #[arg(long)]
    no_jvm_optimize: bool,
    /// Noir API URL used to sync the equipped cosmetic
    #[arg(long)]
    api: Option<String>,
}

#[derive(Debug, Args)]
struct LoginArgs {
    #[arg(long)]
    api: Option<String>,
}

#[derive(Debug, Args)]
struct CosmeticsArgs {
    #[arg(long)]
    api: Option<String>,
    #[arg(long)]
    version: String,
    #[arg(long)]
    game_dir: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct ServersArgs {
    #[arg(long)]
    api: Option<String>,
}

#[derive(Debug, Args)]
struct ModsArgs {
    #[command(subcommand)]
    command: ModsCommand,
}

#[derive(Debug, Subcommand)]
enum ModsCommand {
    /// Search Modrinth or CurseForge for mods
    Search {
        /// Search words (empty lists the most popular)
        query: String,
        /// Minecraft version to match
        #[arg(long, default_value = config::DEFAULT_MC_VERSION)]
        version: String,
        /// modrinth or curseforge
        #[arg(long, default_value = "modrinth")]
        source: String,
        /// fabric, quilt, forge, or neoforge
        #[arg(long, default_value = "fabric")]
        loader: String,
        /// Mod category, for example optimization (used by Modrinth and CurseForge)
        #[arg(long, default_value = "all")]
        category: String,
        /// relevance, downloads, newest, updated, or follows
        #[arg(long, default_value = "relevance")]
        sort: String,
    },
    /// List mods in a version instance, enabled and disabled
    List {
        #[arg(long, default_value = config::DEFAULT_MC_VERSION)]
        version: String,
        #[arg(long)]
        game_dir: Option<PathBuf>,
    },
    /// Install the newest compatible build of a Modrinth project or CurseForge mod
    Install {
        /// Modrinth slug or project id (for example sodium), or a numeric CurseForge mod id
        project: String,
        #[arg(long, default_value = config::DEFAULT_MC_VERSION)]
        version: String,
        /// modrinth or curseforge
        #[arg(long, default_value = "modrinth")]
        source: String,
        /// fabric, quilt, forge, or neoforge
        #[arg(long, default_value = "fabric")]
        loader: String,
        #[arg(long)]
        game_dir: Option<PathBuf>,
    },
    /// Install newer files for mods that came from Modrinth
    Update {
        #[arg(long, default_value = config::DEFAULT_MC_VERSION)]
        version: String,
        /// fabric, quilt, forge, or neoforge
        #[arg(long, default_value = "fabric")]
        loader: String,
        #[arg(long)]
        game_dir: Option<PathBuf>,
    },
}

#[derive(Debug, Args)]
struct SkinsArgs {
    #[command(subcommand)]
    command: SkinsCommand,
}

#[derive(Debug, Subcommand)]
enum SkinsCommand {
    /// List the saved skins
    List,
    /// Download a player's skin from Mojang and save it
    Add {
        username: String,
        /// auto, classic, or slim
        #[arg(long, default_value = "auto")]
        model: String,
    },
    /// Save a local skin PNG file
    AddFile {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
        /// auto, classic, or slim
        #[arg(long, default_value = "auto")]
        model: String,
    },
    /// Choose which saved skin is the active one
    Active { id: String },
    /// Upload the active (or named) skin to the Minecraft account
    Apply { id: Option<String> },
    /// List the capes on the Minecraft account
    Capes,
    /// Equip a cape by id on the Minecraft account (use `none` to remove it)
    Cape { id: String },
}

#[derive(Debug, Args)]
struct HostArgs {
    #[command(subcommand)]
    command: HostCommand,
}

#[derive(Debug, Subcommand)]
enum HostCommand {
    /// Download a server jar and create a local server folder
    Create {
        name: String,
        #[arg(long, default_value = config::DEFAULT_MC_VERSION)]
        version: String,
        #[arg(long, default_value_t = 25565)]
        port: u16,
        #[arg(long, default_value = "2G")]
        memory: String,
        #[arg(long, default_value_t = 10)]
        slots: u32,
        #[arg(long, default_value = "A Noir local server")]
        motd: String,
        /// Only real Minecraft accounts may join (default allows offline accounts)
        #[arg(long)]
        online_mode: bool,
        /// Accept the Minecraft EULA (https://aka.ms/MinecraftEula)
        #[arg(long)]
        eula: bool,
    },
    /// List local servers on this computer
    List,
    /// Delete a local server folder (the server must not be running)
    Delete { name: String },
}

#[derive(Debug, Args)]
struct StatusArgs {
    #[arg(long, default_value = config::DEFAULT_MC_VERSION)]
    version: String,
    #[arg(long)]
    game_dir: Option<PathBuf>,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Error: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Play(args) => cmd_play(args),
        Commands::Login(args) => cmd_login(args),
        Commands::Cosmetics(args) => cmd_cosmetics(args),
        Commands::Servers(args) => cmd_servers(args),
        Commands::Mods(args) => cmd_mods(args),
        Commands::Skins(args) => cmd_skins(args),
        Commands::Host(args) => cmd_host(args),
        Commands::Status(args) => cmd_status(args),
    }
}

fn cmd_play(args: PlayArgs) -> Result<()> {
    let memory = config::parse_memory(&args.memory)?;
    let game_dir = match args.game_dir.as_deref() {
        Some(path) => path.to_path_buf(),
        None => config::instance_dir(&args.version),
    };
    std::fs::create_dir_all(&game_dir)
        .with_context(|| format!("Could not create game directory {}", game_dir.display()))?;

    let account = config::load_account()?;
    let client = config::build_http_client(Duration::from_secs(30))?;

    // If this computer is linked, refresh the cosmetic file before launch.
    if let Some(account) = &account {
        if let Some(api_url) = actions::saved_or_cli_api(args.api.as_deref(), Some(account)) {
            match api::sync_cosmetics(&client, &api_url, account)
                .and_then(|data| config::write_cosmetics_file(&game_dir, &data))
            {
                Ok(path) => println!("Cosmetics synced to {}", path.display()),
                Err(error) => eprintln!("Warning: cosmetic sync failed ({error:#}). The game will still start."),
            }
        }
    }

    let auth = actions::resolve_auth(args.username.as_deref())?;
    if auth.user_type == "legacy" {
        println!(
            "Using offline development account `{}` (local development only; not a real Minecraft login).",
            auth.player_name
        );
    } else {
        println!("Using Minecraft access token from NOIR_MC_ACCESS_TOKEN.");
    }

    let loader = if args.vanilla {
        Loader::Vanilla
    } else {
        Loader::parse(&args.loader).with_context(|| {
            format!(
                "Unknown loader `{}`. Use fabric, quilt, forge, neoforge, or vanilla.",
                args.loader
            )
        })?
    };
    let fps_preset = optimize::FpsPreset::parse(&args.fps_preset).with_context(|| {
        format!(
            "Unknown FPS preset `{}`. Use balanced, max, or off.",
            args.fps_preset
        )
    })?;
    let tuning = optimize::LaunchOptimization {
        jvm: !args.no_jvm_optimize,
        fps_preset,
    };
    let download_client = config::build_http_client(Duration::from_secs(180))?;
    let plan = minecraft::prepare(
        &download_client,
        &game_dir,
        &args.version,
        loader,
        !args.skip_mods && loader.supports_mods(),
        &auth,
        &memory,
        args.server.as_deref(),
        &[],
        None,
        tuning,
        None,
    )?;

    minecraft::print_plan(&plan);

    if args.prepare_only {
        println!("Prepare-only mode: Java was not started.");
        return Ok(());
    }

    let code = minecraft::run(&plan)?;
    if code != 0 {
        bail!("Minecraft exited with code {code}.");
    }
    Ok(())
}

fn cmd_login(args: LoginArgs) -> Result<()> {
    let saved = config::load_account().ok().flatten();
    let api_url = actions::resolve_api(args.api.as_deref(), saved.as_ref());
    let client = config::build_http_client(Duration::from_secs(30))?;
    api::login(&client, &api_url)
}

fn cmd_cosmetics(args: CosmeticsArgs) -> Result<()> {
    let account = config::load_account()?.context("No account saved. Run `noir login` first.")?;
    let api_url = actions::resolve_api(args.api.as_deref(), Some(&account));
    let game_dir = match args.game_dir.as_deref() {
        Some(path) => path.to_path_buf(),
        None => config::instance_dir(&args.version),
    };
    let client = config::build_http_client(Duration::from_secs(30))?;
    let data = api::sync_cosmetics(&client, &api_url, &account)?;
    let path = config::write_cosmetics_file(&game_dir, &data)?;
    let equipped = data
        .equipped
        .as_deref()
        .and_then(|id| data.cosmetics.iter().find(|item| item.id == id))
        .map(|item| item.name.as_str())
        .unwrap_or("none");
    println!("Equipped cosmetic: {equipped}");
    println!("Wrote {} cosmetic(s) to {}", data.cosmetics.len(), path.display());
    Ok(())
}

fn cmd_servers(args: ServersArgs) -> Result<()> {
    let account = config::load_account()?.context("No account saved. Run `noir login` first.")?;
    let api_url = actions::resolve_api(args.api.as_deref(), Some(&account));
    let client = config::build_http_client(Duration::from_secs(30))?;
    let servers = api::fetch_servers(&client, &api_url, &account)?;
    api::print_servers(&servers);
    Ok(())
}

fn instance_game_dir(version: &str, game_dir: Option<&PathBuf>) -> PathBuf {
    match game_dir {
        Some(path) => path.clone(),
        None => config::instance_dir(version),
    }
}

fn cmd_mods(args: ModsArgs) -> Result<()> {
    match args.command {
        ModsCommand::Search {
            query,
            version,
            source,
            loader,
            category,
            sort,
        } => {
            let source = source.trim().to_ascii_lowercase();
            let loader = Loader::parse(&loader)
                .filter(|loader| loader.supports_mods())
                .with_context(|| format!("Unknown mod loader `{loader}`. Use fabric, quilt, forge, or neoforge."))?;
            let client = config::build_http_client(Duration::from_secs(30))?;
            if source == "curseforge" {
                let loader_key = loader.key();
                let hits =
                    curseforge::search_mods(&client, &query, &version, loader_key, &category, &sort)?;
                if hits.is_empty() {
                    println!("No CurseForge mods found.");
                    return Ok(());
                }
                for hit in &hits {
                    let author = hit.author_names();
                    println!(
                        "{}  [id {}]  {} {} downloads",
                        hit.name,
                        hit.id,
                        if author.is_empty() { String::new() } else { format!("by {author},") },
                        hit.download_count
                    );
                    println!("    {}", truncate_text(&hit.summary, 110));
                }
                return Ok(());
            }
            if source != "modrinth" {
                bail!("Unknown mod source `{source}`. Use modrinth or curseforge.");
            }
            let loader_key = loader.modrinth().unwrap_or("fabric");
            let hits = mods::search_mods(&client, &query, &version, loader_key, &category, &sort)?;
            if hits.is_empty() {
                println!("No mods found.");
                return Ok(());
            }
            for hit in &hits {
                println!(
                    "{}  [{}]  {} downloads",
                    hit.title,
                    hit.slug,
                    hit.downloads
                );
                println!("    {}", truncate_text(&hit.description, 110));
            }
            Ok(())
        }
        ModsCommand::List { version, game_dir } => {
            let dir = instance_game_dir(&version, game_dir.as_ref());
            let list = mods::installed_mods(&dir)?;
            if list.is_empty() {
                println!("No mods installed in {}", dir.display());
                return Ok(());
            }
            for item in &list {
                println!(
                    "[{}] {}  ({})",
                    if item.enabled { "on " } else { "off" },
                    item.filename,
                    item.title
                );
            }
            Ok(())
        }
        ModsCommand::Install {
            project,
            version,
            source,
            loader,
            game_dir,
        } => {
            let source = source.trim().to_ascii_lowercase();
            let loader = Loader::parse(&loader)
                .filter(|loader| loader.supports_mods())
                .with_context(|| format!("Unknown mod loader `{loader}`. Use fabric, quilt, forge, or neoforge."))?;
            let dir = instance_game_dir(&version, game_dir.as_ref());
            std::fs::create_dir_all(&dir)?;
            let client = config::build_http_client(Duration::from_secs(180))?;
            let install = if source == "curseforge" {
                let mod_id: u32 = project
                    .trim()
                    .parse()
                    .with_context(|| format!("CurseForge uses a numeric mod id, not `{project}`. Find it in the mod's CurseForge page URL."))?;
                curseforge::install_latest(&client, &dir, mod_id, &version, loader.key())?
            } else if source == "modrinth" {
                mods::install_latest(&client, &dir, &project, &version, loader.modrinth().unwrap_or("fabric"))?
            } else {
                bail!("Unknown mod source `{source}`. Use modrinth or curseforge.");
            };
            println!(
                "{} {} -> {}",
                install.name,
                install.version,
                install.path.display()
            );
            Ok(())
        }
        ModsCommand::Update {
            version,
            loader,
            game_dir,
        } => {
            let loader = Loader::parse(&loader).with_context(|| {
                format!("Unknown loader `{loader}`. Use fabric, quilt, forge, neoforge, or vanilla.")
            })?;
            let dir = instance_game_dir(&version, game_dir.as_ref());
            let client = config::build_http_client(Duration::from_secs(180))?;
            let updates = mods::update_all_mods(&client, &dir, &version, loader)?;
            if updates.is_empty() {
                println!("All Modrinth mods are up to date.");
            } else {
                for item in &updates {
                    println!("Updated {} to {}", item.name, item.version);
                }
            }
            Ok(())
        }
    }
}

fn cmd_skins(args: SkinsArgs) -> Result<()> {
    let mut library = skins::load_library();
    match args.command {
        SkinsCommand::List => {
            print_skin_list(&library);
            Ok(())
        }
        SkinsCommand::Add { username, model } => {
            let client = config::build_http_client(Duration::from_secs(30))?;
            let entry = skins::fetch_skin_by_name(&client, &mut library, &username, &model)?;
            println!("Saved skin `{}` ({}) as {}", entry.name, entry.model, entry.id);
            Ok(())
        }
        SkinsCommand::AddFile { path, name, model } => {
            let entry = skins::add_skin_from_file(&mut library, &path, name.as_deref(), &model)?;
            println!("Saved skin `{}` ({}) as {}", entry.name, entry.model, entry.id);
            Ok(())
        }
        SkinsCommand::Active { id } => {
            skins::set_active(&mut library, &id)?;
            println!("Active skin: {id}");
            Ok(())
        }
        SkinsCommand::Apply { id } => {
            let wanted = id.or_else(|| library.active.clone());
            let wanted = wanted.context("No skin chosen. Use `noir skins active <id>` first.")?;
            let entry = library
                .skins
                .iter()
                .find(|skin| skin.id == wanted)
                .with_context(|| format!("Skin `{wanted}` is not in the library."))?
                .clone();
            let client = config::build_http_client(Duration::from_secs(60))?;
            println!("{}", skins::apply_skin(&client, &entry)?);
            Ok(())
        }
        SkinsCommand::Capes => {
            let client = config::build_http_client(Duration::from_secs(30))?;
            let capes = skins::list_capes(&client)?;
            if capes.is_empty() {
                println!("This Minecraft account has no capes.");
            }
            for cape in &capes {
                println!("{}  {}  [{}]", cape.id, cape.name, cape.state);
            }
            Ok(())
        }
        SkinsCommand::Cape { id } => {
            let client = config::build_http_client(Duration::from_secs(30))?;
            if id.eq_ignore_ascii_case("none") {
                skins::equip_cape(&client, None)?;
                println!("Cape removed.");
            } else {
                skins::equip_cape(&client, Some(&id))?;
                println!("Cape {id} equipped.");
            }
            Ok(())
        }
    }
}

fn print_skin_list(library: &skins::SkinLibrary) {
    if library.skins.is_empty() {
        println!("No skins saved yet. Use `noir skins add <player>` or `noir skins add-file <png>`.");
        return;
    }
    for skin in &library.skins {
        let mark = if library.active.as_deref() == Some(skin.id.as_str()) {
            "*"
        } else {
            " "
        };
        println!(
            "{mark} {}  {}  [{}]  {}",
            skin.id, skin.name, skin.model, skin.source
        );
    }
}

fn cmd_host(args: HostArgs) -> Result<()> {
    match args.command {
        HostCommand::Create {
            name,
            version,
            port,
            memory,
            slots,
            motd,
            online_mode,
            eula,
        } => {
            if !eula {
                bail!(
                    "Minecraft servers need you to accept the Minecraft EULA (https://aka.ms/MinecraftEula). Add --eula to accept it."
                );
            }
            let cfg = server::LocalServerConfig {
                name,
                version,
                port,
                memory,
                max_players: slots,
                motd,
                online_mode,
            };
            let client = config::build_http_client(Duration::from_secs(180))?;
            let dir = server::create_local_server(&client, &cfg, None)?;
            println!("Created local server in {}", dir.display());
            println!("Join address: 127.0.0.1:{} (start it in the desktop app's Servers page)", cfg.port);
            Ok(())
        }
        HostCommand::List => {
            let servers = server::list_local_servers();
            if servers.is_empty() {
                println!("No local servers yet. Use `noir host create <name> --eula`.");
                return Ok(());
            }
            for item in &servers {
                println!(
                    "{}  Minecraft {}  127.0.0.1:{}  {}  {} slots  {}",
                    item.name, item.version, item.port, item.memory, item.max_players,
                    if item.online_mode { "online mode" } else { "offline friendly" }
                );
            }
            Ok(())
        }
        HostCommand::Delete { name } => {
            server::delete_local_server(&name)?;
            println!("Deleted local server `{name}`.");
            Ok(())
        }
    }
}

fn cmd_status(args: StatusArgs) -> Result<()> {
    let game_dir = match args.game_dir.as_deref() {
        Some(path) => path.to_path_buf(),
        None => config::instance_dir(&args.version),
    };
    println!("Game directory: {}", game_dir.display());

    let required = minecraft::required_java_for(&args.version);
    match minecraft::find_java_for(required) {
        Some(java) => {
            let name = minecraft::java_major_version(&java)
                .map(|major| format!("Java {major}"))
                .unwrap_or_else(|| "Java".to_owned());
            println!("{name}: {} (Minecraft {} needs Java {required})", java.display(), args.version);
        }
        None => println!(
            "Java {required}: not found. It is downloaded automatically on Play, or install Java {required} and set JAVA_HOME."
        ),
    }

    let mods_dir = game_dir.join("mods");
    let mod_count = std::fs::read_dir(&mods_dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "jar"))
                .count()
        })
        .unwrap_or(0);
    println!("Installed jars in mods/: {mod_count}");

    let library = skins::load_library();
    println!("Saved skins: {}", library.skins.len());
    println!("Local servers: {}", server::list_local_servers().len());

    match config::load_account()? {
        Some(account) => {
            println!("Noir account: {}", config::account_label(&account));
            if let Some(api_url) = actions::saved_or_cli_api(None, Some(&account)) {
                println!("API URL: {api_url}");
            }
        }
        None => println!("Noir account: not logged in"),
    }

    match config::load_cosmetics_file(&game_dir)? {
        Some(data) => match data.equipped {
            Some(id) => {
                let name = data
                    .cosmetics
                    .iter()
                    .find(|item| item.id == id)
                    .map(|item| item.name.as_str())
                    .unwrap_or(id.as_str());
                println!("Equipped cosmetic: {name}");
            }
            None => println!("Equipped cosmetic: none"),
        },
        None => println!("Equipped cosmetic: none (no cosmetic file)"),
    }
    Ok(())
}

fn truncate_text(text: &str, max_chars: usize) -> String {
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        clean
    } else {
        let mut out: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

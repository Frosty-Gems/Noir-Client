use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use noir_launcher::{actions, api, config, minecraft};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(
    name = "noir",
    version,
    about = "Noir Client launcher: any Minecraft version, Fabric, FPS mods, cosmetics, and hosted servers"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Set up Minecraft + Fabric and start the game
    Play(PlayArgs),
    /// Link this computer to a Noir web account
    Login(LoginArgs),
    /// Download owned cosmetics and write the mod config
    Cosmetics(CosmeticsArgs),
    /// List your hosted Noir servers
    Servers(ServersArgs),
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
    /// Fabric Loader version
    #[arg(long, default_value = config::DEFAULT_FABRIC_LOADER)]
    fabric_loader: String,
    /// Start vanilla without Fabric or mods
    #[arg(long)]
    vanilla: bool,
    /// Game directory (default: <noir root>/instances/<version>)
    #[arg(long)]
    game_dir: Option<PathBuf>,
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

    let download_client = config::build_http_client(Duration::from_secs(180))?;
    let plan = minecraft::prepare(
        &download_client,
        &game_dir,
        &args.version,
        if args.vanilla {
            None
        } else {
            Some(args.fabric_loader.as_str())
        },
        !args.skip_mods,
        &auth,
        &memory,
        args.server.as_deref(),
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

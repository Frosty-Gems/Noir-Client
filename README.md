# Noir Client

Noir is a Minecraft Java client stack with three parts. The launcher runs any version Mojang lists (releases, snapshots, old beta and old alpha). The bundled Noir mod targets **1.21.4**.

| Part | Folder | What it does |
| --- | --- | --- |
| Launcher | `launcher/` | Rust desktop app (`noir-launcher`) and CLI (`noir`). Installs Minecraft (any version in Mojang's manifest) with Fabric, Quilt, Forge, NeoForge, or Vanilla from official sources, browses and installs mods from Modrinth and CurseForge, keeps a skin library, hosts a Minecraft server on this PC, downloads the FPS mods on Fabric/Quilt, installs the Noir mod, and starts the game. |
| Game mod | `mod/` | Fabric client mod in Java 21 (Minecraft 1.21.4). Adds a full in-game menu (`Right Shift`) with searchable modules, a drag-and-drop HUD editor, FPS presets, toggle sprint and sneak, zoom, fullbright, HUD elements, and particle cosmetics. |
| Web service and panel | `api/` | Node 24 TypeScript service with SQLite, plus a static dashboard. Accounts, launcher device linking, cosmetics store, and Minecraft server hosting. |

All code here is original. It does not use Feather Client code, leaked builds, or other closed-source launchers. The launcher does not ship Mojang files: it downloads them at run time.

> Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.

## Current status

**Works and was checked**

- Launcher CLI and desktop app build, and pass 61 unit tests. On 2026-12-20 a real `noir play --prepare-only --vanilla --version 1.8.9 --fps-preset max` run in a temp `NOIR_HOME` wrote the legacy-format `options.txt` (unquoted `renderClouds:false`, `maxFps:260`, no `ao` key) and put the optimized G1GC flags (first `-XX:+IgnoreUnrecognizedVMOptions`) before the classpath. Forge FPS mod slugs were checked live on Modrinth for 1.20.1 (Sodium has no Forge build, Embeddium does). The launcher lists every Minecraft version from Mojang's manifest (all shown on the Versions page) and gives each version its own instance folder (`instances/<version>`). It picks the Java the version needs (8, 17, or 21), finds an installed copy, and downloads a private Adoptium Temurin JRE when none is found. Old versions start as vanilla with `-Djava.library.path` and `--server`/`--port`; Fabric + FPS mods are added when Fabric supports the version. The desktop tabs (Home, Versions, Mods, Skins, Cosmetics, Servers, Settings) are rendered headless in tests, both signed out and with sample data. On Windows on 2026-12-20 the new pieces were checked from the CLI and tests: Modrinth search returned live results, `noir skins add Notch` downloaded the real Mojang skin into the library, `noir host create` downloaded the 1.8.9 server jar, and a real local 1.8.9 server started with Java 8, reached `Done`, answered a `list` console command, and stopped cleanly.
- v0.1.4 fixed the crash on versions other than 1.21.4. The embedded Noir mod now installs only on 1.21.4 (its Fabric dependency is `~1.21.4`); before, Fabric Loader stopped on other versions with an incompatible mod error. Old copies (`noir-client-0.1.0.jar`) are removed from `mods/`. FPS mods are best-effort: a mod with no build for the target version is skipped instead of stopping the launch, and Modrinth update checks only accept files for the instance's Minecraft version and loader. Real launches on Windows: 1.20.1 Fabric loaded 74 mods and reached the game; 1.21.4 Fabric loaded 69 mods including `noir-client 0.2.0` and reached a singleplayer world with the HUD on screen; 1.16.5 prepared with 7 available FPS mods and no bundled mod.
- Fabric mod builds to `mod/build/libs/noir-client-0.2.0.jar` (45 KB).
- API tests pass (7 tests).
- In the live panel: account sign-up/sign-in, demo checkout, equip, launcher code linking, and real server hosting (create with the real Mojang server jar, start, "Online", stop, delete) were run in a browser. The Rust `noir login`, `noir cosmetics`, and `noir servers` commands were tested against the running panel.

**Not done or not verified yet**

- **The desktop window was not viewed on a display.** Compile and headless render tests pass, and the window process starts; the layout itself was not seen. Check the sidebar, the hero Play button, Versions, Mods, Skins, Cosmetics, Servers (both tabs), and Settings on screen.
- **Old versions and snapshots were not all launched inside the game.** 1.20.1 and 1.16.5 file setup and real Fabric starts were checked; 1.8.9, snapshots, betas, and alphas were not started inside the game. Some very old or snapshot versions may still need small fixes.
- **Microsoft login is not built.** `noir play` and the desktop app use an offline development account by default, or an access token from `NOIR_MC_ACCESS_TOKEN` + `NOIR_MC_UUID`. An offline account cannot join online-mode servers, including the servers this panel creates. Microsoft device-code login is the main next step for real play. Uploading a skin or changing a cape on the Skins page also needs that token pair; the skin library and previews work without it.
- **Cosmetics are local in v1.** Particle effects show on your own player on your screen. Other players do not see them. There is no cape and no gameplay effect.
- **The in-game menu was checked with a temporary rebind.** The 1.21.4 menu (categories, search box, FPS toggle, HUD editor bar, Reset layout, Done) and the default HUD layout were clicked through in a real singleplayer world with `noir.exe` and the embedded `noir-client-0.2.0.jar`. The test tool cannot send Right Shift or real mouse drags, so the temp instance bound the menu to middle mouse (and unbound pick-block, because two bindings on one key conflict in 1.21.4). The Right Shift key on a real keyboard and dragging HUD elements with a real mouse were not verified; the mod log showed the press picks the element and release saves, but the test tool did not fire drag events. Closing the menu with Right Shift or Esc was not verified.
- **Server hosting is single-host.** Each server runs as a child process on the machine that runs `api/`, not on a cloud fleet. There are no backups, file manager, scheduler, or console UI yet. Do not expose this panel to untrusted users without OS-level isolation.
- **Stripe is wired but not tested with live keys.** Demo mode is the default. Stripe Checkout creation and signed webhook handling are implemented; the webhook path was tested with a locally signed request.
- The first server start downloads the vanilla Mojang server jar and generates a world. The host needs Java 21+ and enough RAM for the selected heap size.

## Quick start

### 1. Web panel and API

Requires Node.js 24 or newer (for built-in `node:sqlite` and native TypeScript type stripping). There are no npm dependencies.

```bash
cd api
npm start
# open http://localhost:3000
```

Run the API tests with `npm test`. Data is stored in `api/data/noir.db` and `api/data/servers/` by default.

#### Store modes

- Default: `STORE_MODE=demo` when no Stripe key is set. "Buy" grants the cosmetic and marks the order paid, with no money charged. The UI says so.
- Stripe: set `STORE_MODE=stripe`, `STRIPE_SECRET_KEY`, and `STRIPE_WEBHOOK_SECRET`. Prices always come from the server-side product table. Webhook endpoint: `POST /api/store/webhook/stripe`, event `checkout.session.completed` (and `checkout.session.async_payment_succeeded`). Point Stripe at `<PUBLIC_URL>/api/store/webhook/stripe`.

#### Environment variables

| Variable | Default | Use |
| --- | --- | --- |
| `PORT` | `3000` | HTTP port |
| `HOST` | `0.0.0.0` | Bind address |
| `PUBLIC_URL` | `http://localhost:<PORT>` | Public panel URL; used for Stripe return links and launcher codes |
| `NOIR_DATA_DIR` | `api/data` | SQLite database, server folders, server jars |
| `STORE_MODE` | `demo` or `stripe` | Demo by default; `stripe` when `STRIPE_SECRET_KEY` is set |
| `STRIPE_SECRET_KEY` | empty | Stripe secret key for Checkout Sessions |
| `STRIPE_WEBHOOK_SECRET` | empty | Stripe signing secret (`whsec_...`) |
| `JAVA_BIN` | `java` | Java 21+ executable for hosted servers (the launcher itself does not need it) |
| `PUBLIC_HOST` | request host name | Address shown in server join addresses, e.g. `play.example.com` |
| `SERVER_PORT_MIN` / `SERVER_PORT_MAX` | `25565` / `25999` | Port range for hosted servers |
| `MAX_SERVERS_PER_USER` | `2` | Servers per account (hard maximum is 2) |
| `DEVICE_POLL_INTERVAL` | `2` | Seconds between launcher login polls |

Hosted servers bind `0.0.0.0` on their assigned port. For friends to join from outside, the port must be reachable through the host firewall or VPS network, and `PUBLIC_HOST` should be set to the public address. Servers run with `online-mode=true` and require a genuine Minecraft account.

### 2. Launcher

Requires a Rust toolchain and internet access. On Linux, the desktop app also needs the usual window and OpenGL libraries (X11 or Wayland, GL). Java is found automatically: the launcher checks `NOIR_JAVA`, `JAVA_HOME`, its own runtimes, and common install folders, and matches the Java the chosen Minecraft version needs (Java 8 for 1.16.5 and older, 17 for 1.17 to 1.20.4, 21 for 1.20.5 and newer). If no matching Java is found, the first Play downloads a private Adoptium Temurin JRE (about 50 MB) into `<noir root>/runtime/java-<major>`. The game does not need a separate Java install.

```bash
cd launcher
cargo build --release
# Desktop app: open a window (no terminal needed on Windows: noir-launcher.exe)
./target/release/noir-launcher
# CLI:
./target/release/noir play --username DevTester          # offline development account
./target/release/noir play --version 1.8.9 --vanilla    # any version, vanilla
./target/release/noir play --version 1.20.1 --loader forge --prepare-only
./target/release/noir play --version 1.21.4 --loader quilt   # fabric, quilt, forge, neoforge, vanilla
./target/release/noir play --prepare-only --username Dev # download and print the plan only
./target/release/noir mods search sodium --version 1.21.4 # browse Modrinth (Fabric by default)
./target/release/noir mods search jei --version 1.20.1 --loader forge
./target/release/noir mods search jei --source curseforge --version 1.20.1 --loader forge  # needs CURSEFORGE_API_KEY
./target/release/noir mods install sodium --version 1.21.4
./target/release/noir mods install 238222 --source curseforge --version 1.20.1 --loader forge
./target/release/noir mods list --version 1.21.4
./target/release/noir mods update --version 1.21.4
./target/release/noir skins add Notch --model auto      # skin from Mojang into the library
./target/release/noir skins add-file skin.png --name Mine
./target/release/noir skins list
./target/release/noir host create "Friday Night" --version 1.21.4 --eula  # server on this PC
./target/release/noir host list
./target/release/noir login                             # link via the web account page
./target/release/noir cosmetics                         # write the mod's cosmetic config
./target/release/noir servers                           # list hosted servers
./target/release/noir status
```

#### Desktop app (`noir-launcher`)

The layout follows modern launchers such as Feather: a slim sidebar, a top bar with the account chip, a Home hero with the big **PLAY** button, and a full version browser.

- **Home**: a hero banner with the selected version, loader, and the big **PLAY** button. Below it: the game version card (with a loader menu: Fabric + FPS mods, Quilt Loader + FPS mods, Forge, NeoForge, or Vanilla, plus **Choose version**), an optional server address, username, memory, and the launch log. **PLAY** syncs the equipped cosmetic when linked, checks Modrinth for mod updates when enabled, installs the files for the chosen version with the saved JVM arguments and window size, and starts Minecraft on a background thread so the window stays responsive. If a launch fails, an error card lists what to try and offers **Copy log** and **Open game folder**.
- **Versions**: every Minecraft version from Mojang's manifest (about 900, all shown), with filter chips (All, Releases, Snapshots, Old beta, Old alpha) and a search box. Click a version to select it, or press **Play this version**. Each entry shows the type and the Java it needs. Fabric and Quilt add the FPS mods when a build exists for the version; Forge and NeoForge install their loader and add optional FPS mods from Modrinth (FerriteCore, Entity Culling, ImmediatelyFast, ModernFix, and Sodium or Embeddium, best effort) when builds exist, keeping your own mods; Vanilla starts without mods. If a selected loader has no build for a version, the launcher says so in the log and starts vanilla.
- **Add Mods** (separate page): pick the site **Modrinth** or **CurseForge** with the site cards, pick a category from the category list (All categories, Optimization, Utility, Management, Library, World Gen, and more), search mods for your chosen loader (Fabric, Quilt, Forge, NeoForge) and Minecraft version, sort, open the version/file list of a project, and install a file or the latest build. Changing the site or category searches again. Modrinth files are SHA-512 checked and CurseForge files are SHA-1 checked. Category selection works on both sites (CurseForge category ids are looked up from its API). CurseForge needs a free API key (see Settings); without a key the page explains how to get one. Vanilla has no mod loader, so the page asks you to choose one.
- **Mods** (manage page): two tabs. **Installed**: enable/disable mods (`.jar.disabled`), remove mods, add your own `.jar` file, and press **Update from Modrinth** (updates Modrinth mods only). **Profiles**: save the current on/off mod set as a named profile, apply a profile in one click, copy a share code (`noir1:...`), or import a code from someone else.
- **Skins**: a skin library saved in `<noir root>/skins`. Add a skin by Minecraft player name (Mojang profile API) or from a local 64x64/64x32 PNG file, pick Classic, Slim, or Auto, see a 2D front preview drawn from the PNG pixels, set the active skin, and delete skins. **Apply to Minecraft account** uploads the selected skin with `NOIR_MC_ACCESS_TOKEN`. The **Capes** card lists the account's capes and can equip or remove one with the same token.
- **Cosmetics**: the cosmetics you own, with a preview and the equipped item. Refresh re-reads them from the API. Buy or equip items in the web panel.
- **Servers**: two tabs. **Noir hosted**: your hosted servers with status, address (with Copy), and **Join** for online servers. **This PC (local)**: create a Minecraft server in `<noir root>/local-servers/<name>` with the official Mojang server jar for the chosen version (EULA box, port, RAM, slots, MOTD, online-mode switch), then **Start**, **Stop**, **Join** when it is ready, type console commands, **Open folder**, or delete it (two clicks). The server runs while the launcher is open; offline launcher accounts can join because online mode is off by default.
- **Settings**: account link with a device code (opens the browser, the window updates by itself), **Sign out**, game settings (version, loader menu, window size, extra JVM arguments, mod auto-update, show launch log, debug mode, **Performance** controls: FPS preset for new versions Balanced/Max FPS/Off, **Apply to this version** which merges the preset into that instance's `options.txt`, and the optimized Java flags switch, **Repair game files** which checks every file for the version and downloads missing or damaged ones again), a **CurseForge API key** card (paste a key from https://console.curseforge.com/, saved to `<noir root>/curseforge.key`, masked on screen and never written to logs), and local file paths. The token and the CurseForge key are never shown in the window.
- Play works without an account. Cosmetics and Servers need a linked account.
- Window settings (username, memory, server, API URL, version, loader) are saved to `~/.noir/launcher.json`. They are not secret. The old `fabric` flag is still written for compatibility.

#### CLI and shared details

- Game directory: one folder per version, `~/.noir/instances/<version>` (or `$NOIR_HOME/instances/<version>`, or `--game-dir PATH`). Each version keeps its own mods, worlds, and config, so versions do not mix. Account data: `~/.noir/account.json`, mode `0600` on Unix.
- API URL: `--api URL`, then `NOIR_API_URL`, then the saved login URL, then `http://localhost:3000`.
- `--version <id>` picks any version from Mojang's manifest. `--loader fabric|quilt|forge|neoforge|vanilla` picks the mod loader (default `fabric`); `--vanilla` is the same as `--loader vanilla`. When the chosen loader is not available for a version, the launcher falls back to vanilla and says so in the log. Forge and NeoForge failures stop the launch with the installer output because the game cannot start without that loader.
- CurseForge: set `CURSEFORGE_API_KEY` (wins) or save a key in `<noir root>/curseforge.key` from Settings, or in the CLI with `--source curseforge`. The CLI uses a numeric CurseForge mod id for installs.
- Forge and NeoForge: the launcher downloads the official installer jar into `<instance>/installers/`, runs it once with `-Djava.awt.headless=true -jar <installer> --installClient <instance>` using the Java that version needs, and then reuses the generated `versions/<loader-profile>/` JSON. The seed `launcher_profiles.json` is created empty because the installer expects it.
- `--server HOST:PORT` launches with `--quickPlayMultiplayer` on 1.20+, and with `--server`/`--port` on older versions.
- `--skip-mods` skips Modrinth and the Noir mod. `--memory 4G` changes the Java heap.
- `--fps-preset balanced|max|off` picks the preset written to `options.txt` when an instance has none yet (default `balanced`). Existing `options.txt` files are left alone at launch; the Settings button merges a preset into them.
- `--no-jvm-optimize` turns off the optimized G1GC flags. By default every launch gets 18 cross-Java flags after `-Xmx`, starting with `-XX:+IgnoreUnrecognizedVMOptions` so Java 8 through 25 skip flags they do not know (G1GC, `ParallelRefProcEnabled`, `DisableExplicitGC`, `PerfDisableSharedMem`, `UseStringDeduplication`, pause and region tuning).
- Real account tokens: set `NOIR_MC_ACCESS_TOKEN` and `NOIR_MC_UUID`. There is no Microsoft OAuth flow yet, so this is a manual escape hatch, not a finished login.

#### What `play` downloads

- Minecraft 1.21.4 client jar, libraries, natives, and asset index from Mojang's official URLs, with SHA-1/size checks.
- Fabric Loader 0.20.1 and its libraries from `meta.fabricmc.net` / `maven.fabricmc.net`, Quilt Loader (newest build) and its libraries from `meta.quiltmc.org` / `maven.quiltmc.org`, or Forge/NeoForge from `maven.minecraftforge.net` / `maven.neoforged.net` (Forge version from the official promotions list, NeoForge from Maven metadata; NeoForge supports Minecraft 1.20.2 and newer).
- FPS mods for the chosen version from Modrinth, with SHA-512 checks, when Fabric or Quilt is used: Sodium, Lithium, FerriteCore, Entity Culling, ImmediatelyFast, More Culling, BadOptimizations, Krypton, plus Fabric API and Cloth Config (needed by More Culling). A mod with no build for that Minecraft version (for example ImmediatelyFast on 1.16.5) is skipped without stopping the launch. For Forge and NeoForge the launcher tries FerriteCore, Entity Culling, ImmediatelyFast, ModernFix, and the first of Sodium or Embeddium that has a build; missing mods are skipped too.
- Optimized `options.txt` when the instance has none yet (formats differ by era: legacy 1.12 and older use `renderClouds:false` and `fancyGraphics`, 1.13–1.18 use `renderClouds:"fast"` and `graphicsMode`, 1.19+ use `ao:false` and quoted cloud modes). Key binds, FOV, sensitivity, and sound stay at game defaults.
- The embedded Noir Client mod (`launcher/assets/noir-client-0.2.0.jar`). The 45 KB jar is built from `mod/` and installs only for Minecraft 1.21.4, because it depends on `minecraft ~1.21.4`. Older copies in `mods/` are deleted so two copies never load together. Other versions launch with the FPS mods only.
- Mods installed from the Add Mods page or CLI: Modrinth files from the Modrinth CDN (with `noir-mods.json` metadata), and CurseForge files from the CurseForge API / `mediafilez.forgecdn.net` fallback.

Fabric libraries replace vanilla copies of the same Maven `group:artifact` (for example ASM 9.10.1 instead of vanilla ASM 9.6), because Fabric Loader 0.20.1 rejects duplicate ASM classes on the classpath.

### 3. Fabric mod

The source targets Minecraft 1.21.4 with Yarn `1.21.4+build.8`, Fabric Loader 0.20.1, Fabric API `0.119.4+1.21.4`, and Loom `1.19.7`.

Loom 1.19.7 needs **Java 25+ to run Gradle**; the mod itself compiles with `--release 21`.

```bash
cd mod
JAVA_HOME=/path/to/jdk-25 ./gradlew build
# jar: build/libs/noir-client-0.2.0.jar
```

If you change the mod, copy the new jar to `launcher/assets/noir-client-0.2.0.jar` so the launcher installs it.

- `Right Shift` opens the in-game Noir menu above the game without pausing. Left side: All modules, HUD, Movement, Performance, Visual. Right side: search box (`Ctrl+F`), module rows with toggles, FPS preset buttons, and the HUD layout editor. `Right Shift` or `Esc` closes it. Toggles, presets, and drag positions save to `config/noir-client.json`.
- Modules: Show HUD, FPS counter, Coordinates, Cosmetic line, Keystrokes, Armor status, CPS counter, HUD layout, Toggle sprint, Toggle sneak, FPS presets, Fullbright, Cosmetic effects, Zoom. The HUD layout row opens the HUD editor: drag any HUD element to move it, with snap to the screen edges, plus `Done` and `Reset layout` buttons. The editor bar sits on the right so the top-left HUD elements stay clear on small windows.
- Toggle sprint keeps sprint on while you hold forward. Toggle sneak keeps the sneak key pressed after one press.
- `K` cycles three presets: Balanced (render 10, simulation 6, max 180 FPS), Competitive (render 10, simulation 6, max 220 FPS), Max FPS (render 8, simulation 5, max 260 FPS). Each changes real game options (distance, entity distance, particles, clouds, graphics, max FPS, VSync, mipmaps, biome blend) and saves them. The saved preset applies once at start. FOV, brightness, and key binds are not touched.
- Hold `C` to zoom (FOV 30 while held; the saved FOV comes back on release). Fullbright raises gamma to 1.0; turning it off restores 0.5.
- HUD elements: preset and FPS line, cosmetic line, XYZ coordinates, keystrokes (WASD), armor status (item icons with durability, or `No armor`), and CPS (left and right clicks per second). Each element can be turned off in the menu and moved in the HUD editor; positions save as screen fractions.
- Cosmetics are particle effects: `halo`, `crown`, `wings`, and `aura`, built from colored dust plus a few accent particles. Counts are kept low (roughly 4–7 dust particles per tick).
- The mod reads `config/noir-cosmetics.json` from the Minecraft run directory and reloads when its modified time changes:

```json
{
  "equipped": "nova-halo",
  "cosmetics": [
    {
      "id": "nova-halo",
      "name": "Nova Halo",
      "style": "halo",
      "primary": "#FFD166",
      "secondary": "#FFF4C2"
    }
  ]
}
```

- Two small mixins support the mod: `KeyBindingMixin` for toggle sneak and `MouseMixin` for the CPS counter. No network packets, no capes.
- The in-game menu layout and Mako's Optimize modes were used as ideas only; no code was copied from Mako Client (GPL-3.0).

## Store items

| ID | Name | Style | Price (USD) |
| --- | --- | --- | --- |
| `nova-halo` | Nova Halo | `halo` | $4.99 |
| `void-crown` | Void Crown | `crown` | $5.99 |
| `ember-wings` | Ember Wings | `wings` | $7.99 |
| `frost-aura` | Frost Aura | `aura` | $3.99 |

Prices are in `PRODUCT_SEED` in `api/src/db.ts`. The catalog is seeded/updated on API start. Cosmetics are visual only. Capes are excluded to follow the Minecraft Usage Guidelines.

## API summary

All JSON. Errors are `{ "error": "code", "message": "text" }`. Web sessions use an `HttpOnly`, `SameSite=Lax` cookie; the launcher uses `Authorization: Bearer noir_...`.

| Method and path | Auth | Purpose |
| --- | --- | --- |
| `POST /api/auth/register`, `/login`, `/logout` | cookie | Web account sessions |
| `GET /api/auth/me` | cookie or bearer | User, owned cosmetics, equipped item, orders |
| `POST /api/auth/device/start` | none | Start launcher link; returns device code and 8-character user code |
| `POST /api/auth/device/approve` | cookie | Approve a user code from the account page |
| `POST /api/auth/device/token` | none | Poll link; `202 authorization_pending` or `200` with launcher token |
| `GET /api/store/catalog` | none | Active products |
| `POST /api/store/checkout` | cookie | Create a demo order or Stripe Checkout Session |
| `POST /api/store/webhook/stripe` | Stripe signature | Fulfil paid orders, grant the cosmetic once |
| `GET /api/store/orders` | cookie | Order history |
| `POST /api/cosmetics/equip` | cookie | Equip an owned cosmetic or `null` |
| `GET /api/launcher/cosmetics` | bearer or cookie | Selected cosmetics in the mod's file shape |
| `GET /api/servers`, `POST /api/servers` | cookie or bearer | List or create hosted servers |
| `GET /api/servers/:id` | cookie or bearer | Server detail plus last 100 log lines |
| `POST /api/servers/:id/start`, `/stop` | cookie or bearer | Start or stop the server process |
| `DELETE /api/servers/:id` | cookie or bearer | Delete a stopped server and its files |

## Project layout

```text
launcher/        Rust crate: CLI, config, API client, loaders (Fabric/Quilt/Forge/NeoForge), Modrinth and CurseForge mods, skins, local servers, Minecraft launch, egui desktop GUI
  assets/        Embedded Noir mod jar
mod/             Fabric 1.21.4 client mod (Java)
api/             Node 24 TypeScript service
  src/           config, auth, db, hosting, payments, HTTP app
  public/        Static dashboard (HTML, CSS, JS, SVG mark)
  test/          node:test API suite
```

## Design notes

- The loader downloads from official Mojang, Fabric, Quilt, Forge, and NeoForge endpoints plus Modrinth's CDN and the CurseForge API; it never redistributes game jars or mod jars (the embedded Noir jar is our own).
- Store prices are read from the database, not from the browser. Fulfilment is one SQLite transaction that marks the order paid and inserts the entitlement, so replaying a webhook does not duplicate an entitlement.
- Server creation requires an explicit EULA checkbox and writes `eula=true`. Deletion refuses while a server process is running. Each start refreshes `server.properties` from the database row.
- The API uses Node's built-in SQLite, `fetch`, crypto, and HTTP server. There are no runtime npm packages.

## Checks run on 2026-12-19

- `launcher`: `cargo test` — 26 passed; `cargo build --release` — pass.
- `launcher`: real `noir play --version 1.8.9 --vanilla --prepare-only` — pass; it downloaded the 1.8.9 files and Temurin JRE 8 automatically and built the old-style command. Earlier: Java 21 auto-download — pass; 1.21.4 `play --prepare-only` — pass; real `noir play` — Fabric loaded 69 mods including `noir-client 0.1.0`, then GLFW failed because the VM has no display.
- `mod`: `./gradlew clean build` (JDK 25) — pass; jar at `mod/build/libs/noir-client-0.1.0.jar`.
- `api`: `node --test test/api.test.ts` — 7 passed.
- Browser: registration, demo purchase, equip, launcher code link (with the real Rust binary and `noir cosmetics`), real server create/start/stop/delete.
- 2026-12-20 (Windows, from the Feather merge): `cargo test` — 39 passed; `cargo check --all-targets` — clean. Real CLI runs: `noir mods search sodium --version 1.21.4` returned live Modrinth hits; `noir skins add Notch` saved the real Mojang skin; `noir host create "Test World" --version 1.8.9 --eula` downloaded the 1.8.9 server jar; a real `LocalServerProcess` start reached `Done (2.420s)`, answered `list` with `There are 0/10 players online`, and stopped cleanly. `cargo build --release` — pass.
- 2026-12-20 (loaders and CurseForge, Windows): `cargo test` — 50 passed; `cargo build --release` — pass. Real CLI `--prepare-only` runs in temp `NOIR_HOME` folders: Forge 1.20.1 (47.4.32 installer ran headless, BootstrapLauncher, 94 classpath entries, `--launchTarget forgeclient`), Quilt 1.20.1 (KnotClient, 79 entries), NeoForge 1.20.4 (20.4.253 installer ran headless, BootstrapLauncher, 104 entries), Fabric 1.20.1 (KnotClient, 11 FPS/bundled mods downloaded), Vanilla 1.20.1 (65 entries). NeoForge on 1.20.1 stops with the clear `1.20.2 and newer` message. Modrinth search/install worked for Forge 1.20.1 (`cloth-config-11.1.165-forge.jar`). CurseForge was checked without a real key: missing key shows setup instructions, and a fake key gets the HTTP 403 message. The release launcher process started and was closed cleanly.
- 2026-12-20 (v0.1.2, Windows desktop): moved the mod browser to its own **Add Mods** sidebar page (like Feather and other launchers) with large Modrinth/CurseForge site cards and a visible category list instead of a dropdown. Selecting a site or category starts a new search. Added CurseForge category filtering (`/v1/categories` lookup by slug). The **Mods** page now manages installed mods and profiles only. `cargo test` and `cargo build --release` checked.
- 2026-12-20 (v0.1.1, Windows desktop): fixed the background result channels in the GUI (`poll_channels` treated the normal channel close after a finished job as an error, so the Versions list, Modrinth/CurseForge results, installs, skins, capes, and local-server create could show "stopped unexpectedly"). `cargo test` — 51 passed; `cargo build --release` — pass. Checked in the real launcher window: version shows v0.1.1; Home > Change version opens Versions and the full Mojang list loads; clicking `26.4.1` marks it SELECTED and updates the sidebar; the Mods page loads live Modrinth results (Fabric API, Sodium).
- 2026-12-20 (v0.1.4 and mod 0.2.0, Windows): fixed the crash on versions other than 1.21.4 by installing the embedded mod only on 1.21.4, making FPS mods best-effort, and filtering Modrinth updates by version and loader. `cargo test` — 61 passed; `cargo build --release` — pass; `mod`: `./gradlew build` — pass (`noir-client-0.2.0.jar`, 45 KB). Real `--prepare-only` runs in temp `NOIR_HOME`: 1.20.1 (10 FPS mods, old `noir-client-0.1.0.jar` removed, no bundled mod, Temurin JRE 17 auto-installed, 73 classpath entries), 1.21.4 (10 FPS mods plus `noir-client-0.2.0.jar`, 11 mods), 1.16.5 (7 FPS mods; ImmediatelyFast, More Culling, and BadOptimizations skipped). Real launches: 1.20.1 Fabric loaded 74 mods and reached the game; 1.21.4 Fabric loaded 69 mods including `noir-client 0.2.0`. Live check in a 1.21.4 singleplayer world with `noir.exe`: HUD lines (FPS, cosmetic, coordinates, CPS, keystrokes, armor), the menu, a category switch, the search box, FPS toggle (written to `config/noir-client.json`), HUD editor bar, Reset layout, and Done were seen on screen. The menu was opened through a temp middle-mouse rebind because the test tool cannot send Right Shift; real keyboard Right Shift, Esc, and real mouse dragging were not verified. 1.16.5 was prepared but not started into the game.
- Not checked: live Stripe payments, a remote multi-user deployment, skin upload and capes against a live Minecraft token, Modrinth install/update against a real account (covered by unit tests and hash-checked code paths only), a live CurseForge search/install with a real API key, and actually launching Minecraft through Forge/Quilt/NeoForge (planning and file setup only).

# Noir Client

Noir is a Minecraft Java **1.21.4** client stack with three parts:

| Part | Folder | What it does |
| --- | --- | --- |
| Launcher | `launcher/` | Rust desktop app (`noir-launcher`) and CLI (`noir`). Installs Minecraft and Fabric from official sources, downloads the FPS mods from Modrinth, installs the Noir mod, and starts the game. |
| Game mod | `mod/` | Fabric client mod in Java 21. Adds FPS presets (`K` key), an FPS HUD, and particle cosmetics. |
| Web service and panel | `api/` | Node 24 TypeScript service with SQLite, plus a static dashboard. Accounts, launcher device linking, cosmetics store, and Minecraft server hosting. |

All code here is original. It does not use Feather Client code, leaked builds, or other closed-source launchers. The launcher does not ship Mojang files: it downloads them at run time.

> Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.

## Current status

**Works and was checked**

- Launcher CLI and desktop app build, and pass 20 unit tests. A real CLI `play --prepare-only` run downloaded 4,041 assets, 79 classpath entries, and 10 Modrinth jars plus the embedded Noir mod. The desktop tabs (Play, Cosmetics, Servers, Account) are rendered headless in tests, both signed out and with sample data.
- A real `noir play` reached Fabric Loader with 69 mods loaded, including `noir-client 0.1.0`, and set the game user. It stopped at window creation because the test machine has no display (GLFW error).
- Fabric mod builds to `mod/build/libs/noir-client-0.1.0.jar`.
- API tests pass (7 tests).
- In the live panel: account sign-up/sign-in, demo checkout, equip, launcher code linking, and real server hosting (create with the real Mojang server jar, start, "Online", stop, delete) were run in a browser. The Rust `noir login`, `noir cosmetics`, and `noir servers` commands were tested against the running panel.

**Not done or not verified yet**

- **The desktop window was not opened on a display.** The test machine has no display, so the window could not be seen. Compile and headless render tests pass; check the layout, hover states and the Play button on a real computer.
- **Microsoft login is not built.** `noir play` and the desktop app use an offline development account by default, or an access token from `NOIR_MC_ACCESS_TOKEN` + `NOIR_MC_UUID`. An offline account cannot join online-mode servers, including the servers this panel creates. Microsoft device-code login is the main next step for real play.
- **Cosmetics are local in v1.** Particle effects show on your own player on your screen. Other players do not see them. There is no cape and no gameplay effect.
- **In-game visuals were not seen.** The HUD, presets, and particle styles compile and load, but no display was available to look at them in Minecraft.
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
| `JAVA_BIN` | `java` | Java 21+ executable for hosted servers |
| `PUBLIC_HOST` | request host name | Address shown in server join addresses, e.g. `play.example.com` |
| `SERVER_PORT_MIN` / `SERVER_PORT_MAX` | `25565` / `25999` | Port range for hosted servers |
| `MAX_SERVERS_PER_USER` | `2` | Servers per account (hard maximum is 2) |
| `DEVICE_POLL_INTERVAL` | `2` | Seconds between launcher login polls |

Hosted servers bind `0.0.0.0` on their assigned port. For friends to join from outside, the port must be reachable through the host firewall or VPS network, and `PUBLIC_HOST` should be set to the public address. Servers run with `online-mode=true` and require a genuine Minecraft account.

### 2. Launcher

Requires a Rust toolchain, Java 21+ for the game, and internet access. On Linux, the desktop app also needs the usual window and OpenGL libraries (X11 or Wayland, GL).

```bash
cd launcher
cargo build --release
# Desktop app: open a window (no terminal needed on Windows: noir-launcher.exe)
./target/release/noir-launcher
# CLI:
./target/release/noir play --username DevTester          # offline development account
./target/release/noir play --prepare-only --username Dev # download and print the plan only
./target/release/noir login                             # link via the web account page
./target/release/noir cosmetics                         # write the mod's cosmetic config
./target/release/noir servers                           # list hosted servers
./target/release/noir status
```

#### Desktop app (`noir-launcher`)

- **Play**: username, memory, and an optional server address. **PLAY** installs the files, syncs the equipped cosmetic when linked, and starts Minecraft. The log box shows each step. The game runs on a background thread, so the window stays responsive.
- **Cosmetics**: the cosmetics you own, with a preview and the equipped item. Refresh re-reads them from the API. Buy or equip items in the web panel.
- **Servers**: your hosted servers with status, address (with Copy), and **Join** for online servers. Join fills the server field and starts the game.
- **Account**: set the web panel URL, **Link account** with a code (opens the browser, the window updates by itself), **Sign out**, and the local file paths. The token is never shown in the window.
- Play works without an account. Cosmetics and Servers need a linked account.
- Window settings (username, memory, server, API URL) are saved to `~/.noir/launcher.json`. They are not secret.

#### CLI and shared details

- Game directory: `~/.noir/client` (or `$NOIR_HOME/client`, or `--game-dir PATH`). Account data: `~/.noir/account.json`, mode `0600` on Unix.
- API URL: `--api URL`, then `NOIR_API_URL`, then the saved login URL, then `http://localhost:3000`.
- `--server HOST:PORT` launches with `--quickPlayMultiplayer`.
- `--skip-mods` skips Modrinth and the Noir mod. `--memory 4G` changes the Java heap.
- Real account tokens: set `NOIR_MC_ACCESS_TOKEN` and `NOIR_MC_UUID`. There is no Microsoft OAuth flow yet, so this is a manual escape hatch, not a finished login.

#### What `play` downloads

- Minecraft 1.21.4 client jar, libraries, natives, and all 4,041 assets from Mojang's official URLs, with SHA-1/size checks.
- Fabric Loader 0.20.1 and its libraries from `meta.fabricmc.net` / `maven.fabricmc.net`.
- FPS mods for 1.21.4 from Modrinth, with SHA-512 checks: Sodium, Lithium, FerriteCore, Entity Culling, ImmediatelyFast, More Culling, BadOptimizations, Krypton, plus Fabric API and Cloth Config (needed by More Culling).
- The embedded Noir Client mod (`launcher/assets/noir-client-0.1.0.jar`). The 14 KB jar is built from `mod/`.

Fabric libraries replace vanilla copies of the same Maven `group:artifact` (for example ASM 9.10.1 instead of vanilla ASM 9.6), because Fabric Loader 0.20.1 rejects duplicate ASM classes on the classpath.

### 3. Fabric mod

The source targets Minecraft 1.21.4 with Yarn `1.21.4+build.8`, Fabric Loader 0.20.1, Fabric API `0.119.4+1.21.4`, and Loom `1.19.7`.

Loom 1.19.7 needs **Java 25+ to run Gradle**; the mod itself compiles with `--release 21`.

```bash
cd mod
JAVA_HOME=/path/to/jdk-25 ./gradlew build
# jar: build/libs/noir-client-0.1.0.jar
```

If you change the mod, copy the new jar to `launcher/assets/noir-client-0.1.0.jar` so the launcher installs it.

- `K` cycles three presets: Balanced, Competitive, Max FPS. Each changes real game options (render/simulation distance, entity distance, particles, clouds, graphics, max FPS, VSync, mipmaps, biome blend) and saves them. Balanced applies once at start.
- The top-left HUD shows preset, current FPS, and equipped cosmetic.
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

- No mixins, no network packets, no capes.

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
launcher/        Rust crate: CLI, config, API client, Modrinth, Minecraft/Fabric launch
  assets/        Embedded Noir mod jar
mod/             Fabric 1.21.4 client mod (Java)
api/             Node 24 TypeScript service
  src/           config, auth, db, hosting, payments, HTTP app
  public/        Static dashboard (HTML, CSS, JS, SVG mark)
  test/          node:test API suite
```

## Design notes

- The loader downloads from official Mojang/Fabric endpoints and Modrinth's CDN; it never redistributes game jars or mod jars (the embedded Noir jar is our own).
- Store prices are read from the database, not from the browser. Fulfilment is one SQLite transaction that marks the order paid and inserts the entitlement, so replaying a webhook does not duplicate an entitlement.
- Server creation requires an explicit EULA checkbox and writes `eula=true`. Deletion refuses while a server process is running. Each start refreshes `server.properties` from the database row.
- The API uses Node's built-in SQLite, `fetch`, crypto, and HTTP server. There are no runtime npm packages.

## Checks run on 2026-12-19

- `launcher`: `cargo test` — 13 passed; `cargo build --release` — pass.
- `launcher`: real `play --prepare-only` — pass; real `noir play` — Fabric loaded 69 mods including `noir-client 0.1.0`, then GLFW failed because the VM has no display.
- `mod`: `./gradlew clean build` (JDK 25) — pass; jar at `mod/build/libs/noir-client-0.1.0.jar`.
- `api`: `node --test test/api.test.ts` — 7 passed.
- Browser: registration, demo purchase, equip, launcher code link (with the real Rust binary and `noir cosmetics`), real server create/start/stop/delete.
- Not checked: the game window itself, live Stripe payments, a remote multi-user deployment.

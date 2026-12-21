# Noir Client

Noir is a Minecraft Java client stack with three parts. The launcher runs any version Mojang lists (releases, snapshots, old beta and old alpha). The bundled Noir mod is built for every Minecraft release that Fabric Loader supports (**1.14 to 26.4.1**).

| Part | Folder | What it does |
| --- | --- | --- |
| Launcher | `launcher/` | Rust desktop app (`noir-launcher`) and CLI (`noir`). Installs Minecraft (any version in Mojang's manifest) with Fabric, Quilt, Forge, NeoForge, or Vanilla from official sources, browses and installs mods from Modrinth and CurseForge, keeps a skin library, hosts a Minecraft server on this PC, downloads the FPS mods on Fabric/Quilt, installs the Noir mod, and starts the game. |
| Game mod | `mod/` | Fabric client mod built for Minecraft 1.14 to 26.4.1 (Java 8/17/21/25 per game era; 21 jars from one source tree). Adds a full in-game menu (`Right Shift`) with searchable modules, a drag-and-drop HUD editor, FPS presets, toggle sprint and sneak, zoom, fullbright, HUD elements, and particle cosmetics. |
| Web service and panel | `api/` | Node 24 TypeScript service with SQLite, plus a static dashboard. Accounts, launcher device linking, cosmetics store, and Minecraft server hosting. |

All code here is original. It does not use Feather Client code, leaked builds, or other closed-source launchers. The launcher does not ship Mojang files: it downloads them at run time.

> Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.

## Current status

**Works and was checked**

- 2026-12-21 (v0.1.5 release, launcher 0.1.5 + mod 0.3.0): [GitHub release v0.1.5](https://github.com/Frosty-Gems/Noir-Client/releases/tag/v0.1.5) ships `noir-launcher.exe`, `noir.exe`, `noir-client-windows-x64.zip` (both exes, `README.txt`, and the 21 jars in `noir-mods/`), and the 21 `noir-client-0.3.0+mc<target>.jar` files as separate assets. The launcher version is 0.1.5: `noir --version` prints `noir 0.1.5` and the bottom of the sidebar shows `Noir Launcher v0.1.5`. `cargo test` — 83 passed; `cargo build --release` — pass. A real `noir play --prepare-only --version 1.21.4 --loader fabric` run with the release `noir.exe` in a temp `NOIR_HOME` installed `noir-client-0.3.0+mc1.21.4.jar` (11 mods, 92 classpath entries). The 0.3.0 jars were not started in a game, and the release launcher window was not opened.
- 2026-12-21 (mod 0.3.0, all Fabric versions): the in-game mod is now built for every Minecraft release Fabric Loader supports, 1.14 to 26.4.1 (50 versions, 21 jars from one source tree with `//#if MC >= N` switches). `mod/builds.txt` lists every jar with its Minecraft dependency range, Java release, Fabric API version, and covered game versions. The jars compile to Java 8 bytecode on 1.14–1.16.5, 17 on 1.17–1.20.4, 21 on 1.20.5–1.21.11, and 25 on 26.x; all 21 Gradle builds pass. Mixin target methods in each obfuscated jar were checked against that version's intermediary Minecraft jar (`method_1434`, `method_1601`, and `method_1753` on 1.14.4). A scan of every referenced game member against the mapped jars of earlier patch versions in each range found two missing APIs, now fixed: 1.19 has no `enableScissor`/`disableScissor` (the 1.19–1.19.2 jar uses the `RenderSystem` scissor path; the game helper starts at 1.19.3), and 1.21.9/1.21.10 have no `graphicsPreset()` (a separate 1.21.10 jar uses `graphicsMode()`; the 1.21.11 jar uses `graphicsPreset()`). The launcher embeds all 21 jars in `launcher/assets/noir-mods/`, installs the jar for the chosen version, removes other `noir-client-*.jar` copies, and picks Java 25 for 26.x. `cargo test` — 83 passed; `cargo build --release` — pass. Real `noir play --prepare-only --loader fabric` runs in temp `NOIR_HOME` folders: 1.21.4 (92 classpath entries, 11 mods, `noir-client-0.3.0+mc1.21.4.jar`), 1.16.5 (42 entries, `noir-client-0.3.0+mc1.16.5.jar`), 1.14.4 (41 entries, `noir-client-0.3.0+mc1.14.4.jar`), 26.4.1 (Temurin JRE 25 downloaded automatically, 83 entries, `noir-client-0.3.0+mc26.4.1.jar`). After the two fixes below: 1.19 (`noir-client-0.3.0+mc1.19.2.jar` with Fabric API 0.58.0+1.19), 1.21.9 (`mc1.21.10` jar, Fabric API 0.134.1+1.21.9), 1.21.10 (`mc1.21.10` jar, Fabric API 0.138.4+1.21.10), and 1.21.11 (`mc1.21.11` jar, Fabric API 0.141.7+1.21.11) each installed their matching jar. The 1.21.4 live in-game check in this list was made with the older 0.2.0 jar; the 0.3.0 jars were not started in a game.
- Launcher CLI and desktop app build, and pass 82 unit tests. On 2026-12-20 a real `noir play --prepare-only --vanilla --version 1.8.9 --fps-preset max` run in a temp `NOIR_HOME` wrote the legacy-format `options.txt` (unquoted `renderClouds:false`, `maxFps:260`, no `ao` key) and put the optimized G1GC flags (first `-XX:+IgnoreUnrecognizedVMOptions`) before the classpath. Forge FPS mod slugs were checked live on Modrinth for 1.20.1 (Sodium has no Forge build, Embeddium does). The launcher lists every Minecraft version from Mojang's manifest (all shown on the Versions page) and gives each version its own instance folder (`instances/<version>`). It picks the Java the version needs (8, 17, or 21), finds an installed copy, and downloads a private Adoptium Temurin JRE when none is found. Old versions start as vanilla with `-Djava.library.path` and `--server`/`--port`; Fabric + FPS mods are added when Fabric supports the version. The desktop tabs (Home, Versions, Mods, Skins, Cosmetics, Servers, Settings) are rendered headless in tests, both signed out and with sample data. On Windows on 2026-12-20 the new pieces were checked from the CLI and tests: Modrinth search returned live results, `noir skins add Notch` downloaded the real Mojang skin into the library, `noir host create` downloaded the 1.8.9 server jar, and a real local 1.8.9 server started with Java 8, reached `Done`, answered a `list` console command, and stopped cleanly. (The 2026-12-21 mod work later raised the launcher test count to 83.)
- v0.1.4 fixed the crash on versions other than 1.21.4. The embedded Noir mod now installs only on 1.21.4 (its Fabric dependency is `~1.21.4`); before, Fabric Loader stopped on other versions with an incompatible mod error. Old copies (`noir-client-0.1.0.jar`) are removed from `mods/`. FPS mods are best-effort: a mod with no build for the target version is skipped instead of stopping the launch, and Modrinth update checks only accept files for the instance's Minecraft version and loader. Real launches on Windows: 1.20.1 Fabric loaded 74 mods and reached the game; 1.21.4 Fabric loaded 69 mods including `noir-client 0.2.0` and reached a singleplayer world with the HUD on screen; 1.16.5 prepared with 7 available FPS mods and no bundled mod.
- 2026-12-20 (animated star sky): the launcher desktop window now draws a star sky in code behind the whole GUI: a generated Milky Way cloud texture plus sharp star shapes that twinkle and sway, with a rare shooting star. The static background image was removed (`noir-launcher.exe` went from 12.7 MB to 11.9 MB). The sky repaints at 30 fps while focused, slows to 5 fps in the background, and stops while minimized. `cargo test` — 66 passed; `cargo build --release` — pass. The rebuilt `noir-launcher.exe` was opened; Home, Add Mods, Skins, Cosmetics, and Servers were viewed at 1120x720 and Add Mods maximized at 1920x1080 in screenshots. Measured CPU use of the launcher process: 1.3% of one core in the background and 0.000 s over 6 s while minimized; focused 30 fps use was not measured.
- 2026-12-20 (client icon): the attached silver N on a starry tile is now the client icon (`launcher/assets/noir-icon.png`, 256x256 with rounded corners) and the exe icon (`launcher/assets/noir-icon.ico`, 7 sizes from 16 to 256: bitmap frames for 16 to 128, PNG for 256). It is set as the window icon and linked into the icon resource of `noir.exe` and `noir-launcher.exe`. `cargo test` — 68 passed; `cargo build --release` — pass. The rebuilt launcher was opened and the window title bar icon was seen in a screenshot. The 32x32 icon was extracted from the exe and viewed, and the 16, 32, and 48 pixel icon frames were extracted from the `.ico` and viewed. The 24, 64, 128, and 256 pixel frames were not viewed. The taskbar, Windows Explorer file view, and display scaling (125%/150%) were not viewed.
- 2026-12-20 (sidebar wordmark): the top of the sidebar now shows the attached silver NOIR CLIENT wordmark (`launcher/assets/noir-logo.png`, cut from the 1600x639 source picture to 768x160 with a clear background) in place of the icon tile and the NOIR / CLIENT text. A headless paint test checks that the picture fills the 192x40 sidebar header at x = 16, and the asset test checks clear edges and a thin even margin. `cargo test` — 70 passed; `cargo build --release` — pass. The rebuilt launcher was opened and the wordmark was seen at the top of the sidebar in a screenshot. After the final crop tweak, both the new and the older launcher opened a white window in this session, so the last crop was checked with a 192x40 preview picture and the headless paint test, not in a live window. Display scaling (125%/150%) was not viewed.
- 2026-12-20 (shooting stars): shooting stars now cross about 17 times a minute (a new slot every 3.6 seconds on average, so 1.6 to 5.6 seconds between starts; each star is in flight for 1.1 seconds; before, one every 13 seconds). Each one is small, medium, or big, and yellow, white, or blue; no other colours are used. Small, medium, and big differ in tail length (120-160, 190-250, and 280-360 sky units), head size, glow, tail width, and brightness, all set in one size table. One star is in flight at a time, and a star fades out near the window edge. `cargo test` — 75 passed; `cargo build --release` — pass. The rebuilt launcher was opened and showed the sky and sidebar art in a screenshot, but no shooting star was in the captured frames and the screen captures did not change over 11 seconds while the process used 0.34 s of CPU in 5 seconds (it kept painting), so the live look of a shooting star was not viewed. The sizes and colours were checked with the headless paint tests (every size-colour pair draws exactly 11 shapes at mid-flight, nothing is drawn between stars, and the full sky draws 11 more shapes, plus or minus one for the slow star sway, at a star's peak than 0.6 s later for each size) and a 1120x720 preview picture drawn with the same lengths, widths, and colours.
- 2026-12-20 (star twinkle): stars now twinkle much more. Before, the faint and medium stars dropped to 50-78% of their light at the low point of a pulse and the halo and bright spiked stars only to 80-95%, with one slow pulse every 4 to 25 seconds. Now the faint field stars drop to about 20-45% of their light and the medium stars to about 35-55%; the halo stars drop to about 45-64% and the bright spiked stars to about 55-70%, and both also swell and shrink their halo, core, and cross spikes. The pulse is faster: one main wave every 1.6 to 7 seconds, mixed with a small faster ripple so it is uneven. `cargo test` — 78 passed; `cargo build --release` — pass. The twinkle was checked headless: the pulse wave stays between 0 and 1 and moves smoothly to both ends, every star in the fixed sky swings by at least a fifth of its full light within 40 seconds and dips to half its twinkle depth or lower, one bright star draws 9 shapes (glow, spikes, and core) that are bigger and brighter at the top of the pulse than at the bottom and a plain star draws 1 bigger and brighter shape, and the full sky still paints over 1000 shapes. The rebuilt launcher was opened and seen in live window captures: three frames taken about a second apart show a bright star's glow, cross spikes, and brightness growing and shrinking (the summed light in a 29x29 pixel box around the star was 15311, 12418, and 15438 in the three frames), and 2229 sky pixels changed between the first two frames (later that day the cross spikes on the bright stars were removed and the bright stars were redrawn with a round glow; see the next entry).
- 2026-12-20 (round stars): the bright stars no longer have lines through them. Before, each of the 24 bright stars drew 4 straight lines (a cross and a diagonal X) behind its core, so they looked like lines drawn through the star. Now every star is drawn as a round dot with a smooth round glow, and no star draws any line. Halo stars and bright stars each get one small soft glow picture: a 64x64 texture made at startup whose white light falls off smoothly from the center to zero at the rim, tinted to the star's colour. Bright stars get a wider, stronger glow and a white-hot center (3 shapes: glow picture, core dot, center dot); halo stars get a smaller glow (2 shapes); faint stars stay one dot (later the same day every star got a glow and the shooting stars grew 20%; see the next entry). The round glow still pulses with the twinkle. `cargo test` — 80 passed; `cargo build --release` — pass. Tests check that the glow texture is round, smooth, and clear at its rim; that stars draw only circles and glow pictures (1, 2, or 3 shapes, never a line); and that the glow and core grow and brighten at the top of a pulse. The rebuilt launcher was opened with a temporary data folder and seen in live window captures; zoomed crops of bright stars showed a round glow with no lines. The client folder exes and README.txt were updated.
- 2026-12-20 (more glow, bigger shooting stars): every star now glows. Before, only halo and bright stars drew a glow picture; faint and medium stars were a bare dot. Now all stars draw a round glow from the same smooth 64x64 picture: faint and medium stars get a small soft glow (radius 3.0 star sizes, 12% peak strength), halo stars a stronger glow (radius 5.0, 27%), and bright stars the widest and strongest glow (radius 7.9, 53%); the glow falloff is a little fuller (alpha (1 - d)^2, before (1 - d)^2.2). Shooting stars are 20% bigger: length, head, glow, and tail width in the size table are 1.2 times the old numbers (path 144-192, 228-300, and 336-432 sky units; head radius 1.56, 2.28, and 3.24 px; glow radius 4.56, 6.36, and 9.12 px; tail width 0.84-0.96, 1.26-1.14, and 1.8-1.56 px). Colours, timing, and brightness did not change. `cargo test` — 82 passed; `cargo build --release` — pass. All star glows go into one mesh (one draw call) instead of one picture shape for each glowing star. Before that batching, the first version of this change used 3.6-3.7 s of CPU in 10 s with the window focused, and a test build without glows on faint and medium stars used 0.91 s; the final one-mesh build, with the sky set to its 30 fps focused cadence in a temporary test build while the window stayed in the background (focus was not taken from the user's browser), used 0.72 s of CPU in 10 s (7.2% of one core), and 0.11 s in 10 s (1.1%) at its normal background pace. Tests check that every star class adds a glow quad to the shared glow mesh (4 vertices and 6 indices per star, one mesh, texture = the glow picture), that faint < halo < bright in glow width and tint strength, that the shooting-star table is 1.2 times the old numbers, and that the sky still paints (the glow layer is 1 shape; the 2000 field dots, 24 bright dots, and 24 white-hot centers are round dots). The rebuilt launcher was opened with a temporary data folder. 37 live window frames were captured (9 through the capture tool and 28 in two scripted bursts, 16 frames 0.3 s apart and 12 frames 0.25 s apart). In the viewed frames and zoomed crops of a white and a gold bright star, the glow is wide, smooth, and round with no lines; a frame of the final batched build shows the same glows and colours. One burst frame caught a shooting star in flight as a thin pale diagonal streak about 135 px long crossing the sky behind the hero card. In one live frame the white star's brightness row fell smoothly from 154 at the core to 18-21 at 10 px and 6 at 22 px, and the summed light in a 29x29 px box around it was 18,108 (in a live frame before this change, at a different twinkle moment, the peak was 125 and the same box held 10,312 to 11,221). The client folder exes and README.txt were updated.
- Fabric mod builds to `mod/build/libs/noir-client-0.3.0+mc<target>.jar` (21 jars, about 50 KB each; embedded copies in `launcher/assets/noir-mods/`).
- API tests pass (7 tests).
- In the live panel: account sign-up/sign-in, demo checkout, equip, launcher code linking, and real server hosting (create with the real Mojang server jar, start, "Online", stop, delete) were run in a browser. The Rust `noir login`, `noir cosmetics`, and `noir servers` commands were tested against the running panel.

**Not done or not verified yet**

- **The desktop window was seen only on 2026-12-20 (screenshots).** The rebuilt launcher was opened on Windows with the animated star sky. The Home, Add Mods, Skins, Cosmetics, and Servers pages were viewed at 1120x720, and Add Mods was also viewed maximized at 1920x1080; stars stayed sharp and text stayed readable. Versions, Mods, and Settings were viewed earlier with the static background only; they use the same sky and are covered by headless render tests. The sky was seen in still screenshots. A headless test checks that the drawn frames at 0 s and 3 s differ, so stars twinkle and sway over time. Window sizes other than 1120x720 and 1920x1080 (for example 900x620 or an ultrawide window) were not viewed.
- **Old versions and snapshots were not all launched inside the game.** 1.20.1 and 1.16.5 file setup and real Fabric starts were checked; 1.8.9, snapshots, betas, and alphas were not started inside the game. Some very old or snapshot versions may still need small fixes.
- **Microsoft login is not built.** `noir play` and the desktop app use an offline development account by default, or an access token from `NOIR_MC_ACCESS_TOKEN` + `NOIR_MC_UUID`. An offline account cannot join online-mode servers, including the servers this panel creates. Microsoft device-code login is the main next step for real play. Uploading a skin or changing a cape on the Skins page also needs that token pair; the skin library and previews work without it.
- **Cosmetics are local in v1.** Particle effects show on your own player on your screen. Other players do not see them. There is no cape and no gameplay effect.
- **The in-game menu was checked with a temporary rebind.** The 1.21.4 menu (categories, search box, FPS toggle, HUD editor bar, Reset layout, Done) and the default HUD layout were clicked through in a real singleplayer world with `noir.exe` and the embedded `noir-client-0.2.0.jar` (the earlier single-version build). The 0.3.0 jars for all versions (1.14–1.21.11, 26.1–26.4.1) were compiled, their metadata and mixin targets were checked, and the launcher prepared them, but they were not started in a game. The test tool cannot send Right Shift or real mouse drags, so the temp instance bound the menu to middle mouse (and unbound pick-block, because two bindings on one key conflict in 1.21.4). The Right Shift key on a real keyboard and dragging HUD elements with a real mouse were not verified; the mod log showed the press picks the element and release saves, but the test tool did not fire drag events. Closing the menu with Right Shift or Esc was not verified.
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

Requires a Rust toolchain and internet access. On Linux, the desktop app also needs the usual window and OpenGL libraries (X11 or Wayland, GL). Java is found automatically: the launcher checks `NOIR_JAVA`, `JAVA_HOME`, its own runtimes, and common install folders, and matches the Java the chosen Minecraft version needs (Java 8 for 1.16.5 and older, 17 for 1.17 to 1.20.4, 21 for 1.20.5 to 1.21.11, and 25 for 26.x). If no matching Java is found, the first Play downloads a private Adoptium Temurin JRE (about 50 MB) into `<noir root>/runtime/java-<major>`. The game does not need a separate Java install.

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

The layout follows modern launchers such as Feather: a slim sidebar, a top bar with the account chip, a Home hero with the big **PLAY** button, and a full version browser. The whole window sits on an animated night sky drawn by the launcher itself (`launcher/src/starfield.rs`; there is no image file). A soft Milky Way band with dust lanes comes from a small cloud texture made at startup, and every star is drawn as a shape in screen pixels, so stars stay sharp at any window size or full screen. Stars twinkle clearly: their light pulses unevenly. Every star is a round dot with a soft round glow (no lines through it); brighter stars get a wider, stronger glow, and the brightest add a white-hot center. Every glow grows and shrinks with the twinkle. The sky sways slowly, and shooting stars cross often (about 17 a minute, one at a time). Each shooting star is small, medium, or big and is yellow, white, or blue; no other colours are used. The sky repaints at 30 frames per second while the window is focused, slows down when the window is in the background, and stops while it is minimized. The sidebar, hero, and cards are translucent so the stars show through. The client icon (a silver N on a starry rounded tile) comes from `launcher/assets/noir-icon.png`. It is the window icon (title bar and taskbar). The top of the sidebar shows the silver NOIR CLIENT wordmark (`launcher/assets/noir-logo.png`, 768x160 with a clear background). On Windows, `launcher/build.rs` links `launcher/assets/noir-icon.ico` (7 sizes, 16 to 256 pixels: bitmap frames for 16 to 128, PNG for 256) into `noir.exe` and `noir-launcher.exe` when `windres` is on the PATH; without `windres` the build warns and the exe keeps the default file icon, but the window icon still works.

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
- The embedded Noir Client mod (`launcher/assets/noir-mods/noir-client-0.3.0+mc<target>.jar`, 21 jars, about 50 KB each). The launcher installs the jar whose Minecraft range matches the chosen version (all Fabric-supported releases, 1.14 to 26.4.1) and deletes every other `noir-client-*.jar` copy from `mods/`, so two copies never load together. Fabric and Quilt load it; vanilla, Forge, and NeoForge do not. Snapshots and versions before 1.14 launch without it.
- Mods installed from the Add Mods page or CLI: Modrinth files from the Modrinth CDN (with `noir-mods.json` metadata), and CurseForge files from the CurseForge API / `mediafilez.forgecdn.net` fallback.

Fabric libraries replace vanilla copies of the same Maven `group:artifact` (for example ASM 9.10.1 instead of vanilla ASM 9.6), because Fabric Loader 0.20.1 rejects duplicate ASM classes on the classpath.

### 3. Fabric mod

The source builds for every Minecraft release that Fabric Loader supports: 1.14 to 26.4.1. `mod/builds.txt` lists the 21 builds: target Minecraft version, numeric version code, Java release, remap flag, Fabric API version, `minecraft` dependency range, and the game versions that use the jar. One Java source tree in `mod/src/main/java` uses `//#if MC >= N` switches that a Gradle task in `mod/build.gradle` resolves for each target; the sources use official Mojang mappings. Minecraft 1.14–1.21.11 are remapped (`net.fabricmc.fabric-loom-remap` with `loom.officialMojangMappings()`); Minecraft 26.x ships unobfuscated, so those builds use `net.fabricmc.fabric-loom` with no mappings line and plain `implementation` dependencies. Fabric Loader is 0.20.1; Fabric API versions are in `builds.txt` (from `0.28.5+1.14` to `0.170.0+26.4.1`).

Loom 1.20.2 needs **Java 25+ to run Gradle**. Each jar compiles with `--release` for the Java its game needs: 8 (1.14–1.16.5), 17 (1.17–1.20.4), 21 (1.20.5–1.21.11), and 25 (26.1+).

```bash
cd mod
JAVA_HOME=/path/to/jdk-25 ./gradlew build -Pbuild=1.21.4
# jar: build/libs/noir-client-0.3.0+mc1.21.4.jar (1.21.4 is the default target)
# other targets: -Pbuild=1.14.4, 1.15.2, 1.16.5, 1.17.1, 1.18.2, 1.19.2, 1.19.4, 1.20.1, 1.20.4, 1.20.6, 1.21.1, 1.21.3, 1.21.5, 1.21.8, 1.21.10, 1.21.11, 26.1.2, 26.2, 26.3, 26.4.1
```

If you change the mod, rebuild and copy `mod/build/libs/noir-client-0.3.0+mc*.jar` to `launcher/assets/noir-mods/` so the launcher installs them.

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

- Small mixins support the mod: `KeyBindingMixin` for toggle sneak and `MouseMixin` for the CPS counter run on every version (`MouseMixin` targets `onPress` before 1.21.9 and `onButton` from 1.21.9); `HudMixin` is only in the 1.14 build because Fabric API 1.14 has no HUD callback. 26.x uses the Fabric HUD element registry and key mapping helper. The mod handles the drawing, screen, input, option, particle, and key-code API changes of each version in small helper classes (`Gfx`, `Compat`, `Keys`, `FpsPresets`). No network packets, no capes.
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
  assets/        Embedded Noir mod jars (launcher/assets/noir-mods/, one per Minecraft era)
mod/             Fabric client mod, Minecraft 1.14 to 26.4.1 (Java)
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
- 2026-12-21 (mod 0.3.0, multi-version mod): all 21 mod builds pass (`./gradlew build -Pbuild=<target>` for 1.14.4, 1.15.2, 1.16.5, 1.17.1, 1.18.2, 1.19.2, 1.19.4, 1.20.1, 1.20.4, 1.20.6, 1.21.1, 1.21.3, 1.21.4, 1.21.5, 1.21.8, 1.21.10, 1.21.11, 26.1.2, 26.2, 26.3, 26.4.1). Jars checked: `fabric.mod.json` version, `minecraft` range, minimum Java, mixin compatibility level, class file major version (52, 61, 65, 69 = Java 8, 17, 21, 25), `HudMixin` only in the 1.14 jar, and mixin bytecode targets remapped to intermediary names that exist in each version's intermediary Minecraft jar. Launcher: `cargo test` — 83 passed; `cargo build --release` — pass; Java 25 handling added for 26.x (runtime download to `<noir root>/runtime/java-25`). Real `noir play --prepare-only --loader fabric`: 1.21.4, 1.16.5, 1.14.4, and 26.4.1 each installed their matching embedded jar; after the 1.19 scissor fix and the separate 1.21.10 build, 1.19, 1.21.9, 1.21.10, and 1.21.11 also installed their matching jars (`mc1.19.2`, `mc1.21.10`, `mc1.21.10`, `mc1.21.11`). `bundled_mod_table_matches_mod_builds_file` checks that the launcher table and `mod/builds.txt` agree on all 21 jars and 50 versions. No game was started with the 0.3.0 jars.
- 2026-12-21 (v0.1.5 release, launcher 0.1.5 + mod 0.3.0): bumped `launcher/Cargo.toml`, `launcher/Cargo.lock`, and `api/package.json` to 0.1.5. `cargo test` — 83 passed; `cargo build --release` — pass (`noir.exe` 8,773,120 bytes, `noir-launcher.exe` 13,186,560 bytes; `noir --version` printed `noir 0.1.5`; `noir-launcher.exe` contains `Noir Launcher v0.1.5`; all 21 `noir-client-0.3.0+mc*.jar` names are embedded in `noir.exe`). Real `noir play --prepare-only --version 1.21.4 --loader fabric` run with the release `noir.exe` in a temp `NOIR_HOME`: 11 mods including `noir-client-0.3.0+mc1.21.4.jar`, 92 classpath entries. Release `v0.1.5` on GitHub: tag `v0.1.5`; assets `noir-launcher.exe`, `noir.exe`, `noir-client-windows-x64.zip` (11,829,127 bytes; forward-slash entries: both exes, `README.txt`, the `noir-mods/` folder, and 21 jars), and 21 `noir-client-0.3.0+mc*.jar` files; every asset was downloaded and its SHA-256 hash matched the local build. The Windows zip was rebuilt once after an audit to use forward-slash entry names and to fix the version label location in `README.txt`. No game was started with the 0.3.0 jars, and the release launcher window was not opened.
- Not checked: live Stripe payments, a remote multi-user deployment, skin upload and capes against a live Minecraft token, Modrinth install/update against a real account (covered by unit tests and hash-checked code paths only), a live CurseForge search/install with a real API key, and actually launching Minecraft through Forge/Quilt/NeoForge (planning and file setup only).

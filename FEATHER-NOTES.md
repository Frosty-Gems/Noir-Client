# Feather reference files (study only)

Source: `D:\Development Projects\Noir Client\Feather files`
Copied here on 2026-12-20. These files are Feather's proprietary work.
They are ignored by git. Use them to understand behavior only.
Write all our code ourselves.

## What is here

| Path | What it is |
| --- | --- |
| `feather-standalone.jar` | Fabric mod jar, "Feather Loader" chain loader, version 0.2.4, MC 1.20.1, Fabric loader >= 0.15.11 |
| `jar-src/` | Decompiled Java source of the jar (CFR 0.152) |
| `launcher-files/resources/app.asar` | Electron app archive of Feather Launcher 2.6.13-c |
| `launcher-files/resources/app.asar.unpacked/` | Native file outside the archive: `dist/native/cleanup.feather` |
| `launcher-files/resources/app-update.yml` | Update feed: `https://launcher.feathercdn.net/dl/` |
| `asar-extracted/` | Unpacked `app.asar` (1801 files, 41 MB) |

## The jar (Feather Loader chain loader)

Small mod. Entry point `preLaunch`: `net.digitalingot.loader.chain.ChainEntrypoint`.

1. Reads `https://feather-loader.feathermc.com/index.json` (libraries, chainLoader version, fabricLoader versions).
2. Checks chain loader version. If older than index, opens `openUrl` and exits.
3. Downloads each library to `<gameDir>/feather-loader/libs/<name>` when SHA1 differs.
   Adds `classpath: true` libraries to the Fabric classpath.
4. Picks the Fabric Loader API build for the Fabric Loader version in use (highest minimum version first).
5. Calls `net.digitalingot.loader.FeatherEntrypoint.onPreLaunch(index)`.
   That class is NOT in the jar. It comes from the downloaded libraries.
   So the real Feather client code is downloaded at run time and is not in these files.
6. System properties: `feather.loader.local`, `feather.loader.local-only`, `FEATHER_DEBUG`.
7. HTTP client: `HttpsURLConnection`, TLS 1.2, User-Agent `Feather Loader/0.2.4`, 3 retries, 1 KB buffer, download speed callback.

## The launcher (Electron 2.6.13-c)

- Main process: `asar-extracted/dist/main.bundle.js` (minified, 469 KB).
- Renderer: Angular 17 apps in `dist/launcher` (main UI), `dist/launcher-chat`, `dist/launcher-log`.
- Preload scripts: `dist/electron-launcher/preload/` (preload.js 930 KB, preload-launch-fork.js 210 KB, skin and world features, player server addon).
- Core launch logic: native Rust addon `dist/native/index.node` (12 MB), used through `preload/rust-launcher.js`.
- `package.json`: name `feather`, author Digital Ingot, Inc., main `dist/main.bundle.js`.

### Native Rust addon exports (from `rust-launcher.js`)

Tasks and downloads: `getExpectedTasks`, `getDownloaded`, `getCurrentDownloadRate`, `repair`,
`fetchVersionIndex`, `getMetadata`, `getName`, `getSize`, `newHashedFile`.
Launch: `newLaunchOptions`, `startMinecraft`, `setBasePath`, `resetBasePath`,
`setModsToLink`, `resetModsToLink`, `newAccount`, `newAccountSwitcher`, `newDRM`, `proxyTo`.
Software and Java: `fetchSoftwareIndex`, `getSoftwareKind`, `getSoftwareVersion`,
`getSoftwareDefaultJavaArgs`, `listSoftwareVersions`, `listSoftwareJavaVersions`, `getJavaVersionName`.
Server: `startServer`, `getServerPort`, `getServerCPUUsage`, `getServerMemoryUsage`, `getServerPlayerCount`.

### UI routes (Angular)

`""` (home/play), `mods`, `skins`, `settings`, `player-server`, `partner-server`, `**` (fallback).
Feature code sits in `dist/launcher/main.*.js` and chunk files `214`, `650`, `scripts`, `19`, `24`, `398`, `528`, `625`, `672`, `979`.

### Endpoints seen in the code

- `https://launcher.feathercdn.net/dl/` (updates, `app-update.yml`)
- `https://misc-api.feathermc.com/v1/update/url`
- `https://electron-launcher.feathermc.com/` : `languages2/language_list.json`, `launch-background.json`,
  `mod-validation2.json`, `modrinth.json`, `mods.json`, `server-templates2.json`
- `https://feather-loader.feathermc.com/index.json` (loader index)
- `feathermc.com`: `version_index.json`, `runtime_index.json`, `software_index.json`, `proxy_list.json`, `token`, `v1/ban/bans/me`
- `https://chat-images.feathermc.com/`
- Modrinth API v2 (mod search and versions), Mojang profile lookup.
- Microsoft login: live.com OAuth desktop flow, Xbox Live, `api.minecraftservices.com`.
- Telemetry: aptabase, rybbit, ads (inmobi, feathermc.com/ads).

### External libraries the UI uses (from package.json)

Angular 17 + NgRx, ngx-charts, swiper, skinview3d (3D skin viewer), prismarine-nbt (NBT read),
electron-updater, electron-log, fuse.js, markdown-it, jwt-decode, ngx-infinite-scroll, ngx-emoji-mart.

## Notes for the Rust port

- Our plan: keep the Rust launcher (`launcher/`) and add features from Feather one at a time.
- The actual Feather launch logic is compiled inside `index.node`. We can inspect its strings
  and behavior, but we do not copy it.
- The jar is a thin chain loader, not the client. The client is downloaded at run time from
  `feather-loader.feathermc.com`. Nothing in these files is the client mod itself.
- Do not reuse Feather names, logos, domains, or fonts. Our launcher is Noir.

## Feature map: Feather launcher vs Noir (Rust)

Every Feather launcher page and what Noir now has in Rust:

| Feather feature | Noir status |
| --- | --- |
| Home/Play, version selector, news, partner servers | Home with hero Play, version picker, loader menu (Vanilla, Fabric, Quilt, Forge, NeoForge), launch error tips (copy log, open folder). News and partner servers are Feather network services and are not copied. |
| Skins page (skins tab, add by player name, add PNG file, preview, classic/slim) | Ported: `skins.rs` library in `<noir root>/skins`, add by Mojang player name or PNG file, classic/slim/auto, 2D front preview drawn from the PNG pixels. |
| Capes tab | Ported with the Mojang account API: list and equip/remove capes when `NOIR_MC_ACCESS_TOKEN` and `NOIR_MC_UUID` are set. |
| Mods page (Modrinth browse, categories, versions, dependency list, install, manage mods, enable/disable, add own mods, mod profiles, share/import profile codes, auto update) | Ported: `mods.rs` Modrinth search/versions/install with SHA-512 checks, installed list with enable/disable/remove, add local jar, update check via Modrinth hash API, profiles saved in `<noir root>/mod-profiles.json` with share codes (`noir1:` hex). Separate **Add Mods** page in the sidebar: large Modrinth/CurseForge site cards and a category list (single select) on the left, results on the right; selecting a site or category searches again. Loader-aware search/install (Fabric, Quilt, Forge, NeoForge) and a CurseForge source in `curseforge.rs` (official API with a free key, search with category ids from `/v1/categories`, file list, SHA-1 checked install, CDN fallback link). The **Mods** page manages installed mods and profiles. Mod icons and Modrinth's dependency picker are not drawn; Modrinth resolves dependencies itself when browsing. CurseForge auto-update is not built. |
| Player server (create server on this PC, EULA, version, RAM, slots, motd, Java, start/stop, console, player count, open folder, delete) | Ported: `server.rs` uses the official Mojang server jar per version, writes `eula.txt`, `server.properties`, `server.json`, starts/stops Java, pipes console commands, counts players from the log, shows recent output. The CPU/RAM graphs and mod/plugin manager on the server page are not ported. |
| Settings (RAM, Minecraft path, JVM args, resolution, language, log window mode, auto update, debug mode, build channel, repair game) | Ported: loader menu, memory, extra JVM args, window size, mod auto-update switch, show/hide launch log, debug mode, Repair game files, Performance controls (FPS preset for new versions, Apply to this version, optimized JVM flag switch), and a CurseForge API key card (key saved in `<noir root>/curseforge.key` or `CURSEFORGE_API_KEY`). Minecraft path stays `<noir root>` via `NOIR_HOME`; language list and beta/dev build channels belong to Feather's update service. |
| In-game HUD editor / mod menu (Right Shift, category sidebar, toggles, theme presets) | Ported as our own Fabric mod (built for every Fabric-supported Minecraft release, 1.14 to 26.4.1; the launcher bundles one jar per era and installs the jar for the chosen version): Right Shift opens a non-pausing screen in an original OneConfig-style shell (drawn Noir logo mark, sidebar pages Home, Mods, HUD, Keybinds, and Profiles, top search box, group cards that open settings pages, profiles). Module rows have toggles, three FPS preset buttons, toggle sprint and sneak, fullbright, zoom, cosmetics switch, and a drag-and-drop HUD editor with edge snap, Done, and Reset layout. HUD elements (FPS/preset line, cosmetic line, coordinates, keystrokes, armor, CPS) can each be turned off and moved. Mako Client docs were used as ideas only (GPL-3.0, no code copied). |
| Accounts (Microsoft login, account switcher) | Not built. Noir still uses an offline account or `NOIR_MC_ACCESS_TOKEN` + `NOIR_MC_UUID`. A real Microsoft OAuth app registration is needed. |
| In-app chat / friends, logs window | Not built. Chat needs a chat backend and protocol; Noir shows the launch log on Home and hides it with a setting. |
| Updates, telemetry, ads | Not copied. They point at Feather services. |

## Re-run the extraction

- Jar decompile: `java -jar cfr.jar feather-standalone.jar --outputdir out`
- ASAR unpack: the script used is in chat history (bun, reads the 16-byte header at offset 4/12).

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

## Re-run the extraction

- Jar decompile: `java -jar cfr.jar feather-standalone.jar --outputdir out`
- ASAR unpack: the script used is in chat history (bun, reads the 16-byte header at offset 4/12).

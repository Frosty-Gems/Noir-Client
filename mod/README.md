# Noir Client mod (Fabric, Minecraft 1.14 to 26.4.1)

Client-side Fabric mod with an original OneClient-style lobby (our own main menu in place of the
vanilla title screen), an original OneConfig-style in-game menu, a drag-and-drop HUD editor,
FPS presets, toggle sprint and sneak, zoom, fullbright, and particle cosmetics.

The mod is built for **every Minecraft release that Fabric Loader supports**: 1.14 to 26.4.1
(50 versions, Quilt loads Fabric mods too). One Java source tree in `src/main/java` uses
`//#if MC >= N` switches; a task in `build.gradle` resolves them for each target, so the
21 jars stay in step. `builds.txt` lists every build: target Minecraft version, numeric
version code, Java release, remap flag, Fabric API version, the `minecraft` dependency
range, and the game versions that use the jar.

The launcher embeds all 21 jars (`launcher/assets/noir-mods/`) and installs the jar for the
chosen Minecraft version. Snapshots, old alpha, old beta, Forge, NeoForge, and vanilla
cannot load the mod (Fabric only).

## Build

Loom 1.20.2 needs **Java 25 or newer to run Gradle**. Each jar compiles with `--release`
for the Java its game needs: 8 (1.14–1.16.5), 17 (1.17–1.20.4), 21 (1.20.5–1.21.11),
and 25 (26.1+).

- 1.14–1.21.11 are obfuscated: these builds use `net.fabricmc.fabric-loom-remap` with official
  Mojang mappings (`loom.officialMojangMappings()`), and the mixin targets are remapped to
  intermediary names.
- 26.x ships unobfuscated: these builds use `net.fabricmc.fabric-loom` with no mappings line
  and plain `implementation` dependencies.

```bash
cd mod
export JAVA_HOME=/path/to/jdk-25
./gradlew build -Pbuild=1.21.4        # default target when -Pbuild is omitted
./gradlew build -Pbuild=1.14.4        # any target from builds.txt
ls build/libs/noir-client-0.4.0+mc*.jar
```

The jar is `build/libs/noir-client-0.4.0+mc<target>.jar`. Its `fabric.mod.json` carries the
matching `minecraft` range (for example `>=1.14 <1.15` or `>=1.21.9 <26`), the minimum Java
version, and the mixin compatibility level. Put it in the Minecraft `mods/` folder with
Fabric API for that Minecraft version (exact versions in `builds.txt`) and the mods the
launcher installs. After a change, copy the jars to `launcher/assets/noir-mods/`.

## Lobby (Noir main menu)

The Noir lobby takes the place of the vanilla title screen on every Minecraft version the mod
supports (1.14 to 26.4.1). It follows the OneClient flow from the lobby to the menu to the
in-game modules:

- **Lobby:** our drawn Noir logo mark, the NOIR CLIENT wordmark, and glass buttons:
  Singleplayer, Multiplayer, Realms (1.16.5 and newer), then Settings and Mods side by side.
  The backdrop is our own night sky: a dark gradient, a soft purple and cyan glow, and
  twinkling stars. The footer shows `NOIR CLIENT  Fabric <version>` on the left and the Mojang
  notice on the right. The top-right chips are `Vanilla Menu`, `Fullscreen`, and `Quit`.
- **Menu:** **Mods** opens the Noir menu on its Mods page (mod cards). `Esc` or `Right Shift`
  closes the menu and returns to the lobby. In the lobby every setting can be changed and
  toggled; the HUD editor stays in game only (its buttons read `HUD editor in game` and
  `In game only`).
- **In-game modules:** each mod card on the Mods page (Noir HUD, Performance, Movement, Visual,
  Client) opens its own settings page with the module toggles, the FPS preset buttons, and the
  HUD editor button.
- **Vanilla Menu** switches to the vanilla title screen and turns the lobby off (`lobby` in
  `config/noir-client.json`). Turn the lobby back on with the **Noir lobby** module under
  **Client** on the Mods page.
- **How it opens:** the client tick checks the open screen. When the vanilla title screen
  appears and `lobby` is true, the mod swaps in the Noir lobby.

## Menu (`Right Shift`)

`Right Shift` opens the Noir menu above the game without pausing. `Right Shift` or `Esc` closes it.
From the Noir lobby, the **Mods** button opens the same menu on its Mods page, and closing the
menu returns to the lobby.

When OneConfig is installed (the launcher adds it on Minecraft 1.21.1, 1.21.11, and 26.1.2–26.4.1 with OneClient's bundles), OneConfig opens its own screen on the same `Right Shift` press before this mod's tick runs. The mod sees that OneConfig screen and swaps the Noir menu in, so `Right Shift` still shows the Noir menu. OneConfig's menu and HUD editor stay open with `/oneconfig` and `/oneconfig hud`.

The shell follows the OneConfig layout (sidebar with a logo, pages, a top search box, and module cards) and is written as our own code. The logo mark is drawn in the game (a dark N on an accent tile, with a cyan corner dot on large sizes); no Polyfrost or OneLauncher code or assets are used.

- **Backdrop:** blurred and darkened game view, dark panel with a purple and pink accent.
- **Sidebar:** the drawn Noir logo mark, the pages Home, Mods, HUD, Keybinds, and Profiles, and key hints at the bottom. A search box (`Ctrl+F` focuses it) sits at the top of the content area and searches across all modules; type in it to see matching modules from every group.
- **Home:** a hero line, quick actions (FPS preset, HUD editor, Profiles), stat tiles (modules, FPS preset, profile), and links to the mod groups.
- **Mods:** a grid of five mod cards (Noir HUD, Performance, Movement, Visual, Client) with an on/total count. Click a card to open its settings page with a **Back** button, module rows with toggle switches (click to switch on or off), FPS preset buttons, and the HUD layout **Open** button (`In game only` while no world is loaded, for example when the lobby opened the menu). The list scrolls with the mouse wheel; `K` and `C` key chips show the matching key binds. The **Client** card holds the **Noir lobby** toggle.
- **HUD:** HUD element toggles and the button that opens the HUD editor.
- **Keybinds:** the key list (`Right Shift`, `Ctrl+F`, `K`, `C`).
- **Profiles:** Default, Competitive, and Cinematic. Applying one sets its FPS preset and options, saves the profile name in `config/noir-client.json`, and turns toggle sneak off. Toggling a module or choosing an FPS preset sets the profile to `Custom`.

## Pages and profiles

| Profile | HUD elements | Cosmetics | Toggle sprint | Fullbright | FPS preset |
| --- | --- | --- | --- | --- | --- |
| Default | All on | on | off | off | Balanced |
| Competitive | FPS, keystrokes, CPS | off | on | on | Competitive |
| Cinematic | Cosmetic line only | on | off | off | Balanced |

Zoom stays on in every profile, and toggle sneak is set off when a profile is applied. Profiles only change client settings and the FPS preset; the game's FOV, brightness, and key binds are not touched.

| Category | Module | What it does |
| --- | --- | --- |
| HUD | Show HUD | Master switch for every HUD element. |
| HUD | FPS counter | Current FPS and the active preset. |
| HUD | Coordinates | XYZ position. |
| HUD | Cosmetic line | Equipped cosmetic under the FPS line. |
| HUD | Keystrokes | W, A, S, D key boxes that light up while held. |
| HUD | Armor status | Up to four armor icons with durability bars. |
| HUD | CPS counter | Left and right clicks per second. |
| HUD | HUD layout | Opens the HUD editor. |
| Movement | Toggle sprint | Sprint while you hold forward. No double tap. |
| Movement | Toggle sneak | Press sneak once to keep sneaking. Press again to stop. |
| Performance | FPS Presets | Balanced, Competitive, and Max FPS buttons. |
| Performance | Fullbright | Raises brightness to maximum; off puts it back to normal. |
| Visual | Cosmetic effects | Client-side particles around your player. |
| Visual | Zoom | Hold `C` to zoom in. Release `C` to return. |
| Client | Noir lobby | Show the Noir lobby in place of the vanilla title screen. |

## HUD editor

Open **HUD layout** from the HUD category (or All modules) and press **Open**.

- The menu hides and a slim top bar on the right shows the drawn logo mark, **HUD EDITOR**, **Reset layout**, and **Done**. The bar stays clear of the top-left HUD elements on small windows.
- Every HUD element is drawn on screen with an outline and a name badge. Disabled elements show `(off)` and a dim overlay.
- Drag any element with the left mouse button. Elements snap to the screen edges within 8 pixels.
- Positions are saved as fractions of the window size, so they follow window resizes.
- Default places use pixel spacing: FPS, cosmetic line, and coordinates stack at the top-left; CPS, keystrokes, and armor stack at the bottom-left. The boxes do not overlap on short windows.
- **Reset layout** clears the saved positions and puts every element back in its default place.
- **Done** goes back to the menu. `Right Shift` or `Esc` closes the whole menu. Changes are saved to `config/noir-client.json`.

## Key binds

- `Right Shift` opens and closes the menu.
- `K` cycles the FPS preset (only while no screen is open): Balanced, Competitive, Max FPS.
- Hold `C` to zoom (FOV 30 while held; the saved FOV returns on release). When Zoomify is installed (it also uses `C`), the Noir zoom stays off and Zoomify handles the key.

## Settings file

The menu saves to `config/noir-client.json` in the Minecraft run directory:

```json
{
  "showHud": true,
  "showFps": true,
  "showCoords": true,
  "showCosmeticLine": true,
  "showKeystrokes": true,
  "showArmor": true,
  "showCps": true,
  "fullbright": false,
  "cosmetics": true,
  "zoom": true,
  "toggleSprint": false,
  "toggleSneak": false,
  "preset": "balanced",
  "profile": "Default",
  "lobby": true,
  "hudPos": {
    "fps": [0.004, 0.01],
    "coords": [0.004, 0.086]
  }
}
```

Missing fields use their defaults, so a config file from version 0.1.0 still loads (new files get `"lobby": true`). The saved preset applies once when the client starts.

## FPS presets

Each preset changes real video options and saves them. FOV, brightness, sensitivity, and key binds are not touched.

| Preset | Render distance | Simulation distance | Entity distance | Max FPS | VSync | Particles | Clouds | Graphics | Mipmap | Biome blend |
| --- | ---: | ---: | ---: | ---: | --- | --- | --- | --- | ---: | ---: |
| Balanced | 10 | 6 | 0.75 | 180 | off | Decreased | Fast | Fancy | 2 | 0 |
| Competitive | 10 | 6 | 0.50 | 220 | off | Decreased | Fast | Fancy | 2 | 0 |
| Max FPS | 8 | 5 | 0.50 | 260 | off | Minimal | Off | Fast | 0 | 0 |

## Cosmetics

The launcher writes `config/noir-cosmetics.json` in the game directory:

```json
{
  "equipped": "nova-halo",
  "cosmetics": [
    {"id": "nova-halo", "name": "Nova Halo", "style": "halo", "primary": "#FFD166", "secondary": "#FFF4C2"}
  ]
}
```

- Styles: `halo`, `crown`, `wings`, `aura`.
- `equipped` can be `null` or missing. A missing or broken file is ignored.
- The mod checks the file about once a second, so a changed file takes effect without a restart.
- Turn **Cosmetic effects** off in the menu to hide them without restarting.
- Cosmetics are **client-side particles around your own player**. Other players do not see them, and no packets are sent to a server.
- There are no capes, in line with the Mojang Usage Guidelines.

## Version differences

The menu, HUD editor, settings file, and modules are the same on every version. Small
compatibility layers in the mod handle the game API changes:

- **Drawing (`Gfx.java`):** `GuiComponent` (1.14–1.15.2), `PoseStack`/`MatrixStack` (1.16–1.19.4), `GuiGraphics` (1.20–1.21.11), and `GuiGraphicsExtractor` (26.x). Scissor uses GL calls on 1.14–1.15, `RenderSystem` on 1.16–1.19.2, and the game helper (`GuiComponent.enableScissor`) from 1.19.3.
- **Screens (`NoirMenuScreen.java`):** `render` on 1.14–1.21.11, `extractRenderState` on 26.1–26.3 (mouse X/Y arguments) and 26.4 (mouse X/Y on the extractor). Input uses `keyPressed(int, int, int)` before 1.21.9 and `KeyEvent`/`MouseButtonEvent` from 1.21.9.
- **Lobby (`NoirLobbyScreen.java`):** the client tick swaps `TitleScreen` for the lobby. Singleplayer and Multiplayer use `SelectWorldScreen(Screen)` and `JoinMultiplayerScreen(Screen)` on every version. Realms uses `RealmsMainScreen(Screen)` from 1.16.5 and is hidden on 1.14–1.15, which take a `RealmsScreen` parent. Settings uses `OptionsScreen(Screen, Options)` with the old package on 1.14–1.20.6, the `options` package on 1.21–26.2, and the three-argument constructor on 26.1–26.2 (two arguments again on 26.3+). Fullscreen uses `Window.toggleFullScreen()` up to 26.2 and the `fullscreen()` option from 26.3. Quit uses `Minecraft.stop()`. Rendering and clicks use the same version branches as the menu.
- **HUD (`NoirClient.java`):** Fabric `HudRenderCallback` on 1.15–1.21.11 (one lambda argument on 1.15, two from 1.16) and `HudElementRegistry` on 26.x. Fabric API 1.14 has no HUD callback, so the 1.14 jar adds `HudMixin` at the end of `Gui.render`.
- **Keys (`Keys.java`):** Minecraft 26.3 moved from GLFW numbers to SDL numbers for keys and mouse buttons; 1.14–1.21.11 and 26.1–26.2 use GLFW codes, 26.3+ uses `InputConstants` codes.
- **Mixins:** `KeyBindingMixin` (toggle sneak) and `MouseMixin` (CPS) run everywhere; `MouseMixin` targets `onPress` before 1.21.9 and `onButton` from 1.21.9. `HudMixin` is only in the 1.14 build.
- **FPS presets (`FpsPresets.java`):** direct `Options` fields on 1.14–1.18.2, `OptionInstance` from 1.19, `GraphicsStatus` on 1.16–1.21.10 (the `graphicsMode()` option), `GraphicsPreset` from 1.21.11 (the `graphicsPreset()` option), and `ParticleStatus` in its newer package from 1.21.2. The 1.21.11 graphics change is why 1.21.9–1.21.10 and 1.21.11 have separate builds.
- **Particles (`CosmeticEffects.java`):** `DustParticleOptions` takes floats on 1.14–1.16.5, a Vector3f on 1.17–1.21.1, and a packed color on 1.21.2+.

## Notes

- The big FPS gains come from the open-source mods the launcher installs, not from this mod alone: OneClient's HUD, Performance, QoL, and Utility bundles on the Minecraft versions OneClient supports (1.21.1, 1.21.11, 26.1.2–26.4.1), and on other versions the Modrinth FPS list (Sodium, Lithium, FerriteCore, Entity Culling, ImmediatelyFast, More Culling, BadOptimizations, Krypton, Fabric API, Cloth Config, plus C2ME, ScalableLux, Async Logger, Gnetum, Ixeris, and ModernFix).
- The client mixins are small: `KeyBindingMixin` makes the sneak key read as held while toggle sneak is on, `MouseMixin` feeds the CPS counter, and `HudMixin` (1.14 only) calls the HUD draw. No packets are sent by any of them.
- `HudRenderCallback` and the key binding helper are deprecated in newer Fabric API versions but still work on 1.15–1.21.11. 26.x uses the current HUD element registry and key mapping helper. They keep the mod small.
- Everything here is our own code. The menu idea follows common client-menu layouts (Feather and Mako were used as reading material only, and the OneConfig layout was rebuilt from scratch); the lobby follows the OneClient main menu flow as an idea only. No third-party code, fonts, icons, or logos were copied. OneLauncher is GPL-3.0-only and OneConfig is LGPL-3.0 with branding terms, so neither is bundled or linked.

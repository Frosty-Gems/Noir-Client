# Noir Client mod (Fabric 1.21.4)

Client-side Fabric mod with a full in-game menu, a drag-and-drop HUD editor,
FPS presets, toggle sprint and sneak, zoom, fullbright, and particle cosmetics.

The jar only loads on **Minecraft 1.21.4** (`minecraft ~1.21.4`, Java 21, Fabric API).
The launcher installs it for 1.21.4 only. Other versions launch with the FPS mods only.

## Build

Loom 1.19.7 needs **Java 25 or newer to run Gradle**. The mod itself compiles with `--release 21`.

```bash
cd mod
export JAVA_HOME=/path/to/jdk-25
./gradlew build
```

The mod jar is `build/libs/noir-client-0.2.0.jar`. Put it in the Minecraft `mods/` folder together with Fabric API 0.119.4+1.21.4 and the mods the launcher installs.

## Menu (`Right Shift`)

`Right Shift` opens the Noir menu above the game without pausing. `Right Shift` or `Esc` closes it.

- **Backdrop:** blurred and darkened game view, dark panel with a pink accent.
- **Sidebar:** All modules, HUD, Movement, Performance, and Visual. Key hints sit at the bottom.
- **Header:** category name, module count, and a search box (`Ctrl+F` focuses it). Search filters by name, description, or category.
- **Module rows:** a name, one line of description, and a toggle switch (ON/OFF). Click a row to switch it on or off. The list scrolls with the mouse wheel. `K` and `C` key chips show the matching key binds.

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

## HUD editor

Open **HUD layout** from the HUD category (or All modules) and press **Open**.

- The menu hides and a slim top bar on the right shows **HUD EDITOR**, **Reset layout**, and **Done**. The bar stays clear of the top-left HUD elements on small windows.
- Every HUD element is drawn on screen with an outline and a name badge. Disabled elements show `(off)` and a dim overlay.
- Drag any element with the left mouse button. Elements snap to the screen edges within 8 pixels.
- Positions are saved as fractions of the window size, so they follow window resizes.
- Default places use pixel spacing: FPS, cosmetic line, and coordinates stack at the top-left; CPS, keystrokes, and armor stack at the bottom-left. The boxes do not overlap on short windows.
- **Reset layout** clears the saved positions and puts every element back in its default place.
- **Done** goes back to the menu. `Right Shift` or `Esc` closes the whole menu. Changes are saved to `config/noir-client.json`.

## Key binds

- `Right Shift` opens and closes the menu.
- `K` cycles the FPS preset (only while no screen is open): Balanced, Competitive, Max FPS.
- Hold `C` to zoom (FOV 30 while held; the saved FOV returns on release).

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
  "hudPos": {
    "fps": [0.004, 0.01],
    "coords": [0.004, 0.086]
  }
}
```

Missing fields use their defaults, so a config file from version 0.1.0 still loads. The saved preset applies once when the client starts.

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

## Notes

- The big FPS gains come from the open-source mods the launcher installs (Sodium, Lithium, FerriteCore, Entity Culling, ImmediatelyFast, More Culling, BadOptimizations, Krypton, plus Fabric API and Cloth Config), not from this mod alone.
- The mod has two small client mixins: `KeyBindingMixin` makes the sneak key read as held while toggle sneak is on, and `MouseMixin` feeds the CPS counter. No packets are sent by either.
- `HudRenderCallback` and the key binding helper are deprecated in Fabric API 1.21.4 but still work. They keep the mod small.
- Everything here is our own code. The menu idea follows common client-menu layouts (Feather and Mako were used as reading material only); no third-party code or assets were copied.

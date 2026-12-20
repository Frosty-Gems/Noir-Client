# Noir Client mod (Fabric 1.21.4)

Client-side Fabric mod with an in-game menu, FPS presets, a small FPS HUD, zoom,
fullbright, and particle cosmetics.

## Build

Loom 1.19.7 needs **Java 25 or newer to run Gradle**. The mod itself compiles with `--release 21`.

```bash
cd mod
export JAVA_HOME=/path/to/jdk-25
./gradlew build
```

The mod jar is `build/libs/noir-client-0.1.0.jar`. Put it in the Minecraft `mods/` folder together with Fabric API 0.119.4+1.21.4 and the mods the launcher installs.

## Controls

- `Right Shift` opens the Noir menu above the game without pausing. `Right Shift` or `Esc` closes it.
- Left side of the menu: **All**, **HUD**, **Performance**, **Visual**.
- Right side: preset buttons (Balanced, Competitive, Max FPS) and toggles for Show HUD, Coordinates, Cosmetic line, Fullbright, Cosmetic effects, and Hold C to zoom.
- `K` cycles the FPS preset: Balanced, Competitive, Max FPS.
- Hold `C` to zoom (FOV 30 while held; the saved FOV returns on release).
- Fullbright sets gamma to 1.0; turning it off restores 0.5.

## Settings file

The menu saves to `config/noir-client.json` in the Minecraft run directory:

```json
{
  "showHud": true,
  "showCoords": true,
  "showCosmeticLine": true,
  "fullbright": false,
  "cosmetics": true,
  "zoom": true,
  "preset": "balanced"
}
```

The saved preset applies once when the client starts.

## FPS presets

Each preset changes real video options and saves them. FOV, brightness, sensitivity, and key binds are not touched.

| Preset | Render distance | Simulation distance | Entity distance | Max FPS | VSync | Particles | Clouds | Graphics | Mipmap | Biome blend |
| --- | ---: | ---: | ---: | ---: | --- | --- | --- | --- | ---: | ---: |
| Balanced | 10 | 6 | 0.75 | 180 | off | Decreased | Fast | Fancy | 2 | 0 |
| Competitive | 10 | 6 | 0.50 | 220 | off | Decreased | Fast | Fancy | 2 | 0 |
| Max FPS | 8 | 5 | 0.50 | 260 | off | Minimal | Off | Fast | 0 | 0 |

## HUD

- Line 1: preset and current FPS.
- Line 2 (optional): equipped cosmetic or "No cosmetic equipped".
- Line 3 (optional): XYZ coordinates.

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
- Cosmetics are **client-side particles around your own player** in v1. Other players do not see them, and no packets are sent to a server.
- There are no capes, in line with the Mojang Usage Guidelines.

## Notes

- The big FPS gains come from the bundled open-source mods the launcher installs (Sodium, Lithium, FerriteCore, Entity Culling, ImmediatelyFast, More Culling, BadOptimizations, Krypton, plus Fabric API and Cloth Config), not from this mod alone.
- `HudRenderCallback` and the key binding helper are deprecated in Fabric API 1.21.4 but still work. They are used to keep the mod small and compatible.
- The menu layout and feature list were inspired by Mako Client's in-game UI and Optimize modes (ideas only; Mako is GPL-3.0 and no code was copied).
- Not copied from Feather Client or any third-party mod.

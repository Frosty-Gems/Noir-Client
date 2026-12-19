# Noir Client mod (Fabric 1.21.4)

Client-side Fabric mod with FPS presets, a small FPS HUD, and particle cosmetics.

## Build

Loom 1.19.7 needs **Java 25 or newer to run Gradle**. The mod itself compiles with `--release 21`.

```bash
cd mod
export JAVA_HOME=/path/to/jdk-25
./gradlew build
```

The mod jar is `build/libs/noir-client-0.1.0.jar`. Put it in the Minecraft `mods/` folder together with Fabric API 0.119.4+1.21.4 and the mods the launcher installs.

## Controls

- `K` cycles the FPS preset: Balanced, Competitive, Max FPS. Each preset changes real video options and saves them.
- Balanced is applied once when the client starts.
- The HUD in the top-left shows the preset, current FPS, and equipped cosmetic.

| Preset | Render distance | Simulation distance | Max FPS | VSync | Particles | Clouds | Graphics | Mipmap | Biome blend |
| --- | ---: | ---: | ---: | --- | --- | --- | --- | ---: | ---: |
| Balanced | 12 | 8 | 120 | on | Decreased | Fancy | Fancy | 4 | 2 |
| Competitive | 10 | 6 | 180 | off | Decreased | Fast | Fancy | 2 | 0 |
| Max FPS | 8 | 5 | 260 | off | Minimal | Off | Fast | 0 | 0 |

Entity distance is 0.75 for Balanced and 0.50 for the other two presets.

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
- Cosmetics are **client-side particles around your own player** in v1. Other players do not see them, and no packets are sent to a server.
- There are no capes, in line with the Mojang Usage Guidelines.

## Notes

- The big FPS gains come from the bundled open-source mods the launcher installs (Sodium, Lithium, FerriteCore, Entity Culling, ImmediatelyFast, More Culling, BadOptimizations, Krypton, plus Fabric API and Cloth Config), not from this mod alone.
- `HudRenderCallback` is deprecated in Fabric API 1.21.4 but still works. It is used to keep the mod small and compatible.
- Not copied from Feather Client or any third-party mod.

//! Launch tuning for every Minecraft version.
//!
//! Two parts:
//! - JVM flags for the G1 garbage collector. They work on Java 8 through Java 25;
//!   `-XX:+IgnoreUnrecognizedVMOptions` makes older or newer Java skip flags it
//!   does not know instead of failing to start.
//! - Video option presets written to `options.txt`, with formats chosen by the
//!   Minecraft era (legacy, mid, modern) so the game reads the right types.

use anyhow::{bail, Context, Result};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// FPS preset for new instances and for the "Apply FPS preset" button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FpsPreset {
    Balanced,
    MaxFps,
    Off,
}

impl FpsPreset {
    pub const ALL: [FpsPreset; 3] = [FpsPreset::Balanced, FpsPreset::MaxFps, FpsPreset::Off];

    pub fn parse(text: &str) -> Option<FpsPreset> {
        match text.trim().to_ascii_lowercase().as_str() {
            "balanced" | "balance" => Some(FpsPreset::Balanced),
            "max" | "max_fps" | "max-fps" | "maxfps" => Some(FpsPreset::MaxFps),
            "off" | "none" | "skip" => Some(FpsPreset::Off),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            FpsPreset::Balanced => "balanced",
            FpsPreset::MaxFps => "max",
            FpsPreset::Off => "off",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FpsPreset::Balanced => "Balanced",
            FpsPreset::MaxFps => "Max FPS",
            FpsPreset::Off => "Off",
        }
    }
}

/// What one launch should tune.
#[derive(Debug, Clone, Copy)]
pub struct LaunchOptimization {
    /// Add the optimized JVM flags before the version's own JVM arguments.
    pub jvm: bool,
    /// Preset used when the instance has no `options.txt` yet.
    pub fps_preset: FpsPreset,
}

impl Default for LaunchOptimization {
    fn default() -> Self {
        Self {
            jvm: true,
            fps_preset: FpsPreset::Balanced,
        }
    }
}

/// Cross-version G1GC flags. Safe on Java 8, 17, 21, and 25.
pub fn jvm_args() -> Vec<String> {
    [
        "-XX:+IgnoreUnrecognizedVMOptions",
        "-XX:+UseG1GC",
        "-XX:+ParallelRefProcEnabled",
        "-XX:+UnlockExperimentalVMOptions",
        "-XX:+DisableExplicitGC",
        "-XX:+PerfDisableSharedMem",
        "-XX:+UseStringDeduplication",
        "-XX:MaxGCPauseMillis=100",
        "-XX:G1NewSizePercent=28",
        "-XX:G1HeapRegionSize=8M",
        "-XX:G1ReservePercent=20",
        "-XX:G1HeapWastePercent=5",
        "-XX:G1MixedGCCountTarget=3",
        "-XX:G1MixedGCLiveThresholdPercent=90",
        "-XX:InitiatingHeapOccupancyPercent=20",
        "-XX:G1RSetUpdatingPauseTimePercent=5",
        "-XX:SurvivorRatio=32",
        "-XX:MaxTenuringThreshold=1",
    ]
    .iter()
    .map(|flag| (*flag).to_owned())
    .collect()
}

/// `options.txt` key format for a Minecraft version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Era {
    /// Beta, Alpha, and 1.0 through 1.12.2.
    Legacy,
    /// 1.13 through 1.18.2.
    Mid,
    /// 1.19 and newer, plus snapshots.
    Modern,
}

fn era_for(mc_version: &str) -> Era {
    let version = mc_version.trim();

    if version.starts_with('b') || version.starts_with('a') {
        return Era::Legacy;
    }

    let mut parts = version.split('.');
    let major = parts.next().and_then(|part| part.parse::<u32>().ok());

    if major != Some(1) {
        return Era::Modern;
    }

    let minor = parts
        .next()
        .map(|part| part.chars().take_while(char::is_ascii_digit).collect::<String>())
        .and_then(|part| part.parse::<u32>().ok());

    match minor {
        Some(minor) if minor < 13 => Era::Legacy,
        Some(minor) if minor < 19 => Era::Mid,
        _ => Era::Modern,
    }
}

#[derive(Debug, Clone, Copy)]
struct PresetValues {
    render_distance: u32,
    simulation_distance: u32,
    entity_distance_scaling: f32,
    particles: u32,
    clouds_off: bool,
    graphics: u32,
    mipmap_levels: u32,
    max_fps: u32,
}

fn preset_values(preset: FpsPreset) -> Option<PresetValues> {
    match preset {
        FpsPreset::Balanced => Some(PresetValues {
            render_distance: 10,
            simulation_distance: 6,
            entity_distance_scaling: 0.75,
            particles: 1,
            clouds_off: false,
            graphics: 1,
            mipmap_levels: 2,
            max_fps: 180,
        }),
        FpsPreset::MaxFps => Some(PresetValues {
            render_distance: 8,
            simulation_distance: 5,
            entity_distance_scaling: 0.5,
            particles: 2,
            clouds_off: true,
            graphics: 0,
            mipmap_levels: 0,
            max_fps: 260,
        }),
        FpsPreset::Off => None,
    }
}

/// `key:value` lines for the preset, in the format this Minecraft version reads.
pub fn options_lines(mc_version: &str, preset: FpsPreset) -> Vec<String> {
    let Some(values) = preset_values(preset) else {
        return Vec::new();
    };

    let era = era_for(mc_version);
    let clouds = if values.clouds_off { "false" } else { "fast" };
    let fancy = values.graphics > 0;
    let mut lines = Vec::new();

    match era {
        Era::Legacy => {
            lines.push(format!("renderDistance:{}", values.render_distance));
            lines.push(format!("particles:{}", values.particles));
            lines.push(format!("fancyGraphics:{fancy}"));
            lines.push("renderClouds:false".to_owned());
            lines.push(format!("maxFps:{}", values.max_fps));
            lines.push("enableVsync:false".to_owned());
            lines.push(format!("mipmapLevels:{}", values.mipmap_levels));
            lines.push("entityShadows:false".to_owned());
            lines.push("biomeBlendRadius:0".to_owned());
            lines.push("useVbo:true".to_owned());
        }
        Era::Mid => {
            lines.push(format!("renderDistance:{}", values.render_distance));
            lines.push(format!("simulationDistance:{}", values.simulation_distance));
            lines.push(format!(
                "entityDistanceScaling:{}",
                values.entity_distance_scaling
            ));
            lines.push("entityShadows:false".to_owned());
            lines.push(format!("particles:{}", values.particles));
            lines.push(format!("graphicsMode:{}", values.graphics));
            lines.push(format!("fancyGraphics:{fancy}"));
            lines.push("ao:false".to_owned());
            lines.push(format!("renderClouds:\"{clouds}\""));
            lines.push(format!("maxFps:{}", values.max_fps));
            lines.push("enableVsync:false".to_owned());
            lines.push(format!("mipmapLevels:{}", values.mipmap_levels));
            lines.push("biomeBlendRadius:0".to_owned());
        }
        Era::Modern => {
            lines.push(format!("renderDistance:{}", values.render_distance));
            lines.push(format!("simulationDistance:{}", values.simulation_distance));
            lines.push(format!(
                "entityDistanceScaling:{}",
                values.entity_distance_scaling
            ));
            lines.push("entityShadows:false".to_owned());
            lines.push(format!("particles:{}", values.particles));
            lines.push(format!("graphicsMode:{}", values.graphics));
            lines.push("ao:false".to_owned());
            lines.push(format!("renderClouds:\"{clouds}\""));
            lines.push(format!("maxFps:{}", values.max_fps));
            lines.push("enableVsync:false".to_owned());
            lines.push(format!("mipmapLevels:{}", values.mipmap_levels));
            lines.push("biomeBlendRadius:0".to_owned());
        }
    }

    lines
}

fn option_key(line: &str) -> &str {
    line.split(':').next().unwrap_or("").trim()
}

/// Write the preset into `options.txt`. Existing keys are replaced in place;
/// all other user settings (key binds, sound, language, FOV, sensitivity) stay.
pub fn apply_options_preset(
    game_dir: &Path,
    mc_version: &str,
    preset: FpsPreset,
) -> Result<PathBuf> {
    let lines = options_lines(mc_version, preset);

    if lines.is_empty() {
        bail!("Choose Balanced or Max FPS to apply an FPS preset.");
    }

    fs::create_dir_all(game_dir)
        .with_context(|| format!("Could not create {}", game_dir.display()))?;
    let path = game_dir.join("options.txt");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    let mut written: HashSet<String> = HashSet::new();

    for line in existing.lines() {
        if line.trim().is_empty() {
            continue;
        }

        let key = option_key(line);
        if let Some(replacement) = lines.iter().find(|item| option_key(item) == key) {
            if written.insert(key.to_owned()) {
                out.push(replacement.clone());
            }
        } else {
            out.push(line.to_owned());
        }
    }

    for line in &lines {
        if written.insert(option_key(line).to_owned()) {
            out.push(line.clone());
        }
    }

    let mut text = out.join("\n");
    text.push('\n');
    fs::write(&path, text).with_context(|| format!("Could not write {}", path.display()))?;
    Ok(path)
}

/// Write the preset only when the instance has no `options.txt` yet.
pub fn ensure_options(
    game_dir: &Path,
    mc_version: &str,
    preset: FpsPreset,
) -> Result<Option<PathBuf>> {
    if preset == FpsPreset::Off {
        return Ok(None);
    }

    let path = game_dir.join("options.txt");
    if path.exists() {
        return Ok(None);
    }

    apply_options_preset(game_dir, mc_version, preset).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "noir-optimize-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn jvm_flags_start_with_ignore_unknown_and_use_g1gc() {
        let args = jvm_args();
        assert_eq!(args[0], "-XX:+IgnoreUnrecognizedVMOptions");
        assert!(args.contains(&"-XX:+UseG1GC".to_owned()));
        assert!(args.contains(&"-XX:+UseStringDeduplication".to_owned()));
        let unlock = args
            .iter()
            .position(|arg| arg == "-XX:+UnlockExperimentalVMOptions")
            .unwrap();
        let experimental = args
            .iter()
            .position(|arg| arg == "-XX:G1NewSizePercent=28")
            .unwrap();
        assert!(unlock < experimental);
    }

    #[test]
    fn fps_presets_parse() {
        assert_eq!(FpsPreset::parse("Balanced"), Some(FpsPreset::Balanced));
        assert_eq!(FpsPreset::parse("max_fps"), Some(FpsPreset::MaxFps));
        assert_eq!(FpsPreset::parse("off"), Some(FpsPreset::Off));
        assert_eq!(FpsPreset::parse("ultra"), None);
    }

    #[test]
    fn options_format_matches_minecraft_era() {
        let legacy = options_lines("1.8.9", FpsPreset::MaxFps).join("\n");
        assert!(legacy.contains("renderClouds:false"));
        assert!(legacy.contains("fancyGraphics:false"));
        assert!(legacy.contains("renderDistance:8"));
        assert!(legacy.contains("maxFps:260"));
        assert!(!legacy.contains("ao:"));
        assert!(!legacy.contains("graphicsMode:"));

        let mid = options_lines("1.16.5", FpsPreset::Balanced).join("\n");
        assert!(mid.contains("renderClouds:\"fast\""));
        assert!(mid.contains("graphicsMode:1"));
        assert!(mid.contains("ao:false"));
        assert!(mid.contains("renderDistance:10"));

        let modern = options_lines("1.21.4", FpsPreset::MaxFps).join("\n");
        assert!(modern.contains("renderClouds:\"false\""));
        assert!(modern.contains("graphicsMode:0"));
        assert!(modern.contains("simulationDistance:5"));
        assert!(modern.contains("particles:2"));
        assert!(modern.contains("maxFps:260"));
        assert!(modern.contains("enableVsync:false"));

        assert!(options_lines("24w14a", FpsPreset::Balanced)
            .join("\n")
            .contains("ao:false"));
        assert!(options_lines("b1.7.3", FpsPreset::Balanced)
            .join("\n")
            .contains("useVbo:true"));
    }

    #[test]
    fn ensure_options_only_writes_when_missing() {
        let dir = temp_dir("ensure");
        let written = ensure_options(&dir, "1.21.4", FpsPreset::Balanced).unwrap();
        assert!(written.is_some());
        let text = fs::read_to_string(dir.join("options.txt")).unwrap();
        assert!(text.contains("renderDistance:10"));

        fs::write(dir.join("options.txt"), "fov:0.0\n").unwrap();
        let skipped = ensure_options(&dir, "1.21.4", FpsPreset::MaxFps).unwrap();
        assert!(skipped.is_none());
        assert_eq!(fs::read_to_string(dir.join("options.txt")).unwrap(), "fov:0.0\n");

        fs::remove_file(dir.join("options.txt")).unwrap();
        assert!(ensure_options(&dir, "1.21.4", FpsPreset::Off).unwrap().is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn apply_options_keeps_user_settings_and_replaces_keys() {
        let dir = temp_dir("apply");
        fs::write(
            dir.join("options.txt"),
            "fov:0.5\nrenderDistance:16\nlang:en_us\nmaxFps:30\nkey_key.jump:key.keyboard.space\n",
        )
        .unwrap();
        let path = apply_options_preset(&dir, "1.21.4", FpsPreset::MaxFps).unwrap();
        assert_eq!(path, dir.join("options.txt"));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("fov:0.5\n"));
        assert!(text.contains("lang:en_us\n"));
        assert!(text.contains("key_key.jump:key.keyboard.space\n"));
        assert!(text.contains("renderDistance:8\n"));
        assert!(text.contains("maxFps:260\n"));
        assert!(!text.contains("renderDistance:16"));
        assert!(!text.contains("maxFps:30"));

        assert!(apply_options_preset(&dir, "1.21.4", FpsPreset::Off).is_err());
        let _ = fs::remove_dir_all(dir);
    }
}

//! Launch tuning for every Minecraft version.
//!
//! Two parts:
//! - JVM flags that adapt to the computer and the Java version. The choices
//!   follow OneLauncher's launch tuning: a small initial heap, ZGC on Java 21+
//!   when the computer has many cores and enough RAM for the heap, G1GC
//!   otherwise, compact object headers on Java 24+, and the vector module on
//!   Java 21+. `-XX:+IgnoreUnrecognizedVMOptions` stays first so older or newer
//!   Java skips flags it does not know instead of failing to start.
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

/// ZGC needs Java 21+, 12+ cores, an 8 GB heap, and RAM for three heap copies.
const ZGC_MIN_JAVA: u32 = 21;
const ZGC_MIN_CORES: u32 = 12;
const ZGC_MIN_HEAP_MB: u32 = 8192;
const ZGC_RAM_PER_HEAP: u64 = 3;
/// Compact object headers start on Java 24 (experimental on 24, stable on 25).
const COMPACT_HEADERS_MIN_JAVA: u32 = 24;
/// Small initial heap: the JVM grows it on demand instead of starting large.
const INITIAL_HEAP_MB: u32 = 512;

/// Cross-version G1GC flags. Safe on Java 8, 17, 21, and 25.
pub fn jvm_args() -> Vec<String> {
    let mut flags = vec!["-XX:+IgnoreUnrecognizedVMOptions".to_owned()];
    for flag in g1_flags() {
        push_flag(&mut flags, &flag);
    }
    flags
}

/// G1GC flags tuned for short pauses and quick startup. They work on Java 8+.
fn g1_flags() -> Vec<String> {
    [
        "-XX:+UseG1GC",
        "-XX:+ParallelRefProcEnabled",
        "-XX:+UnlockExperimentalVMOptions",
        "-XX:+ExplicitGCInvokesConcurrent",
        "-XX:+PerfDisableSharedMem",
        "-XX:+UseStringDeduplication",
        "-XX:MaxGCPauseMillis=50",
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

fn push_flag(flags: &mut Vec<String>, flag: &str) {
    if !flags.iter().any(|item| item == flag) {
        flags.push(flag.to_owned());
    }
}

fn is_collector_flag(arg: &str) -> bool {
    const COLLECTORS: [&str; 8] = [
        "UseG1GC",
        "UseZGC",
        "UseShenandoahGC",
        "UseParallelGC",
        "UseParallelOldGC",
        "UseSerialGC",
        "UseEpsilonGC",
        "UseConcMarkSweepGC",
    ];
    let Some(option) = arg.trim().strip_prefix("-XX:") else {
        return false;
    };
    let option = option
        .strip_prefix('+')
        .or_else(|| option.strip_prefix('-'))
        .unwrap_or(option);
    let name = option.split('=').next().unwrap_or(option);
    COLLECTORS.contains(&name)
}

fn is_heap_flag(arg: &str) -> bool {
    let arg = arg.trim();
    arg.starts_with("-Xmx")
        || arg.starts_with("-XX:MaxHeapSize=")
        || arg.starts_with("-XX:SoftMaxHeapSize=")
}

/// Heap size in megabytes from text such as `2G`, `4096M`, or `2G` output of
/// `config::parse_memory`. Falls back to 2048 MB for text it cannot read.
pub fn memory_mb(raw: &str) -> u32 {
    let text = raw.trim();
    let digits_end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let amount: u32 = text[..digits_end].parse().unwrap_or(2048);
    let unit = text[digits_end..].trim().to_ascii_uppercase();
    let megabytes = match unit.as_str() {
        "G" | "GB" => amount.saturating_mul(1024),
        "K" | "KB" => amount / 1024,
        _ => amount,
    };
    megabytes.max(256)
}

/// Logical CPU cores on this computer.
pub fn cpu_cores() -> u32 {
    std::thread::available_parallelism()
        .map(|count| count.get() as u32)
        .unwrap_or(1)
}

/// Total physical memory in megabytes, when the operating system can tell us.
#[cfg(windows)]
pub fn total_ram_mb() -> Option<u64> {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct MemoryStatusEx {
        dwLength: u32,
        dwMemoryLoad: u32,
        ullTotalPhys: u64,
        ullAvailPhys: u64,
        ullTotalPageFile: u64,
        ullAvailPageFile: u64,
        ullTotalVirtual: u64,
        ullAvailVirtual: u64,
        ullAvailExtendedVirtual: u64,
    }

    extern "system" {
        fn GlobalMemoryStatusEx(lpBuffer: *mut MemoryStatusEx) -> i32;
    }

    let mut status = MemoryStatusEx {
        dwLength: std::mem::size_of::<MemoryStatusEx>() as u32,
        dwMemoryLoad: 0,
        ullTotalPhys: 0,
        ullAvailPhys: 0,
        ullTotalPageFile: 0,
        ullAvailPageFile: 0,
        ullTotalVirtual: 0,
        ullAvailVirtual: 0,
        ullAvailExtendedVirtual: 0,
    };
    // SAFETY: the structure is plain data with its size set, as the API requires.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0).then(|| status.ullTotalPhys / (1024 * 1024))
}

/// Total physical memory in megabytes, when the operating system can tell us.
#[cfg(target_os = "linux")]
pub fn total_ram_mb() -> Option<u64> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kilobytes: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kilobytes / 1024);
        }
    }
    None
}

/// Total physical memory in megabytes, when the operating system can tell us.
#[cfg(target_os = "macos")]
pub fn total_ram_mb() -> Option<u64> {
    let output = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let bytes: u64 = String::from_utf8_lossy(&output.stdout).trim().parse().ok()?;
    Some(bytes / (1024 * 1024))
}

/// Total physical memory in megabytes, when the operating system can tell us.
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn total_ram_mb() -> Option<u64> {
    None
}

/// Adaptive JVM flags for one launch. Pure function so the choices can be tested.
pub fn jvm_args_for(
    java_major: u32,
    mem_max_mb: u32,
    cores: u32,
    total_ram_mb: Option<u64>,
    custom_args: &[String],
) -> Vec<String> {
    let mut flags = Vec::new();
    push_flag(&mut flags, "-XX:+IgnoreUnrecognizedVMOptions");
    push_flag(&mut flags, &format!("-Xms{}M", mem_max_mb.min(INITIAL_HEAP_MB)));

    let collector_chosen = custom_args.iter().any(|arg| is_collector_flag(arg));
    let heap_chosen = custom_args.iter().any(|arg| is_heap_flag(arg));
    let use_zgc = !collector_chosen
        && java_major >= ZGC_MIN_JAVA
        && cores >= ZGC_MIN_CORES
        && mem_max_mb >= ZGC_MIN_HEAP_MB
        && total_ram_mb.is_some_and(|ram| ram / ZGC_RAM_PER_HEAP >= u64::from(mem_max_mb));
    let use_g1 = !collector_chosen && !use_zgc && java_major >= 8;

    if use_zgc {
        push_flag(&mut flags, "-XX:+UseZGC");
        if java_major <= 22 {
            // Generational ZGC is opt-in on Java 21 and 22; it is the default from 23 on.
            push_flag(&mut flags, "-XX:+ZGenerational");
        }
        if !heap_chosen {
            push_flag(&mut flags, &format!("-XX:SoftMaxHeapSize={}M", mem_max_mb / 2));
        }
    } else if use_g1 {
        for flag in g1_flags() {
            push_flag(&mut flags, &flag);
        }
    }

    if java_major >= COMPACT_HEADERS_MIN_JAVA {
        if java_major == 24 {
            push_flag(&mut flags, "-XX:+UnlockExperimentalVMOptions");
        }
        push_flag(&mut flags, "-XX:+UseCompactObjectHeaders");
    }

    if java_major >= 21 {
        push_flag(&mut flags, "--add-modules=jdk.incubator.vector");
    }

    flags
}

/// Adaptive flags for this computer and this launch.
pub fn tuned_jvm_args(memory: &str, java_major: u32, custom_args: &[String]) -> Vec<String> {
    jvm_args_for(
        java_major,
        memory_mb(memory),
        cpu_cores(),
        total_ram_mb(),
        custom_args,
    )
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
    fn adaptive_flags_use_g1_on_small_or_old_machines() {
        let g1 = jvm_args_for(17, 4096, 8, Some(16384), &[]);
        assert!(g1.contains(&"-XX:+UseG1GC".to_owned()));
        assert!(!g1.contains(&"-XX:+UseZGC".to_owned()));
        assert!(g1.contains(&"-Xms512M".to_owned()));
        assert!(g1.contains(&"-XX:MaxGCPauseMillis=50".to_owned()));
        assert!(g1.contains(&"-XX:+ExplicitGCInvokesConcurrent".to_owned()));
        assert!(!g1.iter().any(|flag| flag.contains("CompactObjectHeaders")));
        assert!(!g1.iter().any(|flag| flag.contains("incubator.vector")));

        // Java 8 keeps working, and the ignore flag comes first.
        let java8 = jvm_args_for(8, 2048, 4, None, &[]);
        assert_eq!(java8[0], "-XX:+IgnoreUnrecognizedVMOptions");
        assert!(java8.contains(&"-XX:+UseG1GC".to_owned()));
        assert!(java8.contains(&"-Xms512M".to_owned()));

        // Small heaps clamp the initial heap to the maximum heap.
        let tiny = jvm_args_for(17, 256, 4, None, &[]);
        assert!(tiny.contains(&"-Xms256M".to_owned()));

        // A 4 GB heap stays on G1 even on a big computer.
        let small = jvm_args_for(21, 4096, 16, Some(65536), &[]);
        assert!(small.contains(&"-XX:+UseG1GC".to_owned()));
        assert!(!small.contains(&"-XX:+UseZGC".to_owned()));
    }

    #[test]
    fn adaptive_flags_use_zgc_on_big_machines() {
        let zgc = jvm_args_for(21, 8192, 12, Some(32768), &[]);
        assert!(zgc.contains(&"-XX:+UseZGC".to_owned()));
        assert!(zgc.contains(&"-XX:+ZGenerational".to_owned()));
        assert!(zgc.contains(&"-XX:SoftMaxHeapSize=4096M".to_owned()));
        assert!(zgc.contains(&"-Xms512M".to_owned()));
        assert!(zgc.contains(&"--add-modules=jdk.incubator.vector".to_owned()));
        assert!(!zgc.contains(&"-XX:+UseG1GC".to_owned()));

        // Generational ZGC is the default from Java 23 on.
        let newer = jvm_args_for(25, 8192, 16, Some(32768), &[]);
        assert!(newer.contains(&"-XX:+UseZGC".to_owned()));
        assert!(!newer.contains(&"-XX:+ZGenerational".to_owned()));

        // Not enough RAM, or too few cores: stay on G1.
        assert!(jvm_args_for(21, 8192, 16, Some(16384), &[]).contains(&"-XX:+UseG1GC".to_owned()));
        assert!(jvm_args_for(21, 8192, 8, Some(65536), &[]).contains(&"-XX:+UseG1GC".to_owned()));
        assert!(jvm_args_for(21, 8192, 12, None, &[]).contains(&"-XX:+UseG1GC".to_owned()));

        // Java 17 never gets ZGC, even with a big heap and many cores.
        assert!(jvm_args_for(17, 8192, 16, Some(65536), &[]).contains(&"-XX:+UseG1GC".to_owned()));

        // A collector or heap size chosen by the user is respected.
        let custom = vec![
            "-XX:+UseShenandoahGC".to_owned(),
            "-Xmx12G".to_owned(),
        ];
        let kept = jvm_args_for(21, 8192, 16, Some(65536), &custom);
        assert!(!kept.contains(&"-XX:+UseZGC".to_owned()));
        assert!(!kept.contains(&"-XX:+UseG1GC".to_owned()));
        let heap = jvm_args_for(21, 8192, 16, Some(65536), &["-Xmx12G".to_owned()]);
        assert!(heap.contains(&"-XX:+UseZGC".to_owned()));
        assert!(!heap.iter().any(|flag| flag.starts_with("-XX:SoftMaxHeapSize=")));
    }

    #[test]
    fn compact_object_headers_start_on_java_24() {
        let java21 = jvm_args_for(21, 2048, 4, None, &[]);
        assert!(!java21.iter().any(|flag| flag.contains("UseCompactObjectHeaders")));
        assert!(java21.contains(&"--add-modules=jdk.incubator.vector".to_owned()));

        let java24 = jvm_args_for(24, 2048, 4, None, &[]);
        assert!(java24.contains(&"-XX:+UseCompactObjectHeaders".to_owned()));
        assert!(java24.contains(&"-XX:+UnlockExperimentalVMOptions".to_owned()));
        assert!(java24.contains(&"--add-modules=jdk.incubator.vector".to_owned()));
        assert_eq!(
            java24
                .iter()
                .filter(|flag| *flag == "-XX:+UnlockExperimentalVMOptions")
                .count(),
            1
        );
        assert_eq!(
            java24
                .iter()
                .filter(|flag| *flag == "-XX:+IgnoreUnrecognizedVMOptions")
                .count(),
            1
        );

        let java25 = jvm_args_for(25, 2048, 4, None, &[]);
        assert!(java25.contains(&"-XX:+UseCompactObjectHeaders".to_owned()));

        // ZGC on a big machine also gets compact headers and keeps the ignore flag first.
        let big = jvm_args_for(25, 8192, 16, Some(65536), &[]);
        assert_eq!(big[0], "-XX:+IgnoreUnrecognizedVMOptions");
        assert!(big.contains(&"-XX:+UseCompactObjectHeaders".to_owned()));
    }

    #[test]
    fn memory_text_converts_to_megabytes() {
        assert_eq!(memory_mb("2G"), 2048);
        assert_eq!(memory_mb("4096M"), 4096);
        assert_eq!(memory_mb("1G"), 1024);
        assert_eq!(memory_mb("512"), 512);
        assert_eq!(memory_mb("1G"), 1024);
        assert_eq!(memory_mb("garbage"), 2048);
        assert_eq!(memory_mb("64K"), 256);
        assert_eq!(jvm_args_for(21, memory_mb("4G"), 4, None, &[])[1], "-Xms512M");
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

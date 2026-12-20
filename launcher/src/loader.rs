//! Mod loader choices the launcher can install for any Minecraft version.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
}

impl Loader {
    /// Order used in menus: the two Fabric-family loaders first, then Forge, NeoForge, Vanilla.
    pub const ALL: [Loader; 5] = [
        Loader::Fabric,
        Loader::Quilt,
        Loader::Forge,
        Loader::NeoForge,
        Loader::Vanilla,
    ];

    pub fn parse(text: &str) -> Option<Loader> {
        match text.trim().to_ascii_lowercase().as_str() {
            "vanilla" | "none" | "off" => Some(Loader::Vanilla),
            "fabric" => Some(Loader::Fabric),
            "quilt" => Some(Loader::Quilt),
            "forge" => Some(Loader::Forge),
            "neoforge" | "neo-forge" | "neo" => Some(Loader::NeoForge),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Loader::Vanilla => "vanilla",
            Loader::Fabric => "fabric",
            Loader::Quilt => "quilt",
            Loader::Forge => "forge",
            Loader::NeoForge => "neoforge",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Loader::Vanilla => "Vanilla",
            Loader::Fabric => "Fabric",
            Loader::Quilt => "Quilt",
            Loader::Forge => "Forge",
            Loader::NeoForge => "NeoForge",
        }
    }

    /// Menu label used on Home, Versions, and Settings.
    pub fn label(self) -> &'static str {
        match self {
            Loader::Vanilla => "Vanilla (no mods)",
            Loader::Fabric => "Fabric + FPS mods",
            Loader::Quilt => "Quilt Loader + FPS mods",
            Loader::Forge => "Forge (+ your mods)",
            Loader::NeoForge => "NeoForge (+ your mods)",
        }
    }

    /// Modrinth loader name used to filter mods. `None` for Vanilla.
    pub fn modrinth(self) -> Option<&'static str> {
        match self {
            Loader::Vanilla => None,
            Loader::Fabric => Some("fabric"),
            Loader::Quilt => Some("quilt"),
            Loader::Forge => Some("forge"),
            Loader::NeoForge => Some("neoforge"),
        }
    }

    /// CurseForge `modLoaderType` value. `None` for Vanilla.
    pub fn curseforge_type(self) -> Option<u32> {
        match self {
            Loader::Vanilla => None,
            Loader::Fabric => Some(4),
            Loader::Quilt => Some(5),
            Loader::Forge => Some(1),
            Loader::NeoForge => Some(6),
        }
    }

    pub fn supports_mods(self) -> bool {
        self != Loader::Vanilla
    }

    /// Fabric and Quilt get the automatic FPS mod set and the bundled Noir mod.
    pub fn installs_fps_mods(self) -> bool {
        matches!(self, Loader::Fabric | Loader::Quilt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaders_parse_and_map_to_mod_sites() {
        for loader in Loader::ALL {
            assert_eq!(Loader::parse(loader.key()), Some(loader));
            assert_eq!(loader.modrinth().is_some(), loader.supports_mods());
            assert_eq!(loader.curseforge_type().is_some(), loader.supports_mods());
        }
        assert_eq!(Loader::parse("Neo-Forge"), Some(Loader::NeoForge));
        assert_eq!(Loader::parse("vanilla"), Some(Loader::Vanilla));
        assert_eq!(Loader::parse("rlcraft"), None);
        assert_eq!(Loader::Forge.modrinth(), Some("forge"));
        assert_eq!(Loader::NeoForge.curseforge_type(), Some(6));
        assert_eq!(Loader::Quilt.curseforge_type(), Some(5));
        assert!(Loader::Quilt.installs_fps_mods());
        assert!(!Loader::Forge.installs_fps_mods());
    }

    #[test]
    fn loaders_serialize_as_lowercase_keys() {
        assert_eq!(serde_json::to_string(&Loader::NeoForge).unwrap(), "\"neoforge\"");
        let back: Loader = serde_json::from_str("\"quilt\"").unwrap();
        assert_eq!(back, Loader::Quilt);
    }
}

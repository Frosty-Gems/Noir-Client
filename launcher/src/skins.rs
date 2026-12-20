//! Skin library, skin preview images, and Minecraft account skin and cape actions.
//!
//! The library lives in `<noir root>/skins`. Skins come from a local PNG file or
//! from a player name through Mojang's public profile API. Uploading a skin or
//! changing a cape needs a real Minecraft access token (`NOIR_MC_ACCESS_TOKEN`
//! and `NOIR_MC_UUID`).

use crate::config;
use anyhow::{bail, Context, Result};
use base64::Engine;
use image::RgbaImage;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkinEntry {
    pub id: String,
    pub name: String,
    /// `classic` (wide arms) or `slim` (3-pixel arms).
    pub model: String,
    /// Where the skin came from, for example `file:skin.png` or `player:Notch`.
    #[serde(default)]
    pub source: String,
    /// PNG file name inside the skins folder.
    pub file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct SkinLibrary {
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub skins: Vec<SkinEntry>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Cape {
    pub id: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub alias: String,
    #[serde(default)]
    pub url: String,
}

/// A real Minecraft account token for skin and cape actions.
#[derive(Debug, Clone)]
pub struct McToken {
    pub access_token: String,
    pub uuid: String,
}

pub fn skins_dir() -> PathBuf {
    config::noir_root().join("skins")
}

pub fn library_path() -> PathBuf {
    skins_dir().join("library.json")
}

pub fn load_library() -> SkinLibrary {
    fs::read_to_string(library_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_library(library: &SkinLibrary) -> Result<()> {
    let dir = skins_dir();
    fs::create_dir_all(&dir).with_context(|| format!("Could not create {}", dir.display()))?;
    let path = library_path();
    let mut text = serde_json::to_string_pretty(library)?;
    text.push('\n');
    fs::write(&path, text).with_context(|| format!("Could not write {}", path.display()))
}

/// Normalize `auto`, `classic`, or `slim`. `auto` resolves to `classic` unless
/// the skin metadata says `slim`.
pub fn resolve_model(requested: &str, metadata_model: Option<&str>) -> String {
    match requested.trim().to_ascii_lowercase().as_str() {
        "slim" => "slim".to_owned(),
        "classic" => "classic".to_owned(),
        _ => {
            if metadata_model.is_some_and(|m| m.eq_ignore_ascii_case("slim")) {
                "slim".to_owned()
            } else {
                "classic".to_owned()
            }
        }
    }
}

fn validate_skin_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 32 {
        bail!("Skin name must be 1 to 32 characters.");
    }
    if name.chars().any(|c| c.is_control()) {
        bail!("Skin name has invalid characters.");
    }
    Ok(name.to_owned())
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 24 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "skin".to_owned()
    } else {
        trimmed
    }
}

/// Check that the bytes are a 64x64 or 64x32 Minecraft skin PNG. Returns the size.
pub fn validate_skin_png(bytes: &[u8]) -> Result<(u32, u32)> {
    let image = image::load_from_memory(bytes).context("The file is not a PNG image.")?;
    let (width, height) = (image.width(), image.height());
    if width != 64 || (height != 64 && height != 32) {
        bail!("A Minecraft skin PNG must be 64x64 or 64x32 pixels (this one is {width}x{height}).");
    }
    Ok((width, height))
}

/// Add a skin PNG to the library and save the library.
pub fn add_skin_from_bytes(
    library: &mut SkinLibrary,
    name: &str,
    model: &str,
    metadata_model: Option<&str>,
    source: &str,
    bytes: &[u8],
) -> Result<SkinEntry> {
    let name = validate_skin_name(name)?;
    validate_skin_png(bytes)?;
    let model = resolve_model(model, metadata_model);
    let digest = Sha512::digest(bytes);
    let short = hex::encode(&digest[..5]);
    let base_id = format!("{}-{short}", slug(&name));
    let mut id = base_id.clone();
    let mut counter = 2;
    while library.skins.iter().any(|skin| skin.id == id) {
        id = format!("{base_id}-{counter}");
        counter += 1;
    }
    let file = format!("{id}.png");
    let dir = skins_dir();
    fs::create_dir_all(&dir).with_context(|| format!("Could not create {}", dir.display()))?;
    fs::write(dir.join(&file), bytes)
        .with_context(|| format!("Could not save the skin file {file}"))?;
    let entry = SkinEntry {
        id: id.clone(),
        name,
        model,
        source: source.to_owned(),
        file,
    };
    library.skins.push(entry.clone());
    if library.active.is_none() {
        library.active = Some(id);
    }
    save_library(library)?;
    Ok(entry)
}

/// Copy a PNG file from disk into the skin library.
pub fn add_skin_from_file(
    library: &mut SkinLibrary,
    path: &Path,
    name: Option<&str>,
    model: &str,
) -> Result<SkinEntry> {
    let bytes = fs::read(path).with_context(|| format!("Could not read {}", path.display()))?;
    let fallback = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("skin")
        .to_owned();
    let display = name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&fallback);
    let source = format!(
        "file:{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("skin.png")
    );
    add_skin_from_bytes(library, display, model, None, &source, &bytes)
}

pub fn remove_skin(library: &mut SkinLibrary, id: &str) -> Result<()> {
    if let Some(index) = library.skins.iter().position(|skin| skin.id == id) {
        let entry = library.skins.remove(index);
        let path = skins_dir().join(&entry.file);
        let _ = fs::remove_file(path);
        if library.active.as_deref() == Some(id) {
            library.active = library.skins.first().map(|skin| skin.id.clone());
        }
        save_library(library)?;
    }
    Ok(())
}

pub fn set_active(library: &mut SkinLibrary, id: &str) -> Result<()> {
    if !library.skins.iter().any(|skin| skin.id == id) {
        bail!("Skin `{id}` is not in the library.");
    }
    library.active = Some(id.to_owned());
    save_library(library)
}

/// Decode the stored PNG for a skin entry into RGBA pixels for the previewer.
pub fn load_texture(entry: &SkinEntry) -> Result<RgbaImage> {
    let path = skins_dir().join(&entry.file);
    let bytes = fs::read(&path).with_context(|| format!("Could not read {}", path.display()))?;
    let image = image::load_from_memory(&bytes).context("The skin file is not a PNG image.")?;
    Ok(image.to_rgba8())
}

/// Read the skin URL and optional model (`slim`) from a Mojang profile JSON property.
pub fn parse_textures_property(value: &str) -> Result<(String, Option<String>)> {
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(value.trim())
        .context("The Mojang texture property is not base64.")?;
    let json: serde_json::Value =
        serde_json::from_slice(&decoded).context("The Mojang texture property is not JSON.")?;
    let skin = json
        .get("textures")
        .and_then(|t| t.get("SKIN"))
        .context("The profile has no skin texture.")?;
    let url = skin
        .get("url")
        .and_then(|u| u.as_str())
        .context("The skin texture has no URL.")?;
    let model = skin
        .get("metadata")
        .and_then(|m| m.get("model"))
        .and_then(|m| m.as_str())
        .map(str::to_owned);
    Ok((url.to_owned(), model))
}

#[derive(Debug, Deserialize)]
struct NameLookup {
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct ProfileProperty {
    name: String,
    #[serde(default)]
    value: String,
}

#[derive(Debug, Deserialize)]
struct ProfileResponse {
    #[serde(default)]
    name: String,
    #[serde(default)]
    properties: Vec<ProfileProperty>,
}

/// Look up a player name on Mojang's API and download that player's skin.
pub fn fetch_skin_by_name(
    client: &Client,
    library: &mut SkinLibrary,
    username: &str,
    model: &str,
) -> Result<SkinEntry> {
    let username = username.trim();
    if username.is_empty() || username.len() > 16 || !username.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        bail!("Enter a Minecraft player name (1 to 16 letters, digits, or underscore).");
    }
    let lookup = client
        .get(format!("https://api.mojang.com/users/profiles/minecraft/{username}"))
        .send()
        .context("Could not reach the Mojang profile API")?;
    if lookup.status().as_u16() == 404 || lookup.status().as_u16() == 204 {
        bail!("Player `{username}` was not found.");
    }
    if !lookup.status().is_success() {
        bail!("Mojang profile lookup failed with HTTP {}.", lookup.status().as_u16());
    }
    let found: NameLookup = lookup.json().context("Mojang returned a bad profile lookup.")?;
    let profile_response = client
        .get(format!(
            "https://sessionserver.mojang.com/session/minecraft/profile/{}",
            found.id
        ))
        .send()
        .context("Could not reach the Mojang session server")?;
    if !profile_response.status().is_success() {
        bail!(
            "Mojang profile request failed with HTTP {}.",
            profile_response.status().as_u16()
        );
    }
    let profile: ProfileResponse = profile_response
        .json()
        .context("Mojang returned a bad profile.")?;
    let textures = profile
        .properties
        .iter()
        .find(|p| p.name == "textures")
        .context("This profile has no skin texture.")?;
    let (url, metadata_model) = parse_textures_property(&textures.value)?;
    let download = client
        .get(&url)
        .send()
        .context("Could not download the skin image")?;
    if !download.status().is_success() {
        bail!("Skin download failed with HTTP {}.", download.status().as_u16());
    }
    let bytes = download.bytes().context("Could not read the skin image")?;
    let display = if profile.name.trim().is_empty() {
        if found.name.trim().is_empty() {
            username
        } else {
            found.name.as_str()
        }
    } else {
        profile.name.as_str()
    };
    add_skin_from_bytes(
        library,
        display,
        model,
        metadata_model.as_deref(),
        &format!("player:{display}"),
        &bytes,
    )
}

/// Read `NOIR_MC_ACCESS_TOKEN` and `NOIR_MC_UUID` when both are set.
pub fn token_from_env() -> Result<Option<McToken>> {
    let token = env::var("NOIR_MC_ACCESS_TOKEN")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let uuid = env::var("NOIR_MC_UUID")
        .ok()
        .map(|v| v.trim().replace('-', ""))
        .filter(|v| !v.is_empty());
    match (token, uuid) {
        (Some(access_token), Some(uuid)) => {
            if uuid.len() != 32 || !uuid.chars().all(|c| c.is_ascii_hexdigit()) {
                bail!("NOIR_MC_UUID must be a 32-character hex UUID (dashes are allowed).");
            }
            Ok(Some(McToken { access_token, uuid }))
        }
        _ => Ok(None),
    }
}

fn require_token() -> Result<McToken> {
    token_from_env()?.context(
        "This needs a real Minecraft account. Set NOIR_MC_ACCESS_TOKEN and NOIR_MC_UUID, then try again.",
    )
}

/// Upload a skin PNG (from the library) to the Minecraft account.
pub fn apply_skin(client: &Client, entry: &SkinEntry) -> Result<String> {
    let token = require_token()?;
    let path = skins_dir().join(&entry.file);
    let bytes = fs::read(&path).with_context(|| format!("Could not read {}", path.display()))?;
    upload_skin(client, &token, &bytes, &entry.model)
}

/// Upload skin PNG bytes to the Minecraft account with the chosen model.
pub fn upload_skin(client: &Client, token: &McToken, png_bytes: &[u8], model: &str) -> Result<String> {
    validate_skin_png(png_bytes)?;
    let variant = if model.eq_ignore_ascii_case("slim") {
        "slim"
    } else {
        "classic"
    };
    let boundary = "----NoirLauncherSkinBoundary7d61";
    let mut body: Vec<u8> = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{variant}\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(png_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let response = client
        .post("https://api.minecraftservices.com/minecraft/profile/skins")
        .header("Authorization", format!("Bearer {}", token.access_token))
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .send()
        .context("Could not reach the Minecraft skin service")?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().unwrap_or_default();
        bail!(
            "Minecraft skin upload failed (HTTP {}): {}",
            status.as_u16(),
            text.trim().chars().take(160).collect::<String>()
        );
    }
    Ok(format!("Skin `{}` is now on your Minecraft account.", entry_label(variant)))
}

fn entry_label(variant: &str) -> &str {
    if variant == "slim" {
        "slim"
    } else {
        "classic"
    }
}

#[derive(Debug, Deserialize)]
struct CapesResponse {
    #[serde(default)]
    capes: Vec<Cape>,
}

/// List the capes owned by the Minecraft account.
pub fn list_capes(client: &Client) -> Result<Vec<Cape>> {
    let token = require_token()?;
    let response = client
        .get("https://api.minecraftservices.com/minecraft/profile/capes")
        .header("Authorization", format!("Bearer {}", token.access_token))
        .send()
        .context("Could not reach the Minecraft cape service")?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().unwrap_or_default();
        bail!(
            "Minecraft cape list failed (HTTP {}): {}",
            status.as_u16(),
            text.trim().chars().take(160).collect::<String>()
        );
    }
    let parsed: CapesResponse = response.json().context("Minecraft returned a bad cape list.")?;
    Ok(parsed.capes)
}

/// Equip a cape by id, or remove the active cape with `None`.
pub fn equip_cape(client: &Client, cape_id: Option<&str>) -> Result<()> {
    let token = require_token()?;
    let url = "https://api.minecraftservices.com/minecraft/profile/capes/active";
    let request = match cape_id {
        Some(id) => client
            .put(url)
            .header("Authorization", format!("Bearer {}", token.access_token))
            .json(&serde_json::json!({ "capeId": id })),
        None => client
            .delete(url)
            .header("Authorization", format!("Bearer {}", token.access_token)),
    };
    let response = request.send().context("Could not reach the Minecraft cape service")?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().unwrap_or_default();
        bail!(
            "Minecraft cape change failed (HTTP {}): {}",
            status.as_u16(),
            text.trim().chars().take(160).collect::<String>()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("noir-skins-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_png() -> Vec<u8> {
        let img = RgbaImage::from_pixel(64, 64, image::Rgba([120, 80, 200, 255]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    #[test]
    fn skin_png_size_is_checked() {
        assert_eq!(validate_skin_png(&sample_png()).unwrap(), (64, 64));
        let small = RgbaImage::from_pixel(16, 16, image::Rgba([0, 0, 0, 255]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(small)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        assert!(validate_skin_png(buf.get_ref()).is_err());
        assert!(validate_skin_png(b"not a png").is_err());
    }

    #[test]
    fn models_resolve_for_auto_classic_and_slim() {
        assert_eq!(resolve_model("auto", None), "classic");
        assert_eq!(resolve_model("auto", Some("slim")), "slim");
        assert_eq!(resolve_model("auto", Some("classic")), "classic");
        assert_eq!(resolve_model("classic", Some("slim")), "classic");
        assert_eq!(resolve_model("slim", None), "slim");
    }

    #[test]
    fn textures_property_gives_url_and_model() {
        let json = r#"{"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/abc","metadata":{"model":"slim"}}}}"#;
        let value = base64::engine::general_purpose::STANDARD.encode(json);
        let (url, model) = parse_textures_property(&value).unwrap();
        assert_eq!(url, "http://textures.minecraft.net/texture/abc");
        assert_eq!(model.as_deref(), Some("slim"));
        let plain = r#"{"textures":{"SKIN":{"url":"http://textures.minecraft.net/texture/def"}}}"#;
        let value = base64::engine::general_purpose::STANDARD.encode(plain);
        assert_eq!(parse_textures_property(&value).unwrap().1, None);
        assert!(parse_textures_property("@@@").is_err());
    }

    #[test]
    fn library_adds_removes_and_uses_hashed_ids() {
        let root = temp_root("library");
        // Point the library folder at the temp dir for this test.
        let old_home = env::var_os("NOIR_HOME");
        env::set_var("NOIR_HOME", &root);
        let mut library = SkinLibrary::default();
        let entry = add_skin_from_bytes(
            &mut library,
            "My Skin!",
            "auto",
            Some("slim"),
            "file:mine.png",
            &sample_png(),
        )
        .unwrap();
        assert_eq!(entry.model, "slim");
        assert!(entry.id.starts_with("my-skin-"));
        assert_eq!(library.active.as_deref(), Some(entry.id.as_str()));
        assert!(load_texture(&entry).is_ok());
        assert!(add_skin_from_bytes(&mut library, "Bad", "classic", None, "x", b"nope").is_err());

        let reloaded = load_library();
        assert_eq!(reloaded.skins.len(), 1);
        remove_skin(&mut library, &entry.id).unwrap();
        assert!(library.skins.is_empty());
        assert!(!skins_dir().join(&entry.file).exists());

        match old_home {
            Some(value) => env::set_var("NOIR_HOME", value),
            None => env::remove_var("NOIR_HOME"),
        }
        let _ = fs::remove_dir_all(&root);
    }
}

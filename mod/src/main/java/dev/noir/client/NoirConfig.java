package dev.noir.client;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import net.fabricmc.loader.api.FabricLoader;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;

/**
 * Settings saved in {@code config/noir-client.json}. The in-game menu edits
 * these values and writes the file again.
 */
public final class NoirConfig {
	private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();

	public boolean showHud = true;
	public boolean showFps = true;
	public boolean showCoords = true;
	public boolean showCosmeticLine = true;
	public boolean showKeystrokes = true;
	public boolean showArmor = true;
	public boolean showCps = true;
	public boolean fullbright = false;
	public boolean cosmetics = true;
	public boolean zoom = true;
	public boolean toggleSprint = false;
	public boolean toggleSneak = false;
	/** Show the Noir lobby in place of the vanilla title screen. */
	public boolean lobby = true;
	public String preset = "balanced";
	/** Last chosen profile: Default, Competitive, Cinematic, or Custom, */
	public String profile = "Default";
	/** HUD element positions on screen as fractions of the window width and height. */
	public Map<String, float[]> hudPos = new HashMap<>();

	public static Path path() {
		return FabricLoader.getInstance().getConfigDir().resolve("noir-client.json");
	}

	public static NoirConfig load() {
		Path file = path();

		if (Files.exists(file)) {
			try {
				String json = new String(Files.readAllBytes(file), StandardCharsets.UTF_8);
				NoirConfig loaded = GSON.fromJson(json, NoirConfig.class);

				if (loaded != null) {
					if (loaded.preset == null) {
						loaded.preset = "balanced";
					}

					if (loaded.profile == null || loaded.profile.trim().isEmpty()) {
						loaded.profile = "Default";
					}

					if (loaded.hudPos == null) {
						loaded.hudPos = new HashMap<>();
					}

					return loaded;
				}
			} catch (Exception ignored) {
				// A broken config file falls back to defaults.
			}
		}

		NoirConfig config = new NoirConfig();
		config.save();
		return config;
	}

	public void save() {
		try {
			Path file = path();
			Files.createDirectories(file.getParent());
			Files.write(file, GSON.toJson(this).getBytes(StandardCharsets.UTF_8));
		} catch (IOException ignored) {
			// Settings still work for this session when the file cannot be written.
		}
	}

	/** Saved position for a HUD element, or its default place. */
	public float[] position(String key, int windowWidth, int windowHeight) {
		if (hudPos != null) {
			float[] saved = hudPos.get(key);

			if (saved != null && saved.length >= 2) {
				return new float[] { clampFraction(saved[0]), clampFraction(saved[1]) };
			}
		}

		return defaultPosition(key, windowWidth, windowHeight);
	}

	public void setPosition(String key, float x, float y) {
		if (hudPos == null) {
			hudPos = new HashMap<>();
		}

		hudPos.put(key, new float[] { clampFraction(x), clampFraction(y) });
	}

	public void resetLayout() {
		if (hudPos != null) {
			hudPos.clear();
		}
	}

	private static float clampFraction(float value) {
		if (Float.isNaN(value)) {
			return 0.0F;
		}

		return Math.max(0.0F, Math.min(1.0F, value));
	}

	/**
	 * Default places in pixels: three lines at the top-left and three stacked
	 * at the bottom-left with a small gap. Pixel spacing keeps the boxes from
	 * overlapping on short windows, where fixed screen fractions would collide.
	 */
	public static float[] defaultPosition(String key, int windowWidth, int windowHeight) {
		int width = Math.max(1, windowWidth);
		int height = Math.max(1, windowHeight);
		int y;

		switch (key) {
			case "cosmetic":
				y = 24;
				break;
			case "coords":
				y = 46;
				break;
			case "cps":
				y = height - 135;
				break;
			case "keystrokes":
				y = height - 109;
				break;
			case "armor":
				y = height - 52;
				break;
			case "fps":
			default:
				y = 2;
				break;
		}
		y = Math.max(2, Math.min(y, height - 24));
		return new float[] { 2.0F / (float) width, y / (float) height };
	}
}

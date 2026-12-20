package dev.noir.client;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import net.fabricmc.loader.api.FabricLoader;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

/**
 * Settings saved in {@code config/noir-client.json}. The in-game menu edits
 * these values and writes the file again.
 */
public final class NoirConfig {
	private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();

	public boolean showHud = true;
	public boolean showCoords = true;
	public boolean showCosmeticLine = true;
	public boolean fullbright = false;
	public boolean cosmetics = true;
	public boolean zoom = true;
	public String preset = "balanced";

	public static Path path() {
		return FabricLoader.getInstance().getConfigDir().resolve("noir-client.json");
	}

	public static NoirConfig load() {
		Path file = path();

		if (Files.exists(file)) {
			try {
				NoirConfig loaded = GSON.fromJson(Files.readString(file, StandardCharsets.UTF_8), NoirConfig.class);

				if (loaded != null) {
					if (loaded.preset == null) {
						loaded.preset = "balanced";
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
			Files.writeString(file, GSON.toJson(this), StandardCharsets.UTF_8);
		} catch (IOException ignored) {
			// Settings still work for this session when the file cannot be written.
		}
	}
}

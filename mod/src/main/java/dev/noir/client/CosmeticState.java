package dev.noir.client;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.File;
import java.io.FileReader;
import java.io.Reader;
import net.minecraft.client.MinecraftClient;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * Reads config/noir-cosmetics.json, written by the Noir launcher.
 *
 * <pre>
 * {
 *   "equipped": "nova-halo",
 *   "cosmetics": [
 *     {"id":"nova-halo","name":"Nova Halo","style":"halo","primary":"#FFD166","secondary":"#FFF4C2"}
 *   ]
 * }
 * </pre>
 *
 * A missing or invalid file simply means "no cosmetic".
 */
public final class CosmeticState {
	private static final Logger LOGGER = LoggerFactory.getLogger("noir-client");

	private static File watchedFile;
	private static long lastModified = Long.MIN_VALUE;
	private static boolean active;
	private static String equippedId;
	private static String equippedName;
	private static String style = "";
	private static int primary = 0xFFD166;
	private static int secondary = 0xFFFFFF;

	private CosmeticState() {
	}

	public static void reloadIfChanged(MinecraftClient client) {
		File file = new File(client.runDirectory, "config/noir-cosmetics.json");

		if (watchedFile == null || !watchedFile.equals(file)) {
			watchedFile = file;
			lastModified = Long.MIN_VALUE;
		}

		if (!file.isFile()) {
			clear();
			lastModified = -1L;
			return;
		}

		long modified = file.lastModified();

		if (modified == lastModified) {
			return;
		}

		lastModified = modified;
		load(file);
	}

	private static void load(File file) {
		try (Reader reader = new FileReader(file)) {
			JsonElement rootElement = JsonParser.parseReader(reader);

			if (!rootElement.isJsonObject()) {
				clear();
				return;
			}

			JsonObject root = rootElement.getAsJsonObject();
			JsonElement equippedElement = root.get("equipped");

			if (equippedElement == null || equippedElement.isJsonNull() || !equippedElement.isJsonPrimitive()) {
				clear();
				return;
			}

			String wantedId = equippedElement.getAsString();
			JsonElement cosmeticsElement = root.get("cosmetics");

			if (cosmeticsElement == null || !cosmeticsElement.isJsonArray()) {
				clear();
				return;
			}

			JsonArray cosmetics = cosmeticsElement.getAsJsonArray();

			for (JsonElement element : cosmetics) {
				if (!element.isJsonObject()) {
					continue;
				}

				JsonObject cosmetic = element.getAsJsonObject();
				String id = stringField(cosmetic, "id");

				if (!wantedId.equals(id)) {
					continue;
				}

				String loadedStyle = stringField(cosmetic, "style");

				if (loadedStyle == null) {
					clear();
					return;
				}

				String name = stringField(cosmetic, "name");

				equippedId = id;
				equippedName = name == null || name.isBlank() ? id : name;
				style = loadedStyle.toLowerCase();
				primary = parseColor(stringField(cosmetic, "primary"), 0xFFD166);
				secondary = parseColor(stringField(cosmetic, "secondary"), 0xFFFFFF);
				active = isKnownStyle(style);
				return;
			}

			clear();
		} catch (Exception exception) {
			// Bad JSON, a file being written, or a permission problem must never crash the game.
			LOGGER.debug("Could not read Noir cosmetics file: {}", exception.getMessage());
			clear();
		}
	}

	private static boolean isKnownStyle(String candidate) {
		return "halo".equals(candidate) || "crown".equals(candidate)
				|| "wings".equals(candidate) || "aura".equals(candidate);
	}

	private static String stringField(JsonObject object, String key) {
		JsonElement element = object.get(key);

		if (element == null || element.isJsonNull() || !element.isJsonPrimitive()) {
			return null;
		}

		return element.getAsString();
	}

	private static int parseColor(String value, int fallback) {
		if (value == null) {
			return fallback;
		}

		String hex = value.trim();

		if (hex.startsWith("#")) {
			hex = hex.substring(1);
		}

		if (hex.length() != 6) {
			return fallback;
		}

		try {
			return Integer.parseInt(hex, 16) & 0xFFFFFF;
		} catch (NumberFormatException exception) {
			return fallback;
		}
	}

	private static void clear() {
		active = false;
		equippedId = null;
		equippedName = null;
		style = "";
	}

	public static boolean isActive() {
		return active;
	}

	public static String equippedId() {
		return equippedId;
	}

	public static String equippedName() {
		return equippedName;
	}

	public static String style() {
		return style;
	}

	public static int primary() {
		return primary;
	}

	public static int secondary() {
		return secondary;
	}
}

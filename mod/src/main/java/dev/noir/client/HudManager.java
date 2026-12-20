package dev.noir.client;

import net.minecraft.client.MinecraftClient;
import net.minecraft.client.gui.DrawContext;
import net.minecraft.entity.player.PlayerEntity;
import net.minecraft.item.ItemStack;
import net.minecraft.text.Text;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * Draws every HUD element from its saved screen position. The same bounds are
 * used by the HUD editor in the menu to drag elements around.
 */
public final class HudManager {
	public static final String[] KEYS = { "fps", "cosmetic", "coords", "keystrokes", "armor", "cps" };
	public static final String[] LABELS = { "FPS", "Cosmetic line", "Coordinates", "Keystrokes", "Armor", "CPS" };

	private static final int PANEL_BG = 0x990B0B14;
	private static final int PANEL_BORDER = 0x662A2A40;
	private static final int ACCENT = 0xFFE879F9;
	private static final int TEXT_DARK = 0xFF140B18;
	private static final int KEY_BG = 0xFF161624;
	private static final int KEY_BORDER = 0xFF34344C;

	private HudManager() {
	}

	public static boolean isEnabled(NoirConfig config, String key) {
		return switch (key) {
			case "fps" -> config.showFps;
			case "cosmetic" -> config.showCosmeticLine;
			case "coords" -> config.showCoords;
			case "keystrokes" -> config.showKeystrokes;
			case "armor" -> config.showArmor;
			case "cps" -> config.showCps;
			default -> false;
		};
	}

	public static int[] size(MinecraftClient client, String key) {
		return switch (key) {
			case "fps" -> new int[] { client.textRenderer.getWidth(fpsText(client)) + 16, 20 };
			case "cosmetic" -> new int[] { client.textRenderer.getWidth(cosmeticText()) + 16, 20 };
			case "coords" -> new int[] { client.textRenderer.getWidth(coordsText(client)) + 16, 20 };
			case "keystrokes" -> new int[] { 74, 51 };
			case "armor" -> new int[] { 80, 24 };
			case "cps" -> new int[] { client.textRenderer.getWidth(cpsText()) + 16, 20 };
			default -> new int[] { 24, 20 };
		};
	}

	/** Screen rectangle of a HUD element: x, y, width, height in scaled pixels. */
	public static int[] bounds(MinecraftClient client, String key) {
		NoirConfig config = NoirClient.config();
		int windowWidth = Math.max(1, client.getWindow().getScaledWidth());
		int windowHeight = Math.max(1, client.getWindow().getScaledHeight());
		int[] size = size(client, key);
		float[] position = config == null ? NoirConfig.defaultPosition(key, windowWidth, windowHeight)
				: config.position(key, windowWidth, windowHeight);
		int x = Math.round(position[0] * windowWidth);
		int y = Math.round(position[1] * windowHeight);
		x = Math.max(0, Math.min(x, Math.max(0, windowWidth - size[0])));
		y = Math.max(0, Math.min(y, Math.max(0, windowHeight - size[1])));
		return new int[] { x, y, size[0], size[1] };
	}

	public static void render(DrawContext context, MinecraftClient client, boolean editor, int mouseX, int mouseY) {
		NoirConfig config = NoirClient.config();

		if (config == null || client.player == null || client.textRenderer == null) {
			return;
		}

		for (int index = 0; index < KEYS.length; index++) {
			String key = KEYS[index];
			boolean enabled = config.showHud && isEnabled(config, key);

			if (!editor && !enabled) {
				continue;
			}

			int[] bounds = bounds(client, key);
			drawElement(context, client, config, key, bounds[0], bounds[1]);

			if (editor) {
				boolean hovered = mouseX >= bounds[0] - 2 && mouseX <= bounds[0] + bounds[2] + 2
						&& mouseY >= bounds[1] - 2 && mouseY <= bounds[1] + bounds[3] + 2;

				if (!enabled) {
					context.fill(bounds[0], bounds[1], bounds[0] + bounds[2], bounds[1] + bounds[3], 0x99000000);
				}

				outline(context, bounds[0] - 1, bounds[1] - 1, bounds[2] + 2, bounds[3] + 2,
						hovered ? 0xFFF0ABFC : 0xAAE879F9);

				String label = LABELS[index] + (enabled ? "" : " (off)");
				int labelWidth = client.textRenderer.getWidth(label) + 8;
				int labelX = Math.max(2, Math.min(bounds[0] - 1, client.getWindow().getScaledWidth() - labelWidth - 2));
				int labelY = bounds[1] >= 15 ? bounds[1] - 13 : bounds[1] + bounds[3] + 2;
				context.fill(labelX, labelY, labelX + labelWidth, labelY + 12, 0xEE10101B);
				context.drawTextWithShadow(client.textRenderer, label, labelX + 4, labelY + 2, 0xFFF0ABFC);
			}
		}
	}

	private static void drawElement(DrawContext context, MinecraftClient client, NoirConfig config, String key, int x, int y) {
		int[] size = size(client, key);

		switch (key) {
			case "fps" -> {
				box(context, x, y, size[0], size[1]);
				context.drawTextWithShadow(client.textRenderer, fpsText(client), x + 8, y + 6, 0xFFFFFFFF);
			}
			case "cosmetic" -> {
				box(context, x, y, size[0], size[1]);
				context.drawTextWithShadow(client.textRenderer, cosmeticText(), x + 8, y + 6, 0xFFFFFFFF);
			}
			case "coords" -> {
				box(context, x, y, size[0], size[1]);
				context.drawTextWithShadow(client.textRenderer, coordsText(client), x + 8, y + 6, 0xFFFFFFFF);
			}
			case "keystrokes" -> drawKeystrokes(context, client, x, y);
			case "armor" -> drawArmor(context, client, x, y);
			case "cps" -> {
				box(context, x, y, size[0], size[1]);
				context.drawTextWithShadow(client.textRenderer, cpsText(), x + 8, y + 6, 0xFFFFFFFF);
			}
			default -> {
			}
		}
	}

	private static void drawKeystrokes(DrawContext context, MinecraftClient client, int x, int y) {
		box(context, x, y, 74, 51);
		boolean forward = client.options != null && client.options.forwardKey.isPressed();
		boolean left = client.options != null && client.options.leftKey.isPressed();
		boolean back = client.options != null && client.options.backKey.isPressed();
		boolean right = client.options != null && client.options.rightKey.isPressed();
		key(context, client, "W", x + 27, y + 4, forward);
		key(context, client, "A", x + 4, y + 27, left);
		key(context, client, "S", x + 27, y + 27, back);
		key(context, client, "D", x + 50, y + 27, right);
	}

	private static void key(DrawContext context, MinecraftClient client, String label, int x, int y, boolean pressed) {
		context.fill(x, y, x + 20, y + 20, pressed ? ACCENT : KEY_BG);
		outline(context, x, y, 20, 20, pressed ? ACCENT : KEY_BORDER);
		context.drawCenteredTextWithShadow(client.textRenderer, Text.literal(label), x + 10, y + 6,
				pressed ? TEXT_DARK : 0xFFFFFFFF);
	}

	private static void drawArmor(DrawContext context, MinecraftClient client, int x, int y) {
		box(context, x, y, 80, 24);
		PlayerEntity player = client.player;

		if (player == null) {
			return;
		}

		List<ItemStack> armor = new ArrayList<>();

		for (ItemStack stack : player.getArmorItems()) {
			if (!stack.isEmpty()) {
				armor.add(stack);
			}
		}

		if (armor.isEmpty()) {
			context.drawTextWithShadow(client.textRenderer, "\u00a77No armor", x + 8, y + 8, 0xFFFFFFFF);
			return;
		}

		for (int index = 0; index < armor.size() && index < 4; index++) {
			int itemX = x + 6 + index * 17;
			int itemY = y + 4;
			context.drawItem(armor.get(index), itemX, itemY);
			context.drawStackOverlay(client.textRenderer, armor.get(index), itemX, itemY);
		}
	}

	private static String fpsText(MinecraftClient client) {
		FpsPresets presets = NoirClient.presets();
		String preset = presets == null ? "Balanced" : presets.current().label();
		return "\u00a7d\u00a7lNOIR \u00a78| \u00a7f" + preset + " \u00a78| \u00a7f" + client.getCurrentFps() + " FPS";
	}

	private static String cosmeticText() {
		String equipped = CosmeticState.equippedName();
		return equipped == null
				? "\u00a77No cosmetic equipped"
				: "\u00a77Cosmetic \u00a78> \u00a7f" + equipped;
	}

	private static String coordsText(MinecraftClient client) {
		PlayerEntity player = client.player;

		if (player == null) {
			return "\u00a77XYZ \u00a7f0.0 \u00a78/ \u00a7f0.0 \u00a78/ \u00a7f0.0";
		}

		return String.format(Locale.ROOT, "\u00a77XYZ \u00a7f%.1f \u00a78/ \u00a7f%.1f \u00a78/ \u00a7f%.1f",
				player.getX(), player.getY(), player.getZ());
	}

	private static String cpsText() {
		return "\u00a77LMB \u00a7f" + CpsTracker.left() + "  \u00a78| \u00a77RMB \u00a7f" + CpsTracker.right();
	}

	private static void box(DrawContext context, int x, int y, int width, int height) {
		context.fill(x, y, x + width, y + height, PANEL_BG);
		outline(context, x, y, width, height, PANEL_BORDER);
		context.fill(x, y, x + 2, y + height, ACCENT);
	}

	public static void outline(DrawContext context, int x, int y, int width, int height, int color) {
		context.fill(x, y, x + width, y + 1, color);
		context.fill(x, y + height - 1, x + width, y + height, color);
		context.fill(x, y, x + 1, y + height, color);
		context.fill(x + width - 1, y, x + width, y + height, color);
	}
}

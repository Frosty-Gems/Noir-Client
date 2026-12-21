package dev.noir.client;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;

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
		if ("fps".equals(key)) {
			return config.showFps;
		}
		if ("cosmetic".equals(key)) {
			return config.showCosmeticLine;
		}
		if ("coords".equals(key)) {
			return config.showCoords;
		}
		if ("keystrokes".equals(key)) {
			return config.showKeystrokes;
		}
		if ("armor".equals(key)) {
			return config.showArmor;
		}
		if ("cps".equals(key)) {
			return config.showCps;
		}
		return false;
	}

	public static int[] size(Minecraft client, String key) {
		Font font = client.font;

		if ("fps".equals(key)) {
			return new int[] { font.width(fpsText(client)) + 16, 20 };
		}
		if ("cosmetic".equals(key)) {
			return new int[] { font.width(cosmeticText()) + 16, 20 };
		}
		if ("coords".equals(key)) {
			return new int[] { font.width(coordsText(client)) + 16, 20 };
		}
		if ("keystrokes".equals(key)) {
			return new int[] { 74, 51 };
		}
		if ("armor".equals(key)) {
			return new int[] { 80, 24 };
		}
		if ("cps".equals(key)) {
			return new int[] { font.width(cpsText()) + 16, 20 };
		}
		return new int[] { 24, 20 };
	}

	/** Screen rectangle of a HUD element: x, y, width, height in scaled pixels. */
	public static int[] bounds(Minecraft client, String key) {
		NoirConfig config = NoirClient.config();
		int windowWidth = Math.max(1, Compat.window(client).getGuiScaledWidth());
		int windowHeight = Math.max(1, Compat.window(client).getGuiScaledHeight());
		int[] size = size(client, key);
		float[] position = config == null ? NoirConfig.defaultPosition(key, windowWidth, windowHeight)
				: config.position(key, windowWidth, windowHeight);
		int x = Math.round(position[0] * windowWidth);
		int y = Math.round(position[1] * windowHeight);
		x = Math.max(0, Math.min(x, Math.max(0, windowWidth - size[0])));
		y = Math.max(0, Math.min(y, Math.max(0, windowHeight - size[1])));
		return new int[] { x, y, size[0], size[1] };
	}

	/** Draws every enabled HUD element. {@code context} is the game's drawing context for this version. */
	public static void render(Object context, Minecraft client, boolean editor, int mouseX, int mouseY) {
		NoirConfig config = NoirClient.config();

		if (config == null || client.player == null || client.font == null) {
			return;
		}

		Gfx g = new Gfx(context);

		for (int index = 0; index < KEYS.length; index++) {
			String key = KEYS[index];
			boolean enabled = config.showHud && isEnabled(config, key);

			if (!editor && !enabled) {
				continue;
			}

			int[] bounds = bounds(client, key);
			drawElement(g, client, config, key, bounds[0], bounds[1]);

			if (editor) {
				boolean hovered = mouseX >= bounds[0] - 2 && mouseX <= bounds[0] + bounds[2] + 2
						&& mouseY >= bounds[1] - 2 && mouseY <= bounds[1] + bounds[3] + 2;

				if (!enabled) {
					g.rect(bounds[0], bounds[1], bounds[0] + bounds[2], bounds[1] + bounds[3], 0x99000000);
				}

				outline(g, bounds[0] - 1, bounds[1] - 1, bounds[2] + 2, bounds[3] + 2,
						hovered ? 0xFFF0ABFC : 0xAAE879F9);

				String label = LABELS[index] + (enabled ? "" : " (off)");
				int labelWidth = client.font.width(label) + 8;
				int labelX = Math.max(2, Math.min(bounds[0] - 1, Compat.window(client).getGuiScaledWidth() - labelWidth - 2));
				int labelY = bounds[1] >= 15 ? bounds[1] - 13 : bounds[1] + bounds[3] + 2;
				g.rect(labelX, labelY, labelX + labelWidth, labelY + 12, 0xEE10101B);
				g.text(label, labelX + 4, labelY + 2, 0xFFF0ABFC);
			}
		}
	}

	private static void drawElement(Gfx g, Minecraft client, NoirConfig config, String key, int x, int y) {
		int[] size = size(client, key);

		if ("fps".equals(key)) {
			box(g, x, y, size[0], size[1]);
			g.text(fpsText(client), x + 8, y + 6, 0xFFFFFFFF);
		} else if ("cosmetic".equals(key)) {
			box(g, x, y, size[0], size[1]);
			g.text(cosmeticText(), x + 8, y + 6, 0xFFFFFFFF);
		} else if ("coords".equals(key)) {
			box(g, x, y, size[0], size[1]);
			g.text(coordsText(client), x + 8, y + 6, 0xFFFFFFFF);
		} else if ("keystrokes".equals(key)) {
			drawKeystrokes(g, client, x, y);
		} else if ("armor".equals(key)) {
			drawArmor(g, client, x, y);
		} else if ("cps".equals(key)) {
			box(g, x, y, size[0], size[1]);
			g.text(cpsText(), x + 8, y + 6, 0xFFFFFFFF);
		}
	}

	private static void drawKeystrokes(Gfx g, Minecraft client, int x, int y) {
		box(g, x, y, 74, 51);
		boolean forward = client.options != null && client.options.keyUp.isDown();
		boolean left = client.options != null && client.options.keyLeft.isDown();
		boolean back = client.options != null && client.options.keyDown.isDown();
		boolean right = client.options != null && client.options.keyRight.isDown();
		key(g, "W", x + 27, y + 4, forward);
		key(g, "A", x + 4, y + 27, left);
		key(g, "S", x + 27, y + 27, back);
		key(g, "D", x + 50, y + 27, right);
	}

	private static void key(Gfx g, String label, int x, int y, boolean pressed) {
		g.rect(x, y, x + 20, y + 20, pressed ? ACCENT : KEY_BG);
		outline(g, x, y, 20, 20, pressed ? ACCENT : KEY_BORDER);
		g.centered(label, x + 10, y + 6, pressed ? TEXT_DARK : 0xFFFFFFFF);
	}

	private static void drawArmor(Gfx g, Minecraft client, int x, int y) {
		box(g, x, y, 80, 24);
		Player player = client.player;

		if (player == null) {
			return;
		}

		EquipmentSlot[] slots = { EquipmentSlot.HEAD, EquipmentSlot.CHEST, EquipmentSlot.LEGS, EquipmentSlot.FEET };
		int shown = 0;

		for (int index = 0; index < slots.length && shown < 4; index++) {
			ItemStack stack = player.getItemBySlot(slots[index]);

			if (!stack.isEmpty()) {
				g.item(stack, x + 6 + shown * 17, y + 4);
				shown++;
			}
		}

		if (shown == 0) {
			g.text("\u00a77No armor", x + 8, y + 8, 0xFFFFFFFF);
		}
	}

	private static String fpsText(Minecraft client) {
		FpsPresets presets = NoirClient.presets();
		String preset = presets == null ? "Balanced" : presets.current().label();
		return "\u00a7d\u00a7lNOIR \u00a78| \u00a7f" + preset + " \u00a78| \u00a7f" + FpsMeter.fps() + " FPS";
	}

	private static String cosmeticText() {
		String equipped = CosmeticState.equippedName();
		return equipped == null
				? "\u00a77No cosmetic equipped"
				: "\u00a77Cosmetic \u00a78> \u00a7f" + equipped;
	}

	private static String coordsText(Minecraft client) {
		Player player = client.player;

		if (player == null) {
			return "\u00a77XYZ \u00a7f0.0 \u00a78/ \u00a7f0.0 \u00a78/ \u00a7f0.0";
		}

//#if MC >= 11500
		double posX = player.getX();
		double posY = player.getY();
		double posZ = player.getZ();
//#else
		double posX = player.x;
		double posY = player.y;
		double posZ = player.z;
//#endif
		return String.format(Locale.ROOT, "\u00a77XYZ \u00a7f%.1f \u00a78/ \u00a7f%.1f \u00a78/ \u00a7f%.1f",
				posX, posY, posZ);
	}

	private static String cpsText() {
		return "\u00a77LMB \u00a7f" + CpsTracker.left() + "  \u00a78| \u00a77RMB \u00a7f" + CpsTracker.right();
	}

	private static void box(Gfx g, int x, int y, int width, int height) {
		g.rect(x, y, x + width, y + height, PANEL_BG);
		outline(g, x, y, width, height, PANEL_BORDER);
		g.rect(x, y, x + 2, y + height, ACCENT);
	}

	public static void outline(Gfx g, int x, int y, int width, int height, int color) {
		g.rect(x, y, x + width, y + 1, color);
		g.rect(x, y + height - 1, x + width, y + height, color);
		g.rect(x, y, x + 1, y + height, color);
		g.rect(x + width - 1, y, x + width, y + height, color);
	}
}

package dev.noir.client;

import net.minecraft.client.gui.DrawContext;
import net.minecraft.client.gui.screen.Screen;
import net.minecraft.text.Text;
import org.lwjgl.glfw.GLFW;

import java.util.ArrayList;
import java.util.List;

/**
 * In-game Noir menu. Right Shift opens it above the game without pausing.
 * Layout: left category list, right setting rows.
 */
public final class NoirMenuScreen extends Screen {
	private enum Category {
		ALL("All"),
		HUD("HUD"),
		PERFORMANCE("Performance"),
		VISUAL("Visual");

		private final String label;

		Category(String label) {
			this.label = label;
		}
	}

	private static final int PANEL_BG = 0xEE101018;
	private static final int SIDEBAR_BG = 0xFF161622;
	private static final int ROW_BG = 0xFF1E1E2E;
	private static final int ROW_HOVER = 0xFF2A2A40;
	private static final int BORDER = 0xFF34344C;
	private static final int ACCENT = 0xFFE879F9;
	private static final int TEXT = 0xFFFFFFFF;
	private static final int MUTED = 0xFF9CA3AF;

	private final List<Hit> hits = new ArrayList<>();
	private Category category = Category.ALL;

	public NoirMenuScreen() {
		super(Text.literal("Noir Client"));
	}

	@Override
	public boolean shouldPause() {
		return false;
	}

	@Override
	public boolean keyPressed(int keyCode, int scanCode, int modifiers) {
		if (keyCode == GLFW.GLFW_KEY_RIGHT_SHIFT) {
			NoirClient.consumeOpenKey();
			close();
			return true;
		}

		return super.keyPressed(keyCode, scanCode, modifiers);
	}

	@Override
	public boolean mouseClicked(double mouseX, double mouseY, int button) {
		if (button == 0) {
			for (Hit hit : hits) {
				if (mouseX >= hit.x1 && mouseX <= hit.x2 && mouseY >= hit.y1 && mouseY <= hit.y2) {
					hit.action.run();
					return true;
				}
			}
		}

		return super.mouseClicked(mouseX, mouseY, button);
	}

	@Override
	public void render(DrawContext context, int mouseX, int mouseY, float deltaTicks) {
		super.render(context, mouseX, mouseY, deltaTicks);
		renderBackground(context, mouseX, mouseY, deltaTicks);
		hits.clear();

		NoirConfig config = NoirClient.config();
		FpsPresets presets = NoirClient.presets();

		if (config == null || presets == null) {
			return;
		}

		int panelWidth = Math.min(600, width - 40);
		int panelHeight = Math.min(390, height - 40);
		int panelX = (width - panelWidth) / 2;
		int panelY = (height - panelHeight) / 2;
		int sidebarWidth = 150;

		context.fill(panelX, panelY, panelX + panelWidth, panelY + panelHeight, PANEL_BG);
		context.drawBorder(panelX, panelY, panelWidth, panelHeight, BORDER);
		context.fill(panelX + 1, panelY + 1, panelX + sidebarWidth, panelY + panelHeight - 1, SIDEBAR_BG);

		context.drawTextWithShadow(textRenderer, "NOIR CLIENT", panelX + 14, panelY + 14, ACCENT);
		context.drawTextWithShadow(textRenderer, "Right Shift / Esc: close", panelX + panelWidth - textRenderer.getWidth("Right Shift / Esc: close") - 14, panelY + 14, MUTED);

		// Left category list.
		int categoryY = panelY + 46;

		for (Category item : Category.values()) {
			boolean selected = item == category;
			int y1 = categoryY;
			int y2 = categoryY + 26;
			int x1 = panelX + 10;
			int x2 = panelX + sidebarWidth - 10;

			if (selected) {
				context.fill(x1, y1, x2, y2, ROW_HOVER);
				context.fill(x1, y1, x1 + 3, y2, ACCENT);
			} else if (mouseX >= x1 && mouseX <= x2 && mouseY >= y1 && mouseY <= y2) {
				context.fill(x1, y1, x2, y2, ROW_BG);
			}

			context.drawTextWithShadow(textRenderer, item.label, x1 + 12, y1 + 9, selected ? TEXT : MUTED);
			int hitX1 = x1;
			int hitY1 = y1;
			int hitX2 = x2;
			int hitY2 = y2;
			Category target = item;
			hits.add(new Hit(hitX1, hitY1, hitX2, hitY2, () -> category = target));
			categoryY += 30;
		}

		int contentX = panelX + sidebarWidth + 16;
		int contentRight = panelX + panelWidth - 16;
		int y = panelY + 44;

		context.drawTextWithShadow(textRenderer, category.label, contentX, y, MUTED);
		y += 18;

		if (category == Category.ALL || category == Category.PERFORMANCE) {
			context.drawTextWithShadow(textRenderer, "FPS PRESETS", contentX, y, MUTED);
			y += 14;

			FpsPresets.Preset currentPreset = presets.current();
			int buttonWidth = (contentRight - contentX - 16) / 3;
			int buttonX = contentX;
			FpsPresets.Preset[] values = FpsPresets.Preset.values();

			for (int index = 0; index < values.length; index++) {
				FpsPresets.Preset preset = values[index];
				boolean selected = preset == currentPreset;
				int x1 = buttonX;
				int x2 = buttonX + buttonWidth;
				int y1 = y;
				int y2 = y + 24;
				boolean hovered = mouseX >= x1 && mouseX <= x2 && mouseY >= y1 && mouseY <= y2;

				context.fill(x1, y1, x2, y2, selected ? ACCENT : (hovered ? ROW_HOVER : ROW_BG));
				context.drawBorder(x1, y1, x2 - x1, y2 - y1, selected ? ACCENT : BORDER);
				context.drawCenteredTextWithShadow(textRenderer, Text.literal(preset.label()),
						(x1 + x2) / 2, y1 + 8, selected ? 0xFF101018 : TEXT);

				int hitX1 = x1;
				int hitY1 = y1;
				int hitX2 = x2;
				int hitY2 = y2;
				hits.add(new Hit(hitX1, hitY1, hitX2, hitY2, () -> NoirClient.selectPreset(preset)));
				buttonX += buttonWidth + 8;
			}

			y += 34;
			context.drawTextWithShadow(textRenderer,
					"Changes real video options. K cycles presets too.", contentX, y, MUTED);
			y += 22;

			y = toggleRow(context, config, mouseX, mouseY, contentX, contentRight, y,
					"Fullbright", config.fullbright, value -> {
						config.fullbright = value;
						NoirClient.setFullbright(value);
					});
		}

		if (category == Category.ALL || category == Category.HUD) {
			if (category == Category.ALL) {
				y += 6;
			}

			y = toggleRow(context, config, mouseX, mouseY, contentX, contentRight, y,
					"Show HUD", config.showHud, value -> config.showHud = value);
			y = toggleRow(context, config, mouseX, mouseY, contentX, contentRight, y,
					"Coordinates", config.showCoords, value -> config.showCoords = value);
			y = toggleRow(context, config, mouseX, mouseY, contentX, contentRight, y,
					"Cosmetic line", config.showCosmeticLine, value -> config.showCosmeticLine = value);
		}

		if (category == Category.ALL || category == Category.VISUAL) {
			if (category == Category.ALL) {
				y += 6;
			}

			y = toggleRow(context, config, mouseX, mouseY, contentX, contentRight, y,
					"Cosmetic effects", config.cosmetics, value -> config.cosmetics = value);
			y = toggleRow(context, config, mouseX, mouseY, contentX, contentRight, y,
					"Hold C to zoom", config.zoom, value -> config.zoom = value);
		}

		context.drawTextWithShadow(textRenderer, "Config: config/noir-client.json", contentX,
				panelY + panelHeight - 18, MUTED);
	}

	private int toggleRow(DrawContext context, NoirConfig config, int mouseX, int mouseY,
			int x1, int x2, int y, String label, boolean value,
			java.util.function.Consumer<Boolean> setter) {
		int y2 = y + 22;
		boolean hovered = mouseX >= x1 && mouseX <= x2 && mouseY >= y && mouseY <= y2;

		context.fill(x1, y, x2, y2, hovered ? ROW_HOVER : ROW_BG);
		context.drawBorder(x1, y, x2 - x1, y2 - y, BORDER);
		context.drawTextWithShadow(textRenderer, label, x1 + 10, y + 7, TEXT);

		String state = value ? "ON" : "OFF";
		int pillWidth = 38;
		int pillX = x2 - pillWidth - 6;
		int pillY = y + 3;
		int pillHeight = 16;

		context.fill(pillX, pillY, pillX + pillWidth, pillY + pillHeight, value ? ACCENT : ROW_HOVER);
		context.drawCenteredTextWithShadow(textRenderer, Text.literal(state),
				pillX + pillWidth / 2, pillY + 4, value ? 0xFF101018 : MUTED);

		int hitX1 = x1;
		int hitY1 = y;
		int hitX2 = x2;
		int hitY2 = y2;
		boolean next = !value;
		hits.add(new Hit(hitX1, hitY1, hitX2, hitY2, () -> {
			setter.accept(next);
			config.save();
		}));

		return y2 + 6;
	}

	private record Hit(int x1, int y1, int x2, int y2, Runnable action) {
	}
}

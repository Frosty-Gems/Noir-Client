package dev.noir.client;

import net.fabricmc.loader.api.FabricLoader;
//#if MC >= 260000
import net.minecraft.client.gui.GuiGraphicsExtractor;
//#elseif MC >= 12000
import net.minecraft.client.gui.GuiGraphics;
//#elseif MC >= 11600
import com.mojang.blaze3d.vertex.PoseStack;
//#endif
//#if MC >= 12109
import net.minecraft.client.input.KeyEvent;
import net.minecraft.client.input.MouseButtonEvent;
//#endif
import net.minecraft.client.gui.components.EditBox;
import net.minecraft.client.gui.components.events.GuiEventListener;
import net.minecraft.client.gui.screens.Screen;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.function.BooleanSupplier;
import java.util.function.Consumer;

/**
 * In-game Noir menu. Right Shift opens it above the game without pausing.
 * Left: categories. Right: searchable module list with toggles, FPS preset
 * buttons, and a drag-and-drop HUD layout editor.
 */
public final class NoirMenuScreen extends Screen {
	private enum Category {
		ALL("All modules", "*"),
		HUD("HUD", "#"),
		MOVEMENT("Movement", ">"),
		PERFORMANCE("Performance", "!"),
		VISUAL("Visual", "~");

		private final String label;
		private final String glyph;

		Category(String label, String glyph) {
			this.label = label;
			this.glyph = glyph;
		}
	}

	private static final int PANEL_BG = 0xF20B0B14;
	private static final int SIDEBAR_BG = 0xFF10101B;
	private static final int CARD_BG = 0xFF161624;
	private static final int CARD_HOVER = 0xFF1E1E30;
	private static final int ROW_ACTIVE = 0xFF232338;
	private static final int BORDER = 0xFF2A2A40;
	private static final int ACCENT = 0xFFE879F9;
	private static final int ACCENT_HOVER = 0xFFF0ABFC;
	private static final int TEXT = 0xFFF5F5FA;
	private static final int MUTED = 0xFF9CA3AF;
	private static final int DARK_TEXT = 0xFF140B18;
	private static final int SIDEBAR_WIDTH = 162;

	private static final class Hit {
		private final int x1;
		private final int y1;
		private final int x2;
		private final int y2;
		private final Runnable action;

		private Hit(int x1, int y1, int x2, int y2, Runnable action) {
			this.x1 = x1;
			this.y1 = y1;
			this.x2 = x2;
			this.y2 = y2;
			this.action = action;
		}
	}

	private static final class Module {
		private final Category category;
		private final String name;
		private final String description;
		private final BooleanSupplier getter;
		private final Consumer<Boolean> setter;
		private final String keybind;
		private final boolean presets;
		private final boolean hudEditor;

		private Module(Category category, String name, String description, BooleanSupplier getter,
				Consumer<Boolean> setter, String keybind, boolean presets, boolean hudEditor) {
			this.category = category;
			this.name = name;
			this.description = description;
			this.getter = getter;
			this.setter = setter;
			this.keybind = keybind;
			this.presets = presets;
			this.hudEditor = hudEditor;
		}
	}

	private final List<Hit> hits = new ArrayList<>();
	private final List<Module> modules = new ArrayList<>();
	private Category category = Category.ALL;
	private String search = "";
	private double scroll = 0.0D;
	private boolean editingHud = false;
	private String dragKey = null;
	private int dragOffsetX = 0;
	private int dragOffsetY = 0;
	private EditBox searchField;
	private int contentLeft = 0;
	private int contentRight = 0;
	private int contentTop = 0;
	private int contentBottom = 0;

	public NoirMenuScreen() {
		super(Compat.txt("Noir Client"));
	}

	public boolean isEditingHud() {
		return editingHud;
	}

	@Override
	public boolean isPauseScreen() {
		return false;
	}

	@Override
	protected void init() {
		buildModules();
		int[] layout = searchLayout();
		int boxWidth = Math.max(60, layout[2] - 12);
//#if MC >= 11600
		searchField = new EditBox(font, layout[0] + 6, layout[1] + 3, boxWidth, 18, Compat.txt("Search modules"));
//#else
		searchField = new EditBox(font, layout[0] + 6, layout[1] + 3, boxWidth, 18, "Search modules");
//#endif
		searchField.setBordered(false);
//#if MC >= 11904
		searchField.setHint(Compat.txt("Search modules..."));
//#endif
		searchField.setTextColor(0xF5F5FA);
		searchField.setMaxLength(40);
		searchField.setResponder(text -> {
			search = text == null ? "" : text;
			scroll = 0.0D;
		});
		searchField.setVisible(!editingHud);
//#if MC >= 11700
		addRenderableWidget(searchField);
//#elseif MC >= 11600
		addWidget(searchField);
//#else
		addButton(searchField);
//#endif
	}

	private void buildModules() {
		NoirConfig config = NoirClient.config();
		modules.clear();

		if (config == null) {
			return;
		}

		// HUD
		add(new Module(Category.HUD, "Show HUD", "Master switch for every HUD element.",
				() -> config.showHud, value -> config.showHud = value, null, false, false));
		add(new Module(Category.HUD, "FPS counter", "Your current FPS and the active preset.",
				() -> config.showFps, value -> config.showFps = value, null, false, false));
		add(new Module(Category.HUD, "Coordinates", "Your XYZ position on screen.",
				() -> config.showCoords, value -> config.showCoords = value, null, false, false));
		add(new Module(Category.HUD, "Cosmetic line", "The equipped cosmetic under the FPS line.",
				() -> config.showCosmeticLine, value -> config.showCosmeticLine = value, null, false, false));
		add(new Module(Category.HUD, "Keystrokes", "WASD key display while you play.",
				() -> config.showKeystrokes, value -> config.showKeystrokes = value, null, false, false));
		add(new Module(Category.HUD, "Armor status", "Armor icons with durability bars.",
				() -> config.showArmor, value -> config.showArmor = value, null, false, false));
		add(new Module(Category.HUD, "CPS counter", "Left and right clicks per second.",
				() -> config.showCps, value -> config.showCps = value, null, false, false));
		add(new Module(Category.HUD, "HUD layout", "Drag every HUD element to any place on your screen.",
				null, null, null, false, true));
		// Movement
		add(new Module(Category.MOVEMENT, "Toggle sprint", "Sprint while you hold forward. No double tap.",
				() -> config.toggleSprint, value -> config.toggleSprint = value, null, false, false));
		add(new Module(Category.MOVEMENT, "Toggle sneak", "Press sneak once to keep sneaking. Press again to stop.",
				() -> config.toggleSneak, value -> {
					config.toggleSneak = value;
					NoirClient.setSneakToggled(false);
				}, null, false, false));
		// Performance
		add(new Module(Category.PERFORMANCE, "FPS Presets", "Balanced, Competitive, and Max FPS change real video options.",
				null, null, "K", true, false));
		add(new Module(Category.PERFORMANCE, "Fullbright", "Raises brightness to maximum. Off puts it back to normal.",
				() -> config.fullbright, value -> {
					config.fullbright = value;
					NoirClient.setFullbright(value);
				}, null, false, false));
		// Visual
		add(new Module(Category.VISUAL, "Cosmetic effects", "Client-side particles around your player.",
				() -> config.cosmetics, value -> config.cosmetics = value, null, false, false));
		add(new Module(Category.VISUAL, "Zoom", "Hold C to zoom in. Release C to return.",
				() -> config.zoom, value -> config.zoom = value, "C", false, false));
	}

	private void add(Module module) {
		modules.add(module);
	}

	// ------------------------------------------------------------------
	// Input
	// ------------------------------------------------------------------

//#if MC >= 12109
	@Override
	public boolean keyPressed(KeyEvent event) {
		int keyCode = event.key();

		if (keyCode == Keys.MENU) {
			NoirClient.consumeOpenKey();
			onClose();
			return true;
		}

		if (super.keyPressed(event)) {
			return true;
		}

		if (keyCode == Keys.SEARCH && event.hasControlDown()
				&& searchField != null && !editingHud) {
			setFocused(searchField);
			return true;
		}

		return false;
	}
//#else
	@Override
	public boolean keyPressed(int keyCode, int scanCode, int modifiers) {
		if (keyCode == Keys.MENU) {
			NoirClient.consumeOpenKey();
			onClose();
			return true;
		}

		if (super.keyPressed(keyCode, scanCode, modifiers)) {
			return true;
		}

		if (keyCode == Keys.SEARCH && (modifiers & Keys.MOD_CONTROL) != 0
				&& searchField != null && !editingHud) {
			setFocused(searchField);
			return true;
		}

		return false;
	}
//#endif

	private boolean handleClick(double mouseX, double mouseY, int button) {
		if (button != 0) {
			return false;
		}

		for (int index = hits.size() - 1; index >= 0; index--) {
			Hit hit = hits.get(index);

			if (mouseX >= hit.x1 && mouseX <= hit.x2 && mouseY >= hit.y1 && mouseY <= hit.y2) {
				if (searchField != null) {
					setFocused((GuiEventListener) null);
				}

				hit.action.run();
				return true;
			}
		}

		if (editingHud) {
			String key = elementAt(mouseX, mouseY);

			if (key != null) {
				int[] bounds = HudManager.bounds(minecraft, key);
				dragKey = key;
				dragOffsetX = (int) Math.round(mouseX) - bounds[0];
				dragOffsetY = (int) Math.round(mouseY) - bounds[1];
			}

			return true;
		}

		return false;
	}

	private boolean handleDrag(double mouseX, double mouseY, int button) {
		if (editingHud && dragKey != null && button == 0) {
			moveElement(dragKey, mouseX, mouseY);
			return true;
		}

		return false;
	}

	private boolean handleRelease(double mouseX, double mouseY, int button) {
		if (editingHud && dragKey != null && button == 0) {
			dragKey = null;
			saveConfig();
			return true;
		}

		return false;
	}

//#if MC >= 12109
	@Override
	public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
		return handleClick(event.x(), event.y(), event.button()) || super.mouseClicked(event, doubleClick);
	}

	@Override
	public boolean mouseDragged(MouseButtonEvent event, double deltaX, double deltaY) {
		return handleDrag(event.x(), event.y(), event.button()) || super.mouseDragged(event, deltaX, deltaY);
	}

	@Override
	public boolean mouseReleased(MouseButtonEvent event) {
		return handleRelease(event.x(), event.y(), event.button()) || super.mouseReleased(event);
	}
//#else
	@Override
	public boolean mouseClicked(double mouseX, double mouseY, int button) {
		return handleClick(mouseX, mouseY, button) || super.mouseClicked(mouseX, mouseY, button);
	}

	@Override
	public boolean mouseDragged(double mouseX, double mouseY, int button, double deltaX, double deltaY) {
		return handleDrag(mouseX, mouseY, button) || super.mouseDragged(mouseX, mouseY, button, deltaX, deltaY);
	}

	@Override
	public boolean mouseReleased(double mouseX, double mouseY, int button) {
		return handleRelease(mouseX, mouseY, button) || super.mouseReleased(mouseX, mouseY, button);
	}
//#endif

//#if MC >= 12002
	@Override
	public boolean mouseScrolled(double mouseX, double mouseY, double horizontalAmount, double verticalAmount) {
		if (!editingHud && mouseX >= contentLeft && mouseX <= contentRight
				&& mouseY >= contentTop && mouseY <= contentBottom) {
			scroll = Math.max(0.0D, scroll - verticalAmount * 24.0D);
			return true;
		}

		return super.mouseScrolled(mouseX, mouseY, horizontalAmount, verticalAmount);
	}
//#else
	@Override
	public boolean mouseScrolled(double mouseX, double mouseY, double amount) {
		if (!editingHud && mouseX >= contentLeft && mouseX <= contentRight
				&& mouseY >= contentTop && mouseY <= contentBottom) {
			scroll = Math.max(0.0D, scroll - amount * 24.0D);
			return true;
		}

		return super.mouseScrolled(mouseX, mouseY, amount);
	}
//#endif

	@Override
	public void onClose() {
		saveConfig();
		super.onClose();
	}

	private void saveConfig() {
		NoirConfig config = NoirClient.config();

		if (config != null) {
			config.save();
		}
	}

	private void moveElement(String key, double mouseX, double mouseY) {
		int[] bounds = HudManager.bounds(minecraft, key);
		int x = (int) Math.round(mouseX) - dragOffsetX;
		int y = (int) Math.round(mouseY) - dragOffsetY;
		int snap = 8;
		int margin = 2;

		if (x < snap) {
			x = margin;
		}

		if (x + bounds[2] > width - snap) {
			x = width - bounds[2] - margin;
		}

		if (y < snap) {
			y = margin;
		}

		if (y + bounds[3] > height - snap) {
			y = height - bounds[3] - margin;
		}

		x = Math.max(0, Math.min(x, Math.max(0, width - bounds[2])));
		y = Math.max(0, Math.min(y, Math.max(0, height - bounds[3])));

		NoirConfig config = NoirClient.config();

		if (config != null && width > 0 && height > 0) {
			config.setPosition(key, (float) x / (float) width, (float) y / (float) height);
		}
	}

	private String elementAt(double mouseX, double mouseY) {
		for (int index = HudManager.KEYS.length - 1; index >= 0; index--) {
			String key = HudManager.KEYS[index];
			int[] bounds = HudManager.bounds(minecraft, key);

			if (mouseX >= bounds[0] && mouseX <= bounds[0] + bounds[2]
					&& mouseY >= bounds[1] && mouseY <= bounds[1] + bounds[3]) {
				return key;
			}
		}

		return null;
	}

	// ------------------------------------------------------------------
	// Rendering
	// ------------------------------------------------------------------

//#if MC >= 260400
	@Override
	public void extractRenderState(GuiGraphicsExtractor context) {
		extractBackground(context);
		renderScreen(new Gfx(context), context.mouseX(), context.mouseY(), 0.0F);
	}
//#elseif MC >= 260000
	@Override
	public void extractRenderState(GuiGraphicsExtractor context, int mouseX, int mouseY, float deltaTicks) {
		extractBackground(context, mouseX, mouseY, deltaTicks);
		renderScreen(new Gfx(context), mouseX, mouseY, deltaTicks);
	}
//#elseif MC >= 12002
	@Override
	public void render(GuiGraphics context, int mouseX, int mouseY, float deltaTicks) {
		renderBackground(context, mouseX, mouseY, deltaTicks);
		renderScreen(new Gfx(context), mouseX, mouseY, deltaTicks);
	}
//#elseif MC >= 12000
	@Override
	public void render(GuiGraphics context, int mouseX, int mouseY, float deltaTicks) {
		renderBackground(context);
		renderScreen(new Gfx(context), mouseX, mouseY, deltaTicks);
	}
//#elseif MC >= 11600
	@Override
	public void render(PoseStack context, int mouseX, int mouseY, float deltaTicks) {
		renderScreen(new Gfx(context), mouseX, mouseY, deltaTicks);
	}
//#else
	@Override
	public void render(int mouseX, int mouseY, float deltaTicks) {
		renderScreen(new Gfx(null), mouseX, mouseY, deltaTicks);
	}
//#endif

	private void renderScreen(Gfx g, int mouseX, int mouseY, float deltaTicks) {
//#if MC < 12000
		// Old versions have no blurred in-game background for screens, so darken the game view here.
		g.rect(0, 0, width, height, 0xB0101010);
//#endif
		hits.clear();

		NoirConfig config = NoirClient.config();

		if (config == null) {
			return;
		}

		if (modules.isEmpty()) {
			buildModules();
		}

		if (editingHud) {
			renderEditor(g, config, mouseX, mouseY);
		} else {
			renderMenu(g, config, mouseX, mouseY, deltaTicks);
		}
	}

	private int[] panelBounds() {
		int panelWidth = Math.max(300, Math.min(780, width - 24));
		int panelHeight = Math.max(210, Math.min(490, height - 24));
		return new int[] { (width - panelWidth) / 2, (height - panelHeight) / 2, panelWidth, panelHeight };
	}

	private int sidebarWidth(int panelWidth) {
		return panelWidth < 560 ? 126 : SIDEBAR_WIDTH;
	}

	/** Search box x, y, width for the current panel size. */
	private int[] searchLayout() {
		int[] panel = panelBounds();
		int sidebar = sidebarWidth(panel[2]);
		int contentX = panel[0] + sidebar + 16;
		int contentRight = panel[0] + panel[2] - 16;
		int contentWidth = contentRight - contentX;
		int boxWidth = Math.max(90, Math.min(172, contentWidth - 110));
		return new int[] { contentRight - boxWidth, panel[1] + 14, boxWidth };
	}

	private void renderMenu(Gfx g, NoirConfig config, int mouseX, int mouseY, float deltaTicks) {
		int[] panel = panelBounds();
		int panelX = panel[0];
		int panelY = panel[1];
		int panelWidth = panel[2];
		int panelHeight = panel[3];
		int sidebar = sidebarWidth(panelWidth);

		g.rect(panelX, panelY, panelX + panelWidth, panelY + panelHeight, PANEL_BG);
		HudManager.outline(g, panelX, panelY, panelWidth, panelHeight, BORDER);
		g.rect(panelX + 1, panelY + 1, panelX + sidebar, panelY + panelHeight - 1, SIDEBAR_BG);
		g.rect(panelX + sidebar, panelY + 1, panelX + sidebar + 1, panelY + panelHeight - 1, BORDER);
		g.rect(panelX, panelY, panelX + panelWidth, panelY + 2, ACCENT);

		// Sidebar header.
		g.text("\u00a7d\u00a7lNOIR \u00a7f\u00a7lCLIENT", panelX + 12, panelY + 14, TEXT);
		g.text("\u00a78v" + modVersion() + "  \u00a77Fabric", panelX + 12, panelY + 28, MUTED);

		// Categories.
		boolean compact = panelHeight < 360;
		int categoryStep = compact ? 26 : 32;
		int categoryHeight = categoryStep - 4;
		int categoryY = panelY + 46;

		for (Category item : Category.values()) {
			boolean selected = item == category;
			int x1 = panelX + 10;
			int x2 = panelX + sidebar - 10;
			int y1 = categoryY;
			int y2 = categoryY + categoryHeight;
			boolean hovered = mouseX >= x1 && mouseX <= x2 && mouseY >= y1 && mouseY <= y2;

			if (selected) {
				g.rect(x1, y1, x2, y2, ROW_ACTIVE);
				g.rect(x1, y1, x1 + 3, y2, ACCENT);
			} else if (hovered) {
				g.rect(x1, y1, x2, y2, CARD_BG);
			}

			int glyphX = x1 + 8;
			int glyphY = y1 + (categoryHeight - 16) / 2;
			g.rect(glyphX, glyphY, glyphX + 16, glyphY + 16, selected ? ACCENT : 0xFF222236);
			g.centered(item.glyph, glyphX + 8, glyphY + 4, selected ? DARK_TEXT : MUTED);
			g.text(item.label, x1 + 30, y1 + (categoryHeight - 8) / 2, selected ? TEXT : MUTED);

			int hitX1 = x1;
			int hitY1 = y1;
			int hitX2 = x2;
			int hitY2 = y2;
			Category target = item;
			hits.add(new Hit(hitX1, hitY1, hitX2, hitY2, () -> {
				category = target;
				scroll = 0.0D;
			}));
			categoryY += categoryStep;
		}

		// Sidebar key hints (hidden on short screens).
		if (panelHeight >= 340) {
			int hintY = panelY + panelHeight - 62;
			g.rect(panelX + 12, hintY - 8, panelX + sidebar - 12, hintY - 7, BORDER);
			keyHint(g, panelX + 12, hintY, "R-SHIFT", "Menu");
			keyHint(g, panelX + 12, hintY + 18, "K", "Cycle preset");
			keyHint(g, panelX + 12, hintY + 36, "C", "Hold to zoom");
		}

		// Content header.
		int contentX = panelX + sidebar + 16;
		int contentRightEdge = panelX + panelWidth - 16;
		int contentWidth = contentRightEdge - contentX;
		String title = category.label;
		g.text("\u00a7l" + title, contentX, panelY + 16, TEXT);
		int[] searchLayout = searchLayout();
		int searchHolderX = searchLayout[0];
		int searchY = searchLayout[1];
		int searchWidth = searchLayout[2];
		g.rect(searchHolderX, searchY, searchHolderX + searchWidth, searchY + 24, 0xFF0E0E18);
		HudManager.outline(g, searchHolderX, searchY, searchWidth, 24,
				searchField != null && searchField.isFocused() ? ACCENT : BORDER);

		if (searchField != null) {
//#if MC >= 11903
			searchField.setX(searchHolderX + 6);
			searchField.setY(searchY + 3);
			searchField.setWidth(Math.max(60, searchWidth - 12));
//#endif
			g.editBox(searchField, mouseX, mouseY, deltaTicks);
		}

		// Visible module list.
		List<Module> visible = new ArrayList<>();

		for (Module module : modules) {
			if (matches(module)) {
				visible.add(module);
			}
		}

		String count = visible.size() + (visible.size() == 1 ? " module" : " modules");
		int countWidth = font.width(count);
		int titleRight = contentX + font.width(title) + 10;

		if (searchHolderX - countWidth - 10 > titleRight) {
			g.text(count, searchHolderX - countWidth - 10, panelY + 22, MUTED);
		}

		contentLeft = contentX;
		contentRight = contentRightEdge - 8;
		contentTop = panelY + 44;
		contentBottom = panelY + panelHeight - 30;
		int viewHeight = Math.max(1, contentBottom - contentTop);
		int gap = 8;
		int totalHeight = 0;

		for (Module module : visible) {
			totalHeight += moduleHeight(module) + gap;
		}

		int maxScroll = Math.max(0, totalHeight - gap - viewHeight);
		scroll = Math.max(0.0D, Math.min(scroll, maxScroll));

		if (visible.isEmpty()) {
			g.centered("No modules match your search.", contentX + contentWidth / 2, contentTop + 24, MUTED);
		} else {
			g.scissorOn(contentX, contentTop, contentRight, contentBottom);
			int y = contentTop + 2 - (int) scroll;

			for (Module module : visible) {
				int rowHeight = moduleHeight(module);

				if (y + rowHeight >= contentTop - 4 && y <= contentBottom + 4) {
					renderModule(g, config, module, contentX, contentRight, y, rowHeight, mouseX, mouseY);
				}

				y += rowHeight + gap;
			}

			g.scissorOff();
		}

		// Scrollbar.
		if (maxScroll > 0) {
			int barX = panelX + panelWidth - 12;
			int trackHeight = viewHeight;
			g.rect(barX, contentTop, barX + 4, contentBottom, 0xFF12121C);
			int thumbHeight = Math.max(24, (int) ((long) trackHeight * viewHeight / Math.max(1, totalHeight - gap)));
			int thumbY = contentTop + (int) ((long) (trackHeight - thumbHeight) * scroll / maxScroll);
			g.rect(barX, thumbY, barX + 4, thumbY + thumbHeight, ACCENT);
		}

		// Footer.
		String footer = contentWidth >= 300
				? "\u00a77Right Shift or Esc closes the menu   \u00a78|   \u00a77K cycles the FPS preset"
				: "\u00a77Esc closes   \u00a78|   \u00a77K preset";
		g.text(trim(footer, contentWidth), contentX, panelY + panelHeight - 19, MUTED);
	}

	private int moduleHeight(Module module) {
		return module.presets ? 86 : 52;
	}

	private boolean matches(Module module) {
		if (category != Category.ALL && module.category != category) {
			return false;
		}

		String query = search.trim().toLowerCase(Locale.ROOT);

		if (query.isEmpty()) {
			return true;
		}

		return module.name.toLowerCase(Locale.ROOT).contains(query)
				|| module.description.toLowerCase(Locale.ROOT).contains(query)
				|| module.category.label.toLowerCase(Locale.ROOT).contains(query);
	}

	private void renderModule(Gfx g, NoirConfig config, Module module, int x1, int x2, int y,
			int rowHeight, int mouseX, int mouseY) {
		boolean inView = mouseY >= contentTop && mouseY <= contentBottom;
		boolean hovered = inView && mouseX >= x1 && mouseX <= x2 && mouseY >= y && mouseY <= y + rowHeight;
		g.rect(x1, y, x2, y + rowHeight, hovered ? CARD_HOVER : CARD_BG);
		HudManager.outline(g, x1, y, x2 - x1, rowHeight, hovered ? 0xFF3A3A58 : BORDER);
		g.rect(x1, y, x1 + 2, y + rowHeight, hovered ? ACCENT : 0xFF2E2E46);

		g.text("\u00a7l" + module.name, x1 + 14, y + 10, TEXT);
		int textWidth = Math.max(40, x2 - x1 - 130);
		g.text("\u00a77" + trim(module.description, textWidth), x1 + 14, y + 24, MUTED);

		if (module.keybind != null) {
			int chipWidth = font.width(module.keybind) + 12;
			int chipX = x2 - 14 - chipWidth;
			int chipY = y + 9;
			g.rect(chipX, chipY, chipX + chipWidth, chipY + 14, 0xFF222236);
			HudManager.outline(g, chipX, chipY, chipWidth, 14, 0xFF3A3A58);
			g.text("\u00a7d" + module.keybind, chipX + 6, chipY + 3, TEXT);
		}

		if (module.presets) {
			FpsPresets presets = NoirClient.presets();
			FpsPresets.Preset currentPreset = presets == null ? FpsPresets.Preset.BALANCED : presets.current();
			int buttonAreaX = x1 + 14;
			int buttonAreaWidth = x2 - x1 - 28;
			FpsPresets.Preset[] values = FpsPresets.Preset.values();
			int buttonGap = 8;
			int buttonWidth = (buttonAreaWidth - buttonGap * (values.length - 1)) / values.length;
			int buttonY = y + 46;
			int buttonHeight = 26;

			for (int index = 0; index < values.length; index++) {
				FpsPresets.Preset preset = values[index];
				boolean selected = preset == currentPreset;
				int bx1 = buttonAreaX + index * (buttonWidth + buttonGap);
				int bx2 = bx1 + buttonWidth;
				boolean buttonHovered = inView && mouseX >= bx1 && mouseX <= bx2
						&& mouseY >= buttonY && mouseY <= buttonY + buttonHeight;

				g.rect(bx1, buttonY, bx2, buttonY + buttonHeight,
						selected ? ACCENT : (buttonHovered ? 0xFF2A2A44 : 0xFF1E1E30));
				HudManager.outline(g, bx1, buttonY, buttonWidth, buttonHeight,
						selected ? ACCENT : (buttonHovered ? ACCENT_HOVER : BORDER));
				g.centered(preset.label(), (bx1 + bx2) / 2, buttonY + 9, selected ? DARK_TEXT : TEXT);

				addHit(bx1, buttonY, bx2, buttonY + buttonHeight, () -> NoirClient.selectPreset(preset));
			}

			return;
		}

		if (module.hudEditor) {
			int buttonWidth = 58;
			int bx2 = x2 - 14;
			int bx1 = bx2 - buttonWidth;
			int by1 = y + (rowHeight - 22) / 2;
			int by2 = by1 + 22;
			boolean buttonHovered = inView && mouseX >= bx1 && mouseX <= bx2 && mouseY >= by1 && mouseY <= by2;
			g.rect(bx1, by1, bx2, by2, buttonHovered ? ACCENT : 0xFF222236);
			HudManager.outline(g, bx1, by1, buttonWidth, 22, buttonHovered ? ACCENT : 0xFF3A3A58);
			g.centered("Open", (bx1 + bx2) / 2, by1 + 7, buttonHovered ? DARK_TEXT : ACCENT);
			addHit(x1, y, bx2, y + rowHeight, this::openHudEditor);
			return;
		}

		// Toggle module.
		boolean on = module.getter != null && module.getter.getAsBoolean();
		int toggleWidth = 46;
		int toggleHeight = 18;
		int tx1 = x2 - 14 - toggleWidth;
		int ty1 = y + (rowHeight - toggleHeight) / 2;
		g.rect(tx1, ty1, tx1 + toggleWidth, ty1 + toggleHeight, on ? ACCENT : 0xFF26263A);
		HudManager.outline(g, tx1, ty1, toggleWidth, toggleHeight, on ? ACCENT : 0xFF3A3A58);
		int knobX = on ? tx1 + toggleWidth - 15 : tx1 + 2;
		g.rect(knobX, ty1 + 2, knobX + 13, ty1 + toggleHeight - 2, on ? 0xFF1A1020 : 0xFF9CA3AF);
		g.text(on ? "ON" : "OFF", on ? tx1 + 6 : tx1 + 19, ty1 + 5, on ? DARK_TEXT : 0xFFD1D5DB);

		Module target = module;
		boolean next = !on;
		addHit(x1, y, x2, y + rowHeight, () -> {
			if (target.setter != null) {
				target.setter.accept(next);

				if (searchField != null && target.hudEditor) {
					setFocused((GuiEventListener) null);
				}
			}

			saveConfig();
		});
	}

	private void addHit(int x1, int y1, int x2, int y2, Runnable action) {
		int hitY1 = Math.max(y1, contentTop);
		int hitY2 = Math.min(y2, contentBottom);

		if (hitY2 > hitY1) {
			hits.add(new Hit(x1, hitY1, x2, hitY2, action));
		}
	}

	private void openHudEditor() {
		editingHud = true;
		dragKey = null;

		if (searchField != null) {
			setFocused((GuiEventListener) null);
			searchField.setVisible(false);
		}
	}

	private void closeHudEditor() {
		editingHud = false;
		dragKey = null;

		if (searchField != null) {
			searchField.setVisible(true);
		}

		saveConfig();
	}

	private void renderEditor(Gfx g, NoirConfig config, int mouseX, int mouseY) {
		g.rect(0, 0, width, height, 0x55000000);

		// Element labels and outlines, then the text/element content on top is drawn by HudManager.
		int titleWidth = font.width("HUD EDITOR");
		int compactWidth = 14 + titleWidth + 12 + 88 + 6 + 58 + 10;
		int maxBarWidth = Math.min(660, width - 24);
		// Keep the top-left free for the HUD elements, then put the bar on the right.
		int safeWidth = Math.max(compactWidth, width - 12 - 180);
		int barWidth = Math.max(compactWidth, Math.min(maxBarWidth, safeWidth));
		int barX = Math.max(12, width - barWidth - 12);
		int barY = 12;
		int barHeight = 40;
		g.rect(barX, barY, barX + barWidth, barY + barHeight, PANEL_BG);
		HudManager.outline(g, barX, barY, barWidth, barHeight, BORDER);
		g.rect(barX, barY, barX + barWidth, barY + 2, ACCENT);
		g.text("\u00a7d\u00a7lHUD EDITOR", barX + 14, barY + 16, TEXT);

		int doneWidth = 58;
		int doneX = barX + barWidth - doneWidth - 10;
		int buttonY = barY + 8;
		int buttonHeight = 24;
		drawEditorButton(g, "Done", doneX, buttonY, doneWidth, buttonHeight, true, mouseX, mouseY);
		hits.add(new Hit(doneX, buttonY, doneX + doneWidth, buttonY + buttonHeight, this::closeHudEditor));

		int resetWidth = 88;
		int resetX = doneX - resetWidth - 8;
		drawEditorButton(g, "Reset layout", resetX, buttonY, resetWidth, buttonHeight, false, mouseX, mouseY);
		hits.add(new Hit(resetX, buttonY, resetX + resetWidth, buttonY + buttonHeight, () -> {
			config.resetLayout();
			saveConfig();
		}));

		String hint = "Drag elements to move them. They snap to edges.";
		int hintX = barX + 128;
		int hintSpace = resetX - hintX - 10;

		if (font.width(hint) <= hintSpace) {
			g.text("\u00a77" + hint, hintX, barY + 16, MUTED);
		}

		// Draw the HUD in editor mode (all elements, with outlines and name badges).
		HudManager.render(g.raw(), minecraft, true, mouseX, mouseY);

		String bottom = "\u00a77Drag to move   \u00a78|   \u00a77Snaps to screen edges   \u00a78|   "
				+ "\u00a77Right Shift or Esc closes";
		int bottomWidth = font.width(bottom) + 24;
		int bottomX = Math.max(2, (width - bottomWidth) / 2);
		int bottomY = height - 32;
		g.rect(bottomX, bottomY, bottomX + bottomWidth, bottomY + 22, 0xDD0B0B14);
		HudManager.outline(g, bottomX, bottomY, bottomWidth, 22, BORDER);
		g.text(bottom, bottomX + 12, bottomY + 7, MUTED);
	}

	private void drawEditorButton(Gfx g, String label, int x, int y, int buttonWidth, int buttonHeight,
			boolean primary, int mouseX, int mouseY) {
		boolean hovered = mouseX >= x && mouseX <= x + buttonWidth && mouseY >= y && mouseY <= y + buttonHeight;
		int fill = primary ? (hovered ? ACCENT_HOVER : ACCENT) : (hovered ? 0xFF2A2A44 : 0xFF1E1E30);
		g.rect(x, y, x + buttonWidth, y + buttonHeight, fill);
		HudManager.outline(g, x, y, buttonWidth, buttonHeight,
				primary ? ACCENT : (hovered ? ACCENT_HOVER : BORDER));
		g.centered(label, x + buttonWidth / 2, y + 8, primary ? DARK_TEXT : TEXT);
	}

	private void keyHint(Gfx g, int x, int y, String key, String label) {
		int chipWidth = font.width(key) + 10;
		g.rect(x, y, x + chipWidth, y + 13, 0xFF1E1E30);
		HudManager.outline(g, x, y, chipWidth, 13, 0xFF3A3A58);
		g.text("\u00a7d" + key, x + 5, y + 3, TEXT);
		g.text("\u00a78" + label, x + chipWidth + 6, y + 3, MUTED);
	}

	private String trim(String text, int maxWidth) {
		if (font.width(text) <= maxWidth) {
			return text;
		}

//#if MC >= 11600
		String cut = font.plainSubstrByWidth(text, Math.max(8, maxWidth - 8));
//#else
		String cut = font.substrByWidth(text, Math.max(8, maxWidth - 8));
//#endif
		return cut + "...";
	}

	private static String modVersion() {
		try {
			return FabricLoader.getInstance().getModContainer("noir-client")
					.map(container -> container.getMetadata().getVersion().getFriendlyString())
					.orElse("dev");
		} catch (Throwable ignored) {
			return "dev";
		}
	}
}

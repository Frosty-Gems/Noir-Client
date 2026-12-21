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
 * It has a OneConfig-style shell with our own look: a sidebar with the Noir
 * logo, a Home page, mod cards that open their own settings page, a HUD page
 * with the drag-and-drop editor, a Keybinds page, config profiles, and one
 * search box that finds every setting.
 */
public final class NoirMenuScreen extends Screen {
	private enum Page {
		HOME("Home", "H"),
		MODS("Mods", "M"),
		HUD("HUD", "#"),
		KEYBINDS("Keybinds", "K"),
		PROFILES("Profiles", "P");

		private final String label;
		private final String glyph;

		Page(String label, String glyph) {
			this.label = label;
			this.glyph = glyph;
		}
	}

	private enum Group {
		HUD("Noir HUD", "H", "FPS, coordinates, keystrokes and more."),
		PERFORMANCE("Performance", "!", "FPS presets and fullbright."),
		MOVEMENT("Movement", ">", "Toggle sprint and sneak."),
		VISUAL("Visual", "~", "Zoom and cosmetics.");

		private final String label;
		private final String glyph;
		private final String summary;

		Group(String label, String glyph, String summary) {
			this.label = label;
			this.glyph = glyph;
			this.summary = summary;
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
	private static final int CYAN = 0xFF38D6FF;
	private static final int TEXT = 0xFFF5F5FA;
	private static final int MUTED = 0xFF9CA3AF;
	private static final int DARK_TEXT = 0xFF140B18;
	private static final int INPUT_BG = 0xFF0E0E18;
	private static final int CHIP_BG = 0xFF222236;
	private static final int CHIP_BORDER = 0xFF3A3A58;
	private static final int TRACK = 0xFF12121C;
	private static final int SIDEBAR_WIDTH = 162;

	private static final String PROFILE_DEFAULT = "Default";
	private static final String PROFILE_COMPETITIVE = "Competitive";
	private static final String PROFILE_CINEMATIC = "Cinematic";
	private static final String PROFILE_CUSTOM = "Custom";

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
		private final Group group;
		private final String name;
		private final String description;
		private final BooleanSupplier getter;
		private final Consumer<Boolean> setter;
		private final String keybind;
		private final boolean presets;
		private final boolean hudEditor;

		private Module(Group group, String name, String description, BooleanSupplier getter,
				Consumer<Boolean> setter, String keybind, boolean presets, boolean hudEditor) {
			this.group = group;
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
	private Page page = Page.HOME;
	private Group openGroup = null;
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
		searchField = new EditBox(font, layout[0] + 6, layout[1] + 3, boxWidth, 18, Compat.txt("Search settings"));
//#else
		searchField = new EditBox(font, layout[0] + 6, layout[1] + 3, boxWidth, 18, "Search settings");
//#endif
		searchField.setBordered(false);
//#if MC >= 11904
		searchField.setHint(Compat.txt("Search settings..."));
//#endif
		searchField.setTextColor(0xFFF5F5FA);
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

		// Noir HUD
		add(new Module(Group.HUD, "Show HUD", "Master switch for every HUD element.",
				() -> config.showHud, value -> config.showHud = value, null, false, false));
		add(new Module(Group.HUD, "FPS counter", "Your current FPS and the active preset.",
				() -> config.showFps, value -> config.showFps = value, null, false, false));
		add(new Module(Group.HUD, "Coordinates", "Your XYZ position on screen.",
				() -> config.showCoords, value -> config.showCoords = value, null, false, false));
		add(new Module(Group.HUD, "Cosmetic line", "The equipped cosmetic under the FPS line.",
				() -> config.showCosmeticLine, value -> config.showCosmeticLine = value, null, false, false));
		add(new Module(Group.HUD, "Keystrokes", "WASD key display while you play.",
				() -> config.showKeystrokes, value -> config.showKeystrokes = value, null, false, false));
		add(new Module(Group.HUD, "Armor status", "Armor icons with durability bars.",
				() -> config.showArmor, value -> config.showArmor = value, null, false, false));
		add(new Module(Group.HUD, "CPS counter", "Left and right clicks per second.",
				() -> config.showCps, value -> config.showCps = value, null, false, false));
		add(new Module(Group.HUD, "HUD layout", "Drag every HUD element to any place on your screen.",
				null, null, null, false, true));
		// Performance
		add(new Module(Group.PERFORMANCE, "FPS Presets", "Balanced, Competitive, and Max FPS change real video options.",
				null, null, "K", true, false));
		add(new Module(Group.PERFORMANCE, "Fullbright", "Raises brightness to maximum. Off puts it back to normal.",
				() -> config.fullbright, value -> {
					config.fullbright = value;
					NoirClient.setFullbright(value);
				}, null, false, false));
		// Movement
		add(new Module(Group.MOVEMENT, "Toggle sprint", "Sprint while you hold forward. No double tap.",
				() -> config.toggleSprint, value -> config.toggleSprint = value, null, false, false));
		add(new Module(Group.MOVEMENT, "Toggle sneak", "Press sneak once to keep sneaking. Press again to stop.",
				() -> config.toggleSneak, value -> {
					config.toggleSneak = value;
					NoirClient.setSneakToggled(false);
				}, null, false, false));
		// Visual
		add(new Module(Group.VISUAL, "Cosmetic effects", "Client-side particles around your player.",
				() -> config.cosmetics, value -> config.cosmetics = value, null, false, false));
		add(new Module(Group.VISUAL, "Zoom", "Hold C to zoom in. Release C to return.",
				() -> config.zoom, value -> config.zoom = value, "C", false, false));
	}

	private void add(Module module) {
		modules.add(module);
	}

	private List<Module> modulesIn(Group group) {
		List<Module> out = new ArrayList<>();

		for (Module module : modules) {
			if (module.group == group) {
				out.add(module);
			}
		}

		return out;
	}

	private List<Module> matchingModules(String query) {
		List<Module> out = new ArrayList<>();

		for (Module module : modules) {
			if (matches(module, query)) {
				out.add(module);
			}
		}

		return out;
	}

	private boolean matches(Module module, String query) {
		if (query == null || query.isEmpty()) {
			return true;
		}

		return module.name.toLowerCase(Locale.ROOT).contains(query)
				|| module.description.toLowerCase(Locale.ROOT).contains(query)
				|| module.group.label.toLowerCase(Locale.ROOT).contains(query);
	}

	private int enabledCount(Group group) {
		int count = 0;

		for (Module module : modules) {
			if (module.group == group && module.getter != null && module.getter.getAsBoolean()) {
				count++;
			}
		}

		return count;
	}

	private int toggleCount(Group group) {
		int count = 0;

		for (Module module : modules) {
			if (module.group == group && module.getter != null) {
				count++;
			}
		}

		return count;
	}

	private int enabledTotal() {
		int count = 0;

		for (Module module : modules) {
			if (module.getter != null && module.getter.getAsBoolean()) {
				count++;
			}
		}

		return count;
	}

	private int toggleTotal() {
		int count = 0;

		for (Module module : modules) {
			if (module.getter != null) {
				count++;
			}
		}

		return count;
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
		if (button != Keys.MOUSE_LEFT) {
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
		if (editingHud && dragKey != null && button == Keys.MOUSE_LEFT) {
			moveElement(dragKey, mouseX, mouseY);
			return true;
		}

		return false;
	}

	private boolean handleRelease(double mouseX, double mouseY, int button) {
		if (editingHud && dragKey != null && button == Keys.MOUSE_LEFT) {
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
		// The game calls extractBackground before this method. Calling it here again would blur twice
		// and throw "Can only blur once per frame".
		renderScreen(new Gfx(context), context.mouseX(), context.mouseY(), 0.0F);
	}
//#elseif MC >= 260000
	@Override
	public void extractRenderState(GuiGraphicsExtractor context, int mouseX, int mouseY, float deltaTicks) {
		// The game calls extractBackground before this method, so draw only our menu here.
		renderScreen(new Gfx(context), mouseX, mouseY, deltaTicks);
	}
//#elseif MC >= 12106
	@Override
	public void render(GuiGraphics context, int mouseX, int mouseY, float deltaTicks) {
		// Minecraft 1.21.6 and newer call renderBackground before render, so draw only our menu here.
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
		return new int[] { contentRight - boxWidth, panel[1] + 12, boxWidth };
	}

	/** Our logo mark: a dark "N" on a bright tile. Drawn with rectangles, so every version has it. */
	private void drawLogoMark(Gfx g, int x, int y, int size, int tile, int mark) {
		g.rect(x, y, x + size, y + size, tile);

		int unit = Math.max(1, size / 16);
		int thickness = Math.max(2, unit);
		int innerWidth = Math.max(2 * thickness + 2, 8 * unit);
		int innerHeight = Math.max(thickness + 2, 10 * unit);
		int ox = x + (size - innerWidth) / 2;
		int oy = y + (size - innerHeight) / 2;

		// Left and right stems.
		g.rect(ox, oy, ox + thickness, oy + innerHeight, mark);
		g.rect(ox + innerWidth - thickness, oy, ox + innerWidth, oy + innerHeight, mark);

		// Diagonal stroke, top-left to bottom-right.
		int steps = 6;
		int spanX = innerWidth - thickness * 2 - thickness;
		int spanY = innerHeight - thickness;

		if (spanX > 0 && spanY > 0) {
			for (int step = 0; step <= steps; step++) {
				int dx = ox + thickness + (int) Math.round((double) spanX * step / steps);
				int dy = oy + (int) Math.round((double) spanY * step / steps);
				g.rect(dx, dy, Math.min(ox + innerWidth - thickness, dx + thickness),
						Math.min(oy + innerHeight, dy + thickness), mark);
			}
		}

		if (size >= 30) {
			// Small cyan light in the top-right corner of the tile, like the launcher icon.
			int dot = Math.max(2, unit);
			g.rect(x + size - dot - 2, y + 2, x + size - 2, y + 2 + dot, CYAN);
		}
	}

	private void keyHint(Gfx g, int x, int y, String key, String label) {
		int chipWidth = font.width(key) + 10;
		g.rect(x, y, x + chipWidth, y + 13, 0xFF1E1E30);
		HudManager.outline(g, x, y, chipWidth, 13, 0xFF3A3A58);
		g.text("\u00a7d" + key, x + 5, y + 3, TEXT);
		g.text("\u00a78" + label, x + chipWidth + 6, y + 3, MUTED);
	}

	private void renderMenu(Gfx g, NoirConfig config, int mouseX, int mouseY, float deltaTicks) {
		int[] panel = panelBounds();
		int panelX = panel[0];
		int panelY = panel[1];
		int panelWidth = panel[2];
		int panelHeight = panel[3];
		int sidebar = sidebarWidth(panelWidth);
		boolean compact = panelHeight < 330;

		g.rect(panelX, panelY, panelX + panelWidth, panelY + panelHeight, PANEL_BG);
		HudManager.outline(g, panelX, panelY, panelWidth, panelHeight, BORDER);
		g.rect(panelX + 1, panelY + 1, panelX + sidebar, panelY + panelHeight - 1, SIDEBAR_BG);
		g.rect(panelX + sidebar, panelY + 1, panelX + sidebar + 1, panelY + panelHeight - 1, BORDER);
		g.rect(panelX, panelY, panelX + panelWidth, panelY + 2, ACCENT);

		// Sidebar brand: our logo mark and wordmark.
		drawLogoMark(g, panelX + 12, panelY + 11, 18, ACCENT, DARK_TEXT);
		g.text("\u00a7d\u00a7lNOIR \u00a7f\u00a7lCLIENT", panelX + 36, panelY + 12, TEXT);
		g.text("\u00a78v" + modVersion() + "  \u00a77Fabric", panelX + 36, panelY + 24, MUTED);
		g.rect(panelX + 12, panelY + 38, panelX + sidebar - 12, panelY + 39, BORDER);

		// Sidebar pages.
		int step = compact ? 25 : 30;
		int itemHeight = step - 4;
		int navY = panelY + 47;
		int navX1 = panelX + 10;
		int navX2 = panelX + sidebar - 10;

		for (Page item : Page.values()) {
			boolean selected = page == item;
			boolean hovered = mouseX >= navX1 && mouseX <= navX2 && mouseY >= navY && mouseY <= navY + itemHeight;

			if (selected) {
				g.rect(navX1, navY, navX2, navY + itemHeight, ROW_ACTIVE);
				g.rect(navX1, navY, navX1 + 3, navY + itemHeight, ACCENT);
			} else if (hovered) {
				g.rect(navX1, navY, navX2, navY + itemHeight, CARD_BG);
			}

			int glyphX = navX1 + 8;
			int glyphY = navY + (itemHeight - 16) / 2;
			g.rect(glyphX, glyphY, glyphX + 16, glyphY + 16, selected ? ACCENT : CHIP_BG);
			g.centered(item.glyph, glyphX + 8, glyphY + 4, selected ? DARK_TEXT : MUTED);
			g.text(item.label, navX1 + 30, navY + (itemHeight - 8) / 2, selected ? TEXT : MUTED);

			final Page target = item;
			hits.add(new Hit(navX1, navY, navX2, navY + itemHeight, () -> {
				page = target;
				openGroup = null;
				scroll = 0.0D;
			}));
			navY += step;
		}

		// Sidebar key hints (hidden on short screens).
		if (!compact && panelHeight >= 340) {
			int hintY = panelY + panelHeight - 58;
			g.rect(panelX + 12, hintY - 8, panelX + sidebar - 12, hintY - 7, BORDER);
			keyHint(g, panelX + 12, hintY, "R-SHIFT", "Menu");
			keyHint(g, panelX + 12, hintY + 16, "CTRL+F", "Search");
			keyHint(g, panelX + 12, hintY + 32, "K", "Preset");
		}

		// Content area.
		int contentX = panelX + sidebar + 16;
		int contentRightEdge = panelX + panelWidth - 16;
		int contentWidth = contentRightEdge - contentX;
		String query = search.trim().toLowerCase(Locale.ROOT);
		String title;

		if (!query.isEmpty()) {
			title = "Search";
		} else if (page == Page.MODS && openGroup != null) {
			title = "Mods / " + openGroup.label;
		} else {
			title = page.label;
		}

		int[] searchBox = searchLayout();
		int searchX = searchBox[0];
		int searchY = searchBox[1];
		int searchWidth = searchBox[2];
		// Back button for a mod settings page.
		boolean hasBack = query.isEmpty() && page == Page.MODS && openGroup != null;
		int titleSpace = searchX - contentX - (hasBack ? 54 : 10);
		String shownTitle = titleSpace >= 28 ? trim(title, titleSpace) : "";

		if (!shownTitle.isEmpty()) {
			g.text("\u00a7l" + shownTitle, contentX, panelY + 14, TEXT);
		}
		g.rect(searchX, searchY, searchX + searchWidth, searchY + 24, INPUT_BG);
		HudManager.outline(g, searchX, searchY, searchWidth, 24,
				searchField != null && searchField.isFocused() ? ACCENT : BORDER);

		if (searchField != null) {
//#if MC >= 11903
			searchField.setX(searchX + 6);
			searchField.setY(searchY + 3);
			searchField.setWidth(Math.max(60, searchWidth - 12));
//#endif
			g.editBox(searchField, mouseX, mouseY, deltaTicks);
		}

		int countRight = searchX - 10;

		if (hasBack) {
			int backWidth = 40;
			int backX = searchX - backWidth - 6;
			int backY = searchY + 2;
			int backHeight = 20;
			boolean hovered = mouseX >= backX && mouseX <= backX + backWidth
					&& mouseY >= backY && mouseY <= backY + backHeight;
			g.rect(backX, backY, backX + backWidth, backY + backHeight, hovered ? ACCENT : CHIP_BG);
			HudManager.outline(g, backX, backY, backWidth, backHeight, hovered ? ACCENT : CHIP_BORDER);
			g.centered("Back", backX + backWidth / 2, backY + 6, hovered ? DARK_TEXT : TEXT);
			hits.add(new Hit(backX, backY, backX + backWidth, backY + backHeight, () -> {
				openGroup = null;
				scroll = 0.0D;
			}));
			countRight = backX - 8;
		}

		int titleRight = contentX + font.width(shownTitle) + 12;

		contentLeft = contentX;
		contentRight = contentRightEdge - 8;
		contentTop = panelY + 44;
		contentBottom = panelY + panelHeight - 26;

		if (!query.isEmpty()) {
			List<Module> visible = matchingModules(query);
			renderModuleList(g, config, visible, titleRight, countRight, mouseX, mouseY);
		} else if (page == Page.HOME) {
			renderHome(g, config, contentX, contentRightEdge, contentTop, contentBottom, mouseX, mouseY);
		} else if (page == Page.MODS && openGroup == null) {
			renderModsPage(g, contentX, contentRightEdge, contentWidth, titleRight, countRight, mouseX, mouseY);
		} else if (page == Page.MODS) {
			renderModuleList(g, config, modulesIn(openGroup), titleRight, countRight, mouseX, mouseY);
		} else if (page == Page.HUD) {
			renderModuleList(g, config, modulesIn(Group.HUD), titleRight, countRight, mouseX, mouseY);
		} else if (page == Page.KEYBINDS) {
			renderKeybindsPage(g, contentX, contentRightEdge, titleRight, countRight, mouseX, mouseY);
		} else {
			renderProfilesPage(g, config, contentX, contentRightEdge, titleRight, countRight, mouseX, mouseY);
		}

		// Footer.
		String footer = contentWidth >= 300
				? "\u00a77Right Shift or Esc closes   \u00a78|   \u00a77Ctrl+F searches   \u00a78|   \u00a77K cycles the FPS preset"
				: "\u00a77Esc closes   \u00a78|   \u00a77Ctrl+F search";
		g.text(trim(footer, contentWidth), contentX, panelY + panelHeight - 17, MUTED);
	}

	private int moduleHeight(Module module) {
		return module.presets ? 86 : 52;
	}

	private void renderModuleList(Gfx g, NoirConfig config, List<Module> visible,
			int titleRight, int countRight, int mouseX, int mouseY) {
		int viewHeight = Math.max(1, contentBottom - contentTop);
		int gap = 8;
		int totalHeight = 0;

		for (Module module : visible) {
			totalHeight += moduleHeight(module) + gap;
		}

		int contentHeight = Math.max(0, totalHeight - (visible.isEmpty() ? 0 : gap));
		int maxScroll = Math.max(0, contentHeight - viewHeight);
		scroll = Math.max(0.0D, Math.min(scroll, maxScroll));

		String count = visible.size() + (visible.size() == 1 ? " setting" : " settings");
		drawCount(g, count, titleRight, countRight);

		if (visible.isEmpty()) {
			g.centered("No settings match your search.", (contentLeft + contentRight) / 2, contentTop + 24, MUTED);
			return;
		}

		g.scissorOn(contentLeft, contentTop, contentRight, contentBottom);
		int y = contentTop + 2 - (int) scroll;

		for (Module module : visible) {
			int rowHeight = moduleHeight(module);

			if (y + rowHeight >= contentTop - 4 && y <= contentBottom + 4) {
				renderModule(g, config, module, contentLeft, contentRight, y, rowHeight, mouseX, mouseY);
			}

			y += rowHeight + gap;
		}

		g.scissorOff();
		drawScrollbar(g, contentHeight, maxScroll, viewHeight);
	}

	private void drawCount(Gfx g, String count, int titleRight, int countRight) {
		int textWidth = font.width(count);

		if (countRight - textWidth - 8 > titleRight) {
			g.text(count, countRight - textWidth, contentTop - 22, MUTED);
		}
	}

	private void drawScrollbar(Gfx g, int contentHeight, int maxScroll, int viewHeight) {
		if (maxScroll <= 0) {
			return;
		}

		int panelX = panelBounds()[0];
		int panelWidth = panelBounds()[2];
		int barX = panelX + panelWidth - 12;
		g.rect(barX, contentTop, barX + 4, contentBottom, TRACK);
		int thumbHeight = Math.max(24, (int) ((long) viewHeight * viewHeight / Math.max(1, contentHeight)));
		int thumbY = contentTop + (int) ((long) (viewHeight - thumbHeight) * scroll / maxScroll);
		g.rect(barX, thumbY, barX + 4, thumbY + thumbHeight, ACCENT);
	}

	// ------------------------------------------------------------------
	// Home page
	// ------------------------------------------------------------------

	private void renderHome(Gfx g, NoirConfig config, int contentX, int contentRight, int top, int bottom,
			int mouseX, int mouseY) {
		int width = contentRight - contentX;
		int height = bottom - top;
		boolean small = height < 190;
		int y = top + 2;

		// Hero card with our logo.
		int heroHeight = small ? 64 : 88;
		g.rect(contentX, y, contentRight, y + heroHeight, CARD_BG);
		HudManager.outline(g, contentX, y, width, heroHeight, BORDER);
		g.rect(contentX, y, contentX + 3, y + heroHeight, ACCENT);
		drawLogoMark(g, contentX + 14, y + (heroHeight - 34) / 2, 34, ACCENT, DARK_TEXT);
		int heroTextX = contentX + 58;
		int heroTextWidth = Math.max(40, contentRight - heroTextX - 10);
		int brandWidth = font.width("\u00a7d\u00a7lNOIR ");
		g.text("\u00a7d\u00a7lNOIR \u00a7f\u00a7l" + trim("CLIENT", Math.max(24, heroTextWidth - brandWidth)),
				heroTextX, y + 15, TEXT);
		g.text(trim("v" + modVersion() + "  Fabric  /  Right Shift menu", heroTextWidth),
				heroTextX, y + 28, MUTED);

		if (!small) {
			g.text(trim("Everything in one menu: mod settings, HUD editor, profiles, and search.",
					heroTextWidth), heroTextX, y + 50, MUTED);
			g.text(trim("Search every setting with Ctrl+F. Right Shift or Esc closes the menu.",
					heroTextWidth), heroTextX, y + 64, MUTED);
		}

		y += heroHeight + 10;

		// Quick actions.
		if (y + 24 <= bottom) {
			int gap = 8;
			int buttonWidth = (width - gap) / 2;
			boolean hudHover = mouseX >= contentX && mouseX <= contentX + buttonWidth
					&& mouseY >= y && mouseY <= y + 24;
			g.rect(contentX, y, contentX + buttonWidth, y + 24, hudHover ? ACCENT_HOVER : ACCENT);
			g.centered("Open HUD editor", contentX + buttonWidth / 2, y + 8, DARK_TEXT);
			addHit(contentX, y, contentX + buttonWidth, y + 24, this::openHudEditor);

			int rightX = contentX + buttonWidth + gap;
			boolean presetHover = mouseX >= rightX && mouseX <= rightX + buttonWidth
					&& mouseY >= y && mouseY <= y + 24;
			g.rect(rightX, y, rightX + buttonWidth, y + 24, presetHover ? 0xFF2A2A44 : CHIP_BG);
			HudManager.outline(g, rightX, y, buttonWidth, 24, presetHover ? ACCENT_HOVER : CHIP_BORDER);
			g.centered("Next FPS preset", rightX + buttonWidth / 2, y + 8, presetHover ? TEXT : ACCENT_HOVER);
			addHit(rightX, y, rightX + buttonWidth, y + 24, this::cyclePreset);

			y += 24 + 10;
		}

		// Status tiles.
		if (y + 44 <= bottom) {
			int gap = 8;
			int tileWidth = (width - gap * 2) / 3;
			FpsPresets presets = NoirClient.presets();
			FpsPresets.Preset preset = presets == null ? FpsPresets.Preset.BALANCED : presets.current();
			String profile = config.profile == null || config.profile.trim().isEmpty()
					? PROFILE_DEFAULT : config.profile;

			drawTile(g, contentX, y, tileWidth, 44, "MODULES",
					enabledTotal() + " / " + toggleTotal() + " on", mouseX, mouseY, () -> {
						page = Page.MODS;
						openGroup = null;
						scroll = 0.0D;
					});
			int secondX = contentX + tileWidth + gap;
			drawTile(g, secondX, y, tileWidth, 44, "FPS PRESET", preset.label(), mouseX, mouseY,
					this::cyclePreset);
			int thirdX = secondX + tileWidth + gap;
			drawTile(g, thirdX, y, tileWidth, 44, "PROFILE", profile, mouseX, mouseY, () -> {
				page = Page.PROFILES;
				openGroup = null;
				scroll = 0.0D;
			});

			y += 44 + 10;
		}

		// Quick links to the mod pages.
		for (Group group : Group.values()) {
			if (y + 26 > bottom) {
				break;
			}

			boolean hovered = mouseX >= contentX && mouseX <= contentRight && mouseY >= y && mouseY <= y + 26;
			g.rect(contentX, y, contentRight, y + 26, hovered ? CARD_HOVER : 0xFF13131F);
			HudManager.outline(g, contentX, y, width, 26, hovered ? CHIP_BORDER : BORDER);
			g.rect(contentX + 6, y + 5, contentX + 22, y + 21, hovered ? ACCENT : CHIP_BG);
			g.centered(group.glyph, contentX + 14, y + 9, hovered ? DARK_TEXT : MUTED);
			g.text("\u00a7l" + group.label, contentX + 30, y + 6, TEXT);
			int count = toggleCount(group);
			String status = width >= 240 ? enabledCount(group) + " / " + count + " on"
					: enabledCount(group) + "/" + count;
			int statusX = contentRight - 10 - font.width(status);

			if (width >= 250) {
				int summaryX = contentX + 30 + font.width("\u00a7l" + group.label) + 10;
				int summarySpace = statusX - 10 - summaryX;

				if (summarySpace >= 40) {
					g.text(trim(group.summary, summarySpace), summaryX, y + 6, MUTED);
				}
			}

			g.text(status, statusX, y + 9, MUTED);

			final Group target = group;
			addHit(contentX, y, contentRight, y + 26, () -> {
				page = Page.MODS;
				openGroup = target;
				scroll = 0.0D;
			});
			y += 30;
		}
	}

	private void drawTile(Gfx g, int x, int y, int width, int height, String label, String value,
			int mouseX, int mouseY, Runnable action) {
		boolean hovered = mouseX >= x && mouseX <= x + width && mouseY >= y && mouseY <= y + height;
		g.rect(x, y, x + width, y + height, hovered ? CARD_HOVER : CARD_BG);
		HudManager.outline(g, x, y, width, height, hovered ? CHIP_BORDER : BORDER);
		g.text("\u00a78" + trim(label, width - 14), x + 8, y + 8, MUTED);
		g.text("\u00a7l" + trim(value, width - 14), x + 8, y + 22, hovered ? ACCENT_HOVER : TEXT);
		addHit(x, y, x + width, y + height, action);
	}

	private void cyclePreset() {
		NoirConfig config = NoirClient.config();
		FpsPresets presets = NoirClient.presets();

		if (config == null || presets == null) {
			return;
		}

		FpsPresets.Preset next = presets.current().next();
		NoirClient.selectPreset(next);
		config.preset = next.key();
		config.profile = PROFILE_CUSTOM;
		saveConfig();
	}

	// ------------------------------------------------------------------
	// Mods page
	// ------------------------------------------------------------------

	private void renderModsPage(Gfx g, int contentX, int contentRight, int width, int titleRight,
			int countRight, int mouseX, int mouseY) {
		int gap = 8;
		int columns = width >= 420 ? 2 : 1;
		int cardWidth = (width - gap * (columns - 1)) / columns;
		int cardHeight = 64;
		Group[] groups = Group.values();
		int rows = (groups.length + columns - 1) / columns;
		int contentHeight = rows * (cardHeight + gap) - gap;
		int viewHeight = Math.max(1, contentBottom - contentTop);
		int maxScroll = Math.max(0, contentHeight - viewHeight);
		scroll = Math.max(0.0D, Math.min(scroll, maxScroll));

		drawCount(g, groups.length + " mod cards", titleRight, countRight);
		g.scissorOn(contentLeft, contentTop, contentRight, contentBottom);

		for (int index = 0; index < groups.length; index++) {
			Group group = groups[index];
			int column = index % columns;
			int row = index / columns;
			int x = contentX + column * (cardWidth + gap);
			int y = contentTop + 2 + row * (cardHeight + gap) - (int) scroll;

			if (y + cardHeight < contentTop - 4 || y > contentBottom + 4) {
				continue;
			}

			boolean hovered = mouseX >= x && mouseX <= x + cardWidth && mouseY >= y && mouseY <= y + cardHeight;
			g.rect(x, y, x + cardWidth, y + cardHeight, hovered ? CARD_HOVER : CARD_BG);
			HudManager.outline(g, x, y, cardWidth, cardHeight, hovered ? ACCENT_HOVER : BORDER);
			g.rect(x + 12, y + (cardHeight - 30) / 2, x + 42, y + (cardHeight - 30) / 2 + 30,
					hovered ? ACCENT : 0xFF2A2340);
			g.centered(group.glyph, x + 27, y + (cardHeight - 30) / 2 + 11, hovered ? DARK_TEXT : ACCENT);

			int textX = x + 52;
			int textWidth = Math.max(30, cardWidth - 68 - 46);
			int enabled = enabledCount(group);
			int total = toggleCount(group);
			g.text("\u00a7l" + group.label, textX, y + 12, TEXT);
			g.text("\u00a77" + trim(group.summary, textWidth), textX, y + 25, MUTED);
			if (cardWidth >= 190) {
				g.text("\u00a78" + enabled + " / " + total + " on", textX, y + 42, MUTED);
			}

			String open = "Open";
			int openWidth = font.width(open) + 14;
			int openX = x + cardWidth - openWidth - 10;
			int openY = y + (cardHeight - 20) / 2;
			boolean openHover = mouseX >= openX && mouseX <= openX + openWidth
					&& mouseY >= openY && mouseY <= openY + 20 && hovered;
			g.rect(openX, openY, openX + openWidth, openY + 20, openHover ? ACCENT : CHIP_BG);
			HudManager.outline(g, openX, openY, openWidth, 20, openHover ? ACCENT : CHIP_BORDER);
			g.centered(open, openX + openWidth / 2, openY + 6, openHover ? DARK_TEXT : ACCENT_HOVER);

			final Group target = group;
			addHit(x, y, x + cardWidth, y + cardHeight, () -> {
				openGroup = target;
				scroll = 0.0D;
			});
		}

		g.scissorOff();
		drawScrollbar(g, contentHeight, maxScroll, viewHeight);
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
			g.rect(chipX, chipY, chipX + chipWidth, chipY + 14, CHIP_BG);
			HudManager.outline(g, chipX, chipY, chipWidth, 14, CHIP_BORDER);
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

				addHit(bx1, buttonY, bx2, buttonY + buttonHeight, () -> {
					NoirClient.selectPreset(preset);
					config.profile = PROFILE_CUSTOM;
					config.save();
				});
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
			g.rect(bx1, by1, bx2, by2, buttonHovered ? ACCENT : CHIP_BG);
			HudManager.outline(g, bx1, by1, buttonWidth, 22, buttonHovered ? ACCENT : CHIP_BORDER);
			g.centered("Open", (bx1 + bx2) / 2, by1 + 7, buttonHovered ? DARK_TEXT : ACCENT_HOVER);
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
		HudManager.outline(g, tx1, ty1, toggleWidth, toggleHeight, on ? ACCENT : CHIP_BORDER);
		int knobX = on ? tx1 + toggleWidth - 15 : tx1 + 2;
		g.rect(knobX, ty1 + 2, knobX + 13, ty1 + toggleHeight - 2, on ? 0xFF1A1020 : 0xFF9CA3AF);
		g.text(on ? "ON" : "OFF", on ? tx1 + 6 : tx1 + 19, ty1 + 5, on ? DARK_TEXT : 0xFFD1D5DB);

		final Module target = module;
		final boolean next = !on;
		addHit(x1, y, x2, y + rowHeight, () -> {
			if (target.setter != null) {
				target.setter.accept(next);
				config.profile = PROFILE_CUSTOM;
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

	// ------------------------------------------------------------------
	// Keybinds page
	// ------------------------------------------------------------------

	private void renderKeybindsPage(Gfx g, int contentX, int contentRight, int titleRight, int countRight,
			int mouseX, int mouseY) {
		final String[][] rows = {
				{ "Open menu", "Open or close this menu above the game.", "RIGHT SHIFT" },
				{ "Focus search", "Jump to the search box from anywhere in the menu.", "CTRL + F" },
				{ "Cycle FPS preset", "Switch between Balanced, Competitive, and Max FPS.", "K" },
				{ "Zoom", "Hold to zoom in while you play. Release to return.", "C" },
		};
		int gap = 6;
		int rowHeight = 44;
		int contentHeight = rows.length * (rowHeight + gap) - gap;
		int viewHeight = Math.max(1, contentBottom - contentTop);
		int maxScroll = Math.max(0, contentHeight - viewHeight);
		scroll = Math.max(0.0D, Math.min(scroll, maxScroll));

		drawCount(g, rows.length + " keys", titleRight, countRight);
		g.scissorOn(contentLeft, contentTop, contentRight, contentBottom);

		for (int index = 0; index < rows.length; index++) {
			String[] row = rows[index];
			int y = contentTop + 2 + index * (rowHeight + gap) - (int) scroll;

			if (y + rowHeight < contentTop - 4 || y > contentBottom + 4) {
				continue;
			}

			g.rect(contentX, y, contentRight, y + rowHeight, CARD_BG);
			HudManager.outline(g, contentX, y, contentRight - contentX, rowHeight, BORDER);
			g.rect(contentX, y, contentX + 2, y + rowHeight, 0xFF2E2E46);
			g.text("\u00a7l" + row[0], contentX + 14, y + 9, TEXT);
			g.text("\u00a77" + trim(row[1], Math.max(40, contentRight - contentX - 150)), contentX + 14, y + 23, MUTED);

			int chipWidth = font.width(row[2]) + 14;
			int chipX = contentRight - 12 - chipWidth;
			int chipY = y + (rowHeight - 18) / 2;
			g.rect(chipX, chipY, chipX + chipWidth, chipY + 18, CHIP_BG);
			HudManager.outline(g, chipX, chipY, chipWidth, 18, CHIP_BORDER);
			g.centered("\u00a7d" + row[2], chipX + chipWidth / 2, chipY + 5, TEXT);
		}

		g.scissorOff();
		drawScrollbar(g, contentHeight, maxScroll, viewHeight);
	}

	// ------------------------------------------------------------------
	// Profiles page
	// ------------------------------------------------------------------

	private void renderProfilesPage(Gfx g, NoirConfig config, int contentX, int contentRight, int titleRight,
			int countRight, int mouseX, int mouseY) {
		final String[][] rows = {
				{ PROFILE_DEFAULT, "Everything on, balanced FPS preset. A clean starting point.",
						"HUD on  /  cosmetics on  /  zoom on  /  sprint and sneak off" },
				{ PROFILE_COMPETITIVE, "Fast and bright for PvP. Fewer HUD lines and faster video options.",
						"FPS, keystrokes, CPS  /  fullbright  /  toggle sprint  /  no particles" },
				{ PROFILE_CINEMATIC, "A calm screen for screenshots. HUD lines off, cosmetic particles on.",
						"cosmetic line  /  particles on  /  zoom on  /  clean screen" },
		};
		int gap = 8;
		int cardHeight = 72;
		int contentHeight = rows.length * (cardHeight + gap) - gap;
		int viewHeight = Math.max(1, contentBottom - contentTop);
		int maxScroll = Math.max(0, contentHeight - viewHeight);
		scroll = Math.max(0.0D, Math.min(scroll, maxScroll));
		String active = config.profile == null || config.profile.trim().isEmpty() ? PROFILE_DEFAULT : config.profile;

		drawCount(g, rows.length + " profiles", titleRight, countRight);
		g.scissorOn(contentLeft, contentTop, contentRight, contentBottom);

		for (int index = 0; index < rows.length; index++) {
			String[] row = rows[index];
			boolean applied = row[0].equals(active);
			int y = contentTop + 2 + index * (cardHeight + gap) - (int) scroll;

			if (y + cardHeight < contentTop - 4 || y > contentBottom + 4) {
				continue;
			}

			boolean hovered = mouseX >= contentX && mouseX <= contentRight && mouseY >= y && mouseY <= y + cardHeight;
			g.rect(contentX, y, contentRight, y + cardHeight, hovered ? CARD_HOVER : CARD_BG);
			HudManager.outline(g, contentX, y, contentRight - contentX, cardHeight,
					applied ? ACCENT : (hovered ? 0xFF3A3A58 : BORDER));
			g.rect(contentX, y, contentX + 3, y + cardHeight, applied ? ACCENT : (hovered ? ACCENT_HOVER : 0xFF2E2E46));

			// Round badge with the first letter of the profile name.
			g.rect(contentX + 14, y + 16, contentX + 42, y + 44, applied ? ACCENT : 0xFF2A2340);
			g.centered(row[0].substring(0, 1), contentX + 28, y + 26, applied ? DARK_TEXT : ACCENT);

			String badge = applied ? "Applied" : "Use";
			int badgeWidth = font.width(badge) + 16;
			int badgeX = contentRight - badgeWidth - 12;
			int descWidth = Math.max(30, badgeX - 12 - (contentX + 52));
			g.text("\u00a7l" + row[0], contentX + 52, y + 11, TEXT);
			g.text(trim(row[1], descWidth), contentX + 52, y + 25, MUTED);
			g.text(trim(row[2], descWidth), contentX + 52, y + 41, MUTED);

			int badgeY = y + 12;
			g.rect(badgeX, badgeY, badgeX + badgeWidth, badgeY + 20, applied ? ACCENT : CHIP_BG);
			HudManager.outline(g, badgeX, badgeY, badgeWidth, 20, applied ? ACCENT : CHIP_BORDER);
			g.centered(badge, badgeX + badgeWidth / 2, badgeY + 6, applied ? DARK_TEXT : TEXT);

			final String name = row[0];
			addHit(contentX, y, contentRight, y + cardHeight, () -> applyProfile(name));
		}

		g.scissorOff();
		drawScrollbar(g, contentHeight, maxScroll, viewHeight);
	}

	private void applyProfile(String name) {
		NoirConfig config = NoirClient.config();

		if (config == null) {
			return;
		}

		if (PROFILE_COMPETITIVE.equals(name)) {
			config.showHud = true;
			config.showFps = true;
			config.showCoords = false;
			config.showCosmeticLine = false;
			config.showKeystrokes = true;
			config.showArmor = false;
			config.showCps = true;
			config.cosmetics = false;
			config.zoom = true;
			config.toggleSprint = true;
			config.toggleSneak = false;
			config.fullbright = true;
			config.preset = FpsPresets.Preset.COMPETITIVE.key();
			config.profile = PROFILE_COMPETITIVE;
		} else if (PROFILE_CINEMATIC.equals(name)) {
			config.showHud = true;
			config.showFps = false;
			config.showCoords = false;
			config.showCosmeticLine = true;
			config.showKeystrokes = false;
			config.showArmor = false;
			config.showCps = false;
			config.cosmetics = true;
			config.zoom = true;
			config.toggleSprint = false;
			config.toggleSneak = false;
			config.fullbright = false;
			config.preset = FpsPresets.Preset.BALANCED.key();
			config.profile = PROFILE_CINEMATIC;
		} else {
			config.showHud = true;
			config.showFps = true;
			config.showCoords = true;
			config.showCosmeticLine = true;
			config.showKeystrokes = true;
			config.showArmor = true;
			config.showCps = true;
			config.cosmetics = true;
			config.zoom = true;
			config.toggleSprint = false;
			config.toggleSneak = false;
			config.fullbright = false;
			config.preset = FpsPresets.Preset.BALANCED.key();
			config.profile = PROFILE_DEFAULT;
		}

		FpsPresets presets = NoirClient.presets();

		if (presets != null) {
			presets.apply(FpsPresets.Preset.fromKey(config.preset));
		}

		NoirClient.setFullbright(config.fullbright);
		NoirClient.setSneakToggled(false);
		saveConfig();
	}

	// ------------------------------------------------------------------
	// HUD editor
	// ------------------------------------------------------------------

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
		int compactWidth = 34 + titleWidth + 12 + 88 + 8 + 58 + 10;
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
		drawLogoMark(g, barX + 12, barY + 12, 16, ACCENT, DARK_TEXT);
		g.text("\u00a7d\u00a7lHUD EDITOR", barX + 34, barY + 16, TEXT);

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
		int hintX = barX + 34 + titleWidth + 12;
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

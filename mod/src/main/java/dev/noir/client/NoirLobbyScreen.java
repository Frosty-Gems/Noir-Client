package dev.noir.client;

//#if MC >= 260000
import net.minecraft.client.gui.GuiGraphicsExtractor;
//#elseif MC >= 12000
import net.minecraft.client.gui.GuiGraphics;
//#elseif MC >= 11600
import com.mojang.blaze3d.vertex.PoseStack;
//#endif
//#if MC >= 12109
import net.minecraft.client.input.MouseButtonEvent;
//#endif
//#if MC >= 12100
import net.minecraft.client.gui.screens.options.OptionsScreen;
//#else
import net.minecraft.client.gui.screens.OptionsScreen;
//#endif
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.multiplayer.JoinMultiplayerScreen;
import net.minecraft.client.gui.screens.worldselection.SelectWorldScreen;
//#if MC >= 11600
import com.mojang.realmsclient.RealmsMainScreen;
//#endif

import java.util.ArrayList;
import java.util.List;

/**
 * Noir lobby: our own main menu in place of the vanilla title screen. It
 * follows the OneClient flow: the lobby has the game buttons (Singleplayer,
 * Multiplayer, Realms), Settings, and Mods, and Mods opens the Noir menu on
 * its Mods page, where each mod card opens its in-game module settings. The
 * top-right buttons switch to the vanilla title screen, toggle fullscreen, or
 * quit. The code is our own and is built for every Minecraft version the mod
 * supports, including the versions OneClient has no bundles for.
 */
public final class NoirLobbyScreen extends Screen {
	private static final int TEXT = 0xFFF5F5FA;
	private static final int MUTED = 0xFF9CA3AF;
	private static final int DIM = 0xFF6B7280;
	private static final int ACCENT = 0xFFE879F9;
	private static final int ACCENT_HOVER = 0xFFF0ABFC;
	private static final int CYAN = 0xFF38D6FF;
	private static final int DARK_TEXT = 0xFF140B18;
	private static final int BUTTON_BG = 0xD9141426;
	private static final int BUTTON_HOVER = 0xFF262640;
	private static final int BUTTON_BORDER = 0xFF3A3A58;
	private static final int CHIP_BG = 0x9910101B;
	private static final int CHIP_HOVER = 0xFF2A2A44;
	private static final int CHIP_BORDER = 0xFF2A2A40;
	private static final int DANGER_BG = 0xFF7F1D1D;
	private static final int DANGER_BORDER = 0xFFEF4444;

//#if MC >= 11600
	private static final boolean SHOW_REALMS = true;
//#else
	// Minecraft 1.14 and 1.15 take a RealmsScreen parent, so the Realms button is hidden there.
	private static final boolean SHOW_REALMS = false;
//#endif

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

	private final List<Hit> hits = new ArrayList<>();

	public NoirLobbyScreen() {
		super(Compat.txt("Noir Client"));
	}

	@Override
	public boolean isPauseScreen() {
		return false;
	}

	@Override
	public boolean shouldCloseOnEsc() {
		return false;
	}

	// ------------------------------------------------------------------
	// Input
	// ------------------------------------------------------------------

	private boolean handleClick(double mouseX, double mouseY, int button) {
		if (button != Keys.MOUSE_LEFT) {
			return false;
		}

		for (int index = hits.size() - 1; index >= 0; index--) {
			Hit hit = hits.get(index);

			if (mouseX >= hit.x1 && mouseX <= hit.x2 && mouseY >= hit.y1 && mouseY <= hit.y2) {
				hit.action.run();
				return true;
			}
		}

		return false;
	}

//#if MC >= 12109
	@Override
	public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
		return handleClick(event.x(), event.y(), event.button()) || super.mouseClicked(event, doubleClick);
	}
//#else
	@Override
	public boolean mouseClicked(double mouseX, double mouseY, int button) {
		return handleClick(mouseX, mouseY, button) || super.mouseClicked(mouseX, mouseY, button);
	}
//#endif

	// ------------------------------------------------------------------
	// Rendering
	// ------------------------------------------------------------------

//#if MC >= 260400
	@Override
	public void extractRenderState(GuiGraphicsExtractor context) {
		renderLobby(new Gfx(context), context.mouseX(), context.mouseY());
	}
//#elseif MC >= 260000
	@Override
	public void extractRenderState(GuiGraphicsExtractor context, int mouseX, int mouseY, float deltaTicks) {
		renderLobby(new Gfx(context), mouseX, mouseY);
	}
//#elseif MC >= 12000
	@Override
	public void render(GuiGraphics context, int mouseX, int mouseY, float deltaTicks) {
		renderLobby(new Gfx(context), mouseX, mouseY);
	}
//#elseif MC >= 11600
	@Override
	public void render(PoseStack context, int mouseX, int mouseY, float deltaTicks) {
		renderLobby(new Gfx(context), mouseX, mouseY);
	}
//#else
	@Override
	public void render(int mouseX, int mouseY, float deltaTicks) {
		renderLobby(new Gfx(null), mouseX, mouseY);
	}
//#endif

	private void renderLobby(Gfx g, int mouseX, int mouseY) {
		hits.clear();
		drawBackdrop(g);

		boolean compact = height < 330;
		int logoSize = compact ? 38 : 56;
		int buttonHeight = compact ? 22 : 26;
		int gap = compact ? 6 : 8;
		int columnWidth = Math.max(160, Math.min(250, width - 32));
		int columnX = (width - columnWidth) / 2;

		int wordY = logoSize + (compact ? 8 : 11);
		int captionY = wordY + 10;
		int headerBottom = captionY + 13;
		int headerGap = compact ? 10 : 16;
		int fullRows = SHOW_REALMS ? 3 : 2;
		int buttonsHeight = fullRows * (buttonHeight + gap) + buttonHeight;
		int blockHeight = headerBottom + headerGap + buttonsHeight;
		int startY = Math.max(4, (height - blockHeight) / 2 - (compact ? 0 : 6));

		// Our logo mark, wordmark, and version line.
		Gfx.logoMark(g, width / 2 - logoSize / 2, startY, logoSize, ACCENT, DARK_TEXT);
		g.centered("\u00a7d\u00a7lNOIR \u00a7f\u00a7lCLIENT", width / 2, startY + wordY, TEXT);
		g.centered("\u00a77v" + Compat.modVersion() + "  \u00a78|  \u00a77" + Compat.platformLabel(),
				width / 2, startY + captionY, MUTED);

		// Main buttons.
		int y = startY + headerBottom + headerGap;
		drawButton(g, columnX, y, columnX + columnWidth, y + buttonHeight, "Singleplayer", true, mouseX, mouseY,
				() -> Compat.setScreen(minecraft, new SelectWorldScreen(this)));
		y += buttonHeight + gap;
		drawButton(g, columnX, y, columnX + columnWidth, y + buttonHeight, "Multiplayer", false, mouseX, mouseY,
				() -> Compat.setScreen(minecraft, new JoinMultiplayerScreen(this)));
		y += buttonHeight + gap;

		if (SHOW_REALMS) {
			drawButton(g, columnX, y, columnX + columnWidth, y + buttonHeight, "Realms", false, mouseX, mouseY,
					this::openRealms);
			y += buttonHeight + gap;
		}

		int half = (columnWidth - gap) / 2;
		drawButton(g, columnX, y, columnX + half, y + buttonHeight, "Settings", false, mouseX, mouseY,
				this::openOptions);
		drawButton(g, columnX + half + gap, y, columnX + columnWidth, y + buttonHeight, "Mods", false, mouseX, mouseY,
				() -> Compat.setScreen(minecraft, new NoirMenuScreen(true)));

		// Window controls in the top-right corner.
		int chipY = compact ? 6 : 10;
		int chipRight = width - 10;
		chipRight = drawChip(g, "Quit", chipRight, chipY, mouseX, mouseY, true, () -> minecraft.stop());
		chipRight = drawChip(g, "Fullscreen", chipRight, chipY, mouseX, mouseY, false, NoirClient::toggleFullscreen);
		drawChip(g, "Vanilla Menu", chipRight, chipY, mouseX, mouseY, false, NoirClient::useVanillaLobby);

		// Footer: brand at the left, Mojang notice at the right.
		if (height >= 300) {
			int footerY = height - 20;
			Gfx.logoMark(g, 10, height - 23, 13, ACCENT, DARK_TEXT);
			g.text("\u00a7d\u00a7lNOIR \u00a7f\u00a7lCLIENT  \u00a77" + Compat.platformLabel(), 28, footerY, TEXT);

			String notice = "Copyright Mojang AB. Do not distribute!";
			int noticeWidth = font.width(notice);

			if (width >= 470) {
				g.text("\u00a78" + notice, width - noticeWidth - 10, footerY, DIM);
			}
		}
	}

	private void drawButton(Gfx g, int x1, int y1, int x2, int y2, String label, boolean primary,
			int mouseX, int mouseY, Runnable action) {
		boolean hovered = mouseX >= x1 && mouseX <= x2 && mouseY >= y1 && mouseY <= y2;
		int fill;
		int border;
		int color;

		if (primary) {
			fill = hovered ? ACCENT_HOVER : ACCENT;
			border = fill;
			color = DARK_TEXT;
		} else {
			fill = hovered ? BUTTON_HOVER : BUTTON_BG;
			border = hovered ? ACCENT_HOVER : BUTTON_BORDER;
			color = TEXT;
		}

		g.rect(x1, y1, x2, y2, fill);
		HudManager.outline(g, x1, y1, x2 - x1, y2 - y1, border);
		g.centered(label, (x1 + x2) / 2, y1 + (y2 - y1 - 8) / 2, color);
		hits.add(new Hit(x1, y1, x2, y2, action));
	}

	/** Draws a small top-right chip button and returns the right edge for the next chip. */
	private int drawChip(Gfx g, String label, int rightX, int y, int mouseX, int mouseY, boolean danger,
			Runnable action) {
		int chipWidth = font.width(label) + 16;
		int x = rightX - chipWidth;
		boolean hovered = mouseX >= x && mouseX <= rightX && mouseY >= y && mouseY <= y + 18;
		int fill = hovered ? (danger ? DANGER_BG : CHIP_HOVER) : CHIP_BG;
		int border = hovered ? (danger ? DANGER_BORDER : ACCENT_HOVER) : CHIP_BORDER;
		int color = hovered ? TEXT : MUTED;
		g.rect(x, y, rightX, y + 18, fill);
		HudManager.outline(g, x, y, chipWidth, 18, border);
		g.centered(label, x + chipWidth / 2, y + 5, color);
		hits.add(new Hit(x, y, rightX, y + 18, action));
		return x - 6;
	}

	/** Night-sky backdrop in the Noir colors: a dark gradient, a soft glow, and twinkling stars. */
	private void drawBackdrop(Gfx g) {
		int bands = 28;
		int top = 0xFF05050D;
		int bottom = 0xFF1B1032;

		for (int index = 0; index < bands; index++) {
			int y1 = height * index / bands;
			int y2 = height * (index + 1) / bands;

			if (y2 > y1) {
				g.rect(0, y1, width, y2, mix(top, bottom, (float) index / (float) (bands - 1)));
			}
		}

		int glowWidth = Math.max(160, Math.min(440, width - 40));
		int glowX = (width - glowWidth) / 2;
		g.rect(glowX, height / 4, glowX + glowWidth, height * 3 / 4, 0x0FE879F9);
		g.rect(glowX + 30, height / 3, glowX + glowWidth - 30, height * 2 / 3, 0x0F38D6FF);
		drawStars(g);
	}

	private void drawStars(Gfx g) {
		if (width <= 0 || height <= 0) {
			return;
		}

		long now = System.currentTimeMillis();
		long state = 0x243F6A8885A308D3L;
		int count = Math.max(40, Math.min(120, width * height / 3000));

		for (int index = 0; index < count; index++) {
			state = state * 6364136223846793005L + 1442695040888963407L;
			int x = (int) ((state >>> 33) % width);
			state = state * 6364136223846793005L + 1442695040888963407L;
			int y = (int) ((state >>> 33) % height);
			state = state * 6364136223846793005L + 1442695040888963407L;
			int kind = (int) ((state >>> 33) % 29);
			int size = kind == 0 ? 2 : 1;
			long phase = (now / 130L + index * 41L) % 14L;
			boolean dim = phase > 10L;
			boolean bright = phase < 3L;
			int color;

			if (kind == 1) {
				color = dim ? 0x6638D6FF : CYAN;
			} else if (kind == 2) {
				color = dim ? 0x66E879F9 : ACCENT;
			} else {
				color = dim ? 0x55F5F5FA : (bright ? 0xEEF5F5FA : 0x99F5F5FA);
			}

			g.rect(x, y, x + size, y + size, color);
		}
	}

	private static int mix(int from, int to, float amount) {
		int red = (int) ((from >> 16 & 0xFF) + ((to >> 16 & 0xFF) - (from >> 16 & 0xFF)) * amount);
		int green = (int) ((from >> 8 & 0xFF) + ((to >> 8 & 0xFF) - (from >> 8 & 0xFF)) * amount);
		int blue = (int) ((from & 0xFF) + ((to & 0xFF) - (from & 0xFF)) * amount);
		return 0xFF000000 | red << 16 | green << 8 | blue;
	}

	// ------------------------------------------------------------------
	// Button actions
	// ------------------------------------------------------------------

	private void openRealms() {
//#if MC >= 11600
		Compat.setScreen(minecraft, new RealmsMainScreen(this));
//#endif
	}

	private void openOptions() {
//#if MC >= 260100 && MC < 260300
		Compat.setScreen(minecraft, new OptionsScreen(this, minecraft.options, false));
//#else
		Compat.setScreen(minecraft, new OptionsScreen(this, minecraft.options));
//#endif
	}
}

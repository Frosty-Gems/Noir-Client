package dev.noir.client;

import com.mojang.blaze3d.platform.Window;
//#if MC >= 260000
import net.minecraft.client.gui.GuiGraphicsExtractor;
//#elseif MC >= 12000
import net.minecraft.client.gui.GuiGraphics;
//#elseif MC >= 11600
import com.mojang.blaze3d.vertex.PoseStack;
//#endif
//#if MC >= 11600 && MC < 11903
import com.mojang.blaze3d.systems.RenderSystem;
//#endif
//#if MC < 11600
import org.lwjgl.opengl.GL11;
//#endif
//#if MC < 12000
import net.minecraft.client.gui.GuiComponent;
//#endif
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.EditBox;
import net.minecraft.world.item.ItemStack;

/**
 * Small drawing helper that hides the game's drawing API changes between
 * Minecraft versions: rectangles, text, scissor, item icons, and the search box.
 */
//#if MC >= 12000
final class Gfx {
//#else
final class Gfx extends GuiComponent {
//#endif
	private final Object raw;

	Gfx(Object raw) {
		this.raw = raw;
	}

	/** The game's own drawing object (PoseStack, GuiGraphics, ...). */
	Object raw() {
		return raw;
	}

	void rect(int x1, int y1, int x2, int y2, int argb) {
//#if MC >= 260000
		((GuiGraphicsExtractor) raw).fill(x1, y1, x2, y2, argb);
//#elseif MC >= 12000
		((GuiGraphics) raw).fill(x1, y1, x2, y2, argb);
//#elseif MC >= 11600
		GuiComponent.fill((PoseStack) raw, x1, y1, x2, y2, argb);
//#else
		GuiComponent.fill(x1, y1, x2, y2, argb);
//#endif
	}

	/** Draws one line of text with a drop shadow. The text is always fully opaque. */
	void text(String value, int x, int y, int color) {
		// Newer game versions skip text when the alpha bits are zero, so force alpha to 255.
		int argb = color | 0xFF000000;
		Minecraft client = Minecraft.getInstance();
//#if MC >= 260000
		((GuiGraphicsExtractor) raw).text(client.font, value, x, y, argb);
//#elseif MC >= 12000
		((GuiGraphics) raw).drawString(client.font, value, x, y, argb);
//#elseif MC >= 11600
		client.font.drawShadow((PoseStack) raw, value, x, y, argb);
//#else
		client.font.drawShadow(value, x, y, argb);
//#endif
	}

	void centered(String value, int centerX, int y, int color) {
		text(value, centerX - Minecraft.getInstance().font.width(value) / 2, y, color);
	}

	void scissorOn(int x1, int y1, int x2, int y2) {
//#if MC >= 260000
		((GuiGraphicsExtractor) raw).enableScissor(x1, y1, x2, y2);
//#elseif MC >= 12000
		((GuiGraphics) raw).enableScissor(x1, y1, x2, y2);
//#elseif MC >= 11903
		GuiComponent.enableScissor(x1, y1, x2, y2);
//#elseif MC >= 11600
		Minecraft client = Minecraft.getInstance();
		Window window = client.getWindow();
		double scale = guiScale(window);
		int screenHeight = window.getScreenHeight();
		RenderSystem.enableScissor((int) Math.floor(x1 * scale), (int) Math.floor(screenHeight - y2 * scale),
				(int) Math.ceil((x2 - x1) * scale), (int) Math.ceil((y2 - y1) * scale));
//#else
		Minecraft client = Minecraft.getInstance();
//#if MC >= 11500
		Window window = client.getWindow();
//#else
		Window window = client.window;
//#endif
		double scale = guiScale(window);
		int screenHeight = window.getScreenHeight();
		GL11.glEnable(GL11.GL_SCISSOR_TEST);
		GL11.glScissor((int) Math.floor(x1 * scale), (int) Math.floor(screenHeight - y2 * scale),
				(int) Math.ceil((x2 - x1) * scale), (int) Math.ceil((y2 - y1) * scale));
//#endif
	}

	void scissorOff() {
//#if MC >= 260000
		((GuiGraphicsExtractor) raw).disableScissor();
//#elseif MC >= 12000
		((GuiGraphics) raw).disableScissor();
//#elseif MC >= 11903
		GuiComponent.disableScissor();
//#elseif MC >= 11600
		RenderSystem.disableScissor();
//#else
		GL11.glDisable(GL11.GL_SCISSOR_TEST);
//#endif
	}

	//#if MC < 11903
	private static double guiScale(Window window) {
		return (double) window.getScreenWidth() / (double) Math.max(1, window.getGuiScaledWidth());
	}
	//#endif

	/** Draws an item icon with its count and durability bar. */
	void item(ItemStack stack, int x, int y) {
//#if MC >= 260000
		GuiGraphicsExtractor extractor = (GuiGraphicsExtractor) raw;
		extractor.item(stack, x, y);
		extractor.itemDecorations(Minecraft.getInstance().font, stack, x, y);
//#elseif MC >= 12000
		GuiGraphics graphics = (GuiGraphics) raw;
		graphics.renderItem(stack, x, y);
		graphics.renderItemDecorations(Minecraft.getInstance().font, stack, x, y);
//#elseif MC >= 11903
		Minecraft.getInstance().getItemRenderer().renderAndDecorateItem((PoseStack) raw, stack, x, y);
//#else
		Minecraft.getInstance().getItemRenderer().renderAndDecorateItem(stack, x, y);
//#endif
	}

	/** Draws the search box. */
	void editBox(EditBox box, int mouseX, int mouseY, float deltaTicks) {
//#if MC >= 260400
		box.extractRenderState((GuiGraphicsExtractor) raw);
//#elseif MC >= 260000
		box.extractRenderState((GuiGraphicsExtractor) raw, mouseX, mouseY, deltaTicks);
//#elseif MC >= 12000
		box.render((GuiGraphics) raw, mouseX, mouseY, deltaTicks);
//#elseif MC >= 11600
		box.render((PoseStack) raw, mouseX, mouseY, deltaTicks);
//#else
		box.render(mouseX, mouseY, deltaTicks);
//#endif
	}
}

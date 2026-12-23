package dev.noir.client;

import com.mojang.blaze3d.platform.Window;
import net.fabricmc.loader.api.FabricLoader;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;
//#if MC < 11900
import net.minecraft.network.chat.TextComponent;
//#endif

/** Small helpers for game classes that were renamed between versions. */
final class Compat {
	private Compat() {
	}

	/** Plain text component. The class for it changed name in Minecraft 1.19. */
	static Component txt(String value) {
//#if MC >= 11900
		return Component.literal(value);
//#else
		return new TextComponent(value);
//#endif
	}

	/** The screen that is open now, or null when the player sees the game. */
	static Screen screen(Minecraft client) {
//#if MC >= 260200
		return client.gui.screen();
//#else
		return client.screen;
//#endif
	}

	/** The game window. */
	static Window window(Minecraft client) {
//#if MC >= 11500
		return client.getWindow();
//#else
		return client.window;
//#endif
	}

	/** Opens a screen, or closes the current screen when the value is null. */
	static void setScreen(Minecraft client, Screen screen) {
//#if MC >= 260200
		client.gui.setScreen(screen);
//#else
		client.setScreen(screen);
//#endif
	}

	/** Version of the Noir mod, for menus. */
	static String modVersion() {
		try {
			return FabricLoader.getInstance().getModContainer("noir-client")
					.map(container -> container.getMetadata().getVersion().getFriendlyString())
					.orElse("dev");
		} catch (Throwable ignored) {
			return "dev";
		}
	}

	/** Loader and Minecraft version for the lobby footer, for example "Fabric 1.21.11". */
	static String platformLabel() {
		try {
			String version = FabricLoader.getInstance().getModContainer("minecraft")
					.map(container -> container.getMetadata().getVersion().getFriendlyString())
					.orElse("");
			return version.isEmpty() ? "Fabric" : "Fabric " + version;
		} catch (Throwable ignored) {
			return "Fabric";
		}
	}
}

package dev.noir.client;

import com.mojang.blaze3d.platform.InputConstants;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.loader.api.FabricLoader;
//#if MC >= 260000
import net.fabricmc.fabric.api.client.keymapping.v1.KeyMappingHelper;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElementRegistry;
//#else
import net.fabricmc.fabric.api.client.keybinding.v1.KeyBindingHelper;
//#if MC >= 11500
import net.fabricmc.fabric.api.client.rendering.v1.HudRenderCallback;
//#endif
//#endif
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;

/**
 * Client entry point: key bindings, HUD, FPS presets, fullbright, zoom,
 * toggle sprint/sneak, cosmetics, and the Right Shift menu.
 */
public final class NoirClient implements ClientModInitializer {
	private static final String HUD_PREFIX = "\u00a7d\u00a7lNOIR \u00a77| ";

	private static KeyMapping openMenuKey;
	private static KeyMapping cyclePresetKey;
	private static KeyMapping zoomKey;
	private static FpsPresets presets;
	private static NoirConfig config;
	private static boolean appliedStartupPreset;
	private static int ticks;
	private static boolean zooming;
	private static boolean ownZoom;
	private static int savedFov;
	private static boolean sneakToggled;

	@Override
	public void onInitializeClient() {
		config = NoirConfig.load();
		presets = new FpsPresets(Minecraft.getInstance());
		// Zoomify (from the OneClient bundles) uses the C key and changes the FOV
		// itself, so the Noir zoom stays off when Zoomify is installed.
		ownZoom = !FabricLoader.getInstance().isModLoaded("zoomify");

//#if MC >= 260000
		KeyMapping.Category category = KeyMapping.Category.register(
				net.minecraft.resources.Identifier.fromNamespaceAndPath("noir-client", "main"));
		openMenuKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.noir.open_menu", Keys.MENU, category));
		cyclePresetKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.noir.cycle_preset", Keys.PRESET, category));
		zoomKey = KeyMappingHelper.registerKeyMapping(new KeyMapping(
				"key.noir.zoom", Keys.ZOOM, category));
//#elseif MC >= 12109
		KeyMapping.Category category = KeyMapping.Category.register(
//#if MC >= 12111
				net.minecraft.resources.Identifier.fromNamespaceAndPath("noir-client", "main"));
//#else
				net.minecraft.resources.ResourceLocation.fromNamespaceAndPath("noir-client", "main"));
//#endif
		openMenuKey = KeyBindingHelper.registerKeyBinding(new KeyMapping(
				"key.noir.open_menu", InputConstants.Type.KEYSYM, Keys.MENU, category));
		cyclePresetKey = KeyBindingHelper.registerKeyBinding(new KeyMapping(
				"key.noir.cycle_preset", InputConstants.Type.KEYSYM, Keys.PRESET, category));
		zoomKey = KeyBindingHelper.registerKeyBinding(new KeyMapping(
				"key.noir.zoom", InputConstants.Type.KEYSYM, Keys.ZOOM, category));
//#else
		openMenuKey = KeyBindingHelper.registerKeyBinding(new KeyMapping(
				"key.noir.open_menu", InputConstants.Type.KEYSYM, Keys.MENU, "category.noir"));
		cyclePresetKey = KeyBindingHelper.registerKeyBinding(new KeyMapping(
				"key.noir.cycle_preset", InputConstants.Type.KEYSYM, Keys.PRESET, "category.noir"));
		zoomKey = KeyBindingHelper.registerKeyBinding(new KeyMapping(
				"key.noir.zoom", InputConstants.Type.KEYSYM, Keys.ZOOM, "category.noir"));
//#endif

		ClientTickEvents.END_CLIENT_TICK.register(client -> {
			// onInitializeClient can run before options are loaded, so apply once on the first tick.
			if (!appliedStartupPreset && client.options != null) {
				appliedStartupPreset = true;
				presets.apply(FpsPresets.Preset.fromKey(config.preset));
			}

			// The Noir lobby takes the place of the vanilla title screen on every version.
			if (config.lobby && Compat.screen(client) instanceof TitleScreen) {
				Compat.setScreen(client, new NoirLobbyScreen());
			}

			while (openMenuKey.consumeClick()) {
				Screen current = Compat.screen(client);
				// OneConfig (from the OneClient bundles) opens its own menu on the same
				// key press before this tick runs. Show the Noir menu on that key instead;
				// OneConfig stays open with the /oneconfig command.
				if (current == null || isOneConfigScreen(current)) {
					Compat.setScreen(client, new NoirMenuScreen());
				}
			}

			while (cyclePresetKey.consumeClick()) {
				if (client.options == null || Compat.screen(client) != null) {
					continue;
				}

				FpsPresets.Preset preset = presets.cycle();
				config.preset = preset.key();
				config.save();

				if (client.player != null) {
					net.minecraft.network.chat.Component message = Compat.txt(HUD_PREFIX + "\u00a7fFPS preset: \u00a7d"
							+ preset.label() + " \u00a77(view distance "
							+ viewDistance(client) + ", max "
							+ maxFps(client) + " FPS)");
//#if MC >= 260000
					client.player.sendSystemMessage(message);
//#else
					client.player.displayClientMessage(message, false);
//#endif
				}
			}

			if (client.options != null) {
//#if MC >= 11900
				if (config.fullbright && client.options.gamma().get() < 1.0D) {
					client.options.gamma().set(1.0D);
				}
//#else
				if (config.fullbright && client.options.gamma < 1.0D) {
					client.options.gamma = 1.0D;
				}
//#endif

				zoom(client);
				toggleSneakTick(client);
				toggleSprintTick(client);
			}

			ticks++;

			// Check the cosmetics file about once a second so re-equipping needs no restart.
			if (ticks % 20 == 0) {
				CosmeticState.reloadIfChanged(client);
			}

			if (config.cosmetics && client.player != null && client.level != null) {
				CosmeticEffects.tick(client, ticks);
			}
		});

//#if MC >= 260400
		HudElementRegistry.addLast(net.minecraft.resources.Identifier.fromNamespaceAndPath("noir-client", "hud"),
				context -> renderHud(context));
//#elseif MC >= 260000
		HudElementRegistry.addLast(net.minecraft.resources.Identifier.fromNamespaceAndPath("noir-client", "hud"),
				(context, tickCounter) -> renderHud(context));
//#elseif MC >= 11600
		HudRenderCallback.EVENT.register((context, tickCounter) -> renderHud(context));
//#elseif MC >= 11500
		HudRenderCallback.EVENT.register(tickCounter -> renderHud(null));
//#endif
	}

	/** Entry point for the 1.14 HUD mixin, which has no drawing context to pass. */
	public static void renderHudLegacy() {
		renderHud(null);
	}

	/** Draws the HUD over the game view. The context object is the game's drawing API for this version. */
	private static void renderHud(Object context) {
		Minecraft client = Minecraft.getInstance();
		FpsMeter.frame();

		if (client.options == null || client.player == null || config == null) {
			return;
		}

		Screen screen = Compat.screen(client);

		if (screen instanceof NoirMenuScreen && ((NoirMenuScreen) screen).isEditingHud()) {
			return;
		}

		HudManager.render(context, client, false, 0, 0);
	}

	private static int viewDistance(Minecraft client) {
//#if MC >= 11900
		return client.options.renderDistance().get();
//#else
		return client.options.renderDistance;
//#endif
	}

	private static int maxFps(Minecraft client) {
//#if MC >= 11900
		return client.options.framerateLimit().get();
//#else
		return client.options.framerateLimit;
//#endif
	}

	private static int getFov(Minecraft client) {
//#if MC >= 11900
		return client.options.fov().get();
//#else
		return (int) Math.round(client.options.fov);
//#endif
	}

	private static void setFov(Minecraft client, int value) {
//#if MC >= 11900
		client.options.fov().set(value);
//#else
		client.options.fov = value;
//#endif
	}

	/** True for the OneConfig menu and HUD editor screens, which share our menu key. */
	private static boolean isOneConfigScreen(Screen screen) {
		return screen.getClass().getName().startsWith("org.polyfrost.oneconfig.");
	}

	private static void zoom(Minecraft client) {
		boolean active = ownZoom && config.zoom && zoomKey.isDown() && Compat.screen(client) == null && client.player != null;

		if (active) {
			if (!zooming) {
				savedFov = getFov(client);
				zooming = true;
			}

			setFov(client, 30);
		} else if (zooming) {
			setFov(client, savedFov);
			zooming = false;
		}
	}

	private static void toggleSneakTick(Minecraft client) {
		if (!config.toggleSneak || Compat.screen(client) != null || client.player == null) {
			sneakToggled = false;
			return;
		}

//#if MC >= 11500
		while (client.options.keyShift.consumeClick()) {
//#else
		while (client.options.keySneak.consumeClick()) {
//#endif
			sneakToggled = !sneakToggled;
		}
	}

	private static void toggleSprintTick(Minecraft client) {
		if (!config.toggleSprint || Compat.screen(client) != null || client.player == null) {
			return;
		}

		if (client.options.keyUp.isDown()
//#if MC >= 11500
				&& !client.player.isCrouching()
//#else
				&& !client.player.isSneaking()
//#endif
				&& !client.player.isSprinting()
				&& client.player.getFoodData().getFoodLevel() > 6) {
			client.player.setSprinting(true);
		}
	}

	/** Keeps the sneak key held down while toggle sneak is on. Used by the key binding mixin. */
	public static boolean shouldForceSneak(KeyMapping binding) {
		Minecraft client = Minecraft.getInstance();

		if (sneakToggled && config != null && config.toggleSneak
				&& client != null && client.options != null && Compat.screen(client) == null) {
//#if MC >= 11500
			return binding == client.options.keyShift;
//#else
			return binding == client.options.keySneak;
//#endif
		}

		return false;
	}

	static void setSneakToggled(boolean value) {
		sneakToggled = value;
	}

	static NoirConfig config() {
		return config;
	}

	static FpsPresets presets() {
		return presets;
	}

	/** Switches back to the vanilla title screen and turns the Noir lobby off. */
	static void useVanillaLobby() {
		if (config != null) {
			config.lobby = false;
			config.save();
		}

		Minecraft client = Minecraft.getInstance();

		if (client != null) {
			Compat.setScreen(client, new TitleScreen());
		}
	}

	static void toggleFullscreen() {
		Minecraft client = Minecraft.getInstance();

		if (client == null || client.options == null) {
			return;
		}

//#if MC >= 260300
		client.options.fullscreen().set(!client.options.fullscreen().get());
		client.options.save();
//#else
		Compat.window(client).toggleFullScreen();
//#endif
	}

	/** Clear the open-menu key press so the screen can close without opening again. */
	static void consumeOpenKey() {
		if (openMenuKey != null) {
//#if MC >= 11500
			openMenuKey.setDown(false);
//#else
			openMenuKey.consumeClick();
//#endif
		}
	}

	static void selectPreset(FpsPresets.Preset preset) {
		if (presets != null) {
			presets.apply(preset);
		}

		if (config != null) {
			config.preset = preset.key();
			config.save();
		}
	}

	/** Fullbright raises the brightness option to its maximum. Off restores the default. */
	static void setFullbright(boolean enabled) {
		Minecraft client = Minecraft.getInstance();

		if (client.options == null) {
			return;
		}

//#if MC >= 11900
		client.options.gamma().set(enabled ? 1.0D : 0.5D);
//#else
		client.options.gamma = enabled ? 1.0D : 0.5D;
//#endif
		client.options.save();
	}
}

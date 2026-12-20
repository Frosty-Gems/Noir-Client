package dev.noir.client;

import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.keybinding.v1.KeyBindingHelper;
import net.fabricmc.fabric.api.client.rendering.v1.HudRenderCallback;
import net.minecraft.client.MinecraftClient;
import net.minecraft.client.option.KeyBinding;
import net.minecraft.client.util.InputUtil;
import net.minecraft.text.Text;
import org.lwjgl.glfw.GLFW;

import java.util.Locale;

public final class NoirClient implements ClientModInitializer {
	private static final String HUD_PREFIX = "\u00a7d\u00a7lNOIR \u00a77| ";

	private static KeyBinding openMenuKey;
	private static KeyBinding cyclePresetKey;
	private static KeyBinding zoomKey;
	private static FpsPresets presets;
	private static NoirConfig config;
	private static boolean appliedStartupPreset;
	private static int ticks;
	private static boolean zooming;
	private static int savedFov;

	@Override
	public void onInitializeClient() {
		config = NoirConfig.load();
		presets = new FpsPresets(MinecraftClient.getInstance());

		openMenuKey = KeyBindingHelper.registerKeyBinding(new KeyBinding(
				"key.noir.open_menu",
				InputUtil.Type.KEYSYM,
				GLFW.GLFW_KEY_RIGHT_SHIFT,
				"category.noir"
		));

		cyclePresetKey = KeyBindingHelper.registerKeyBinding(new KeyBinding(
				"key.noir.cycle_preset",
				InputUtil.Type.KEYSYM,
				GLFW.GLFW_KEY_K,
				"category.noir"
		));

		zoomKey = KeyBindingHelper.registerKeyBinding(new KeyBinding(
				"key.noir.zoom",
				InputUtil.Type.KEYSYM,
				GLFW.GLFW_KEY_C,
				"category.noir"
		));

		ClientTickEvents.END_CLIENT_TICK.register(client -> {
			// onInitializeClient can run before options are loaded, so apply once on the first tick.
			if (!appliedStartupPreset && client.options != null) {
				appliedStartupPreset = true;
				presets.apply(FpsPresets.Preset.fromKey(config.preset));
			}

			while (openMenuKey.wasPressed()) {
				if (client.currentScreen == null) {
					client.setScreen(new NoirMenuScreen());
				}
			}

			while (cyclePresetKey.wasPressed()) {
				if (client.options == null) {
					continue;
				}

				FpsPresets.Preset preset = presets.cycle();
				config.preset = preset.key();
				config.save();

				if (client.player != null) {
					client.player.sendMessage(Text.literal(HUD_PREFIX + "\u00a7fFPS preset: \u00a7d"
							+ preset.label() + " \u00a77(view distance "
							+ client.options.getViewDistance().getValue() + ", max "
							+ client.options.getMaxFps().getValue() + " FPS)"), false);
				}
			}

			if (client.options != null) {
				if (config.fullbright && client.options.getGamma().getValue() < 1.0D) {
					client.options.getGamma().setValue(1.0D);
				}

				zoom(client);
			}

			ticks++;

			// Check the cosmetics file about once a second so re-equipping needs no restart.
			if (ticks % 20 == 0) {
				CosmeticState.reloadIfChanged(client);
			}

			if (config.cosmetics && client.player != null && client.world != null) {
				CosmeticEffects.tick(client, ticks);
			}
		});

		HudRenderCallback.EVENT.register((context, tickCounter) -> {
			MinecraftClient client = MinecraftClient.getInstance();

			if (client.options == null || client.player == null || !config.showHud) {
				return;
			}

			String preset = presets.current().label();
			String lineOne = HUD_PREFIX + "\u00a7f" + preset + " \u00a78| \u00a7f"
					+ client.getCurrentFps() + " FPS";
			int y = 6;

			context.drawTextWithShadow(client.textRenderer, lineOne, 6, y, 0xFFFFFF);
			y += 12;

			if (config.showCosmeticLine) {
				String equipped = CosmeticState.equippedName();
				String lineTwo = equipped == null
						? "\u00a77No cosmetic equipped"
						: "\u00a77Cosmetic \u00a78> \u00a7f" + equipped;

				context.drawTextWithShadow(client.textRenderer, lineTwo, 6, y, 0xFFFFFF);
				y += 12;
			}

			if (config.showCoords) {
				String coords = String.format(Locale.ROOT, "\u00a77XYZ \u00a7f%.1f \u00a78/ \u00a7f%.1f \u00a78/ \u00a7f%.1f",
						client.player.getX(), client.player.getY(), client.player.getZ());

				context.drawTextWithShadow(client.textRenderer, coords, 6, y, 0xFFFFFF);
			}
		});
	}

	private static void zoom(MinecraftClient client) {
		boolean active = config.zoom && zoomKey.isPressed() && client.currentScreen == null && client.player != null;

		if (active) {
			if (!zooming) {
				savedFov = client.options.getFov().getValue();
				zooming = true;
			}

			client.options.getFov().setValue(30);
		} else if (zooming) {
			client.options.getFov().setValue(savedFov);
			zooming = false;
		}
	}

	static NoirConfig config() {
		return config;
	}

	static FpsPresets presets() {
		return presets;
	}

	/** Clear the open-menu key press so the screen can close without opening again. */
	static void consumeOpenKey() {
		if (openMenuKey != null) {
			openMenuKey.setPressed(false);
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
		MinecraftClient client = MinecraftClient.getInstance();

		if (client.options == null) {
			return;
		}

		client.options.getGamma().setValue(enabled ? 1.0D : 0.5D);
		client.options.write();
	}
}

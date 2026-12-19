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

public final class NoirClient implements ClientModInitializer {
	private static final String HUD_PREFIX = "\u00a7d\u00a7lNOIR \u00a77| ";

	private static KeyBinding cyclePresetKey;
	private static FpsPresets presets;
	private static boolean appliedStartupPreset;
	private static int ticks;

	@Override
	public void onInitializeClient() {
		presets = new FpsPresets(MinecraftClient.getInstance());

		cyclePresetKey = KeyBindingHelper.registerKeyBinding(new KeyBinding(
				"key.noir.cycle_preset",
				InputUtil.Type.KEYSYM,
				GLFW.GLFW_KEY_K,
				"category.noir"
		));

		ClientTickEvents.END_CLIENT_TICK.register(client -> {
			// onInitializeClient can run before options are loaded, so apply once on the first tick.
			if (!appliedStartupPreset && client.options != null) {
				appliedStartupPreset = true;
				presets.apply(FpsPresets.Preset.BALANCED);
			}

			while (cyclePresetKey.wasPressed()) {
				if (client.options == null) {
					continue;
				}

				FpsPresets.Preset preset = presets.cycle();

				if (client.player != null) {
					client.player.sendMessage(Text.literal(HUD_PREFIX + "\u00a7fFPS preset: \u00a7d"
							+ preset.label() + " \u00a77(view distance "
							+ client.options.getViewDistance().getValue() + ", max "
							+ client.options.getMaxFps().getValue() + " FPS)"), false);
				}
			}

			ticks++;

			// Check the cosmetics file about once a second so re-equipping needs no restart.
			if (ticks % 20 == 0) {
				CosmeticState.reloadIfChanged(client);
			}

			if (client.player != null && client.world != null) {
				CosmeticEffects.tick(client, ticks);
			}
		});

		HudRenderCallback.EVENT.register((context, tickCounter) -> {
			MinecraftClient client = MinecraftClient.getInstance();

			if (client.options == null || client.player == null) {
				return;
			}

			String preset = presets.current().label();
			String lineOne = HUD_PREFIX + "\u00a7f" + preset + " \u00a78| \u00a7f"
					+ client.getCurrentFps() + " FPS";
			String equipped = CosmeticState.equippedName();
			String lineTwo = equipped == null
					? "\u00a77No cosmetic equipped"
					: "\u00a77Cosmetic \u00a78> \u00a7f" + equipped;

			context.drawTextWithShadow(client.textRenderer, lineOne, 6, 6, 0xFFFFFF);
			context.drawTextWithShadow(client.textRenderer, lineTwo, 6, 18, 0xFFFFFF);
		});
	}
}

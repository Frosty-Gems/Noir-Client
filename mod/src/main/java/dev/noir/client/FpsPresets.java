package dev.noir.client;

import net.minecraft.client.MinecraftClient;
import net.minecraft.client.option.CloudRenderMode;
import net.minecraft.client.option.GraphicsMode;
import net.minecraft.particle.ParticlesMode;

/**
 * Applies real vanilla option values for each FPS preset.
 * Nothing here is a placebo: every field is a normal game option that the
 * user can still change afterwards in the vanilla video settings screen.
 * FOV, brightness, sensitivity, and key bindings are never touched.
 */
public final class FpsPresets {
	public enum Preset {
		BALANCED("Balanced", "balanced", 10, 6, 0.75D, ParticlesMode.DECREASED, CloudRenderMode.FAST, GraphicsMode.FANCY, 180, false, 2, 0),
		COMPETITIVE("Competitive", "competitive", 10, 6, 0.50D, ParticlesMode.DECREASED, CloudRenderMode.FAST, GraphicsMode.FANCY, 220, false, 2, 0),
		MAX_FPS("Max FPS", "max", 8, 5, 0.50D, ParticlesMode.MINIMAL, CloudRenderMode.OFF, GraphicsMode.FAST, 260, false, 0, 0);

		private final String label;
		private final String key;
		private final int viewDistance;
		private final int simulationDistance;
		private final double entityDistanceScaling;
		private final ParticlesMode particles;
		private final CloudRenderMode clouds;
		private final GraphicsMode graphics;
		private final int maxFps;
		private final boolean vsync;
		private final int mipmapLevels;
		private final int biomeBlendRadius;

		Preset(String label, String key, int viewDistance, int simulationDistance, double entityDistanceScaling,
				ParticlesMode particles, CloudRenderMode clouds, GraphicsMode graphics, int maxFps,
				boolean vsync, int mipmapLevels, int biomeBlendRadius) {
			this.label = label;
			this.key = key;
			this.viewDistance = viewDistance;
			this.simulationDistance = simulationDistance;
			this.entityDistanceScaling = entityDistanceScaling;
			this.particles = particles;
			this.clouds = clouds;
			this.graphics = graphics;
			this.maxFps = maxFps;
			this.vsync = vsync;
			this.mipmapLevels = mipmapLevels;
			this.biomeBlendRadius = biomeBlendRadius;
		}

		public String label() {
			return label;
		}

		public String key() {
			return key;
		}

		public Preset next() {
			Preset[] values = values();
			return values[(ordinal() + 1) % values.length];
		}

		public static Preset fromKey(String value) {
			if (value != null) {
				String normalized = value.trim().toLowerCase();

				for (Preset preset : values()) {
					if (preset.key.equals(normalized)) {
						return preset;
					}
				}

				if (normalized.equals("max_fps")) {
					return MAX_FPS;
				}
			}

			return BALANCED;
		}
	}

	private final MinecraftClient client;
	private Preset current = Preset.BALANCED;

	public FpsPresets(MinecraftClient client) {
		this.client = client;
	}

	public Preset current() {
		return current;
	}

	/**
	 * Switch to the next preset and report the one that was applied.
	 */
	public Preset cycle() {
		apply(current.next());
		return current;
	}

	public void apply(Preset preset) {
		if (client.options == null) {
			return;
		}

		current = preset;
		client.options.getViewDistance().setValue(preset.viewDistance);
		client.options.getSimulationDistance().setValue(preset.simulationDistance);
		client.options.getEntityDistanceScaling().setValue(preset.entityDistanceScaling);
		client.options.getParticles().setValue(preset.particles);
		client.options.getCloudRenderMode().setValue(preset.clouds);
		client.options.getGraphicsMode().setValue(preset.graphics);
		client.options.getMaxFps().setValue(preset.maxFps);
		client.options.getEnableVsync().setValue(preset.vsync);
		client.options.getMipmapLevels().setValue(preset.mipmapLevels);
		client.options.getBiomeBlendRadius().setValue(preset.biomeBlendRadius);
		client.options.write();
	}
}

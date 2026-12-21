package dev.noir.client;

import net.minecraft.client.CloudStatus;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Options;
//#if MC >= 12111
import net.minecraft.client.GraphicsPreset;
//#elseif MC >= 11600
import net.minecraft.client.GraphicsStatus;
//#endif
//#if MC >= 12102
import net.minecraft.server.level.ParticleStatus;
//#else
import net.minecraft.client.ParticleStatus;
//#endif

/**
 * Applies real vanilla option values for each FPS preset.
 * Nothing here is a placebo: every field is a normal game option that the
 * user can still change afterwards in the vanilla video settings screen.
 * FOV, brightness, sensitivity, and key bindings are never touched.
 */
public final class FpsPresets {
	// Particle, cloud, and graphics levels are stored as small numbers so the
	// preset table does not depend on game enum names that changed per version.
	// particles: 0 minimal, 1 decreased, 2 all
	// clouds: 0 off, 1 fast, 2 fancy
	// graphics: 0 fast, 1 fancy
	public enum Preset {
		BALANCED("Balanced", "balanced", 10, 6, 0.75D, 1, 1, 1, 180, false, 2, 0),
		COMPETITIVE("Competitive", "competitive", 10, 6, 0.50D, 1, 1, 1, 220, false, 2, 0),
		MAX_FPS("Max FPS", "max", 8, 5, 0.50D, 0, 0, 0, 260, false, 0, 0);

		private final String label;
		private final String key;
		private final int viewDistance;
		private final int simulationDistance;
		private final double entityDistanceScaling;
		private final int particles;
		private final int clouds;
		private final int graphics;
		private final int maxFps;
		private final boolean vsync;
		private final int mipmapLevels;
		private final int biomeBlendRadius;

		Preset(String label, String key, int viewDistance, int simulationDistance, double entityDistanceScaling,
				int particles, int clouds, int graphics, int maxFps, boolean vsync, int mipmapLevels,
				int biomeBlendRadius) {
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

	private final Minecraft client;
	private Preset current = Preset.BALANCED;

	public FpsPresets(Minecraft client) {
		this.client = client;
	}

	public Preset current() {
		return current;
	}

	/** Switch to the next preset and report the one that was applied. */
	public Preset cycle() {
		apply(current.next());
		return current;
	}

	public void apply(Preset preset) {
		Options options = client.options;

		if (options == null) {
			return;
		}

		current = preset;
//#if MC >= 11900
		options.renderDistance().set(preset.viewDistance);
//#if MC >= 11800
		options.simulationDistance().set(preset.simulationDistance);
//#endif
//#if MC >= 11600
		options.entityDistanceScaling().set(preset.entityDistanceScaling);
//#endif
		options.particles().set(particlesValue(preset.particles));
		options.cloudStatus().set(cloudsValue(preset.clouds));
//#if MC >= 12111
		options.graphicsPreset().set(graphicsValue(preset.graphics));
//#elseif MC >= 11600
		options.graphicsMode().set(graphicsValue(preset.graphics));
//#endif
		options.framerateLimit().set(preset.maxFps);
		options.enableVsync().set(preset.vsync);
		options.mipmapLevels().set(preset.mipmapLevels);
		options.biomeBlendRadius().set(preset.biomeBlendRadius);
//#else
		options.renderDistance = preset.viewDistance;
//#if MC >= 11800
		options.simulationDistance = preset.simulationDistance;
//#endif
//#if MC >= 11600
		options.entityDistanceScaling = (float) preset.entityDistanceScaling;
		options.graphicsMode = graphicsValue(preset.graphics);
//#endif
		options.particles = particlesValue(preset.particles);
		options.renderClouds = cloudsValue(preset.clouds);
		options.framerateLimit = preset.maxFps;
		options.enableVsync = preset.vsync;
		options.mipmapLevels = preset.mipmapLevels;
		options.biomeBlendRadius = preset.biomeBlendRadius;
//#endif
		options.save();
	}

	private static ParticleStatus particlesValue(int level) {
		if (level <= 0) {
			return ParticleStatus.MINIMAL;
		}

		return level == 1 ? ParticleStatus.DECREASED : ParticleStatus.ALL;
	}

	private static CloudStatus cloudsValue(int level) {
		if (level <= 0) {
			return CloudStatus.OFF;
		}

		return level == 1 ? CloudStatus.FAST : CloudStatus.FANCY;
	}

//#if MC >= 12111
	private static GraphicsPreset graphicsValue(int level) {
		return level <= 0 ? GraphicsPreset.FAST : GraphicsPreset.FANCY;
	}
//#elseif MC >= 11600
	private static GraphicsStatus graphicsValue(int level) {
		return level <= 0 ? GraphicsStatus.FAST : GraphicsStatus.FANCY;
	}
//#endif
}

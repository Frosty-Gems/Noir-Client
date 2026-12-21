package dev.noir.client;

/**
 * Counts drawn HUD frames per second. Doing it here works the same on every
 * Minecraft version; the game's own FPS getter is missing in old versions.
 */
final class FpsMeter {
	private static long windowStart = System.nanoTime();
	private static int frames;
	private static int fps;

	private FpsMeter() {
	}

	static void frame() {
		frames++;
		long now = System.nanoTime();
		long elapsed = now - windowStart;

		if (elapsed >= 1000000000L) {
			fps = (int) Math.round(frames * 1000000000.0D / (double) elapsed);
			frames = 0;
			windowStart = now;
		}
	}

	static int fps() {
		return fps;
	}
}

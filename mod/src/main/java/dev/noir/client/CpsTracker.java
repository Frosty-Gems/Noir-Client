package dev.noir.client;

import net.minecraft.client.MinecraftClient;
import org.lwjgl.glfw.GLFW;

import java.util.ArrayDeque;
import java.util.Deque;

/**
 * Counts left and right mouse clicks in the last second while no screen is open.
 */
public final class CpsTracker {
	private static final long WINDOW_MS = 1000L;
	private static final Deque<Long> LEFT = new ArrayDeque<>();
	private static final Deque<Long> RIGHT = new ArrayDeque<>();

	private CpsTracker() {
	}

	/** Called from the mouse button hook for every mouse press and release. */
	public static void onMouseButton(int button, int action) {
		if (action != GLFW.GLFW_PRESS) {
			return;
		}

		MinecraftClient client = MinecraftClient.getInstance();

		if (client == null || client.currentScreen != null || client.player == null) {
			return;
		}

		if (button == GLFW.GLFW_MOUSE_BUTTON_LEFT) {
			add(LEFT);
		} else if (button == GLFW.GLFW_MOUSE_BUTTON_RIGHT) {
			add(RIGHT);
		}
	}

	private static void add(Deque<Long> clicks) {
		long now = System.currentTimeMillis();
		prune(clicks, now);
		clicks.addLast(now);
	}

	private static int count(Deque<Long> clicks, long now) {
		prune(clicks, now);
		return clicks.size();
	}

	private static void prune(Deque<Long> clicks, long now) {
		while (!clicks.isEmpty() && now - clicks.peekFirst() > WINDOW_MS) {
			clicks.removeFirst();
		}
	}

	public static int left() {
		return count(LEFT, System.currentTimeMillis());
	}

	public static int right() {
		return count(RIGHT, System.currentTimeMillis());
	}
}

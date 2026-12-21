package dev.noir.client;

//#if MC >= 260000
import com.mojang.blaze3d.platform.InputConstants;
//#else
import org.lwjgl.glfw.GLFW;
//#endif

/**
 * Key codes and mouse button numbers used by the mod. Minecraft 26.3 moved
 * from GLFW numbers to SDL numbers, so each build reads the matching values.
 */
final class Keys {
	private Keys() {
	}

//#if MC >= 260000
	static final int MENU = InputConstants.KEY_RSHIFT;
	static final int PRESET = InputConstants.KEY_K;
	static final int ZOOM = InputConstants.KEY_C;
	static final int SEARCH = InputConstants.KEY_F;
//#else
	static final int MENU = GLFW.GLFW_KEY_RIGHT_SHIFT;
	static final int PRESET = GLFW.GLFW_KEY_K;
	static final int ZOOM = GLFW.GLFW_KEY_C;
	static final int SEARCH = GLFW.GLFW_KEY_F;
	static final int MOD_CONTROL = GLFW.GLFW_MOD_CONTROL;
//#endif

	/** Mouse press action value used on every version. */
	static final int CLICK_PRESS = 1;
//#if MC >= 260300
	static final int MOUSE_LEFT = 1;
	static final int MOUSE_RIGHT = 3;
//#else
	static final int MOUSE_LEFT = 0;
	static final int MOUSE_RIGHT = 1;
//#endif
}

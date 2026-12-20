package dev.noir.client.mixin;

import dev.noir.client.CpsTracker;
import net.minecraft.client.Mouse;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Feeds mouse button presses to the CPS counter. */
@Mixin(Mouse.class)
public abstract class MouseMixin {
	@Inject(method = "onMouseButton", at = @At("HEAD"))
	private void noir$trackClicks(long window, int button, int action, int mods, CallbackInfo callback) {
		CpsTracker.onMouseButton(button, action);
	}
}

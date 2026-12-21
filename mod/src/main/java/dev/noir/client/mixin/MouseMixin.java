package dev.noir.client.mixin;

import dev.noir.client.CpsTracker;
import net.minecraft.client.MouseHandler;
//#if MC >= 12109
import net.minecraft.client.input.MouseButtonInfo;
//#endif
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Feeds mouse button presses to the CPS counter. */
@Mixin(MouseHandler.class)
public abstract class MouseMixin {
//#if MC >= 12109
	@Inject(method = "onButton", at = @At("HEAD"))
	private void noir$trackClicks(long window, MouseButtonInfo buttonInfo, int action, CallbackInfo callback) {
		CpsTracker.onMouseButton(buttonInfo.button(), action);
	}
//#else
	@Inject(method = "onPress", at = @At("HEAD"))
	private void noir$trackClicks(long window, int button, int action, int mods, CallbackInfo callback) {
		CpsTracker.onMouseButton(button, action);
	}
//#endif
}

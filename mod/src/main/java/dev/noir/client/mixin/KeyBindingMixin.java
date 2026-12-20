package dev.noir.client.mixin;

import dev.noir.client.NoirClient;
import net.minecraft.client.option.KeyBinding;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** Makes the sneak key read as held while toggle sneak is on. */
@Mixin(KeyBinding.class)
public abstract class KeyBindingMixin {
	@Inject(method = "isPressed", at = @At("HEAD"), cancellable = true)
	private void noir$forceSneak(CallbackInfoReturnable<Boolean> callback) {
		if (NoirClient.shouldForceSneak((KeyBinding) (Object) this)) {
			callback.setReturnValue(true);
		}
	}
}

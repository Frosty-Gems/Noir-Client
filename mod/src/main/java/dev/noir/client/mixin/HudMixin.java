package dev.noir.client.mixin;
//#if MC < 11500
import dev.noir.client.NoirClient;
import net.minecraft.client.gui.Gui;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Minecraft 1.14 has no HUD callback in Fabric API, so this mixin calls the
 * Noir HUD at the end of the vanilla HUD draw. Newer builds use the Fabric
 * callback instead.
 */
@Mixin(Gui.class)
public abstract class HudMixin {
	@Inject(method = "render", at = @At("TAIL"))
	private void noir$renderHud(float partialTicks, CallbackInfo callback) {
		NoirClient.renderHudLegacy();
	}
}
//#endif

package dev.noir.client;

import net.minecraft.client.MinecraftClient;
import net.minecraft.client.network.ClientPlayerEntity;
import net.minecraft.client.world.ClientWorld;
import net.minecraft.particle.DustParticleEffect;
import net.minecraft.particle.ParticleEffect;
import net.minecraft.particle.ParticleTypes;

/**
 * Spawns a small number of client-side particles around the local player.
 * These particles are visual only. They give no gameplay advantage and do not
 * send any packets to a server.
 */
public final class CosmeticEffects {
	private CosmeticEffects() {
	}

	public static void tick(MinecraftClient client, int age) {
		ClientPlayerEntity player = client.player;
		ClientWorld world = client.world;

		if (player == null || world == null || !CosmeticState.isActive()) {
			return;
		}

		double x = player.getX();
		double y = player.getY();
		double z = player.getZ();
		double yaw = Math.toRadians(player.getBodyYaw());
		// Yaw 0 faces +Z (south). These vectors keep the effects aligned with the body.
		double rightX = -Math.cos(yaw);
		double rightZ = -Math.sin(yaw);
		double forwardX = -Math.sin(yaw);
		double forwardZ = Math.cos(yaw);

		switch (CosmeticState.style()) {
			case "halo" -> halo(world, x, y, z, player.getHeight(), age);
			case "crown" -> crown(world, x, y, z, player.getHeight(), rightX, rightZ, forwardX, forwardZ, age);
			case "wings" -> wings(world, x, y, z, rightX, rightZ, forwardX, forwardZ, age);
			case "aura" -> aura(world, x, y, z, age);
			default -> {
				// Unknown styles are ignored by CosmeticState.
			}
		}
	}

	private static void halo(ClientWorld world, double x, double y, double z, float height, int age) {
		double ringY = y + height + 0.38D + Math.sin(age * 0.08D) * 0.03D;
		double spin = age * 0.16D;

		for (int i = 0; i < 3; i++) {
			double angle = spin + (Math.PI * 2.0D * i) / 3.0D;
			double px = x + Math.cos(angle) * 0.42D;
			double pz = z + Math.sin(angle) * 0.42D;
			spawnDust(world, CosmeticState.primary(), 0.80F, px, ringY, pz, 0.0D, 0.008D, 0.0D);
		}

		if ((age & 1) == 0) {
			double angle = -spin * 0.7D;
			spawnDust(world, CosmeticState.secondary(), 0.55F,
					x + Math.cos(angle) * 0.36D, ringY + 0.05D, z + Math.sin(angle) * 0.36D,
					0.0D, 0.012D, 0.0D);
		}

		if (age % 8 == 0) {
			spawn(world, ParticleTypes.END_ROD, x, ringY + 0.06D, z, 0.0D, 0.01D, 0.0D);
		}
	}

	private static void crown(ClientWorld world, double x, double y, double z, float height,
			double rightX, double rightZ, double forwardX, double forwardZ, int age) {
		double baseY = y + height + 0.10D + Math.sin(age * 0.05D) * 0.015D;
		int phase = age & 7;

		for (int i = 0; i < 4; i++) {
			int point = (phase + i * 2) & 7;
			double angle = (Math.PI * 2.0D * point) / 8.0D;
			double side = Math.cos(angle) * 0.24D;
			double front = Math.sin(angle) * 0.20D;
			double px = x + rightX * side + forwardX * front;
			double pz = z + rightZ * side + forwardZ * front;
			// Four tall points alternate with four short points to suggest a crown.
			double spike = (point & 1) == 0 ? 0.19D : 0.09D;
			double py = baseY + spike + Math.sin(age * 0.09D + point) * 0.012D;
			int color = (point & 1) == 0 ? CosmeticState.primary() : CosmeticState.secondary();
			spawnDust(world, color, 0.75F, px, py, pz, 0.0D, 0.004D, 0.0D);
		}

		if (age % 10 == 0) {
			spawnDust(world, CosmeticState.secondary(), 0.6F, x, baseY + 0.30D, z, 0.0D, 0.01D, 0.0D);
		}
	}

	private static void wings(ClientWorld world, double x, double y, double z,
			double rightX, double rightZ, double forwardX, double forwardZ, int age) {
		double flap = Math.sin(age * 0.22D);
		int phase = age & 3;

		for (int side = -1; side <= 1; side += 2) {
			for (int i = 0; i < 2; i++) {
				int segment = (phase + i * 2) & 3;
				double s = (segment + 1) / 4.0D;
				double spread = side * (0.26D + 0.50D * s);
				double sweepBack = -(0.10D + 0.18D * s);
				double lift = 0.40D * s + flap * 0.10D * s + 0.02D * Math.sin(age * 0.17D + s * 5.0D);
				double px = x + rightX * spread + forwardX * sweepBack;
				double pz = z + rightZ * spread + forwardZ * sweepBack;
				double py = y + 1.02D + lift;
				int color = segment >= 2 ? CosmeticState.secondary() : CosmeticState.primary();
				spawnDust(world, color, segment >= 2 ? 0.60F : 0.78F, px, py, pz, 0.0D, -0.004D, 0.0D);
			}

			if ((age & 3) == side + 1) {
				double outer = side * 0.80D;
				double px = x + rightX * outer - forwardX * 0.30D;
				double pz = z + rightZ * outer - forwardZ * 0.30D;
				spawn(world, (age & 4) == 0 ? ParticleTypes.END_ROD : ParticleTypes.ENCHANTED_HIT,
						px, y + 1.02D + 0.36D + flap * 0.10D, pz, 0.0D, 0.01D, 0.0D);
			}
		}
	}

	private static void aura(ClientWorld world, double x, double y, double z, int age) {
		double ringRadius = 0.55D + Math.sin(age * 0.1D) * 0.05D;

		for (int i = 0; i < 4; i++) {
			int step = age * 3 + i * 7;
			double angle = step * 0.35D;
			double rise = ((age * 7 + i * 13) % 16) / 16.0D;
			double px = x + Math.cos(angle) * ringRadius;
			double pz = z + Math.sin(angle) * ringRadius;
			double py = y + 0.10D + rise * 1.15D;
			int color = (i & 1) == 0 ? CosmeticState.primary() : CosmeticState.secondary();
			spawnDust(world, color, 0.62F, px, py, pz, 0.0D, 0.012D, 0.0D);
		}

		if (age % 5 == 0) {
			double angle = age * 0.25D;
			spawn(world, ParticleTypes.ENCHANTED_HIT, x + Math.cos(angle) * 0.45D,
					y + 0.55D + Math.sin(age * 0.13D) * 0.20D, z + Math.sin(angle) * 0.45D,
					0.0D, 0.015D, 0.0D);
		}
	}

	private static void spawnDust(ClientWorld world, int color, float scale,
			double x, double y, double z, double velocityX, double velocityY, double velocityZ) {
		world.addParticle(new DustParticleEffect(color & 0xFFFFFF, scale), x, y, z, velocityX, velocityY, velocityZ);
	}

	private static void spawn(ClientWorld world, ParticleEffect effect,
			double x, double y, double z, double velocityX, double velocityY, double velocityZ) {
		world.addParticle(effect, x, y, z, velocityX, velocityY, velocityZ);
	}
}

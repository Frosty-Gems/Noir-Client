import path from 'node:path';

export type StoreMode = 'demo' | 'stripe';

export type AppConfig = {
  host: string;
  port: number;
  dataDir: string;
  dbPath: string;
  publicDir: string;
  publicUrl: string;
  publicHost: string;
  storeMode: StoreMode;
  stripeSecretKey: string;
  stripeWebhookSecret: string;
  javaBin: string;
  serverPortMin: number;
  serverPortMax: number;
  maxServersPerUser: number;
  devicePollIntervalSeconds: number;
};

function positiveInt(value: string | undefined, fallback: number): number {
  const parsed = Number.parseInt(value ?? '', 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

/**
 * Read settings from environment variables.
 * STORE_MODE defaults to "demo" without a Stripe key, and "stripe" with one.
 */
export function loadConfig(env: Record<string, string | undefined> = process.env): AppConfig {
  const port = positiveInt(env.PORT, 3000);
  const apiRoot = path.resolve(import.meta.dirname, '..');
  const dataDir = path.resolve(env.NOIR_DATA_DIR || env.DATA_DIR || path.join(apiRoot, 'data'));
  const stripeSecretKey = (env.STRIPE_SECRET_KEY || '').trim();
  const stripeWebhookSecret = (env.STRIPE_WEBHOOK_SECRET || '').trim();
  const requestedMode = (env.STORE_MODE || (stripeSecretKey ? 'stripe' : 'demo')).trim().toLowerCase();
  const storeMode: StoreMode = requestedMode === 'stripe' ? 'stripe' : 'demo';
  const portMin = positiveInt(env.SERVER_PORT_MIN, 25565);
  const portMax = Math.max(portMin, positiveInt(env.SERVER_PORT_MAX, 25999));

  return {
    host: (env.HOST || '0.0.0.0').trim(),
    port,
    dataDir,
    dbPath: path.join(dataDir, 'noir.db'),
    publicDir: path.join(apiRoot, 'public'),
    publicUrl: (env.PUBLIC_URL || `http://localhost:${port}`).trim().replace(/\/+$/, ''),
    publicHost: (env.PUBLIC_HOST || '').trim(),
    storeMode,
    stripeSecretKey,
    stripeWebhookSecret,
    javaBin: (env.JAVA_BIN || env.NOIR_JAVA || 'java').trim(),
    serverPortMin: portMin,
    serverPortMax: portMax,
    maxServersPerUser: positiveInt(env.MAX_SERVERS_PER_USER, 2),
    devicePollIntervalSeconds: positiveInt(env.DEVICE_POLL_INTERVAL, 2),
  };
}

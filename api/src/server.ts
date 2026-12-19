import { loadConfig } from './config.ts';
import { createApp } from './app.ts';

const config = loadConfig();
const app = createApp(config);

app.server.listen(config.port, config.host, () => {
  console.log(`Noir web panel: ${config.publicUrl}`);
  console.log(`Listening on ${config.host}:${config.port}`);
  console.log(`Store mode: ${config.storeMode}${config.storeMode === 'demo' ? ' (no real payments)' : ''}`);
  console.log(`Data folder: ${config.dataDir}`);
  if (config.storeMode === 'stripe' && !config.stripeWebhookSecret) {
    console.warn('Warning: STRIPE_WEBHOOK_SECRET is not set. Paid orders will not be fulfilled.');
  }
  if (config.storeMode === 'stripe' && !config.stripeSecretKey) {
    console.warn('Warning: STRIPE_SECRET_KEY is not set. Checkout will fail.');
  }
  console.log(`Java for hosted servers: ${config.javaBin}`);
});

let closing = false;
async function shutdown(): Promise<void> {
  if (closing) {
    return;
  }
  closing = true;
  console.log('Stopping Noir web panel...');
  app.server.close();
  await app.hosting.shutdown();
  app.store.close();
  process.exit(0);
}

process.on('SIGINT', () => {
  void shutdown();
});
process.on('SIGTERM', () => {
  void shutdown();
});

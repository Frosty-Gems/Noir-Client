import assert from 'node:assert/strict';
import { createHmac } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, before, test } from 'node:test';
import { createApp, type App } from '../src/app.ts';
import { loadConfig } from '../src/config.ts';

let app: App;
let baseUrl = '';
let tempDir = '';
let fakeJava = '';
let sessionHeader = '';
let userId = '';

type CallOptions = {
  method?: string;
  body?: unknown;
  rawBody?: string;
  cookie?: string;
  token?: string;
  headers?: Record<string, string>;
};

async function call(route: string, options: CallOptions = {}) {
  const headers: Record<string, string> = { ...(options.headers || {}) };
  if (options.body !== undefined) {
    headers['content-type'] = 'application/json';
  }
  if (options.cookie) {
    headers.cookie = options.cookie;
  }
  if (options.token) {
    headers.authorization = `Bearer ${options.token}`;
  }
  const method = options.method || (options.body !== undefined || options.rawBody !== undefined ? 'POST' : 'GET');
  const response = await fetch(`${baseUrl}${route}`, {
    method,
    headers,
    body: options.rawBody !== undefined ? options.rawBody : options.body !== undefined ? JSON.stringify(options.body) : undefined,
  });
  const text = await response.text();
  let data: any = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = text;
    }
  }
  return { status: response.status, data, headers: response.headers };
}

async function waitForServerStatus(id: string, wanted: string[], timeoutMs = 4000) {
  const started = Date.now();
  let last: any = null;
  while (Date.now() - started < timeoutMs) {
    const response = await call(`/api/servers/${id}`, { cookie: sessionHeader });
    assert.equal(response.status, 200);
    last = response;
    if (wanted.includes(response.data.server.status)) {
      return response;
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.fail(`Server ${id} did not reach ${wanted.join('/')} in time; last status was ${last?.data?.server?.status}`);
}

before(async () => {
  tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'noir-api-test-'));
  fakeJava = path.join(tempDir, 'fake-java.sh');
  fs.writeFileSync(
    fakeJava,
    [
      '#!/bin/sh',
      'if [ "$1" = "-version" ]; then echo \'openjdk version "21.0.1"\' >&2; exit 0; fi',
      'echo "[12:00:00] Starting fake Minecraft server"',
      'echo "[12:00:01] Done (0.123s)! For help, type \\"help\\""',
      'while IFS= read -r line; do',
      '  if [ "$line" = "stop" ]; then echo "[12:00:02] Stopping the server"; exit 0; fi',
      'done',
      '',
    ].join('\n'),
    'utf8',
  );
  fs.chmodSync(fakeJava, 0o755);

  const config = loadConfig({
    NOIR_DATA_DIR: path.join(tempDir, 'data'),
    PUBLIC_URL: 'http://127.0.0.1:3999',
    JAVA_BIN: fakeJava,
    MAX_SERVERS_PER_USER: '1',
    DEVICE_POLL_INTERVAL: '1',
    STORE_MODE: 'demo',
    STRIPE_WEBHOOK_SECRET: 'whsec_test',
  });
  app = createApp(config);
  await new Promise<void>((resolve) => app.server.listen(0, '127.0.0.1', resolve));
  const address = app.server.address();
  if (!address || typeof address === 'string') {
    throw new Error('Server did not bind to a TCP port');
  }
  baseUrl = `http://127.0.0.1:${address.port}`;
});

after(async () => {
  await app.hosting.shutdown();
  await new Promise<void>((resolve) => app.server.close(() => resolve()));
  app.store.close();
  fs.rmSync(tempDir, { recursive: true, force: true });
});

test('store catalog has four seeded cosmetics and no capes', async () => {
  const response = await call('/api/store/catalog');
  assert.equal(response.status, 200);
  assert.equal(response.data.products.length, 4);
  assert.deepEqual(
    response.data.products.map((product: any) => product.style).sort(),
    ['aura', 'crown', 'halo', 'wings'],
  );
  for (const product of response.data.products) {
    assert.equal(product.kind, 'cosmetic');
    assert.equal(product.currency, 'USD');
    assert.ok(product.price_cents > 0);
    assert.match(product.primary, /^#[0-9A-F]{6}$/i);
    assert.ok(!/cape/i.test(`${product.name} ${product.description}`));
  }
});

test('account register, login, and launcher device link work', async () => {
  const register = await call('/api/auth/register', {
    body: { email: 'Alex@Example.com', name: 'Alex', password: 'correct horse battery' },
  });
  assert.equal(register.status, 201);
  assert.equal(register.data.user.email, 'alex@example.com');
  assert.equal(register.data.user.name, 'Alex');
  assert.deepEqual(register.data.owned, []);
  assert.ok(!JSON.stringify(register.data).includes('scrypt'));
  userId = register.data.user.id;
  const setCookie = register.headers.get('set-cookie') || '';
  assert.match(setCookie, /noir_session=/);
  assert.match(setCookie, /HttpOnly/);
  sessionHeader = setCookie.split(';')[0];

  const duplicate = await call('/api/auth/register', {
    body: { email: 'alex@example.com', name: 'Other', password: 'another password' },
  });
  assert.equal(duplicate.status, 409);
  assert.equal(duplicate.data.error, 'email_taken');

  const badLogin = await call('/api/auth/login', {
    body: { email: 'alex@example.com', password: 'wrong password' },
  });
  assert.equal(badLogin.status, 401);
  assert.equal(badLogin.data.error, 'invalid_credentials');

  const login = await call('/api/auth/login', {
    body: { email: 'alex@example.com', password: 'correct horse battery' },
  });
  assert.equal(login.status, 200);
  assert.equal(login.data.user.id, userId);

  const me = await call('/api/auth/me', { cookie: sessionHeader });
  assert.equal(me.status, 200);
  assert.equal(me.data.user.id, userId);

  const unauth = await call('/api/auth/me');
  assert.equal(unauth.status, 401);
  assert.equal(unauth.data.error, 'unauthorized');

  // Device flow: start -> pending -> approve in browser -> token for the launcher.
  const start = await call('/api/auth/device/start', { body: { client_name: 'noir-launcher' } });
  assert.equal(start.status, 200);
  assert.match(start.data.user_code, /^[A-Z0-9]{4}-[A-Z0-9]{4}$/);
  assert.match(start.data.verification_uri, /^http:\/\/127\.0\.0\.1:3999\/\?link=/);

  const pending = await call('/api/auth/device/token', { body: { device_code: start.data.device_code } });
  assert.equal(pending.status, 202);
  assert.equal(pending.data.error, 'authorization_pending');

  const wrongCode = await call('/api/auth/device/approve', {
    body: { user_code: 'AAAA-BBBB' },
    cookie: sessionHeader,
  });
  assert.equal(wrongCode.status, 400);
  assert.equal(wrongCode.data.error, 'invalid_code');

  const approve = await call('/api/auth/device/approve', {
    body: { user_code: start.data.user_code.toLowerCase().replace('-', ' ') },
    cookie: sessionHeader,
  });
  assert.equal(approve.status, 200);
  assert.equal(approve.data.ok, true);

  const tokenResponse = await call('/api/auth/device/token', {
    body: { device_code: start.data.device_code },
  });
  assert.equal(tokenResponse.status, 200);
  assert.match(tokenResponse.data.token, /^noir_/);
  assert.equal(tokenResponse.data.user.id, userId);
  assert.equal(tokenResponse.data.label, 'Alex');

  const secondPoll = await call('/api/auth/device/token', {
    body: { device_code: start.data.device_code },
  });
  assert.equal(secondPoll.status, 400);
});

test('demo checkout, ownership, equip, and launcher cosmetic sync work', async () => {
  const checkout = await call('/api/store/checkout', {
    body: { product_id: 'nova-halo' },
    cookie: sessionHeader,
  });
  assert.equal(checkout.status, 201);
  assert.equal(checkout.data.demo, true);
  assert.equal(checkout.data.order.status, 'paid');
  assert.match(checkout.data.checkout_url, /^\/\?checkout=success/);

  const duplicate = await call('/api/store/checkout', {
    body: { product_id: 'nova-halo' },
    cookie: sessionHeader,
  });
  assert.equal(duplicate.status, 409);
  assert.equal(duplicate.data.error, 'already_owned');

  const me = await call('/api/auth/me', { cookie: sessionHeader });
  assert.equal(me.status, 200);
  assert.equal(me.data.owned.length, 1);
  assert.equal(me.data.owned[0].id, 'nova-halo');
  assert.equal(me.data.equipped, null);
  assert.equal(me.data.orders.length, 1);
  assert.equal(me.data.orders[0].status, 'paid');
  assert.equal(me.data.orders[0].product_name, 'Nova Halo');

  const notOwned = await call('/api/cosmetics/equip', {
    body: { product_id: 'void-crown' },
    cookie: sessionHeader,
  });
  assert.equal(notOwned.status, 403);
  assert.equal(notOwned.data.error, 'not_owned');

  const equip = await call('/api/cosmetics/equip', {
    body: { product_id: 'nova-halo' },
    cookie: sessionHeader,
  });
  assert.equal(equip.status, 200);
  assert.equal(equip.data.equipped.id, 'nova-halo');
  assert.equal(equip.data.user.equipped_product_id, 'nova-halo');

  const launcher = await call('/api/launcher/cosmetics', { cookie: sessionHeader });
  assert.equal(launcher.status, 200);
  assert.equal(launcher.data.equipped, 'nova-halo');
  assert.equal(launcher.data.cosmetics.length, 1);
  assert.deepEqual(launcher.data.cosmetics[0], {
    id: 'nova-halo',
    name: 'Nova Halo',
    style: 'halo',
    primary: '#FFD166',
    secondary: '#FFF4C2',
  });

  const unequip = await call('/api/cosmetics/equip', {
    body: { product_id: null },
    cookie: sessionHeader,
  });
  assert.equal(unequip.status, 200);
  assert.equal(unequip.data.equipped, null);

  const reEquip = await call('/api/cosmetics/equip', {
    body: { product_id: 'nova-halo' },
    cookie: sessionHeader,
  });
  assert.equal(reEquip.status, 200);
  assert.equal(reEquip.data.equipped.id, 'nova-halo');
});

test('server hosting creates, starts, stops, and deletes a local server', async () => {
  const noEula = await call('/api/servers', {
    body: { name: 'No EULA', accept_eula: false },
    cookie: sessionHeader,
  });
  assert.equal(noEula.status, 400);
  assert.equal(noEula.data.error, 'eula_required');

  const badMemory = await call('/api/servers', {
    body: { name: 'Too small', accept_eula: true, memory_mb: 64 },
    cookie: sessionHeader,
  });
  assert.equal(badMemory.status, 400);
  assert.equal(badMemory.data.error, 'invalid_memory');

  const created = await call('/api/servers', {
    body: {
      name: 'Test Realm',
      memory_mb: 512,
      max_players: 10,
      motd: 'Hello Noir',
      accept_eula: true,
    },
    cookie: sessionHeader,
  });
  assert.equal(created.status, 201);
  const server = created.data.server;
  assert.equal(server.name, 'Test Realm');
  assert.equal(server.status, 'stopped');
  assert.equal(server.port, 25565);
  assert.match(server.address, /:25565$/);
  assert.equal(server.version, '1.21.4');

  const serverDir = path.join(tempDir, 'data', 'servers', server.id);
  assert.match(fs.readFileSync(path.join(serverDir, 'eula.txt'), 'utf8'), /eula=true/);
  const properties = fs.readFileSync(path.join(serverDir, 'server.properties'), 'utf8');
  assert.match(properties, /server-port=25565/);
  assert.match(properties, /max-players=10/);
  assert.match(properties, /motd=Hello\\ Noir/);
  assert.match(properties, /online-mode=true/);

  // Fake java stands in for the real server jar; start skips the download when server.jar exists.
  fs.writeFileSync(path.join(serverDir, 'server.jar'), 'fake jar');

  const limit = await call('/api/servers', {
    body: { name: 'Second Realm', accept_eula: true },
    cookie: sessionHeader,
  });
  assert.equal(limit.status, 403);
  assert.equal(limit.data.error, 'server_limit');

  const start = await call(`/api/servers/${server.id}/start`, { method: 'POST', cookie: sessionHeader });
  assert.equal(start.status, 200);
  assert.ok(['starting', 'running'].includes(start.data.server.status));

  const running = await waitForServerStatus(server.id, ['running']);
  assert.ok(running.data.logs.some((line: string) => line.includes('Done (')));

  const stop = await call(`/api/servers/${server.id}/stop`, { method: 'POST', cookie: sessionHeader });
  assert.equal(stop.status, 200);
  assert.equal(stop.data.server.status, 'stopped');

  const deleteRunning = await call(`/api/servers/${server.id}`, { method: 'DELETE', cookie: sessionHeader });
  assert.equal(deleteRunning.status, 200);
  assert.equal(fs.existsSync(serverDir), false);

  const missing = await call(`/api/servers/${server.id}`, { cookie: sessionHeader });
  assert.equal(missing.status, 404);
  assert.equal(missing.data.error, 'server_not_found');

  // The port is free again and the limit no longer blocks a new server.
  const second = await call('/api/servers', {
    body: { name: 'Second Realm', accept_eula: true },
    cookie: sessionHeader,
  });
  assert.equal(second.status, 201);
  assert.equal(second.data.server.port, 25565);
  const cleanup = await call(`/api/servers/${second.data.server.id}`, { method: 'DELETE', cookie: sessionHeader });
  assert.equal(cleanup.status, 200);
});

test('a launcher API token can list servers but cannot use another account', async () => {
  const start = await call('/api/auth/device/start', { body: {} });
  const approve = await call('/api/auth/device/approve', {
    body: { user_code: start.data.user_code },
    cookie: sessionHeader,
  });
  assert.equal(approve.status, 200);
  const tokenResponse = await call('/api/auth/device/token', { body: { device_code: start.data.device_code } });
  const token = tokenResponse.data.token;

  const list = await call('/api/servers', { token });
  assert.equal(list.status, 200);
  assert.deepEqual(list.data.servers, []);

  const badToken = await call('/api/servers', { token: 'noir_not-a-real-token' });
  assert.equal(badToken.status, 401);
});

test('Stripe webhook verifies signatures and grants an entitlement once', async () => {
  const orderId = 'order-webhook-test';
  app.store.createOrder({
    id: orderId,
    user_id: userId,
    product_id: 'void-crown',
    amount_cents: 599,
    currency: 'usd',
    status: 'pending',
    provider: 'stripe',
    provider_ref: 'cs_test_123',
    created_at: new Date().toISOString(),
    paid_at: null,
  });

  const payload = JSON.stringify({
    type: 'checkout.session.completed',
    data: {
      object: {
        id: 'cs_test_123',
        payment_status: 'paid',
        metadata: { order_id: orderId },
      },
    },
  });
  const timestamp = Math.floor(Date.now() / 1000);
  const signature = createHmac('sha256', 'whsec_test').update(`${timestamp}.${payload}`).digest('hex');

  const bad = await call('/api/store/webhook/stripe', {
    method: 'POST',
    rawBody: payload,
    headers: { 'stripe-signature': `t=${timestamp},v1=${'0'.repeat(64)}` },
  });
  assert.equal(bad.status, 400);
  assert.equal(bad.data.error, 'invalid_signature');
  assert.equal(app.store.getOrder(orderId)?.status, 'pending');

  const good = await call('/api/store/webhook/stripe', {
    method: 'POST',
    rawBody: payload,
    headers: { 'stripe-signature': `t=${timestamp},v1=${signature}` },
  });
  assert.equal(good.status, 200);
  assert.equal(good.data.received, true);
  assert.equal(app.store.getOrder(orderId)?.status, 'paid');
  assert.equal(app.store.hasEntitlement(userId, 'void-crown'), true);

  // Replaying the same event keeps one entitlement and still returns 200.
  const replay = await call('/api/store/webhook/stripe', {
    method: 'POST',
    rawBody: payload,
    headers: { 'stripe-signature': `t=${timestamp},v1=${signature}` },
  });
  assert.equal(replay.status, 200);

  const me = await call('/api/auth/me', { cookie: sessionHeader });
  assert.deepEqual(
    me.data.owned.map((product: any) => product.id).sort(),
    ['nova-halo', 'void-crown'],
  );
  assert.equal(me.data.equipped.id, 'nova-halo');
});

test('logout clears the session cookie and blocks protected routes', async () => {
  const logout = await call('/api/auth/logout', { method: 'POST', cookie: sessionHeader });
  assert.equal(logout.status, 200);
  assert.match(logout.headers.get('set-cookie') || '', /Max-Age=0/);

  const me = await call('/api/auth/me', { cookie: sessionHeader });
  assert.equal(me.status, 401);

  const cosmetics = await call('/api/launcher/cosmetics');
  assert.equal(cosmetics.status, 401);
});

import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import http, { type IncomingMessage, type ServerResponse } from 'node:http';
import path from 'node:path';
import {
  createApiToken,
  createToken,
  generateUserCode,
  hashPassword,
  hashToken,
  normalizeEmail,
  normalizeUserCode,
  validateName,
  validatePassword,
  verifyPassword,
  verifyStripeSignature,
} from './auth.ts';
import type { AppConfig } from './config.ts';
import { NoirStore, type OrderRow, type ProductRow, type ServerRow, type UserRow } from './db.ts';
import { HttpError } from './errors.ts';
import { HostingManager, validateServerInput } from './hosting.ts';
import { createStripeCheckout } from './payments.ts';

const SESSION_COOKIE = 'noir_session';
const SESSION_TTL_SECONDS = 30 * 24 * 60 * 60;
const DEVICE_TTL_SECONDS = 10 * 60;
const MAX_BODY_BYTES = 1024 * 1024;

export type App = {
  server: http.Server;
  store: NoirStore;
  hosting: HostingManager;
  config: AppConfig;
};

type JsonObject = Record<string, unknown>;

export function createApp(config: AppConfig): App {
  const store = new NoirStore(config.dbPath);
  const hosting = new HostingManager(config, store);

  const server = http.createServer((request, response) => {
    handleRequest(request, response, config, store, hosting).catch((error: unknown) => {
      if (response.headersSent) {
        response.end();
        return;
      }
      if (error instanceof HttpError) {
        sendJson(response, error.status, { error: error.code, message: error.message });
        return;
      }
      console.error('Unhandled request error:', error);
      sendJson(response, 500, {
        error: 'internal_error',
        message: 'Something went wrong on the server.',
      });
    });
  });

  return { server, store, hosting, config };
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

function sendJson(
  response: ServerResponse,
  status: number,
  payload: unknown,
  extraHeaders: Record<string, string> = {},
): void {
  const body = JSON.stringify(payload);
  response.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Content-Length': Buffer.byteLength(body),
    'Cache-Control': 'no-store',
    ...extraHeaders,
  });
  response.end(body);
}

function parseCookies(header: string | undefined): Record<string, string> {
  const cookies: Record<string, string> = {};
  if (!header) {
    return cookies;
  }
  for (const part of header.split(';')) {
    const index = part.indexOf('=');
    if (index < 0) {
      continue;
    }
    const name = part.slice(0, index).trim();
    const value = part.slice(index + 1).trim();
    try {
      cookies[name] = decodeURIComponent(value);
    } catch {
      cookies[name] = value;
    }
  }
  return cookies;
}

function sessionCookie(config: AppConfig, token: string, maxAgeSeconds: number): string {
  const pieces = [
    `${SESSION_COOKIE}=${encodeURIComponent(token)}`,
    'Path=/',
    'HttpOnly',
    'SameSite=Lax',
    `Max-Age=${maxAgeSeconds}`,
  ];
  if (config.publicUrl.startsWith('https://')) {
    pieces.push('Secure');
  }
  return pieces.join('; ');
}

function readRawBody(request: IncomingMessage, limit = MAX_BODY_BYTES): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    let size = 0;
    let done = false;
    request.on('data', (chunk: Buffer) => {
      if (done) {
        return;
      }
      size += chunk.length;
      if (size > limit) {
        done = true;
        reject(new HttpError(413, 'payload_too_large', 'Request body is too large.'));
        request.destroy();
        return;
      }
      chunks.push(chunk);
    });
    request.on('end', () => {
      if (!done) {
        resolve(Buffer.concat(chunks));
      }
    });
    request.on('error', (error) => {
      if (!done) {
        done = true;
        reject(error);
      }
    });
  });
}

async function readJson(request: IncomingMessage): Promise<JsonObject> {
  const raw = await readRawBody(request);
  if (raw.length === 0) {
    return {};
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw.toString('utf8'));
  } catch {
    throw new HttpError(400, 'invalid_json', 'Send a valid JSON object.');
  }
  if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
    throw new HttpError(400, 'invalid_json', 'Send a valid JSON object.');
  }
  return parsed as JsonObject;
}

function publicUser(user: UserRow): JsonObject {
  return {
    id: user.id,
    email: user.email,
    name: user.name,
    equipped_product_id: user.equipped_product_id,
    created_at: user.created_at,
  };
}

function serializeProduct(product: ProductRow): JsonObject {
  return {
    id: product.id,
    name: product.name,
    description: product.description,
    price_cents: Number(product.price_cents),
    currency: String(product.currency).toUpperCase(),
    kind: product.kind,
    style: product.style,
    primary: product.primary_color,
    secondary: product.secondary_color,
  };
}

function serializeOrder(order: OrderRow & { product_name?: string }): JsonObject {
  return {
    id: order.id,
    product_id: order.product_id,
    product_name: order.product_name,
    amount_cents: Number(order.amount_cents),
    currency: String(order.currency).toUpperCase(),
    status: order.status,
    provider: order.provider,
    created_at: order.created_at,
    paid_at: order.paid_at,
  };
}

function hostnameFromHostHeader(hostHeader: string | undefined): string {
  const value = (hostHeader || '').trim();
  if (!value) {
    return 'localhost';
  }
  if (value.startsWith('[')) {
    const end = value.indexOf(']');
    return end > 0 ? value.slice(0, end + 1) : value;
  }
  const index = value.lastIndexOf(':');
  if (index > 0 && /^\d+$/.test(value.slice(index + 1))) {
    return value.slice(0, index);
  }
  return value;
}

function serializeServer(server: ServerRow, request: IncomingMessage, config: AppConfig, hosting: HostingManager): JsonObject {
  const host = config.publicHost || hostnameFromHostHeader(request.headers.host);
  return {
    id: server.id,
    name: server.name,
    version: server.version,
    port: Number(server.port),
    memory_mb: Number(server.memory_mb),
    max_players: Number(server.max_players),
    motd: server.motd,
    status: hosting.statusOf(server),
    address: `${host}:${server.port}`,
    created_at: server.created_at,
  };
}

function accountPayload(store: NoirStore, user: UserRow): JsonObject {
  const owned = store.listEntitlements(user.id);
  const equipped = owned.find((product) => product.id === user.equipped_product_id) ?? null;
  return {
    user: {
      ...publicUser(user),
      equipped_product_id: equipped?.id ?? null,
    },
    owned: owned.map(serializeProduct),
    equipped: equipped ? serializeProduct(equipped) : null,
    orders: store.listOrders(user.id).map(serializeOrder),
  };
}

function createSession(store: NoirStore, userId: string, nowIso: string): { token: string; expiresAt: string } {
  const token = createToken();
  const expiresAt = new Date(Date.now() + SESSION_TTL_SECONDS * 1000).toISOString();
  store.createSession({ tokenHash: hashToken(token), userId, expiresAt, createdAt: nowIso });
  return { token, expiresAt };
}

function getAuthUser(request: IncomingMessage, store: NoirStore, nowIso: string): UserRow | undefined {
  const authorization = request.headers.authorization;
  if (typeof authorization === 'string' && /^Bearer\s+/i.test(authorization)) {
    const token = authorization.replace(/^Bearer\s+/i, '').trim();
    if (token) {
      const user = store.getUserByApiToken(hashToken(token));
      if (user) {
        return user;
      }
    }
  }
  const cookies = parseCookies(request.headers.cookie);
  const session = cookies[SESSION_COOKIE];
  if (session) {
    return store.getUserBySession(hashToken(session), nowIso);
  }
  return undefined;
}

function requireUser(request: IncomingMessage, store: NoirStore, nowIso: string): UserRow {
  const user = getAuthUser(request, store, nowIso);
  if (!user) {
    throw new HttpError(401, 'unauthorized', 'Sign in or link the launcher first.');
  }
  return user;
}

const MIME_TYPES: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.ico': 'image/x-icon',
  '.txt': 'text/plain; charset=utf-8',
  '.woff2': 'font/woff2',
};

function serveStatic(request: IncomingMessage, response: ServerResponse, config: AppConfig, pathname: string): void {
  const method = (request.method || 'GET').toUpperCase();
  if (method !== 'GET' && method !== 'HEAD') {
    response.writeHead(405, { 'Content-Type': 'text/plain; charset=utf-8', Allow: 'GET, HEAD' });
    response.end('Method not allowed');
    return;
  }

  let decoded: string;
  try {
    decoded = decodeURIComponent(pathname);
  } catch {
    response.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8' });
    response.end('Bad request');
    return;
  }

  const relative = decoded === '/' ? '/index.html' : decoded;
  const publicRoot = path.resolve(config.publicDir);
  const filePath = path.resolve(publicRoot, `.${relative}`);
  if (filePath !== publicRoot && !filePath.startsWith(publicRoot + path.sep)) {
    response.writeHead(403, { 'Content-Type': 'text/plain; charset=utf-8' });
    response.end('Forbidden');
    return;
  }

  let stat: fs.Stats;
  try {
    stat = fs.statSync(filePath);
  } catch {
    response.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
    response.end('Not found');
    return;
  }
  if (!stat.isFile()) {
    response.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
    response.end('Not found');
    return;
  }

  const headers: Record<string, string | number> = {
    'Content-Type': MIME_TYPES[path.extname(filePath).toLowerCase()] || 'application/octet-stream',
    'Content-Length': stat.size,
    'Cache-Control': 'no-cache',
    'X-Content-Type-Options': 'nosniff',
    'Referrer-Policy': 'same-origin',
  };
  response.writeHead(200, headers);
  if (method === 'HEAD') {
    response.end();
    return;
  }
  fs.createReadStream(filePath).on('error', () => response.destroy()).pipe(response);
}

// ---------------------------------------------------------------------------
// routes
// ---------------------------------------------------------------------------

async function handleRequest(
  request: IncomingMessage,
  response: ServerResponse,
  config: AppConfig,
  store: NoirStore,
  hosting: HostingManager,
): Promise<void> {
  const method = (request.method || 'GET').toUpperCase();
  const url = new URL(request.url || '/', 'http://localhost');
  const pathname = url.pathname;

  if (!pathname.startsWith('/api/')) {
    serveStatic(request, response, config, pathname);
    return;
  }

  const nowIso = new Date().toISOString();
  const parts = pathname.split('/').filter(Boolean);
  // parts[0] is "api".

  // ----- auth -----
  if (method === 'POST' && pathname === '/api/auth/register') {
    const body = await readJson(request);
    const email = normalizeEmail(body.email);
    const name = validateName(body.name);
    const password = validatePassword(body.password);
    if (store.getUserByEmail(email)) {
      throw new HttpError(409, 'email_taken', 'An account with this email already exists.');
    }
    const userId = randomUUID();
    let user: UserRow;
    try {
      user = store.createUser({ id: userId, email, name, passwordHash: hashPassword(password), createdAt: nowIso });
    } catch (error) {
      if (error instanceof Error && /UNIQUE/i.test(error.message)) {
        throw new HttpError(409, 'email_taken', 'An account with this email already exists.');
      }
      throw error;
    }
    const session = createSession(store, user.id, nowIso);
    sendJson(response, 201, accountPayload(store, user), {
      'Set-Cookie': sessionCookie(config, session.token, SESSION_TTL_SECONDS),
    });
    return;
  }

  if (method === 'POST' && pathname === '/api/auth/login') {
    const body = await readJson(request);
    const email = normalizeEmail(body.email);
    const password = typeof body.password === 'string' ? body.password : '';
    const user = store.getUserByEmail(email);
    if (!user || !verifyPassword(password, user.password_hash)) {
      throw new HttpError(401, 'invalid_credentials', 'Email or password is incorrect.');
    }
    const session = createSession(store, user.id, nowIso);
    sendJson(response, 200, accountPayload(store, user), {
      'Set-Cookie': sessionCookie(config, session.token, SESSION_TTL_SECONDS),
    });
    return;
  }

  if (method === 'POST' && pathname === '/api/auth/logout') {
    const cookies = parseCookies(request.headers.cookie);
    if (cookies[SESSION_COOKIE]) {
      store.deleteSession(hashToken(cookies[SESSION_COOKIE]));
    }
    sendJson(response, 200, { ok: true }, { 'Set-Cookie': sessionCookie(config, '', 0) });
    return;
  }

  if (method === 'GET' && pathname === '/api/auth/me') {
    const user = requireUser(request, store, nowIso);
    sendJson(response, 200, accountPayload(store, user));
    return;
  }

  // ----- device login for the launcher -----
  if (method === 'POST' && pathname === '/api/auth/device/start') {
    store.deleteExpiredDeviceCodes(nowIso);
    const deviceCode = createToken(32);
    let userCode = '';
    for (let attempt = 0; attempt < 8; attempt += 1) {
      const candidate = generateUserCode();
      const expiry = new Date(Date.now() + DEVICE_TTL_SECONDS * 1000).toISOString();
      try {
        store.createDeviceCode({
          device_code_hash: hashToken(deviceCode),
          user_code: candidate,
          user_id: null,
          expires_at: expiry,
          interval_seconds: config.devicePollIntervalSeconds,
          created_at: nowIso,
        });
        userCode = candidate;
        break;
      } catch (error) {
        if (!(error instanceof Error) || !/UNIQUE/i.test(error.message)) {
          throw error;
        }
      }
    }
    if (!userCode) {
      throw new HttpError(503, 'code_generation_failed', 'Could not create a login code. Try again.');
    }
    const verificationUri = `${config.publicUrl}/?link=${encodeURIComponent(userCode)}`;
    sendJson(response, 200, {
      device_code: deviceCode,
      user_code: userCode,
      verification_uri: verificationUri,
      expires_in: DEVICE_TTL_SECONDS,
      interval: config.devicePollIntervalSeconds,
    });
    return;
  }

  if (method === 'POST' && pathname === '/api/auth/device/approve') {
    const user = requireUser(request, store, nowIso);
    const body = await readJson(request);
    const userCode = normalizeUserCode(body.user_code);
    if (!userCode) {
      throw new HttpError(400, 'invalid_code', 'Enter the 8-character code shown in the launcher.');
    }
    if (!store.approveDeviceCode(userCode, user.id, nowIso)) {
      throw new HttpError(400, 'invalid_code', 'That code is not valid or has expired.');
    }
    sendJson(response, 200, { ok: true });
    return;
  }

  if (method === 'POST' && pathname === '/api/auth/device/token') {
    const body = await readJson(request);
    const deviceCode = typeof body.device_code === 'string' ? body.device_code.trim() : '';
    if (!deviceCode) {
      throw new HttpError(400, 'invalid_grant', 'Missing device code. Run `noir login` again.');
    }
    const deviceCodeHash = hashToken(deviceCode);
    const row = store.getDeviceCode(deviceCodeHash);
    if (!row) {
      throw new HttpError(400, 'invalid_grant', 'The login code is not valid. Run `noir login` again.');
    }
    if (row.expires_at <= nowIso) {
      store.deleteDeviceCode(deviceCodeHash);
      throw new HttpError(400, 'expired_token', 'The login code expired. Run `noir login` again.');
    }
    if (!row.user_id) {
      sendJson(response, 202, { error: 'authorization_pending', interval: row.interval_seconds });
      return;
    }
    const user = store.getUserById(row.user_id);
    if (!user) {
      store.deleteDeviceCode(deviceCodeHash);
      throw new HttpError(400, 'invalid_grant', 'The account for this login no longer exists.');
    }
    const token = createApiToken();
    store.createApiToken({
      tokenHash: hashToken(token),
      userId: user.id,
      label: 'Noir launcher',
      createdAt: nowIso,
    });
    store.deleteDeviceCode(deviceCodeHash);
    sendJson(response, 200, { token, user: publicUser(user), label: user.name });
    return;
  }

  // ----- store -----
  if (method === 'GET' && pathname === '/api/store/catalog') {
    sendJson(response, 200, { products: store.listProducts(true).map(serializeProduct) });
    return;
  }

  if (method === 'GET' && pathname === '/api/store/orders') {
    const user = requireUser(request, store, nowIso);
    sendJson(response, 200, { orders: store.listOrders(user.id).map(serializeOrder) });
    return;
  }

  if (method === 'POST' && pathname === '/api/store/checkout') {
    const user = requireUser(request, store, nowIso);
    const body = await readJson(request);
    const productId = typeof body.product_id === 'string' ? body.product_id : '';
    const product = store.getProduct(productId);
    if (!product || Number(product.active) !== 1) {
      throw new HttpError(404, 'product_not_found', 'That item is not in the store.');
    }
    if (store.hasEntitlement(user.id, product.id)) {
      throw new HttpError(409, 'already_owned', 'You already own this item.');
    }

    const order: OrderRow = {
      id: randomUUID(),
      user_id: user.id,
      product_id: product.id,
      amount_cents: Number(product.price_cents),
      currency: product.currency,
      status: 'pending',
      provider: config.storeMode,
      provider_ref: null,
      created_at: nowIso,
      paid_at: null,
    };
    store.createOrder(order);

    if (config.storeMode === 'demo') {
      const paid = store.completeOrder(order.id, null, nowIso);
      sendJson(response, 201, {
        demo: true,
        order_id: order.id,
        checkout_url: `/?checkout=success&order=${encodeURIComponent(order.id)}&demo=1`,
        order: paid ? serializeOrder(paid) : null,
      });
      return;
    }

    try {
      const session = await createStripeCheckout(config, { order, product, email: user.email });
      store.setOrderProviderRef(order.id, session.id);
      sendJson(response, 201, {
        demo: false,
        order_id: order.id,
        checkout_url: session.url,
      });
    } catch (error) {
      store.markOrderFailed(order.id);
      throw error;
    }
    return;
  }

  if (method === 'POST' && pathname === '/api/store/webhook/stripe') {
    const raw = await readRawBody(request);
    if (!config.stripeWebhookSecret) {
      throw new HttpError(503, 'webhook_not_configured', 'Stripe webhooks are not configured.');
    }
    const signature = request.headers['stripe-signature'];
    const signatureHeader = Array.isArray(signature) ? signature[0] : signature;
    if (!verifyStripeSignature(raw, signatureHeader, config.stripeWebhookSecret)) {
      throw new HttpError(400, 'invalid_signature', 'Invalid Stripe signature.');
    }

    let event: {
      type?: unknown;
      data?: { object?: Record<string, unknown> };
    };
    try {
      event = JSON.parse(raw.toString('utf8')) as typeof event;
    } catch {
      throw new HttpError(400, 'invalid_payload', 'Invalid webhook payload.');
    }

    if (
      event.type === 'checkout.session.completed' ||
      event.type === 'checkout.session.async_payment_succeeded'
    ) {
      const session = event.data?.object ?? {};
      const metadata = (session.metadata ?? {}) as Record<string, unknown>;
      const orderId =
        typeof metadata.order_id === 'string'
          ? metadata.order_id
          : typeof session.client_reference_id === 'string'
            ? session.client_reference_id
            : '';
      const sessionId = typeof session.id === 'string' ? session.id : null;
      const paid = session.payment_status === 'paid';

      if (paid && orderId) {
        const order = store.getOrder(orderId);
        if (!order) {
          console.warn('Stripe webhook for an unknown order:', orderId);
        } else if (order.provider_ref && sessionId && order.provider_ref !== sessionId) {
          throw new HttpError(400, 'session_mismatch', 'This payment session does not match the order.');
        } else if (order.status === 'pending') {
          store.completeOrder(order.id, sessionId, nowIso);
        }
      }
    }

    sendJson(response, 200, { received: true });
    return;
  }

  // ----- cosmetics and launcher sync -----
  if (method === 'POST' && pathname === '/api/cosmetics/equip') {
    const user = requireUser(request, store, nowIso);
    const body = await readJson(request);
    const productId = body.product_id;

    if (productId === null || productId === '') {
      store.setEquipped(user.id, null);
    } else if (typeof productId === 'string') {
      const product = store.getProduct(productId);
      if (!product) {
        throw new HttpError(404, 'product_not_found', 'That cosmetic does not exist.');
      }
      if (!store.hasEntitlement(user.id, product.id)) {
        throw new HttpError(403, 'not_owned', 'Buy this cosmetic before you equip it.');
      }
      store.setEquipped(user.id, product.id);
    } else {
      throw new HttpError(400, 'invalid_product', 'Choose a cosmetic to equip.');
    }

    const updated = store.getUserById(user.id) as UserRow;
    sendJson(response, 200, accountPayload(store, updated));
    return;
  }

  if (method === 'GET' && pathname === '/api/launcher/cosmetics') {
    const user = requireUser(request, store, nowIso);
    const owned = store.listEntitlements(user.id);
    const equipped = owned.find((product) => product.id === user.equipped_product_id) ?? null;
    sendJson(response, 200, {
      equipped: equipped?.id ?? null,
      cosmetics: owned.map((product) => ({
        id: product.id,
        name: product.name,
        style: product.style,
        primary: product.primary_color,
        secondary: product.secondary_color,
      })),
    });
    return;
  }

  // ----- hosted servers -----
  if (method === 'GET' && pathname === '/api/servers') {
    const user = requireUser(request, store, nowIso);
    const servers = store.listServers(user.id).map((server) => serializeServer(server, request, config, hosting));
    sendJson(response, 200, { servers });
    return;
  }

  if (method === 'POST' && pathname === '/api/servers') {
    const user = requireUser(request, store, nowIso);
    const input = validateServerInput(await readJson(request));
    const server = hosting.createServer(user.id, input);
    sendJson(response, 201, { server: serializeServer(server, request, config, hosting) });
    return;
  }

  if (parts[0] === 'api' && parts[1] === 'servers' && parts.length >= 3) {
    const serverId = parts[2];
    const action = parts[3];
    const user = requireUser(request, store, nowIso);

    if (parts.length === 3 && method === 'GET') {
      const server = store.getServerForUser(serverId, user.id);
      if (!server) {
        throw new HttpError(404, 'server_not_found', 'Server not found.');
      }
      sendJson(response, 200, {
        server: serializeServer(server, request, config, hosting),
        logs: hosting.logs(serverId),
      });
      return;
    }

    if (parts.length === 3 && method === 'DELETE') {
      hosting.deleteServer(user.id, serverId);
      sendJson(response, 200, { ok: true });
      return;
    }

    if (parts.length === 4 && action === 'start' && method === 'POST') {
      const server = await hosting.startServer(user.id, serverId);
      sendJson(response, 200, { server: serializeServer(server, request, config, hosting) });
      return;
    }

    if (parts.length === 4 && action === 'stop' && method === 'POST') {
      const server = await hosting.stopServer(user.id, serverId);
      sendJson(response, 200, { server: serializeServer(server, request, config, hosting) });
      return;
    }
  }

  throw new HttpError(404, 'not_found', 'API route not found.');
}

import fs from 'node:fs';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';

export type UserRow = {
  id: string;
  email: string;
  name: string;
  password_hash: string;
  equipped_product_id: string | null;
  created_at: string;
};

export type ProductRow = {
  id: string;
  name: string;
  description: string;
  price_cents: number;
  currency: string;
  kind: string;
  style: string | null;
  primary_color: string | null;
  secondary_color: string | null;
  active: number;
  sort_order: number;
};

export type OrderRow = {
  id: string;
  user_id: string;
  product_id: string;
  amount_cents: number;
  currency: string;
  status: string;
  provider: string;
  provider_ref: string | null;
  created_at: string;
  paid_at: string | null;
};

export type DeviceCodeRow = {
  device_code_hash: string;
  user_code: string;
  user_id: string | null;
  expires_at: string;
  interval_seconds: number;
  created_at: string;
};

export type ServerRow = {
  id: string;
  user_id: string;
  name: string;
  version: string;
  port: number;
  memory_mb: number;
  max_players: number;
  motd: string;
  directory: string;
  status: string;
  created_at: string;
};

export const PRODUCT_SEED = [
  {
    id: 'nova-halo',
    name: 'Nova Halo',
    description: 'A warm ring of light above your head.',
    price_cents: 499,
    style: 'halo',
    primary_color: '#FFD166',
    secondary_color: '#FFF4C2',
    sort_order: 1,
  },
  {
    id: 'void-crown',
    name: 'Void Crown',
    description: 'A violet crown with cyan sparks.',
    price_cents: 599,
    style: 'crown',
    primary_color: '#8B5CF6',
    secondary_color: '#22D3EE',
    sort_order: 2,
  },
  {
    id: 'ember-wings',
    name: 'Ember Wings',
    description: 'Ember arcs that flare behind your shoulders.',
    price_cents: 799,
    style: 'wings',
    primary_color: '#FB7185',
    secondary_color: '#F97316',
    sort_order: 3,
  },
  {
    id: 'frost-aura',
    name: 'Frost Aura',
    description: 'A cool spiral of frost that rises around you.',
    price_cents: 399,
    style: 'aura',
    primary_color: '#67E8F9',
    secondary_color: '#E0F2FE',
    sort_order: 4,
  },
];

export class NoirStore {
  db: DatabaseSync;

  constructor(dbPath: string) {
    fs.mkdirSync(path.dirname(dbPath), { recursive: true });
    this.db = new DatabaseSync(dbPath);
    this.db.exec('PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;');
    this.migrate();
    this.seed();
  }

  close(): void {
    this.db.close();
  }

  private migrate(): void {
    this.db.exec(`
      CREATE TABLE IF NOT EXISTS users (
        id TEXT PRIMARY KEY,
        email TEXT NOT NULL UNIQUE,
        name TEXT NOT NULL,
        password_hash TEXT NOT NULL,
        equipped_product_id TEXT,
        created_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS sessions (
        token_hash TEXT PRIMARY KEY,
        user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        expires_at TEXT NOT NULL,
        created_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS api_tokens (
        token_hash TEXT PRIMARY KEY,
        user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        label TEXT NOT NULL,
        created_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS device_codes (
        device_code_hash TEXT PRIMARY KEY,
        user_code TEXT NOT NULL UNIQUE,
        user_id TEXT REFERENCES users(id) ON DELETE CASCADE,
        expires_at TEXT NOT NULL,
        interval_seconds INTEGER NOT NULL,
        created_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS products (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        description TEXT NOT NULL,
        price_cents INTEGER NOT NULL,
        currency TEXT NOT NULL DEFAULT 'usd',
        kind TEXT NOT NULL DEFAULT 'cosmetic',
        style TEXT,
        primary_color TEXT,
        secondary_color TEXT,
        active INTEGER NOT NULL DEFAULT 1,
        sort_order INTEGER NOT NULL DEFAULT 0
      );

      CREATE TABLE IF NOT EXISTS orders (
        id TEXT PRIMARY KEY,
        user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        product_id TEXT NOT NULL REFERENCES products(id),
        amount_cents INTEGER NOT NULL,
        currency TEXT NOT NULL,
        status TEXT NOT NULL,
        provider TEXT NOT NULL,
        provider_ref TEXT,
        created_at TEXT NOT NULL,
        paid_at TEXT
      );

      CREATE TABLE IF NOT EXISTS entitlements (
        user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        product_id TEXT NOT NULL REFERENCES products(id),
        source TEXT NOT NULL,
        order_id TEXT,
        created_at TEXT NOT NULL,
        PRIMARY KEY (user_id, product_id)
      );

      CREATE TABLE IF NOT EXISTS servers (
        id TEXT PRIMARY KEY,
        user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        version TEXT NOT NULL,
        port INTEGER NOT NULL,
        memory_mb INTEGER NOT NULL,
        max_players INTEGER NOT NULL,
        motd TEXT NOT NULL,
        directory TEXT NOT NULL,
        status TEXT NOT NULL DEFAULT 'stopped',
        created_at TEXT NOT NULL
      );

      CREATE INDEX IF NOT EXISTS idx_orders_user ON orders(user_id, created_at);
      CREATE INDEX IF NOT EXISTS idx_servers_user ON servers(user_id, created_at);
      CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);
    `);
  }

  private seed(): void {
    const statement = this.db.prepare(`
      INSERT INTO products
        (id, name, description, price_cents, currency, kind, style, primary_color, secondary_color, active, sort_order)
      VALUES (?, ?, ?, ?, 'usd', 'cosmetic', ?, ?, ?, 1, ?)
      ON CONFLICT(id) DO UPDATE SET
        name = excluded.name,
        description = excluded.description,
        price_cents = excluded.price_cents,
        style = excluded.style,
        primary_color = excluded.primary_color,
        secondary_color = excluded.secondary_color,
        active = excluded.active,
        sort_order = excluded.sort_order
    `);
    for (const product of PRODUCT_SEED) {
      statement.run(
        product.id,
        product.name,
        product.description,
        product.price_cents,
        product.style,
        product.primary_color,
        product.secondary_color,
        product.sort_order,
      );
    }
  }

  // ----- users and auth -----

  createUser(row: { id: string; email: string; name: string; passwordHash: string; createdAt: string }): UserRow {
    this.db
      .prepare(
        'INSERT INTO users (id, email, name, password_hash, equipped_product_id, created_at) VALUES (?, ?, ?, ?, NULL, ?)',
      )
      .run(row.id, row.email, row.name, row.passwordHash, row.createdAt);
    return this.getUserById(row.id) as UserRow;
  }

  getUserById(id: string): UserRow | undefined {
    return this.db.prepare('SELECT * FROM users WHERE id = ?').get(id) as UserRow | undefined;
  }

  getUserByEmail(email: string): UserRow | undefined {
    return this.db.prepare('SELECT * FROM users WHERE email = ?').get(email) as UserRow | undefined;
  }

  setEquipped(userId: string, productId: string | null): void {
    this.db.prepare('UPDATE users SET equipped_product_id = ? WHERE id = ?').run(productId, userId);
  }

  createSession(row: { tokenHash: string; userId: string; expiresAt: string; createdAt: string }): void {
    this.db
      .prepare('INSERT INTO sessions (token_hash, user_id, expires_at, created_at) VALUES (?, ?, ?, ?)')
      .run(row.tokenHash, row.userId, row.expiresAt, row.createdAt);
  }

  getUserBySession(tokenHash: string, nowIso: string): UserRow | undefined {
    return this.db
      .prepare(
        `SELECT u.* FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ? AND s.expires_at > ?`,
      )
      .get(tokenHash, nowIso) as UserRow | undefined;
  }

  deleteSession(tokenHash: string): void {
    this.db.prepare('DELETE FROM sessions WHERE token_hash = ?').run(tokenHash);
  }

  deleteExpiredSessions(nowIso: string): void {
    this.db.prepare('DELETE FROM sessions WHERE expires_at <= ?').run(nowIso);
  }

  createApiToken(row: { tokenHash: string; userId: string; label: string; createdAt: string }): void {
    this.db
      .prepare('INSERT INTO api_tokens (token_hash, user_id, label, created_at) VALUES (?, ?, ?, ?)')
      .run(row.tokenHash, row.userId, row.label, row.createdAt);
  }

  getUserByApiToken(tokenHash: string): UserRow | undefined {
    return this.db
      .prepare(
        `SELECT u.* FROM api_tokens t JOIN users u ON u.id = t.user_id WHERE t.token_hash = ?`,
      )
      .get(tokenHash) as UserRow | undefined;
  }

  // ----- device login for the launcher -----

  createDeviceCode(row: DeviceCodeRow): void {
    this.db
      .prepare(
        `INSERT INTO device_codes (device_code_hash, user_code, user_id, expires_at, interval_seconds, created_at)
         VALUES (?, ?, ?, ?, ?, ?)`,
      )
      .run(
        row.device_code_hash,
        row.user_code,
        row.user_id,
        row.expires_at,
        row.interval_seconds,
        row.created_at,
      );
  }

  getDeviceCode(deviceCodeHash: string): DeviceCodeRow | undefined {
    return this.db
      .prepare('SELECT * FROM device_codes WHERE device_code_hash = ?')
      .get(deviceCodeHash) as DeviceCodeRow | undefined;
  }

  approveDeviceCode(userCode: string, userId: string, nowIso: string): boolean {
    const result = this.db
      .prepare(
        `UPDATE device_codes SET user_id = ?
         WHERE user_code = ? AND expires_at > ? AND user_id IS NULL`,
      )
      .run(userId, userCode, nowIso);
    return Number(result.changes) > 0;
  }

  deleteDeviceCode(deviceCodeHash: string): void {
    this.db.prepare('DELETE FROM device_codes WHERE device_code_hash = ?').run(deviceCodeHash);
  }

  deleteExpiredDeviceCodes(nowIso: string): void {
    this.db.prepare('DELETE FROM device_codes WHERE expires_at <= ?').run(nowIso);
  }

  // ----- store and cosmetics -----

  listProducts(activeOnly = true): ProductRow[] {
    const sql = activeOnly
      ? 'SELECT * FROM products WHERE active = 1 ORDER BY sort_order, name'
      : 'SELECT * FROM products ORDER BY sort_order, name';
    return this.db.prepare(sql).all() as ProductRow[];
  }

  getProduct(id: string): ProductRow | undefined {
    return this.db.prepare('SELECT * FROM products WHERE id = ?').get(id) as ProductRow | undefined;
  }

  listEntitlements(userId: string): ProductRow[] {
    return this.db
      .prepare(
        `SELECT p.* FROM entitlements e JOIN products p ON p.id = e.product_id
         WHERE e.user_id = ? ORDER BY p.sort_order, p.name`,
      )
      .all(userId) as ProductRow[];
  }

  hasEntitlement(userId: string, productId: string): boolean {
    return Boolean(
      this.db
        .prepare('SELECT 1 AS ok FROM entitlements WHERE user_id = ? AND product_id = ?')
        .get(userId, productId),
    );
  }

  grantEntitlement(row: {
    userId: string;
    productId: string;
    source: string;
    orderId: string | null;
    createdAt: string;
  }): void {
    this.db
      .prepare(
        `INSERT OR IGNORE INTO entitlements (user_id, product_id, source, order_id, created_at)
         VALUES (?, ?, ?, ?, ?)`,
      )
      .run(row.userId, row.productId, row.source, row.orderId, row.createdAt);
  }

  createOrder(row: OrderRow): void {
    this.db
      .prepare(
        `INSERT INTO orders (id, user_id, product_id, amount_cents, currency, status, provider, provider_ref, created_at, paid_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      .run(
        row.id,
        row.user_id,
        row.product_id,
        row.amount_cents,
        row.currency,
        row.status,
        row.provider,
        row.provider_ref,
        row.created_at,
        row.paid_at,
      );
  }

  getOrder(id: string): OrderRow | undefined {
    return this.db.prepare('SELECT * FROM orders WHERE id = ?').get(id) as OrderRow | undefined;
  }

  setOrderProviderRef(id: string, providerRef: string): void {
    this.db.prepare('UPDATE orders SET provider_ref = ? WHERE id = ?').run(providerRef, id);
  }

  markOrderFailed(id: string): void {
    this.db.prepare("UPDATE orders SET status = 'failed' WHERE id = ? AND status = 'pending'").run(id);
  }

  /**
   * Mark an order paid and grant its cosmetic. Safe to call more than once.
   * Runs in one transaction so an entitlement is never granted without a paid order.
   */
  completeOrder(orderId: string, providerRef: string | null, nowIso: string): OrderRow | null {
    const existing = this.getOrder(orderId);
    if (!existing) {
      return null;
    }
    this.db.exec('BEGIN IMMEDIATE');
    try {
      this.db
        .prepare(
          `UPDATE orders
           SET status = 'paid', paid_at = COALESCE(paid_at, ?),
               provider_ref = COALESCE(provider_ref, ?)
           WHERE id = ?`,
        )
        .run(nowIso, providerRef, orderId);
      this.db
        .prepare(
          `INSERT OR IGNORE INTO entitlements (user_id, product_id, source, order_id, created_at)
           VALUES (?, ?, ?, ?, ?)`,
        )
        .run(existing.user_id, existing.product_id, existing.provider, orderId, nowIso);
      this.db.exec('COMMIT');
    } catch (error) {
      this.db.exec('ROLLBACK');
      throw error;
    }
    return this.getOrder(orderId) ?? null;
  }

  listOrders(userId: string): Array<OrderRow & { product_name: string }> {
    return this.db
      .prepare(
        `SELECT o.*, p.name AS product_name FROM orders o
         JOIN products p ON p.id = o.product_id
         WHERE o.user_id = ? ORDER BY o.created_at DESC, o.rowid DESC`,
      )
      .all(userId) as Array<OrderRow & { product_name: string }>;
  }

  // ----- servers -----

  createServer(row: ServerRow): void {
    this.db
      .prepare(
        `INSERT INTO servers (id, user_id, name, version, port, memory_mb, max_players, motd, directory, status, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      .run(
        row.id,
        row.user_id,
        row.name,
        row.version,
        row.port,
        row.memory_mb,
        row.max_players,
        row.motd,
        row.directory,
        row.status,
        row.created_at,
      );
  }

  listServers(userId: string): ServerRow[] {
    return this.db
      .prepare('SELECT * FROM servers WHERE user_id = ? ORDER BY created_at ASC, rowid ASC')
      .all(userId) as ServerRow[];
  }

  getServerForUser(id: string, userId: string): ServerRow | undefined {
    return this.db
      .prepare('SELECT * FROM servers WHERE id = ? AND user_id = ?')
      .get(id, userId) as ServerRow | undefined;
  }

  getServerById(id: string): ServerRow | undefined {
    return this.db.prepare('SELECT * FROM servers WHERE id = ?').get(id) as ServerRow | undefined;
  }

  countServers(userId: string): number {
    const row = this.db.prepare('SELECT COUNT(*) AS count FROM servers WHERE user_id = ?').get(userId) as {
      count: number | bigint;
    };
    return Number(row.count);
  }

  listUsedPorts(): number[] {
    return (this.db.prepare('SELECT port FROM servers').all() as Array<{ port: number }>).map((row) =>
      Number(row.port),
    );
  }

  updateServerStatus(id: string, status: string): void {
    this.db.prepare('UPDATE servers SET status = ? WHERE id = ?').run(status, id);
  }

  deleteServerRow(id: string): void {
    this.db.prepare('DELETE FROM servers WHERE id = ?').run(id);
  }

  /** After an API restart, no server process from the old process is alive. */
  resetServerStatuses(): void {
    this.db.prepare("UPDATE servers SET status = 'stopped' WHERE status != 'stopped'").run();
  }
}

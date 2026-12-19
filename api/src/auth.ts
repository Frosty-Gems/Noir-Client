import { createHash, createHmac, randomBytes, scryptSync, timingSafeEqual } from 'node:crypto';
import { HttpError } from './errors.ts';

const SCRYPT_N = 16384;
const SCRYPT_R = 8;
const SCRYPT_P = 1;
const SCRYPT_KEYLEN = 64;
const SCRYPT_MAXMEM = 64 * 1024 * 1024;
const EMAIL_PATTERN = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
const USER_CODE_ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';

export function normalizeEmail(input: unknown): string {
  if (typeof input !== 'string') {
    throw new HttpError(400, 'invalid_email', 'Enter a valid email address.');
  }
  const email = input.trim().toLowerCase();
  if (email.length === 0 || email.length > 254 || !EMAIL_PATTERN.test(email)) {
    throw new HttpError(400, 'invalid_email', 'Enter a valid email address.');
  }
  return email;
}

export function validateName(input: unknown): string {
  if (typeof input !== 'string') {
    throw new HttpError(400, 'invalid_name', 'Enter a display name (1 to 32 characters).');
  }
  const name = input.trim().replace(/\s+/g, ' ');
  if (name.length === 0 || [...name].length > 32 || /[\u0000-\u001f\u007f]/.test(name)) {
    throw new HttpError(400, 'invalid_name', 'Enter a display name (1 to 32 characters).');
  }
  return name;
}

export function validatePassword(input: unknown): string {
  if (typeof input !== 'string' || input.length < 8) {
    throw new HttpError(400, 'invalid_password', 'Use a password with at least 8 characters.');
  }
  if (input.length > 200) {
    throw new HttpError(400, 'invalid_password', 'That password is too long.');
  }
  return input;
}

export function hashPassword(password: string): string {
  const salt = randomBytes(16);
  const derived = scryptSync(password.normalize('NFKC'), salt, SCRYPT_KEYLEN, {
    N: SCRYPT_N,
    r: SCRYPT_R,
    p: SCRYPT_P,
    maxmem: SCRYPT_MAXMEM,
  });
  return `scrypt$${SCRYPT_N}$${SCRYPT_R}$${SCRYPT_P}$${salt.toString('base64url')}$${derived.toString('base64url')}`;
}

export function verifyPassword(password: string, stored: string): boolean {
  try {
    const parts = stored.split('$');
    if (parts.length !== 6 || parts[0] !== 'scrypt') {
      return false;
    }
    const n = Number(parts[1]);
    const r = Number(parts[2]);
    const p = Number(parts[3]);
    if (!Number.isFinite(n) || !Number.isFinite(r) || !Number.isFinite(p)) {
      return false;
    }
    const salt = Buffer.from(parts[4], 'base64url');
    const expected = Buffer.from(parts[5], 'base64url');
    const derived = scryptSync(password.normalize('NFKC'), salt, expected.length, {
      N: n,
      r,
      p,
      maxmem: SCRYPT_MAXMEM,
    });
    return derived.length === expected.length && timingSafeEqual(derived, expected);
  } catch {
    return false;
  }
}

export function createToken(bytes = 32): string {
  return randomBytes(bytes).toString('base64url');
}

export function createApiToken(): string {
  return `noir_${createToken(32)}`;
}

export function hashToken(token: string): string {
  return createHash('sha256').update(token, 'utf8').digest('hex');
}

export function generateUserCode(): string {
  let raw = '';
  for (let index = 0; index < 8; index += 1) {
    raw += USER_CODE_ALPHABET[randomBytes(1)[0] % USER_CODE_ALPHABET.length];
  }
  return `${raw.slice(0, 4)}-${raw.slice(4)}`;
}

/** Accept "abcd efgh" or "ABCD-EFGH" and return "ABCD-EFGH". */
export function normalizeUserCode(input: unknown): string {
  if (typeof input !== 'string') {
    return '';
  }
  const raw = input.toUpperCase().replace(/[^A-Z0-9]/g, '');
  if (raw.length !== 8) {
    return '';
  }
  return `${raw.slice(0, 4)}-${raw.slice(4)}`;
}

/**
 * Verify a Stripe-Signature header against the raw request body.
 * Header format: t=timestamp,v1=signature[,v1=...].
 */
export function verifyStripeSignature(
  rawBody: Buffer,
  header: string | undefined,
  secret: string,
  nowSeconds = Math.floor(Date.now() / 1000),
  toleranceSeconds = 300,
): boolean {
  if (!header || !secret) {
    return false;
  }
  const timestampPart = header
    .split(',')
    .map((part) => part.trim())
    .find((part) => part.startsWith('t='));
  if (!timestampPart) {
    return false;
  }
  const timestamp = Number(timestampPart.slice(2));
  if (!Number.isInteger(timestamp) || Math.abs(nowSeconds - timestamp) > toleranceSeconds) {
    return false;
  }
  const signatures = header
    .split(',')
    .map((part) => part.trim())
    .filter((part) => part.startsWith('v1='))
    .map((part) => part.slice(3));
  if (signatures.length === 0) {
    return false;
  }
  const expected = createHmac('sha256', secret)
    .update(`${timestamp}.${rawBody.toString('utf8')}`, 'utf8')
    .digest();
  return signatures.some((candidate) => {
    if (!/^[0-9a-f]{64}$/i.test(candidate)) {
      return false;
    }
    const supplied = Buffer.from(candidate, 'hex');
    return supplied.length === expected.length && timingSafeEqual(supplied, expected);
  });
}

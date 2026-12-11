/**
 * Exchange configuration, read once at startup from the environment.
 *
 * Secrets arrive as docker secrets (technical_document.md §6): each `NAME`
 * may instead be given as `NAME_FILE`, a path such as `/run/secrets/...`,
 * which wins over the plain variable. The names match the engine's
 * publisher (`engine::publish`), so one pair of secrets serves both sides.
 * Secret values are never logged or included in errors.
 */

import { readFileSync } from 'node:fs';

/** Minimum HMAC key length in bytes, as the engine enforces. */
export const MIN_KEY_BYTES = 32;

export interface ExchangeConfig {
  /** Interface both listeners bind to. Localhost by default (§6). */
  host: string;
  /** Engine → exchange ingestion listener (internal network only). */
  ingestPort: number;
  /** Operator admin listener (published to the host's loopback only). */
  adminPort: number;
  /** Bearer token the engine presents. */
  publishToken: string;
  /** HMAC-SHA256 key the engine signs batches with. */
  publishKey: string;
}

export class ConfigError extends Error {}

type Env = Record<string, string | undefined>;

function secret(env: Env, name: string): string {
  const file = env[`${name}_FILE`];
  let value: string | undefined;
  if (file !== undefined && file.trim() !== '') {
    try {
      value = readFileSync(file.trim(), 'utf8');
    } catch {
      throw new ConfigError(`cannot read ${name}_FILE`);
    }
  } else {
    value = env[name];
  }
  value = value?.trim() ?? '';
  if (value === '') {
    throw new ConfigError(`${name} (or ${name}_FILE) is required`);
  }
  return value;
}

function port(env: Env, name: string, fallback: number): number {
  const raw = env[name];
  if (raw === undefined || raw === '') return fallback;
  const n = Number(raw);
  if (!Number.isInteger(n) || n < 1 || n > 65535) {
    throw new ConfigError(`${name} must be a TCP port`);
  }
  return n;
}

/** Read and validate the configuration from `env` (default: the process). */
export function loadConfig(env: Env = process.env): ExchangeConfig {
  const publishKey = secret(env, 'FWM_PUBLISH_KEY');
  if (Buffer.byteLength(publishKey, 'utf8') < MIN_KEY_BYTES) {
    throw new ConfigError(`FWM_PUBLISH_KEY must be at least ${MIN_KEY_BYTES} bytes`);
  }
  const config: ExchangeConfig = {
    host: env.EXCHANGE_HOST?.trim() || '127.0.0.1',
    ingestPort: port(env, 'EXCHANGE_INGEST_PORT', 8081),
    adminPort: port(env, 'EXCHANGE_ADMIN_PORT', 8080),
    publishToken: secret(env, 'FWM_PUBLISH_TOKEN'),
    publishKey,
  };
  if (config.ingestPort === config.adminPort) {
    throw new ConfigError('EXCHANGE_INGEST_PORT and EXCHANGE_ADMIN_PORT must differ');
  }
  return config;
}

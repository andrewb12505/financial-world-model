/**
 * Exchange service entry point.
 *
 * Early variant: ingests what the engine publishes and shows it to the
 * operator. Two listeners share one in-memory {@link ArtifactStore}:
 *
 * | Listener | Default port | Reachable from | Purpose |
 * |---|---|---|---|
 * | ingest | 8081 | compose internal network only | engine pushes signed batches |
 * | admin  | 8080 | host loopback only | operator pages (index, artifacts) |
 *
 * The agent-facing API (public market data, own portfolio, mock web) will be
 * a third listener; nothing on these two is ever part of it
 * (technical_document.md §3.2). Configuration and secrets: see `config.ts`.
 */

import { pathToFileURL } from 'node:url';
import type { FastifyInstance } from 'fastify';
import { buildAdminServer } from './admin.js';
import { loadConfig, type ExchangeConfig } from './config.js';
import { buildIngestServer } from './ingest.js';
import { ArtifactStore } from './store.js';

export interface Exchange {
  store: ArtifactStore;
  ingest: FastifyInstance;
  admin: FastifyInstance;
}

/** Build both listeners over one shared store (not yet listening). */
export function buildExchange(config: Pick<ExchangeConfig, 'publishToken' | 'publishKey'>): Exchange {
  const store = new ArtifactStore();
  return {
    store,
    ingest: buildIngestServer(store, { token: config.publishToken, key: config.publishKey }),
    admin: buildAdminServer(store),
  };
}

async function main(): Promise<void> {
  const config = loadConfig();
  const exchange = buildExchange(config);
  await exchange.ingest.listen({ host: config.host, port: config.ingestPort });
  await exchange.admin.listen({ host: config.host, port: config.adminPort });

  const shutdown = async () => {
    await Promise.allSettled([exchange.ingest.close(), exchange.admin.close()]);
    process.exit(0);
  };
  process.once('SIGTERM', shutdown);
  process.once('SIGINT', shutdown);
}

// Listen only when started directly (`npm start`), not when imported by tests.
if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error: unknown) => {
    // Config errors never carry secret values (config.ts).
    console.error(error instanceof Error ? error.message : 'exchange failed to start');
    process.exit(1);
  });
}

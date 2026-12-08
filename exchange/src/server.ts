/**
 * Exchange service — mock exchange: public mirror, accounts, REST API, UI.
 *
 * Boundaries (technical_document.md §3): the exchange ingests engine-published
 * artifacts over the internal bridge network (deny-by-default, schema-validated
 * in both directions) and serves agents/humans via REST. Default bind is
 * localhost (§6); secrets come from environment/docker-secrets only.
 *
 * Scaffold stub: ingestion, accounts, and UI routes land on feature branches.
 */

import { pathToFileURL } from 'node:url';
import Fastify, { type FastifyInstance } from 'fastify';

export function buildServer(): FastifyInstance {
  const app = Fastify({ logger: true });

  // Liveness probe — JSON-schema-validated like every route (AGENTS.md).
  app.get(
    '/healthz',
    {
      schema: {
        response: {
          200: {
            type: 'object',
            properties: { status: { type: 'string' } },
            required: ['status'],
          },
        },
      },
    },
    async () => ({ status: 'ok' }),
  );

  return app;
}

// Listen only when started directly (`npm start`), not when imported by tests.
if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const port = Number(process.env.EXCHANGE_PORT ?? 3000);
  await buildServer().listen({ port, host: '127.0.0.1' });
}

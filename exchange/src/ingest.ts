/**
 * Engine → exchange ingestion (technical_document.md §3.1, §4.2).
 *
 * Its own listener, reachable only on the compose stack's internal network;
 * never published to the host and never part of the agent's API. The engine
 * pushes signed `DocumentBatch`es here (`engine::publish`).
 *
 * Order of checks, cheapest trust first:
 * 1. bearer token and HMAC-SHA256 signature over the **raw** body, before
 *    the body is parsed at all (401 on failure);
 * 2. JSON parse, then strict schema validation: unknown fields are rejected,
 *    not stripped; URLs must be on reserved `.example` hosts (400);
 * 3. integrity: each document's `html_sha256` matches its HTML, and nothing
 *    is published after the batch's `as_of` (422);
 * 4. sequence and uniqueness rules of {@link ArtifactStore} (409).
 *
 * Any 2xx acknowledges the batch; a duplicate re-send is acknowledged too.
 */

import { createHash, createHmac, timingSafeEqual } from 'node:crypto';
import Fastify, { type FastifyInstance, type FastifyServerOptions } from 'fastify';
import type { ArtifactStore, DocumentBatch } from './store.js';

/** Where the engine POSTs batches. */
export const INGEST_PATH = '/internal/v1/batches';

/** Largest accepted batch body. */
export const BODY_LIMIT = 64 * 1024 * 1024;

declare module 'fastify' {
  interface FastifyRequest {
    /** Hex SHA-256 of the raw request body (set by the ingest parser). */
    bodySha256?: string;
  }
}

export interface IngestSecrets {
  token: string;
  key: string;
}

/** Strict validation: reject unknown fields, never coerce or default. */
export const STRICT_AJV: FastifyServerOptions['ajv'] = {
  customOptions: { removeAdditional: false, coerceTypes: false, useDefaults: false },
};

const ISO_UTC = '^\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}Z$';

const documentSchema = {
  type: 'object',
  additionalProperties: false,
  required: ['document_id', 'url', 'channel', 'published_at', 'html', 'html_sha256'],
  properties: {
    document_id: { type: 'integer', minimum: 0 },
    // Reserved names only (technical_document.md §3.4).
    url: {
      type: 'string',
      maxLength: 2048,
      pattern: '^https://[a-z0-9-]+(\\.[a-z0-9-]+)*\\.example/[^\\s"<>]*$',
    },
    channel: {
      type: 'string',
      enum: ['WireJournalism', 'CorporatePR', 'SocialMedia', 'OfficialFiling'],
    },
    published_at: { type: 'string', pattern: ISO_UTC },
    html: { type: 'string' },
    html_sha256: { type: 'string', pattern: '^[0-9a-f]{64}$' },
  },
} as const;

const batchSchema = {
  type: 'object',
  additionalProperties: false,
  required: ['sequence', 'as_of', 'documents'],
  properties: {
    sequence: { type: 'integer', minimum: 1 },
    as_of: { type: 'string', pattern: ISO_UTC },
    documents: { type: 'array', minItems: 1, maxItems: 100_000, items: documentSchema },
  },
} as const;

function sha256(data: Buffer | string): Buffer {
  return createHash('sha256').update(data).digest();
}

/** Constant-time string equality (hashing first equalizes lengths). */
function sameSecret(a: string, b: string): boolean {
  return timingSafeEqual(sha256(a), sha256(b));
}

/** Does `header` carry a valid `sha256=<hex>` HMAC of `body` under `key`? */
export function validSignature(key: string, body: Buffer, header: string | undefined): boolean {
  const hex = header?.startsWith('sha256=') ? header.slice('sha256='.length) : '';
  if (!/^[0-9a-f]{64}$/.test(hex)) return false;
  const expected = createHmac('sha256', key).update(body).digest();
  return timingSafeEqual(expected, Buffer.from(hex, 'hex'));
}

function httpError(statusCode: number, message: string): Error & { statusCode: number } {
  return Object.assign(new Error(message), { statusCode });
}

export function buildIngestServer(
  store: ArtifactStore,
  secrets: IngestSecrets,
  options: FastifyServerOptions = {},
): FastifyInstance {
  const app = Fastify({ logger: true, bodyLimit: BODY_LIMIT, ...options, ajv: STRICT_AJV });

  // Authenticate the raw bytes before anything parses them.
  app.removeContentTypeParser('application/json');
  app.addContentTypeParser('application/json', { parseAs: 'buffer' }, (req, body, done) => {
    const raw = body as Buffer;
    const auth = req.headers.authorization ?? '';
    const signature = req.headers['x-fwm-signature'];
    if (
      !sameSecret(auth, `Bearer ${secrets.token}`) ||
      !validSignature(secrets.key, raw, typeof signature === 'string' ? signature : undefined)
    ) {
      done(httpError(401, 'unauthorized'), undefined);
      return;
    }
    req.bodySha256 = sha256(raw).toString('hex');
    try {
      done(null, JSON.parse(raw.toString('utf8')));
    } catch {
      done(httpError(400, 'body is not valid JSON'), undefined);
    }
  });

  // Errors never echo internal state; 4xx keep a short reason for the
  // engine's logs.
  app.setErrorHandler((error: Error & { statusCode?: number; validation?: unknown }, _req, reply) => {
    const status = error.validation !== undefined ? 400 : (error.statusCode ?? 500);
    if (status >= 500) {
      app.log.error(error);
      return reply.code(500).send({ error: 'internal error' });
    }
    return reply.code(status).send({ error: error.message });
  });

  app.get(
    '/healthz',
    {
      schema: {
        response: {
          200: {
            type: 'object',
            additionalProperties: false,
            properties: { status: { type: 'string' } },
            required: ['status'],
          },
        },
      },
    },
    async () => ({ status: 'ok' }),
  );

  app.post<{ Body: DocumentBatch }>(
    INGEST_PATH,
    {
      schema: {
        headers: {
          type: 'object',
          required: ['x-fwm-sequence'],
          properties: { 'x-fwm-sequence': { type: 'string', pattern: '^[1-9][0-9]*$' } },
        },
        body: batchSchema,
      },
    },
    async (req, reply) => {
      const batch = req.body;
      if (req.headers['x-fwm-sequence'] !== String(batch.sequence)) {
        return reply.code(400).send({ error: 'X-FWM-Sequence does not match the body' });
      }
      for (const doc of batch.documents) {
        if (sha256(doc.html).toString('hex') !== doc.html_sha256) {
          return reply.code(422).send({ error: `document ${doc.document_id}: html_sha256 mismatch` });
        }
        if (doc.published_at > batch.as_of) {
          return reply.code(422).send({ error: `document ${doc.document_id}: published after as_of` });
        }
      }
      const result = store.accept(batch, req.bodySha256 ?? '');
      switch (result.status) {
        case 'accepted':
          req.log.info({ sequence: batch.sequence, documents: result.added }, 'batch accepted');
          return reply.code(204).send();
        case 'duplicate':
          req.log.info({ sequence: batch.sequence }, 'duplicate batch acknowledged');
          return reply.code(204).send();
        case 'conflict':
          req.log.warn({ sequence: batch.sequence, reason: result.reason }, 'batch rejected');
          return reply.code(409).send({ error: result.reason });
      }
    },
  );

  return app;
}

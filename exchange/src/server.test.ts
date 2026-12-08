/**
 * Smoke tests for the exchange stub — node:test against the compiled output
 * (`npm test` builds first, then runs `node --test dist/`).
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { buildServer } from './server.js';

test('GET /healthz responds 200 { status: "ok" }', async () => {
  const app = buildServer();
  try {
    const res = await app.inject({ method: 'GET', url: '/healthz' });
    assert.equal(res.statusCode, 200);
    assert.deepEqual(res.json(), { status: 'ok' });
  } finally {
    await app.close();
  }
});

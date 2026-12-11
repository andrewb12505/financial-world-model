/**
 * Ingestion and admin listeners — node:test against the compiled output
 * (`npm test` builds first, then runs `node --test dist/`).
 */

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash, createHmac, randomBytes } from 'node:crypto';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { ADMIN_PAGES } from './admin.js';
import { ConfigError, loadConfig } from './config.js';
import { INGEST_PATH } from './ingest.js';
import { buildExchange, type Exchange } from './server.js';
import type { DocumentBatch, PublishedDocument } from './store.js';

// Fresh per run: no key material in the source.
const TOKEN = randomBytes(16).toString('hex');
const KEY = randomBytes(32).toString('hex');

function exchange(): Exchange {
  const ex = buildExchange({ publishToken: TOKEN, publishKey: KEY });
  ex.ingest.log.level = 'silent';
  ex.admin.log.level = 'silent';
  return ex;
}

async function closeAll(ex: Exchange) {
  await Promise.all([ex.ingest.close(), ex.admin.close()]);
}

function sha(text: string): string {
  return createHash('sha256').update(text).digest('hex');
}

function doc(id: number, title = `Story ${id}`, path = `/news/2026/12/10/story-${id}`): PublishedDocument {
  const html = `<!DOCTYPE html><html><head><title>${title}</title></head><body><h1>${title}</h1><script>window.x=1</script></body></html>`;
  return {
    document_id: id,
    url: `https://www.ledgerlinewire.example${path}`,
    channel: 'WireJournalism',
    published_at: `2026-12-10T0${id % 10}:00:00Z`,
    html,
    html_sha256: sha(html),
  };
}

function batch(sequence: number, docs: PublishedDocument[]): DocumentBatch {
  return { sequence, as_of: '2026-12-10T23:00:00Z', documents: docs };
}

interface Send {
  token?: string;
  key?: string;
  sequence?: string;
}

/** POST `body` (an object or a raw string) signed as the engine would. */
function post(ex: Exchange, body: object | string, opts: Send = {}) {
  const raw = typeof body === 'string' ? body : JSON.stringify(body);
  const seq = opts.sequence ?? String((body as DocumentBatch).sequence ?? 1);
  return ex.ingest.inject({
    method: 'POST',
    url: INGEST_PATH,
    headers: {
      'content-type': 'application/json',
      authorization: `Bearer ${opts.token ?? TOKEN}`,
      'x-fwm-signature': `sha256=${createHmac('sha256', opts.key ?? KEY).update(raw).digest('hex')}`,
      'x-fwm-sequence': seq,
    },
    payload: raw,
  });
}

test('a signed batch is stored and listed', async () => {
  const ex = exchange();
  try {
    const res = await post(ex, batch(1, [doc(1), doc(2)]));
    assert.equal(res.statusCode, 204);
    assert.equal(ex.store.size, 2);
    assert.equal(ex.store.lastSequence, 1);
    const list = await ex.admin.inject({ method: 'GET', url: '/artifacts' });
    assert.equal(list.statusCode, 200);
    assert.match(list.body, /href="\/artifacts\/1">Story 1<\/a>/);
    assert.match(list.body, /https:\/\/www\.ledgerlinewire\.example\/news\/2026\/12\/10\/story-2/);
  } finally {
    await closeAll(ex);
  }
});

test('unauthenticated or tampered batches are rejected before parsing', async () => {
  const ex = exchange();
  try {
    const good = batch(1, [doc(1)]);
    assert.equal((await post(ex, good, { token: 'wrong' })).statusCode, 401);
    assert.equal((await post(ex, good, { key: randomBytes(32).toString('hex') })).statusCode, 401);
    // Not even valid JSON: authentication still answers first.
    assert.equal((await post(ex, '{not json', { token: 'wrong' })).statusCode, 401);
    const unsigned = await ex.ingest.inject({
      method: 'POST',
      url: INGEST_PATH,
      headers: { 'content-type': 'application/json', authorization: `Bearer ${TOKEN}`, 'x-fwm-sequence': '1' },
      payload: JSON.stringify(good),
    });
    assert.equal(unsigned.statusCode, 401);
    assert.doesNotMatch(unsigned.body, new RegExp(TOKEN));
    assert.equal(ex.store.size, 0);
  } finally {
    await closeAll(ex);
  }
});

test('the schema is strict: unknown fields and foreign hosts are rejected', async () => {
  const ex = exchange();
  try {
    const leaky = { ...doc(1), event_id: 7 };
    assert.equal((await post(ex, batch(1, [leaky]))).statusCode, 400);
    assert.equal((await post(ex, { ...batch(1, [doc(1)]), extra: true })).statusCode, 400);
    for (const url of ['https://real-news.com/a', 'http://www.ledgerlinewire.example/a', 'https://x.example']) {
      assert.equal((await post(ex, batch(1, [{ ...doc(1), url }]))).statusCode, 400, url);
    }
    assert.equal((await post(ex, batch(1, [doc(1)]), { sequence: '2' })).statusCode, 400);
    assert.equal((await post(ex, '{bad json')).statusCode, 400);
    assert.equal(ex.store.size, 0);
  } finally {
    await closeAll(ex);
  }
});

test('integrity: hashes must match and nothing may postdate as_of', async () => {
  const ex = exchange();
  try {
    const tampered = { ...doc(1), html: doc(1).html.replace('Story', 'Stroy') };
    assert.equal((await post(ex, batch(1, [tampered]))).statusCode, 422);
    const late = { ...doc(1), published_at: '2026-12-11T00:00:00Z' };
    assert.equal((await post(ex, batch(1, [late]))).statusCode, 422);
    assert.equal(ex.store.size, 0);
  } finally {
    await closeAll(ex);
  }
});

test('re-sends are duplicates; anything else out of sequence conflicts', async () => {
  const ex = exchange();
  try {
    const first = batch(1, [doc(1)]);
    assert.equal((await post(ex, first)).statusCode, 204);
    // The engine re-sends unchanged after a lost acknowledgement.
    assert.equal((await post(ex, first)).statusCode, 204);
    assert.equal(ex.store.size, 1);
    // Same sequence, different body; a gap; a URL reused.
    assert.equal((await post(ex, batch(1, [doc(2)]))).statusCode, 409);
    assert.equal((await post(ex, batch(3, [doc(3)]))).statusCode, 409);
    const reused = { ...doc(4), url: doc(1).url };
    assert.equal((await post(ex, batch(2, [reused]))).statusCode, 409);
    assert.equal(ex.store.size, 1);
    assert.equal((await post(ex, batch(2, [doc(2), doc(3)]))).statusCode, 204);
    assert.equal(ex.store.size, 3);
    assert.equal(ex.store.lastSequence, 2);
  } finally {
    await closeAll(ex);
  }
});

test('the listeners are separate: no admin on ingest, no ingest on admin', async () => {
  const ex = exchange();
  try {
    assert.equal((await ex.ingest.inject({ method: 'GET', url: '/' })).statusCode, 404);
    assert.equal((await ex.ingest.inject({ method: 'GET', url: '/artifacts' })).statusCode, 404);
    const viaAdmin = await ex.admin.inject({
      method: 'POST',
      url: INGEST_PATH,
      headers: { 'content-type': 'application/json' },
      payload: JSON.stringify(batch(1, [doc(1)])),
    });
    assert.equal(viaAdmin.statusCode, 404);
    const health = await ex.ingest.inject({ method: 'GET', url: '/healthz' });
    assert.deepEqual(health.json(), { status: 'ok' });
  } finally {
    await closeAll(ex);
  }
});

test('the admin index links every admin page', async () => {
  const ex = exchange();
  try {
    const res = await ex.admin.inject({ method: 'GET', url: '/' });
    assert.equal(res.statusCode, 200);
    for (const p of ADMIN_PAGES) assert.match(res.body, new RegExp(`href="${p.path}"`));
    assert.match(res.headers['content-security-policy'] as string, /default-src 'none'/);
    assert.equal(res.headers['cache-control'], 'no-store');
  } finally {
    await closeAll(ex);
  }
});

test('artifacts are viewable, sandboxed, and escaped in listings', async () => {
  const ex = exchange();
  try {
    const nasty = doc(1, 'Q&amp;A: &lt;script&gt;alert(1)&lt;/script&gt;');
    assert.equal((await post(ex, batch(1, [nasty]))).statusCode, 204);
    const list = await ex.admin.inject({ method: 'GET', url: '/artifacts' });
    assert.match(list.body, /Q&amp;A: &lt;script&gt;alert\(1\)&lt;\/script&gt;/);
    assert.doesNotMatch(list.body, /<script>alert/);

    const view = await ex.admin.inject({ method: 'GET', url: '/artifacts/1' });
    assert.equal(view.statusCode, 200);
    assert.equal(view.body, nasty.html);
    assert.match(view.headers['content-security-policy'] as string, /^sandbox; default-src 'none'/);
    assert.equal(view.headers['x-content-type-options'], 'nosniff');

    assert.equal((await ex.admin.inject({ method: 'GET', url: '/artifacts/99' })).statusCode, 404);
    assert.equal((await ex.admin.inject({ method: 'GET', url: '/artifacts/abc' })).statusCode, 400);
    assert.equal((await ex.admin.inject({ method: 'GET', url: '/artifacts?x=1' })).statusCode, 400);
    assert.equal((await ex.admin.inject({ method: 'GET', url: '/nope' })).statusCode, 404);
  } finally {
    await closeAll(ex);
  }
});

test('configuration reads docker secrets and never echoes them', () => {
  const dir = mkdtempSync(join(tmpdir(), 'exchange-config-'));
  const keyFile = join(dir, 'key');
  const tokenFile = join(dir, 'token');
  writeFileSync(keyFile, `${KEY}\n`);
  writeFileSync(tokenFile, `${TOKEN}\n`);
  const cfg = loadConfig({ FWM_PUBLISH_KEY_FILE: keyFile, FWM_PUBLISH_TOKEN_FILE: tokenFile, FWM_PUBLISH_KEY: 'ignored' });
  assert.equal(cfg.publishKey, KEY);
  assert.equal(cfg.publishToken, TOKEN);
  assert.equal(cfg.host, '127.0.0.1');
  assert.deepEqual([cfg.ingestPort, cfg.adminPort], [8081, 8080]);

  const short = KEY.slice(0, 10);
  const cases: Record<string, string | undefined>[] = [
    { FWM_PUBLISH_TOKEN: TOKEN },
    { FWM_PUBLISH_KEY: KEY },
    { FWM_PUBLISH_KEY: short, FWM_PUBLISH_TOKEN: TOKEN },
    { FWM_PUBLISH_KEY: KEY, FWM_PUBLISH_TOKEN: TOKEN, EXCHANGE_ADMIN_PORT: '8081' },
    { FWM_PUBLISH_KEY_FILE: join(dir, 'missing'), FWM_PUBLISH_TOKEN: TOKEN },
  ];
  for (const env of cases) {
    assert.throws(
      () => loadConfig(env),
      (e: unknown) =>
        e instanceof ConfigError && !e.message.includes(KEY) && !e.message.includes(TOKEN) && !e.message.includes(short),
    );
  }
});

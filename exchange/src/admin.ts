/**
 * Operator admin pages (technical_document.md §3.2, §6).
 *
 * Their own listener, published only on the host's loopback; never part of
 * the agent's API, never linked from anything the agent can reach. The agent
 * must not see or call any page here. Authentication lands in a later change;
 * until then the separate, loopback-only listener is the boundary.
 *
 * - `/`: the admin index, linking every admin page;
 * - `/artifacts`: every document the engine has published;
 * - `/artifacts/:id`: one document, served under a sandboxing CSP so its
 *   inline scripts never run with the admin origin's privileges.
 */

import Fastify, { type FastifyInstance, type FastifyReply, type FastifyServerOptions } from 'fastify';
import { documentTitle, esc, page } from './html.js';
import { STRICT_AJV } from './ingest.js';
import type { ArtifactStore } from './store.js';

/** Admin pages, as the index lists them. Add new pages here. */
export const ADMIN_PAGES: ReadonlyArray<{ path: string; title: string; about: string }> = [
  { path: '/artifacts', title: 'Artifacts', about: 'Every document the engine has published, with a link to view each.' },
];

const ADMIN_HEADERS = {
  'content-type': 'text/html; charset=utf-8',
  'cache-control': 'no-store',
  'x-content-type-options': 'nosniff',
  'referrer-policy': 'no-referrer',
  'x-frame-options': 'DENY',
  'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
};

/**
 * Engine pages are untrusted markup from the admin's point of view: no
 * scripts, no network, an opaque origin (`sandbox`), inline styles only.
 */
const ARTIFACT_HEADERS = {
  ...ADMIN_HEADERS,
  'content-security-policy':
    "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
};

/** No query parameters on any admin page. */
const NO_QUERY = { type: 'object', additionalProperties: false, properties: {} } as const;

function html(reply: FastifyReply, status: number, body: string, headers = ADMIN_HEADERS) {
  return reply.code(status).headers(headers).send(body);
}

function hostOf(url: string): string {
  return url.slice('https://'.length).split('/')[0] ?? '';
}

export function buildAdminServer(store: ArtifactStore, options: FastifyServerOptions = {}): FastifyInstance {
  const app = Fastify({ logger: true, ...options, ajv: STRICT_AJV });

  app.setErrorHandler((error: Error & { statusCode?: number; validation?: unknown }, _req, reply) => {
    const status = error.validation !== undefined ? 400 : (error.statusCode ?? 500);
    if (status >= 500) app.log.error(error);
    const message = status >= 500 ? 'Something went wrong.' : 'Bad request.';
    return html(reply, status, page('Error', `<p>${esc(message)}</p>`));
  });
  app.setNotFoundHandler((_req, reply) => html(reply, 404, page('Not found', '<p>No such admin page.</p>')));

  app.get('/', { schema: { querystring: NO_QUERY } }, async (_req, reply) => {
    const items = ADMIN_PAGES.map(
      (p) => `<li><a href="${esc(p.path)}">${esc(p.title)}</a> <span class="note">${esc(p.about)}</span></li>`,
    ).join('\n');
    return html(
      reply,
      200,
      page(
        'Exchange admin',
        `<p class="note">Operator pages. Never exposed to agents.</p>
<ul>
${items}
</ul>
<p class="note">Documents received: ${esc(store.size)} · last batch: ${esc(store.lastSequence)}</p>`,
      ),
    );
  });

  app.get('/artifacts', { schema: { querystring: NO_QUERY } }, async (_req, reply) => {
    const docs = store.list();
    const rows = docs
      .map(
        (d) => `<tr><td>${esc(d.document_id)}</td><td>${esc(d.published_at)}</td><td>${esc(d.channel)}</td>
<td>${esc(hostOf(d.url))}</td><td><a href="/artifacts/${esc(d.document_id)}">${esc(documentTitle(d.html) || '(untitled)')}</a><br><code>${esc(d.url)}</code></td><td>${esc(d.sequence)}</td></tr>`,
      )
      .join('\n');
    const body =
      docs.length === 0
        ? '<p>No artifacts received yet.</p>'
        : `<p class="note">${esc(docs.length)} documents, in publication order.</p>
<table>
<thead><tr><th>ID</th><th>Published (UTC)</th><th>Channel</th><th>Site</th><th>Title and URL</th><th>Batch</th></tr></thead>
<tbody>
${rows}
</tbody>
</table>`;
    return html(reply, 200, page('Artifacts', body));
  });

  app.get<{ Params: { id: string } }>(
    '/artifacts/:id',
    {
      schema: {
        querystring: NO_QUERY,
        params: {
          type: 'object',
          additionalProperties: false,
          required: ['id'],
          // Path params arrive as strings; no coercion, so match digits.
          properties: { id: { type: 'string', pattern: '^(0|[1-9][0-9]{0,15})$' } },
        },
      },
    },
    async (req, reply) => {
      const doc = store.get(Number(req.params.id));
      if (doc === undefined) {
        return html(reply, 404, page('Not found', '<p>No artifact with that ID.</p>'));
      }
      return html(reply, 200, doc.html, ARTIFACT_HEADERS);
    },
  );

  return app;
}

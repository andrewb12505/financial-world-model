/**
 * Minimal HTML helpers for the exchange's own pages: escaping and a shared
 * page shell. Plain template strings, no templating dependency; every value
 * interpolated into markup goes through {@link esc}.
 */

const ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
};

/** Escape text for use in HTML content or a quoted attribute. */
export function esc(text: string | number): string {
  return String(text).replace(/[&<>"']/g, (c) => ESCAPES[c] ?? c);
}

/** Decode the few entities that appear in escaped page titles. */
export function decodeEntities(text: string): string {
  return text
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#x27;|&#39;/g, "'")
    .replace(/&#x2F;/g, '/')
    .replace(/&amp;/g, '&');
}

/** The text of a document's `<title>`, or `''`. */
export function documentTitle(html: string): string {
  const m = /<title>([\s\S]*?)<\/title>/i.exec(html);
  return m?.[1] !== undefined ? decodeEntities(m[1].trim()) : '';
}

/** A complete admin page around `body` (already-escaped markup). */
export function page(title: string, body: string): string {
  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="robots" content="noindex, nofollow">
<title>${esc(title)} · Exchange admin</title>
<style>
body{font-family:system-ui,sans-serif;margin:2rem;max-width:72rem;color:#222}
nav a{margin-right:1rem}table{border-collapse:collapse;width:100%}
th,td{text-align:left;padding:.3rem .5rem;border-bottom:1px solid #ddd;vertical-align:top}
th{background:#f4f4f4}code{font-size:.85em;color:#555}.note{color:#666}
</style>
</head>
<body>
<nav><a href="/">Admin</a> <a href="/artifacts">Artifacts</a></nav>
<h1>${esc(title)}</h1>
${body}
</body>
</html>
`;
}

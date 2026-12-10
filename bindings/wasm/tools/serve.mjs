// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// A tiny static file server for the demo and the browser tests: plain files
// with a content type, nothing else. Like GitHub Pages it sends no cross-origin
// isolation headers, so the page cannot use SharedArrayBuffer. It serves the
// repository root, so that the demo, the package and tests/scripts are all reachable.
// Usage: node tools/serve.mjs   (port 8871, or PORT=...), then open /bindings/wasm/demo/
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.wav': 'audio/wav',
  '.aif': 'audio/aiff',
  '.aiff': 'audio/aiff',
  '.json': 'application/json',
  '.f32': 'application/octet-stream',
};

/**
 * Serves the folder `root` on `port`; resolves with the server.
 * @param {number} [port]
 * @param {string} [host]
 * @param {string} [root]
 */
export function serve(port = 8871, host = '127.0.0.1', root = ROOT) {
  const server = createServer(async (req, res) => {
    const path = decodeURIComponent(new URL(req.url ?? '/', 'http://local').pathname);
    const file = normalize(join(root, path.endsWith('/') ? `${path}index.html` : path));
    if (!file.startsWith(root)) {
      res.writeHead(403).end();
      return;
    }
    try {
      const body = await readFile(file);
      res.writeHead(200, { 'Content-Type': TYPES[extname(file)] ?? 'application/octet-stream', 'Content-Length': body.length, 'Cache-Control': 'no-store' });
      res.end(body);
    } catch {
      res.writeHead(404, { 'Content-Type': 'text/plain' }).end('not found');
    }
  });
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, host, () => resolve(server));
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const server = await serve(Number(process.env.PORT) || 8871);
  console.log(`Serving the repository at http://127.0.0.1:${server.address().port}/bindings/wasm/demo/ (Ctrl+C stops it)`);
}

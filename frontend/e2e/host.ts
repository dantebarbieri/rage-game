import { existsSync, readFileSync, statSync } from 'node:fs';
import http from 'node:http';
import net, { type AddressInfo } from 'node:net';
import path from 'node:path';

const BASE = '/rage';
const API = `http://127.0.0.1:${process.env.API_PORT ?? 3103}`;
/** A running nginx with docker/nginx.conf to take the app from, instead of `dist`. */
const FRONTEND = process.env.FRONTEND;
const TYPES: Record<string, string> = {
  '.css': 'text/css',
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.wasm': 'application/wasm',
  '.webmanifest': 'application/manifest+json',
  '.woff2': 'font/woff2',
};
const accounts = {
  public_url: 'https://accounts.invalid',
  rated_pool: 'rage:ffa',
  casual_pool: 'rage:casual',
  variant: 'standard',
  rules_version: '1',
};

/** As docker/nginx.conf does: the file, 404 for a missing asset, or else the app. */
function serveFile(pathname: string, response: http.ServerResponse) {
  const file = path.join('dist', path.normalize(decodeURIComponent(pathname)));
  const found = existsSync(file) && statSync(file).isFile();
  const asset = pathname.startsWith('/assets/');
  if (!found && asset) return response.writeHead(404).end();
  const served = found ? file : 'dist/index.html';
  response
    .writeHead(200, {
      'content-type': TYPES[path.extname(served)] ?? 'application/octet-stream',
      'cache-control': asset ? 'max-age=31536000, immutable' : 'no-cache',
    })
    .end(readFileSync(served));
}

/**
 * The app as in production: on a host it shares with other games, behind a proxy that removes
 * /rage from every request, with the real game server. Beside it are a page at /, another game
 * at /skyjo/, and accounts where nobody is signed in. `api` is another game server, which then speaks
 * for itself.
 */
export async function startHost(api?: string) {
  const games = api ?? API;
  const host = {
    origin: '',
    /** The host cannot be reached. Playwright cannot take WebKit offline with a service worker. */
    down: false,
    /** Every path anyone asked for. */
    asked: [] as string[],
    close: () => {},
  };
  const server = http.createServer((request, response) => {
    if (host.down) return void request.socket.destroy();
    const { pathname, search } = new URL(request.url!, 'http://host.invalid');
    host.asked.push(pathname);
    if (pathname === '/' || pathname === '/skyjo/') {
      return void response.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><h1>${pathname}</h1>`);
    }
    if (pathname.startsWith('/accounts/v1/session/')) {
      return void response.writeHead(200, { 'content-type': 'application/json' }).end('{"account":null}');
    }
    if (pathname === BASE) return void response.writeHead(308, { location: `${BASE}/` }).end();
    if (!pathname.startsWith(`${BASE}/`)) return void response.writeHead(404).end();
    const inner = pathname.slice(BASE.length);
    if (inner === '/api/meta' && !api) {
      return void response
        .writeHead(200, { 'content-type': 'application/json' })
        .end(JSON.stringify({ engine_rev: 1, accounts }));
    }
    const file = !inner.startsWith('/api/');
    if (file && !FRONTEND) return void serveFile(inner, response);
    const upstream = http.request(
      new URL(inner + search, file || !api ? (FRONTEND ?? games) : games),
      { method: request.method, headers: request.headers },
      (answer) => {
        response.writeHead(answer.statusCode!, answer.headers);
        answer.pipe(response);
      },
    );
    upstream.on('error', () => response.writeHead(502).end());
    request.pipe(upstream);
  });
  server.on('upgrade', (request, socket, head) => {
    host.asked.push(request.url!);
    socket.on('error', () => {});
    if (host.down || !request.url!.startsWith(`${BASE}/api/`)) return void socket.destroy();
    const { hostname, port } = new URL(FRONTEND ?? games);
    const upstream = net.connect(Number(port), hostname, () => {
      const headers = request.rawHeaders.map((part, i) => (i % 2 ? `${part}\r\n` : `${part}: `)).join('');
      upstream.write(`GET ${request.url!.slice(BASE.length)} HTTP/1.1\r\n${headers}\r\n`);
      upstream.write(head);
      socket.pipe(upstream).pipe(socket);
    });
    upstream.on('error', () => socket.destroy());
    socket.on('close', () => upstream.destroy());
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  host.origin = `http://localhost:${(server.address() as AddressInfo).port}`;
  host.close = () => {
    server.close();
    server.closeAllConnections();
  };
  return host;
}

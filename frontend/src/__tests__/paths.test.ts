import { readFileSync, readdirSync } from 'node:fs';
import { expect, test } from 'vitest';
import { roomPath } from '@/components/online/match';
import { BASE } from '@/lib/paths';

/** The host is shared with other games, so an address that starts at its root belongs to someone else. */
const ROOTED = [
  /\b(?:fetch|assign|open|register|Worker|WebSocket|EventSource)\(\s*['"`]\//,
  /\b(?:href|src|action|poster)=(?:\{\s*)?['"`]\//,
  /\$\{(?:[\w.]*\.)?(?:origin|host)\}\//,
  /\burl\(\s*['"]?\//,
  /\blocation\.(?:href|pathname)\s*={1,3}\s*['"`]\//,
];
const rooted = (text: string) => text.split('\n').filter((line) => ROOTED.some((pattern) => pattern.test(line)));
const files = readdirSync('src', { recursive: true, encoding: 'utf8' })
  .filter((name) => /\.(tsx?|css)$/.test(name) && !name.includes('__tests__'))
  .map((name) => [name, readFileSync(`src/${name}`, 'utf8')]);

test('nothing asks for an address outside the game', () => {
  expect(files.length).toBeGreaterThan(40);
  expect(files.flatMap(([name, text]) => rooted(text).map((line) => `${name}: ${line.trim()}`))).toEqual([]);
});

test('such an address would be found', () => {
  for (const line of [
    'fetch(`/api${path}`)',
    "<a href='/rules'>",
    '<img src={`/x.svg`} />',
    '`${window.location.origin}/rooms/${code}`',
    '`wss://${host}/api`',
    'url(/font.woff2)',
    "location.pathname === '/play'",
  ])
    expect(rooted(line)).toEqual([line]);
  for (const line of ['<Link to="/rules">', '`${origin}${BASE}/rooms`', 'fetch(`${BASE}/api`)', '<a href={ALL_GAMES}>'])
    expect(rooted(line)).toEqual([]);
});

test('everything stored in the browser is named after the game', () => {
  const keys = files.flatMap(([, text]) =>
    [...text.matchAll(/\b\w*KEY = '([^']*)'|Storage\.\w+\('([^']*)'/g)].map(([, key, used]) => key ?? used),
  );
  expect(keys.length).toBeGreaterThan(5);
  // Every game that has a theme calls it that, and it is light or dark in all of them.
  expect(keys.filter((key) => !key.startsWith('rage.') && key !== 'theme')).toEqual([]);
});

test('only a table of this game is opened in the app', () => {
  expect(BASE).toBe('/rage');
  const { origin } = window.location;
  expect(roomPath(`${origin}/rage/rooms/ABC234`)).toBe('/rooms/ABC234');
  for (const other of ['/rooms/ABC234', '/skyjo/rooms/ABC234', '/rage/rooms/', '/rage/play', 'https://example.com/rage/rooms/ABC234'])
    expect(roomPath(new URL(other, origin).href)).toBeNull();
});

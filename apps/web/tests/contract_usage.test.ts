// Cross-surface contract usage (spec 0056 R17): every API path literal or
// template in the web client must exist in the generated OpenAPI document.

import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(import.meta.dirname, '../../..');
const openapi = JSON.parse(readFileSync(resolve(root, 'specs/daemon/openapi.json'), 'utf8')) as {
  paths: Record<string, Record<string, unknown>>;
};
const models = readFileSync(resolve(root, 'apps/web/src/api/models.ts'), 'utf8');
const clientTypes = readFileSync(resolve(root, 'apps/web/src/api/client.ts'), 'utf8');

const API_FILES = ['daemon.ts', 'routes.ts', 'routesPanels.ts', 'routesAdmin.ts', 'transport.ts'];

function escapeSegment(segment: string): string {
  return segment.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function pathRegex(template: string): RegExp {
  const body = template
    .split('/')
    .map((segment) =>
      segment.startsWith('{') && segment.endsWith('}') ? '[^/]+' : escapeSegment(segment),
    )
    .join('/');
  return new RegExp(`^${body}$`);
}

const documentPaths = Object.keys(openapi.paths);

function normalizeLiteral(literal: string): string {
  let path = literal;
  // `query(...)` templates are always a suffix; drop it before interpolation.
  const queryAt = path.indexOf('${query(');
  if (queryAt >= 0) path = path.slice(0, queryAt);
  path = path.replace(/\$\{[^}]*\}/g, 'X');
  path = path.replace(/\/+$/, '');
  return path;
}

function extractPaths(source: string): string[] {
  const found: string[] = [];
  for (const match of source.matchAll(/[`'"'](\/api\/v[12][^`'"']*)[`'"']/g)) {
    const raw = match[1] ?? '';
    if (!raw.startsWith('/api/v1') && !raw.startsWith('/api/v2')) continue;
    if (/[\s\\]/.test(raw)) continue;
    found.push(normalizeLiteral(raw));
  }
  return found;
}

describe('contract usage', () => {
  it('every web API path template matches an OpenAPI operation path', () => {
    const matchers = documentPaths.map((path) => ({ path, regex: pathRegex(path) }));
    const missing: string[] = [];
    let total = 0;
    for (const file of API_FILES) {
      const source = readFileSync(resolve(root, 'apps/web/src/api', file), 'utf8');
      for (const raw of extractPaths(source)) {
        total += 1;
        if (!matchers.some((entry) => entry.regex.test(raw))) {
          missing.push(`${file}: ${raw}`);
        }
      }
    }
    expect(total).toBeGreaterThan(40);
    expect(missing).toEqual([]);
  });

  it('generated models include the parity and surface DTOs used by the client', () => {
    for (const name of [
      'TranscriptEntry',
      'MessagesResponse',
      'ConfigResponse',
      'TerminalSnapshot',
      'QueueListResponse',
      'WorkspacesResponse',
      'GoalResponse',
      'AccountStatusResponse',
      'AccountLoginView',
      'CapabilitiesView',
      'SideAnswer',
      'HistoryResponse',
      'PluginsResponse',
      'ConnectionsResponse',
    ]) {
      expect(models, `missing DTO ${name}`).toContain(name);
    }
    expect(clientTypes).toContain('EventPayloadMap');
  });
});

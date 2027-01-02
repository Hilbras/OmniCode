// Client core + UI state tests (WEB-04/06/07): envelope parsing, error
// normalization, 401 hook, cookie mode, frame guards, gui-state sync, panel
// tab operations and toast store.

import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  DaemonClient,
  DaemonError,
  isApprovalRequest,
  isApprovalResolved,
  isEventFrame,
  isQuestionRequest,
  isQuestionResolved,
} from '../src/api/daemon';
import type { ServerFrame } from '../src/api/generated';
import { loadGuiState, saveGuiState } from '../src/lib/guiState';
import { usePanelsStore } from '../src/stores/panels';
import { useToastsStore } from '../src/stores/toasts';
import { useUiStore } from '../src/stores/ui';

const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });

describe('daemon client core', () => {
  const fetchMock = vi.fn();

  beforeEach(() => {
    fetchMock.mockReset();
    vi.stubGlobal('fetch', fetchMock);
  });

  afterEach(() => vi.unstubAllGlobals());

  it('parses envelopes and sends identity headers; cookie mode omits authorization', async () => {
    fetchMock.mockResolvedValueOnce(
      jsonResponse({ ok: true, data: { sessions: [] }, request_id: 'r1' }),
    );
    const client = new DaemonClient({ baseUrl: 'http://127.0.0.1:1', token: 'tok' });
    const data = await client.request<{ sessions: unknown[] }>('GET', '/api/v1/sessions');
    expect(data.sessions).toEqual([]);
    const init = (fetchMock.mock.calls[0]?.[1] ?? {}) as RequestInit;
    const headers = init.headers as Record<string, string>;
    expect(headers.authorization).toBe('Bearer tok');
    expect(headers['x-omnicode-client-ui-mode']).toBe('web');

    client.useCookie();
    fetchMock.mockResolvedValueOnce(
      jsonResponse({ ok: true, data: { prompt_running: false }, request_id: 'r2' }),
    );
    await client.request('GET', '/api/v1/sessions/s-1/runtime');
    const cookieInit = (fetchMock.mock.calls[1]?.[1] ?? {}) as RequestInit;
    const cookieHeaders = (cookieInit.headers ?? {}) as Record<string, string>;
    expect(cookieHeaders.authorization).toBeUndefined();
  });

  it('normalizes daemon error envelopes and triggers the 401 hook', async () => {
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        { ok: false, error: { code: 'not_found', message: 'missing' }, request_id: 'r' },
        404,
      ),
    );
    const client = new DaemonClient({ baseUrl: 'http://127.0.0.1:1', token: '' });
    await expect(client.request('GET', '/api/v1/nope')).rejects.toMatchObject({
      code: 'not_found',
      status: 404,
      message: 'missing',
    });

    const seen: string[] = [];
    client.onUnauthorized((event) => seen.push(event.message));
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        { ok: false, error: { code: 'unauthorized', message: 'login' }, request_id: 'r' },
        401,
      ),
    );
    await expect(client.request('GET', '/api/v1/sessions')).rejects.toBeInstanceOf(DaemonError);
    expect(seen).toEqual(['login']);
  });

  it('reports network and invalid-response failures as typed errors', async () => {
    fetchMock.mockRejectedValueOnce(new TypeError('offline'));
    const client = new DaemonClient({ baseUrl: 'http://127.0.0.1:1', token: 't' });
    await expect(client.request('GET', '/api/v1/x')).rejects.toMatchObject({
      code: 'network',
      status: 0,
    });
    fetchMock.mockResolvedValueOnce(new Response('<html>', { status: 502 }));
    await expect(client.request('GET', '/api/v1/x')).rejects.toMatchObject({
      code: 'invalid_response',
      status: 502,
    });
  });

  it('narrows frame guards on literal type tags', () => {
    const approval = { type: 'approval_request', request: {} } as unknown as ServerFrame;
    const resolved = {
      type: 'approval_resolved',
      id: 'a',
      session_id: 's',
      decision: 'allow',
      answers: {},
    } as unknown as ServerFrame;
    const question = { type: 'question_request', request: {} } as unknown as ServerFrame;
    const qResolved = {
      type: 'question_resolved',
      id: 'q',
      session_id: 's',
      dismissed: true,
      answers: null,
    } as unknown as ServerFrame;
    expect(isApprovalRequest(approval)).toBe(true);
    expect(isApprovalResolved(resolved)).toBe(true);
    expect(isQuestionRequest(question)).toBe(true);
    expect(isQuestionResolved(qResolved)).toBe(true);
    expect(isEventFrame({ type: 'pong' } as unknown as ServerFrame)).toBe(false);
  });
});

describe('ui state and gui-state helpers', () => {
  beforeEach(() => {
    localStorage.clear();
    setActivePinia(createPinia());
  });

  it('persists sidebar width and theme style on the html element', () => {
    const ui = useUiStore();
    ui.initTheme();
    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(document.documentElement.dataset.style).toBe('studio');
    ui.setStyle('oc2');
    expect(document.documentElement.dataset.style).toBe('oc2');
    expect(localStorage.getItem('omnicode.style')).toBe('oc2');
    ui.setSidebarWidth(9999);
    expect(ui.sidebarWidth).toBe(480);
    ui.setSidebarWidth(10);
    expect(ui.sidebarWidth).toBe(220);
  });

  it('loads and saves gui state through the daemon with a local cache fallback', async () => {
    const client = {
      request: vi.fn(async (method: string, _path: string, body?: { value?: unknown }) => {
        if (method === 'PUT') return { key: 'web.pins', value: body?.value };
        return { key: 'web.pins', value: ['s-1'] };
      }),
    } as unknown as DaemonClient;
    await expect(loadGuiState(client, 'pins', [])).resolves.toEqual(['s-1']);
    await saveGuiState(client, 'pins', ['s-2']);
    expect(localStorage.getItem('omnicode.gui.pins')).toBe('["s-2"]');
    const offline = {
      request: vi.fn(async () => {
        throw new Error('offline');
      }),
    } as unknown as DaemonClient;
    await expect(loadGuiState(offline, 'pins', [])).resolves.toEqual(['s-2']);
  });

  it('manages panel tabs: open, activate, reorder and close targets', () => {
    const panels = usePanelsStore();
    panels.openPanel('files', 'Files');
    panels.openPanel('history', 'History');
    panels.openPanel('diff', 'Diff');
    expect(panels.tabs.map((tab) => tab.type)).toEqual(['files', 'history', 'diff']);
    expect(panels.open).toBe(true);
    panels.activateTab(panels.tabs[1]!.id);
    expect(panels.activeId).toBe(panels.tabs[1]!.id);
    panels.moveTab(2, 0);
    expect(panels.tabs.map((tab) => tab.type)).toEqual(['diff', 'files', 'history']);
    panels.closeOthers(panels.tabs[0]!.id);
    expect(panels.tabs).toHaveLength(1);
    panels.closeTab(panels.tabs[0]!.id);
    expect(panels.open).toBe(false);
    expect(panels.tabs).toHaveLength(0);
  });

  it('pushes and dismisses toasts', () => {
    const toasts = useToastsStore();
    const id = toasts.success('saved');
    expect(toasts.toasts).toHaveLength(1);
    toasts.dismiss(id);
    expect(toasts.toasts).toHaveLength(0);
  });
});

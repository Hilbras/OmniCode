// Files panel and search panel (spec 0026c): FS browsing through the
// policy-checked routes (including forbidden_path verdicts) and search scope
// + opening a hit's session.

import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { DaemonClient } from '../src/api/daemon';
import { DaemonError } from '../src/api/daemon';
import FilesPanel from '../src/features/panels/FilesPanel.vue';
import SearchPanel from '../src/features/panels/SearchPanel.vue';
import { useUiStore } from '../src/stores/ui';

const root = {
  path: '.',
  truncated: false,
  entries: [
    { name: 'src', path: 'src', kind: 'dir', size: 0, sensitive: false },
    { name: 'README.md', path: 'README.md', kind: 'file', size: 4, sensitive: false },
    { name: '.env', path: '.env', kind: 'file', size: 9, sensitive: true },
  ],
};

function filesClient() {
  return {
    options: { baseUrl: 'http://127.0.0.1:1', token: 't' },
    request: vi.fn(async (_method: string, path: string) => {
      if (path.startsWith('/api/v1/sessions/s-1/fs/file')) {
        const query = new URLSearchParams(path.split('?')[1] ?? '');
        if (query.get('path') === '.env') {
          throw new DaemonError('forbidden_path', 'path is sensitive', 403, {
            verdict: 'sensitive',
          });
        }
        return { path: 'README.md', content: '# hello', bytes: 7 };
      }
      if (path.includes('path=src')) {
        return {
          path: 'src',
          truncated: false,
          entries: [
            { name: 'main.ts', path: 'src/main.ts', kind: 'file', size: 10, sensitive: false },
          ],
        };
      }
      return root;
    }),
    onFrame: vi.fn(() => () => {}),
    connect: vi.fn(async () => {}),
  };
}

describe('files panel', () => {
  let pinia: ReturnType<typeof createPinia>;
  beforeEach(() => {
    pinia = createPinia();
    setActivePinia(pinia);
    localStorage.clear();
  });

  it('lists the workspace, enters directories, goes up and previews a file', async () => {
    const client = filesClient();
    const ui = useUiStore();
    ui.currentSession = 's-1';
    const wrapper = mount(FilesPanel, {
      props: { client: client as unknown as DaemonClient },
      global: { plugins: [pinia] },
    });
    await flushPromises();

    expect(wrapper.text()).toContain('src');
    expect(wrapper.text()).toContain('README.md');
    expect(wrapper.text()).toContain('sensitive');

    const dir = wrapper.findAll('button.entry').find((button) => button.text().includes('src'));
    await dir?.trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('main.ts');
    expect(client.request).toHaveBeenCalledWith(
      'GET',
      expect.stringContaining('/api/v1/sessions/s-1/fs?path=src'),
    );

    const up = wrapper.findAll('button').find((button) => button.text() === 'Up');
    await up?.trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('README.md');

    const readme = wrapper
      .findAll('button.entry')
      .find((button) => button.text().includes('README.md'));
    await readme?.trigger('click');
    await flushPromises();
    expect(wrapper.find('pre.content').text()).toBe('# hello');
    wrapper.unmount();
  });

  it('shows the policy verdict when the daemon refuses a sensitive path', async () => {
    const client = filesClient();
    const ui = useUiStore();
    ui.currentSession = 's-1';
    const wrapper = mount(FilesPanel, {
      props: { client: client as unknown as DaemonClient },
      global: { plugins: [pinia] },
    });
    await flushPromises();

    const secret = wrapper.findAll('button.entry').find((button) => button.text().includes('.env'));
    await secret?.trigger('click');
    await flushPromises();
    const alert = wrapper.find('[role="alert"]');
    expect(alert.text()).toContain('Blocked by path policy (sensitive)');
    expect(alert.text()).toContain('path is sensitive');
    expect(wrapper.find('pre.content').exists()).toBe(false);
    wrapper.unmount();
  });

  it('asks for a session when none is open', async () => {
    const client = filesClient();
    const wrapper = mount(FilesPanel, {
      props: { client: client as unknown as DaemonClient },
      global: { plugins: [pinia] },
    });
    await flushPromises();
    expect(wrapper.text()).toContain('Open a session to browse its workspace files.');
    wrapper.unmount();
  });
});

describe('search panel', () => {
  let pinia: ReturnType<typeof createPinia>;
  beforeEach(() => {
    pinia = createPinia();
    setActivePinia(pinia);
    localStorage.clear();
  });

  it('scopes the query to the current session, reports incompleteness and opens a hit', async () => {
    const request = vi.fn(async () => ({
      hits: [{ session_id: 's-2', message_id: 'm-1', role: 'user', snippet: 'hello world', ts: 1 }],
      total: 1,
      complete: false,
      reason: 'scan budget',
    }));
    const client = {
      options: { baseUrl: 'http://127.0.0.1:1', token: 't' },
      request,
      onFrame: vi.fn(() => () => {}),
      connect: vi.fn(async () => {}),
    };
    const ui = useUiStore();
    ui.currentSession = 's-1';
    const wrapper = mount(SearchPanel, {
      props: { client: client as unknown as DaemonClient },
      global: { plugins: [pinia] },
    });

    await wrapper.find('input[type="search"]').setValue('hello');
    await wrapper.find('form').trigger('submit');
    await flushPromises();
    expect(request).toHaveBeenCalledWith('GET', expect.stringContaining('session_id=s-1'));
    expect(wrapper.text()).toContain('1 hit(s) of 1');
    expect(wrapper.text()).toContain('incomplete: scan budget');
    expect(wrapper.text()).toContain('hello world');

    const open = wrapper.findAll('button').find((button) => button.text() === 'Open');
    await open?.trigger('click');
    await flushPromises();
    expect(ui.currentSession).toBe('s-2');
    expect(client.connect).toHaveBeenCalledWith('s-2', 0);
    wrapper.unmount();
  });
});

// Theme persistence and shell accessibility (spec 0026c): the light/dark
// choice survives reloads and the shell keeps labelled controls when the
// sidebar collapses or the locale switches.

import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { DaemonClient } from '../src/api/daemon';
import AppShell from '../src/features/shell/AppShell.vue';
import { locale, setLocale } from '../src/i18n';
import { PREF_THEME } from '../src/lib/prefs';
import { useUiStore } from '../src/stores/ui';

const session = {
  id: 's-1',
  title: 'A11y session',
  archived: false,
  last_seq: 2,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  main_agent: 'main',
  plan_mode: false,
  prompt_running: false,
};

function fakeClient() {
  return {
    listSessions: vi.fn(async () => ({ sessions: [session] })),
    createSession: vi.fn(async () => ({ session })),
    prompt: vi.fn(async () => ({ accepted: true })),
    connect: vi.fn(async () => {}),
    onFrame: vi.fn(() => () => {}),
    onStatus: vi.fn(() => () => {}),
    request: vi.fn(async () => ({ providers: [], default: null })),
    close: vi.fn(),
  };
}

describe('theme persistence', () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.dataset.theme = '';
    setActivePinia(createPinia());
  });

  it('defaults to dark, applies and persists a switch, and restores on reload', () => {
    const ui = useUiStore();
    expect(ui.theme).toBe('dark');
    ui.initTheme();
    expect(document.documentElement.dataset.theme).toBe('dark');

    ui.setTheme('light');
    expect(document.documentElement.dataset.theme).toBe('light');
    expect(localStorage.getItem(PREF_THEME)).toBe('light');

    // Simulate a reload with a fresh Pinia instance.
    setActivePinia(createPinia());
    const reloaded = useUiStore();
    expect(reloaded.theme).toBe('light');
    reloaded.initTheme();
    expect(document.documentElement.dataset.theme).toBe('light');
  });

  it('falls back to dark for an unknown stored value', () => {
    localStorage.setItem(PREF_THEME, 'neon');
    expect(useUiStore().theme).toBe('dark');
  });
});

describe('shell accessibility and locale', () => {
  let pinia: ReturnType<typeof createPinia>;
  beforeEach(() => {
    localStorage.clear();
    locale.value = 'en';
    document.documentElement.lang = 'en';
    pinia = createPinia();
    setActivePinia(pinia);
  });

  it('keeps a labelled control to reopen a collapsed sidebar and marks the active panel', async () => {
    const client = fakeClient();
    const ui = useUiStore();
    const wrapper = mount(AppShell, {
      props: { client: client as unknown as DaemonClient, hasToken: true },
      global: { plugins: [pinia] },
    });
    await flushPromises();

    const active = wrapper.find('[data-testid="panel-chat"]');
    expect(active.attributes('aria-pressed')).toBe('true');
    const collapse = wrapper.find('button[aria-label="Collapse sidebar"]');
    expect(collapse.exists()).toBe(true);
    await collapse.trigger('click');
    expect(wrapper.find('aside.sidebar').exists()).toBe(false);

    const reopen = wrapper.find('[data-testid="show-sidebar"]');
    expect(reopen.exists()).toBe(true);
    expect(reopen.attributes('aria-label')).toBe('Show sidebar');
    await reopen.trigger('click');
    expect(wrapper.find('aside.sidebar').exists()).toBe(true);
    wrapper.unmount();
    expect(ui.sidebarOpen).toBe(true);
  });

  it('re-renders shell labels when the locale switches to Chinese', async () => {
    const client = fakeClient();
    const wrapper = mount(AppShell, {
      props: { client: client as unknown as DaemonClient, hasToken: true },
      global: { plugins: [pinia] },
    });
    await flushPromises();
    expect(wrapper.text()).toContain('New chat');

    setLocale('zh');
    await flushPromises();
    expect(wrapper.text()).toContain('新建对话');
    expect(wrapper.text()).toContain('文件');
    expect(wrapper.text()).not.toContain('New chat');
    setLocale('en');
    wrapper.unmount();
  });
});

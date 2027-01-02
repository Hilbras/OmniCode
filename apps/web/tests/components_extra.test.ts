// Extra component tests (WEB-10/11): tool cards with diffs and output
// escaping, virtual list windowing and message cards with thinking blocks.

import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it } from 'vitest';
import MessageCard from '../src/features/chat/MessageCard.vue';
import VirtualList from '../src/features/chat/VirtualList.vue';
import ToolCard from '../src/features/tools/ToolCard.vue';
import type { TurnView } from '../src/lib/events';

const toolEntry = (
  name: string,
  args: unknown,
  output = '',
  status: 'ok' | 'running' | 'error' = 'ok',
): TurnView => ({
  role: 'tool',
  text: '',
  seq: 1,
  streaming: false,
  tool: { toolCallId: 'c1', name, args, output, status },
});

describe('tool cards', () => {
  beforeEach(() => setActivePinia(createPinia()));

  it('renders a Bash card with stripped ANSI output and status', () => {
    const wrapper = mount(ToolCard, {
      props: { entry: toolEntry('Bash', { command: 'echo hi' }, '\u001b[32mhi\u001b[0m') },
    });
    expect(wrapper.classes()).toContain('tool');
    expect(wrapper.attributes('data-status')).toBe('ok');
    expect(wrapper.find('.output').text()).toBe('hi');
    expect(wrapper.text()).toContain('echo hi');
  });

  it('renders an Edit card as a colored line diff', () => {
    const wrapper = mount(ToolCard, {
      props: {
        entry: toolEntry('Edit', {
          file_path: 'a.ts',
          old_string: 'old line',
          new_string: 'new line',
        }),
      },
    });
    expect(wrapper.find('.diff-view').exists()).toBe(true);
    expect(wrapper.find('.diff-line.del').text()).toContain('old line');
    expect(wrapper.find('.diff-line.add').text()).toContain('new line');
  });

  it('falls back to generic JSON for unknown tools and escapes markup', () => {
    const wrapper = mount(ToolCard, {
      props: { entry: toolEntry('Mystery', { key: '<b>x</b>' }, '<script>alert(1)</script>') },
    });
    expect(wrapper.text()).toContain('Mystery');
    expect(wrapper.find('script').exists()).toBe(false);
    expect(wrapper.find('.output').text()).toContain('<script>');
  });
});

describe('virtual list', () => {
  it('renders everything for small lists and windows large ones', async () => {
    const small = Array.from({ length: 5 }, (_, index) => index);
    const wrapper = mount(VirtualList, {
      props: { items: small, keyFn: (item) => String(item) },
      slots: {
        default: '<template #default="{ item }"><span class="row">{{ item }}</span></template>',
      },
    });
    expect(wrapper.findAll('.row')).toHaveLength(5);

    const large = Array.from({ length: 200 }, (_, index) => index);
    const windowed = mount(VirtualList, {
      props: {
        items: large,
        keyFn: (item) => String(item),
        estimate: 100,
        scrollTop: 2000,
        viewport: 600,
      },
      slots: {
        default: '<template #default="{ item }"><span class="row">{{ item }}</span></template>',
      },
    });
    const rows = windowed.findAll('.row');
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.length).toBeLessThan(200);
    expect(rows[0]?.text()).toBe('16');
  });
});

describe('message card', () => {
  it('renders thinking details and sanitized assistant markdown', () => {
    const wrapper = mount(MessageCard, {
      props: {
        entry: {
          role: 'assistant',
          text: 'Hello **world** <script>x</script>',
          thinking: 'pondering',
          seq: 2,
          streaming: false,
        },
      },
    });
    expect(wrapper.find('details.thinking').exists()).toBe(true);
    expect(wrapper.find('.markdown strong').text()).toBe('world');
    expect(wrapper.find('script').exists()).toBe(false);
  });
});

<script setup lang="ts">
// Tool-call card registry (WEB-11): specialized renderers for the core tools
// with a safe generic fallback. Args/output are untrusted text and escaped.

import { computed, ref } from 'vue';
import { t } from '../../i18n';
import { computeDiff, type DiffLine, parsePatch } from '../../lib/diff';
import type { TurnView } from '../../lib/events';
import { useToastsStore } from '../../stores/toasts';
import AppIcon from '../ui/AppIcon.vue';
import DiffView from './DiffView.vue';

const props = defineProps<{ entry: TurnView }>();
const toasts = useToastsStore();
const expanded = ref(false);
const argsOpen = ref(false);

const tool = computed(() => props.entry.tool);
const name = computed(() => tool.value?.name ?? '');
const lower = computed(() => name.value.toLowerCase());
const args = computed<Record<string, unknown>>(() => {
  const value = tool.value?.args;
  return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {};
});
const output = computed(() => {
  const raw = tool.value?.output ?? '';
  return stripAnsi(raw);
});
const isLong = computed(() => output.value.length > 4000);
const shownOutput = computed(() =>
  isLong.value && !expanded.value ? `${output.value.slice(0, 4000)}\n…` : output.value,
);

function str(key: string): string {
  const value = args.value[key];
  return typeof value === 'string' ? value : '';
}

const label = computed(() => {
  const key = lower.value;
  const map: Record<string, string> = {
    read: 'tools.read',
    write: 'tools.write',
    edit: 'tools.edit',
    applypatch: 'tools.patch',
    bash: 'tools.bash',
    grep: 'tools.grep',
    glob: 'tools.glob',
    websearch: 'tools.webSearch',
    fetchurl: 'tools.webFetch',
    webfetch: 'tools.webFetch',
    agent: 'tools.agent',
    askuserquestion: 'tools.askUser',
    taskoutput: 'tools.task',
    taskstop: 'tools.task',
    bashoutput: 'tools.task',
    croncreate: 'tools.cron',
    cronlist: 'tools.cron',
    crondelETE: 'tools.cron',
    skill: 'tools.skill',
    memory: 'tools.memory',
    memory_search: 'tools.memory',
    memory_save: 'tools.memory',
    todo: 'tools.todo',
    todowrite: 'tools.todo',
    enterplanmode: 'tools.plan',
    exitplanmode: 'tools.plan',
    notifyuser: 'tools.notify',
    browser: 'tools.browser',
    computerscreenshot: 'tools.computer',
    computerclick: 'tools.computer',
    computertype: 'tools.computer',
    computerkey: 'tools.computer',
    computerapplication: 'tools.computer',
  };
  const keyName = map[key];
  return keyName ? t(keyName) : name.value || t('tools.generic');
});

const kind = computed(() => {
  const key = lower.value;
  if (key === 'read') return 'read';
  if (key === 'write') return 'write';
  if (key === 'edit') return 'edit';
  if (key === 'applypatch') return 'patch';
  if (key === 'bash') return 'bash';
  if (key === 'grep' || key === 'glob') return 'search';
  if (key === 'websearch' || key === 'fetchurl' || key === 'webfetch') return 'web';
  if (key === 'agent') return 'agent';
  return 'generic';
});

const diffLines = computed<DiffLine[]>(() => {
  const key = lower.value;
  if (key === 'edit') return computeDiff(str('old_string'), str('new_string'));
  if (key === 'write') return computeDiff('', str('content'));
  if (key === 'applypatch') {
    const patch = str('patch') || str('input') || str('diff');
    return patch ? parsePatch(patch) : [];
  }
  return [];
});

const summary = computed(() => {
  const key = lower.value;
  if (key === 'read' || key === 'write' || key === 'edit' || key === 'applypatch') {
    return str('file_path') || str('path');
  }
  if (key === 'bash') return str('command');
  if (key === 'grep') return `${str('pattern')}${str('path') ? ` · ${str('path')}` : ''}`;
  if (key === 'glob') return str('pattern');
  if (key === 'websearch') return str('query');
  if (key === 'fetchurl' || key === 'webfetch') return str('url');
  if (key === 'agent')
    return str('description') || str('subagent_type') || str('prompt').slice(0, 80);
  if (key === 'askuserquestion') return t('tools.askUser');
  if (key === 'notifyuser') return str('message');
  if (key === 'skill') return str('skill') || str('name');
  if (key === 'bash') return str('command');
  if (key === 'task') return str('description') || str('command');
  if (key === 'todowrite') {
    const raw = args.value.todos;
    return Array.isArray(raw) ? `${raw.length} todo(s)` : '';
  }
  return '';
});

const ANSI_ESCAPE = new RegExp(`${String.fromCharCode(27)}\\[[0-?]*[ -/]*[@-~]`, 'g');

function stripAnsi(value: string): string {
  return value.replace(ANSI_ESCAPE, '').replace(/\r/g, '');
}

const argsText = computed(() => {
  try {
    return JSON.stringify(tool.value?.args ?? {}, null, 2);
  } catch {
    return String(tool.value?.args);
  }
});

async function copyOutput() {
  try {
    await navigator.clipboard.writeText(output.value);
    toasts.success(t('toast.copiedOutput'));
  } catch {
    toasts.error(t('toast.copied'));
  }
}
</script>

<template>
  <article class="card tool" :data-status="tool?.status ?? 'running'">
    <header class="tool-head">
      <span class="tool-name"><AppIcon name="wrench" :size="14" />{{ label }}</span>
      <span v-if="summary" class="tool-summary">{{ summary }}</span>
      <span class="tool-meta">
        <span v-if="tool?.cached" class="badge">{{ t('tools.cached') }}</span>
        <span v-if="tool?.truncated" class="badge">{{ t('tools.truncated') }}</span>
        <span class="badge" :class="tool?.status === 'error' ? 'err' : tool?.status === 'ok' ? 'ok' : 'accent'">
          {{ tool?.status ?? 'running' }}
        </span>
      </span>
    </header>

    <DiffView v-if="diffLines.length" :lines="diffLines" />
    <template v-else-if="kind === 'read' && shownOutput">
      <pre class="output read-output">{{ shownOutput }}</pre>
    </template>
    <template v-else-if="kind === 'web'">
      <a v-if="summary" class="web-link" :href="summary" target="_blank" rel="noopener noreferrer">{{ summary }}</a>
      <pre v-if="shownOutput" class="output">{{ shownOutput }}</pre>
    </template>
    <template v-else-if="shownOutput">
      <pre class="output">{{ shownOutput }}</pre>
    </template>
    <p v-else-if="tool?.status === 'running'" class="meta">{{ t('chat.running') }}…</p>

    <div v-if="isLong || kind === 'generic' || Object.keys(args).length > 0" class="tool-foot">
      <button v-if="isLong" type="button" class="ghost" @click="expanded = !expanded">
        {{ expanded ? t('tools.showLess') : t('tools.showMore') }}
      </button>
      <button v-if="kind === 'generic' || Object.keys(args).length > 0" type="button" class="ghost" @click="argsOpen = !argsOpen">
        {{ argsOpen ? t('tools.showLess') : t('tools.arguments') }}
      </button>
      <button v-if="output" type="button" class="ghost" @click="copyOutput">{{ t('tools.copyOutput') }}</button>
    </div>
    <details v-if="argsOpen" class="args-details" open>
      <summary>{{ t('tools.arguments') }}</summary>
      <pre class="args">{{ argsText }}</pre>
    </details>
  </article>
</template>

<style scoped>
.card.tool {
  border: 1px solid var(--line);
  border-radius: var(--radius-lg);
  background: var(--surface-inset);
  padding: 8px 10px;
  max-width: 920px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.card.tool[data-status='running'] {
  border-style: dashed;
}
.card.tool[data-status='error'] {
  border-color: color-mix(in srgb, var(--err) 55%, var(--line));
}
.tool-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}
.tool-name {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-weight: var(--font-weight-medium);
  color: var(--text-strong);
}
.tool-summary {
  color: var(--text-muted);
  font-family: var(--font-family-mono);
  font-size: 11px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 420px;
}
.tool-meta {
  margin-left: auto;
  display: inline-flex;
  gap: 4px;
}
.args,
.output {
  margin: 0;
  max-height: 260px;
  overflow: auto;
  font-size: 12px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--surface-inset);
  border-radius: var(--radius-sm);
  padding: 6px 8px;
}
.read-output {
  border-left: 2px solid var(--line-strong);
}
.tool-foot {
  display: flex;
  gap: 4px;
  flex-wrap: wrap;
}
.tool-foot button {
  font-size: 11px;
  padding: 2px 6px;
}
.web-link {
  font-size: 12px;
  overflow-wrap: anywhere;
}
.args-details summary {
  cursor: pointer;
  font-size: 11px;
  color: var(--text-muted);
}
</style>

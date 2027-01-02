<script setup lang="ts">
// Terminal panel (spec 0026b/c): xterm.js view bound to a daemon PTY over
// the /ws binary frame protocol. Loaded lazily by the shell (xterm chunk).

import { FitAddon } from '@xterm/addon-fit';
import { Terminal } from '@xterm/xterm';
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { encodeInput, encodeResize } from '../../lib/terminalFrames';
import { useTerminalsStore } from '../../stores/terminals';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';

const props = defineProps<{ client: DaemonClient }>();
const store = useTerminalsStore();
const toasts = useToastsStore();
const role = ref<'controller' | 'observer'>('controller');
const ui = useUiStore();
const host = ref<HTMLDivElement>();
const attachError = ref<string>();
const closed = ref(false);
let term: Terminal | undefined;
let fit: FitAddon | undefined;
let socket: WebSocket | undefined;
let resizeObserver: ResizeObserver | undefined;
let generation = 0;
let disposed = false;

const errorText = computed(() => attachError.value ?? store.error);

function theme() {
  const styles = getComputedStyle(document.documentElement);
  const read = (name: string) => styles.getPropertyValue(name).trim();
  return {
    background: read('--background-layer-01') || '#1c1c1c',
    foreground: read('--text-base') || '#f1ece8',
    cursor: read('--palette-primary') || '#fab283',
    selectionBackground: read('--surface-raised-stronger') || '#2e2e2e',
  };
}

function send(bytes: Uint8Array) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(bytes);
}

function writeLine(text: string) {
  term?.write(`\r\n[${text}]\r\n`);
}

async function attach(id: string) {
  const current = ++generation;
  const previous = socket;
  socket = undefined;
  previous?.close();
  term?.dispose();
  term = undefined;
  fit = undefined;
  closed.value = false;
  attachError.value = undefined;

  const reduced =
    typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
  fit = new FitAddon();
  term = new Terminal({
    fontFamily: getComputedStyle(document.documentElement).getPropertyValue('--font-family-mono'),
    fontSize: 13,
    cursorBlink: !reduced,
    convertEol: true,
    theme: theme(),
    scrollback: 5000,
  });
  term.loadAddon(fit);
  if (host.value) {
    term.open(host.value);
    fit.fit();
  }
  term.onData((data) => send(encodeInput(id, data)));

  let ticket: string;
  try {
    ticket = await store.ticket(props.client, id, role.value);
  } catch (cause) {
    if (current === generation) {
      attachError.value = cause instanceof Error ? cause.message : String(cause);
    }
    return;
  }
  if (disposed || current !== generation) return;

  const base = props.client.options.baseUrl.replace(/^http/, 'ws');
  const ws = new WebSocket(`${base}/ws?ticket=${encodeURIComponent(ticket)}`);
  socket = ws;
  ws.binaryType = 'arraybuffer';
  ws.onopen = () => {
    if (socket !== ws) return;
    ws.send(JSON.stringify({ type: 'terminal_attach', terminal_id: id, ticket, offset: 0 }));
  };
  ws.onmessage = (event) => {
    if (socket !== ws) return;
    if (typeof event.data === 'string') {
      try {
        const frame = JSON.parse(event.data) as { type?: string; message?: string };
        if (frame.type === 'terminal_attached') {
          const dims = { rows: term?.rows ?? 24, cols: term?.cols ?? 80 };
          send(encodeResize(id, dims.rows, dims.cols));
        } else if (frame.type === 'error') {
          attachError.value = frame.message ?? 'terminal error';
        }
      } catch {
        /* ignore non-JSON text frames */
      }
      return;
    }
    const frame = store.decode(new Uint8Array(event.data as ArrayBuffer));
    if (!frame || frame.terminalId !== id) return;
    if (frame.kind === 'output') term?.write(frame.data);
    else if (frame.kind === 'eof') writeLine(t('terminal.exited'));
    else if (frame.kind === 'exit') {
      writeLine(
        frame.code === undefined
          ? t('terminal.exitUnknown')
          : t('terminal.exitCode', { code: frame.code }),
      );
    }
  };
  ws.onclose = () => {
    if (socket === ws && !disposed) closed.value = true;
  };
}

function reconnect() {
  const id = store.selected;
  if (id) void attach(id);
}

function toggleRole() {
  role.value = role.value === 'controller' ? 'observer' : 'controller';
  const id = store.selected;
  if (id) void attach(id);
}

function quoteSelection() {
  const selection = term?.getSelection();
  if (!selection) return;
  ui.setDraft(ui.draft ? `${ui.draft}\n${selection}` : selection);
  toasts.success(t('terminal.quoted'));
}

function fitAndResize() {
  fit?.fit();
  const id = store.selected;
  if (id && term) send(encodeResize(id, term.rows, term.cols));
}

async function createTerminal() {
  try {
    await store.create(props.client);
  } catch (cause) {
    attachError.value = cause instanceof Error ? cause.message : String(cause);
  }
}

watch(
  () => store.selected,
  (id, previous) => {
    if (disposed || id === previous) return;
    if (id) void attach(id);
    else {
      generation += 1;
      const prior = socket;
      socket = undefined;
      prior?.close();
      term?.dispose();
      term = undefined;
    }
  },
);

// Changing the theme re-colours the xterm palette.
watch(
  () => ui.theme,
  () => {
    if (term) term.options.theme = theme();
  },
);

onBeforeUnmount(() => {
  disposed = true;
  generation += 1;
  resizeObserver?.disconnect();
  socket?.close();
  socket = undefined;
  term?.dispose();
});

// Fit when the panel mounts and whenever the host resizes.
watch(host, async (element) => {
  if (!element) return;
  resizeObserver = new ResizeObserver(() => fitAndResize());
  resizeObserver.observe(element);
  if (store.rows.length === 0) await store.refresh(props.client);
  if (disposed) return;
  if (store.rows.length === 0) await createTerminal();
  else if (!store.selected || !store.rows.some((row) => row.id === store.selected)) {
    store.select(store.rows[0]?.id ?? '');
  } else await attach(store.selected);
});
</script>

<template>
  <section class="terminal-panel">
    <header>
      <div class="term-tabs" role="tablist" :aria-label="t('terminal.tabs')">
        <button
          v-for="row in store.rows"
          :key="row.id"
          type="button"
          role="tab"
          class="term-tab"
          :class="{ active: store.selected === row.id }"
          :aria-selected="store.selected === row.id"
          @click="store.select(row.id)"
        >
          {{ row.title ?? row.command }}
        </button>
      </div>
      <button type="button" :aria-label="t('terminal.newLabel')" @click="createTerminal">
        {{ t('terminal.new') }}
      </button>
      <button
        v-if="store.selected"
        type="button"
        class="danger"
        @click="store.close(props.client, store.selected)"
      >
        {{ t('terminal.close') }}
      </button>
      <button type="button" class="ghost mini" :title="t('terminal.role')" @click="toggleRole">
        {{ role === 'controller' ? t('terminal.controller') : t('terminal.observer') }}
      </button>
      <button type="button" class="ghost mini" @click="quoteSelection">{{ t('terminal.quote') }}</button>
      <button v-if="closed" type="button" class="primary" @click="reconnect">
        {{ t('terminal.reconnect') }}
      </button>
      <span v-if="closed" class="meta" role="status">{{ t('terminal.closed') }}</span>
      <span v-if="errorText" class="error" role="alert">{{ errorText }}</span>
    </header>
    <div ref="host" class="screen" :aria-label="t('terminal.screen')" />
  </section>
</template>

<style scoped>
.terminal-panel {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  padding: 8px 12px 12px;
  gap: 8px;
}
header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.term-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 3px;
}
.term-tab {
  font-size: 11px;
  padding: 3px 7px;
}
.term-tab.active {
  border-color: var(--accent);
  color: var(--accent);
  background: var(--accent-soft);
}
.mini {
  font-size: 11px;
  padding: 2px 6px;
}
.screen {
  flex: 1;
  min-height: 0;
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-lg);
  padding: 6px;
  background: var(--background-layer-01);
}
button.danger {
  border-color: var(--palette-error);
  color: var(--palette-error);
}
.error {
  color: var(--palette-error);
  font-size: var(--font-size-small);
}
.meta {
  font-size: var(--font-size-small);
  opacity: 0.7;
}
</style>

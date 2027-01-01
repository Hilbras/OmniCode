<script setup lang="ts">
// Terminal panel (spec 0026b): xterm.js view bound to a daemon PTY over the
// /ws binary frame protocol.

import { FitAddon } from '@xterm/addon-fit';
import { Terminal } from '@xterm/xterm';
import { onBeforeUnmount, ref, watch } from 'vue';
import '@xterm/xterm/css/xterm.css';
import type { DaemonClient } from '../../api/daemon';
import { encodeInput, encodeResize } from '../../lib/terminalFrames';
import { useTerminalsStore } from '../../stores/terminals';

const props = defineProps<{ client: DaemonClient }>();
const store = useTerminalsStore();
const host = ref<HTMLDivElement>();
let term: Terminal | undefined;
let fit: FitAddon | undefined;
let socket: WebSocket | undefined;
let resizeObserver: ResizeObserver | undefined;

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

async function attach(id: string) {
  socket?.close();
  term?.dispose();
  fit = new FitAddon();
  term = new Terminal({
    fontFamily: getComputedStyle(document.documentElement).getPropertyValue('--font-family-mono'),
    fontSize: 13,
    cursorBlink: true,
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
  const ticket = await store.ticket(props.client, id);
  const base = props.client.options.baseUrl.replace(/^http/, 'ws');
  socket = new WebSocket(`${base}/ws?ticket=${ticket}`);
  socket.binaryType = 'arraybuffer';
  socket.onopen = () => {
    socket?.send(JSON.stringify({ type: 'terminal_attach', terminal_id: id, ticket, offset: 0 }));
  };
  socket.onmessage = (event) => {
    if (typeof event.data === 'string') {
      if (event.data.includes('terminal_attached')) {
        const dims = { rows: term?.rows ?? 24, cols: term?.cols ?? 80 };
        send(encodeResize(id, dims.rows, dims.cols));
      }
      return;
    }
    const frame = store.decode(new Uint8Array(event.data as ArrayBuffer));
    if (!frame || frame.terminalId !== id) return;
    if (frame.kind === 'output') term?.write(frame.data);
    else if (frame.kind === 'eof') term?.write('\r\n[process exited]\r\n');
    else if (frame.kind === 'exit') {
      term?.write(`\r\n[exit ${frame.code ?? 'unknown'}]\r\n`);
    }
  };
}

function fitAndResize() {
  fit?.fit();
  const id = store.selected;
  if (id && term) send(encodeResize(id, term.rows, term.cols));
}

async function createTerminal() {
  const row = await store.create(props.client);
  await attach(row.id);
}

watch(
  () => store.selected,
  async (id) => {
    if (id) await attach(id);
  },
);

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
  socket?.close();
  term?.dispose();
});

// Fit when the panel mounts and whenever the host resizes.
watch(host, (element) => {
  if (!element) return;
  resizeObserver = new ResizeObserver(() => fitAndResize());
  resizeObserver.observe(element);
  if (store.rows.length === 0) void createTerminal();
  else if (store.selected) void attach(store.selected);
});
</script>

<template>
  <section class="terminal-panel">
    <header>
      <select
        :value="store.selected"
        @change="store.select(($event.target as HTMLSelectElement).value)"
      >
        <option v-for="row in store.rows" :key="row.id" :value="row.id">
          {{ row.title ?? row.command }} · {{ row.id }}
        </option>
      </select>
      <button type="button" @click="createTerminal">New</button>
      <button
        v-if="store.selected"
        type="button"
        class="danger"
        @click="store.close(props.client, store.selected)"
      >
        Close
      </button>
      <span v-if="store.error" class="error">{{ store.error }}</span>
    </header>
    <div ref="host" class="screen" />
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
  align-items: center;
  gap: 8px;
}
select {
  background: var(--surface-base);
  color: inherit;
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-md);
  padding: 4px 8px;
  font: inherit;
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
</style>

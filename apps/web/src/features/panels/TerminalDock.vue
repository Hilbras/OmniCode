<script setup lang="ts">
// Bottom terminal dock (WEB-16): resizable drawer hosting the terminal panel.

import { defineAsyncComponent, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { usePanelsStore } from '../../stores/panels';
import AppIcon from '../ui/AppIcon.vue';

const TerminalPanel = defineAsyncComponent(() => import('./TerminalPanel.vue'));
const props = defineProps<{ client: DaemonClient }>();
const panels = usePanelsStore();
const resizing = ref(false);

function startResize(event: MouseEvent) {
  event.preventDefault();
  resizing.value = true;
  const startY = event.clientY;
  const startHeight = panels.terminalHeight;
  const onMove = (move: MouseEvent) => {
    if (!resizing.value) return;
    panels.setTerminalHeight(startHeight + (startY - move.clientY));
  };
  const onUp = () => {
    resizing.value = false;
    document.removeEventListener('mousemove', onMove);
    document.removeEventListener('mouseup', onUp);
  };
  document.addEventListener('mousemove', onMove);
  document.addEventListener('mouseup', onUp);
}
</script>

<template>
  <section class="terminal-dock" :style="{ height: `${panels.terminalHeight}px` }" :aria-label="t('panel.terminal')">
    <div class="dock-grip" role="separator" aria-orientation="horizontal" @mousedown="startResize" />
    <header class="dock-head">
      <AppIcon name="terminal" :size="13" />
      <strong>{{ t('panel.terminal') }}</strong>
      <span class="spacer" />
      <button type="button" class="ghost icon-btn" :aria-label="t('common.close')" :title="t('common.close')" @click="panels.setTerminalOpen(false)">
        <AppIcon name="x" :size="13" />
      </button>
    </header>
    <div class="dock-body">
      <TerminalPanel :client="props.client" />
    </div>
  </section>
</template>

<style scoped>
.terminal-dock {
  position: relative;
  display: flex;
  flex-direction: column;
  min-height: 120px;
  max-height: 600px;
  border: 1px solid var(--line);
  border-radius: var(--radius-dock);
  background: var(--surface);
  overflow: hidden;
  flex: none;
}
.dock-grip {
  height: 5px;
  cursor: row-resize;
  background: transparent;
}
.dock-grip:hover { background: var(--accent-soft); }
.dock-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 3px 8px;
  border-bottom: 1px solid var(--line);
  background: var(--surface-2);
  font-size: 12px;
}
.spacer { flex: 1; }
.icon-btn { padding: 2px 4px; color: var(--text-muted); }
.dock-body { display: flex; flex: 1; min-height: 0; overflow: hidden; }
</style>

<script setup lang="ts">
// Right dock (WEB-07): tab bar with drag reorder, close targets, launcher menu
// with capability gating, resize handle and lazy panel host.

import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { PANEL_REGISTRY } from '../../lib/panels';
import { usePanelsStore } from '../../stores/panels';
import { useRuntimeStore } from '../../stores/runtime';
import { type DockPanel, useUiStore } from '../../stores/ui';
import AppIcon from '../ui/AppIcon.vue';
import PanelHost from './PanelHost.vue';

const props = defineProps<{ client: DaemonClient }>();
const panels = usePanelsStore();
const runtime = useRuntimeStore();
const ui = useUiStore();
const launcherOpen = ref(false);
const menuTab = ref<string>();
const dragIndex = ref<number>();
let resizing = false;

const active = computed(() => panels.active);

function available(type: DockPanel): boolean {
  const def = PANEL_REGISTRY[type];
  if (def.capability) return runtime.can(def.capability);
  return true;
}

const launcherTypes = computed(() =>
  (Object.keys(PANEL_REGISTRY) as DockPanel[]).filter(
    (type) => type !== 'chat' && type !== 'settings',
  ),
);

function launch(type: DockPanel) {
  if (!available(type)) return;
  panels.openPanel(type, t(PANEL_REGISTRY[type].titleKey));
  launcherOpen.value = false;
}

function startResize(event: MouseEvent) {
  event.preventDefault();
  resizing = true;
  const startX = event.clientX;
  const startWidth = panels.width;
  const onMove = (move: MouseEvent) => {
    if (!resizing) return;
    panels.setWidth(startWidth + (startX - move.clientX));
  };
  const onUp = () => {
    resizing = false;
    document.removeEventListener('mousemove', onMove);
    document.removeEventListener('mouseup', onUp);
  };
  document.addEventListener('mousemove', onMove);
  document.addEventListener('mouseup', onUp);
}

function onDragStart(index: number, event: DragEvent) {
  dragIndex.value = index;
  event.dataTransfer?.setData('text/plain', String(index));
}

function onDrop(index: number, event: DragEvent) {
  event.preventDefault();
  const from = dragIndex.value ?? Number(event.dataTransfer?.getData('text/plain'));
  dragIndex.value = undefined;
  if (Number.isFinite(from)) panels.moveTab(from, index);
}

function closeMenu() {
  menuTab.value = undefined;
}

onMounted(() => document.addEventListener('click', closeMenu));
onBeforeUnmount(() => document.removeEventListener('click', closeMenu));
</script>

<template>
  <aside v-if="panels.open && panels.tabs.length" class="dock" :style="{ width: `${panels.width}px` }" :aria-label="t('panel.tabs')">
    <div class="dock-resizer" role="separator" aria-orientation="vertical" @mousedown="startResize" />
    <div class="tab-bar" role="tablist" :aria-label="t('panel.tabs')">
      <div
        v-for="(tab, index) in panels.tabs"
        :key="tab.id"
        class="tab-wrap"
        :class="{ active: panels.activeId === tab.id }"
        draggable="true"
        @dragstart="onDragStart(index, $event)"
        @dragover.prevent
        @drop="onDrop(index, $event)"
      >
        <button
          type="button"
          class="tab"
          role="tab"
          :aria-selected="panels.activeId === tab.id"
          :title="tab.title"
          @click="panels.activateTab(tab.id)"
          @auxclick.middle.prevent="panels.closeTab(tab.id)"
        >
          <AppIcon :name="PANEL_REGISTRY[tab.type].icon" :size="13" />
          <span class="tab-title">{{ tab.title }}</span>
        </button>
        <button
          type="button"
          class="ghost tab-menu"
          :aria-label="t('sidebar.sessionActions')"
          @click.stop="menuTab = menuTab === tab.id ? undefined : tab.id"
        >
          ▾
        </button>
        <button
          type="button"
          class="ghost tab-close"
          :aria-label="t('panel.closeTab')"
          :title="t('panel.closeTab')"
          @click.stop="panels.closeTab(tab.id)"
        >
          ✕
        </button>
        <div v-if="menuTab === tab.id" class="tab-menu-pop" @click.stop>
          <button type="button" class="ghost mini" @click="panels.closeTab(tab.id); menuTab = undefined">{{ t('panel.closeTab') }}</button>
          <button type="button" class="ghost mini" @click="panels.closeOthers(tab.id); menuTab = undefined">{{ t('panel.closeOthers') }}</button>
          <button type="button" class="ghost mini" @click="panels.closeRight(tab.id); menuTab = undefined">{{ t('panel.closeRight') }}</button>
        </div>
      </div>
      <span class="spacer" />
      <div class="launcher-wrap">
        <button type="button" class="ghost icon-btn" :aria-label="t('panel.launcher')" :title="t('panel.launcher')" @click.stop="launcherOpen = !launcherOpen">
          <AppIcon name="plus" :size="14" />
        </button>
        <div v-if="launcherOpen" class="launcher" @click.stop>
          <button
            v-for="type in launcherTypes"
            :key="type"
            type="button"
            class="launcher-item"
            :disabled="!available(type)"
            :title="available(type) ? t(PANEL_REGISTRY[type].titleKey) : t('panel.capabilityOff', { name: t(PANEL_REGISTRY[type].titleKey) })"
            @click="launch(type)"
          >
            <AppIcon :name="PANEL_REGISTRY[type].icon" :size="14" />
            <span>{{ t(PANEL_REGISTRY[type].titleKey) }}</span>
          </button>
        </div>
      </div>
      <button type="button" class="ghost icon-btn" :aria-label="t('common.close')" :title="t('common.close')" @click="panels.setOpen(false)">
        <AppIcon name="x" :size="14" />
      </button>
    </div>
    <div class="dock-body">
      <PanelHost v-if="active" :client="props.client" :type="active.type" :payload="active.payload" />
    </div>
  </aside>
</template>

<style scoped>
.dock {
  position: relative;
  display: flex;
  flex-direction: column;
  min-height: 0;
  min-width: 260px;
  max-width: 720px;
  border: 1px solid var(--line);
  border-radius: var(--radius-dock);
  background: var(--surface);
  overflow: hidden;
  flex: none;
}
.dock-resizer {
  position: absolute;
  left: -3px;
  top: 0;
  bottom: 0;
  width: 6px;
  cursor: col-resize;
  z-index: 5;
}
.dock-resizer:hover {
  background: var(--accent-soft);
}
.tab-bar {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 5px 6px;
  border-bottom: 1px solid var(--line);
  background: var(--surface-2);
  overflow-x: auto;
}
.tab-wrap {
  display: inline-flex;
  align-items: center;
  border-radius: var(--radius-md);
  border: 1px solid transparent;
  max-width: 170px;
}
.tab-wrap.active {
  background: var(--surface);
  border-color: var(--line-strong);
}
.tab {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border: none;
  background: transparent;
  padding: 4px 6px;
  font-size: 12px;
  min-width: 0;
}
.tab-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tab-menu,
.tab-close {
  padding: 2px 4px;
  font-size: 10px;
  color: var(--text-muted);
}
.tab-menu-pop {
  position: absolute;
  margin-top: 80px;
  z-index: 25;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 4px;
  border: 1px solid var(--line-strong);
  border-radius: var(--radius-md);
  background: var(--surface-2);
  box-shadow: var(--shadow-md);
}
.tab-menu-pop .mini { font-size: 11px; padding: 3px 6px; text-align: left; }
.spacer { flex: 1; }
.icon-btn { padding: 3px 5px; color: var(--text-muted); }
.launcher-wrap { position: relative; }
.launcher {
  position: absolute;
  right: 0;
  top: 100%;
  margin-top: 4px;
  z-index: 30;
  min-width: 170px;
  max-height: 320px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 1px;
  padding: 4px;
  border: 1px solid var(--line-strong);
  border-radius: var(--radius-lg);
  background: var(--surface-2);
  box-shadow: var(--shadow-md);
}
.launcher-item {
  display: flex;
  align-items: center;
  gap: 6px;
  border: none;
  background: transparent;
  padding: 5px 7px;
  font-size: 12px;
  text-align: left;
}
.launcher-item:hover:not(:disabled) { background: var(--accent-soft); }
.dock-body {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}
</style>

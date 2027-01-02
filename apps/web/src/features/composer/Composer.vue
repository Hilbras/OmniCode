<script setup lang="ts">
// Composer 2.0 view (WEB-12): state and actions live in useComposer.ts.
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import AppIcon from '../ui/AppIcon.vue';
import { useComposer } from './useComposer';

const props = defineProps<{ client: DaemonClient }>();
const {
  ui,
  chat,
  textarea,
  fileInput,
  error,
  busy,
  steerMode,
  menuOpen,
  menuItems,
  menuIndex,
  attachments,
  dragging,
  running,
  permission,
  planMode,
  modelAliases,
  currentModel,
  contextTokens,
  onKeydown,
  selectMenu,
  send,
  openFilePicker,
  uploadFiles,
  onPaste,
  onDrop,
  patchSessionField,
  changeModel,
  stop,
} = useComposer(props);
</script>

<template>
  <form
    class="composer"
    :class="{ dragging }"
    @submit.prevent="send"
    @dragover.prevent="dragging = true"
    @dragleave="dragging = false"
    @drop="onDrop"
  >
    <div v-if="attachments.length" class="attachment-row">
      <span v-for="(file, index) in attachments" :key="`${file.name}-${index}`" class="attachment-chip">
        <AppIcon name="paperclip" :size="12" />{{ file.name }}
        <button type="button" class="ghost" :aria-label="t('composer.removeAttachment', { name: file.name })" @click="attachments.splice(index, 1)">✕</button>
      </span>
    </div>
    <div v-if="menuOpen && menuItems.length" class="composer-menu" role="listbox">
      <button
        v-for="(item, index) in menuItems"
        :key="item"
        type="button"
        class="menu-item"
        :class="{ active: index === menuIndex }"
        role="option"
        :aria-selected="index === menuIndex"
        @mousedown.prevent="selectMenu(index)"
      >
        {{ item }}
      </button>
    </div>
    <textarea
      ref="textarea"
      v-model="ui.draft"
      rows="2"
      :placeholder="t('composer.placeholder')"
      :aria-label="t('composer.label')"
      @keydown="onKeydown"
      @paste="onPaste"
    />
    <div class="composer-bar">
      <button type="button" class="ghost icon-button" :title="t('composer.attach')" :aria-label="t('composer.attach')" @click="openFilePicker">
        <AppIcon name="paperclip" :size="15" />
      </button>
      <input ref="fileInput" type="file" multiple hidden @change="uploadFiles(($event.target as HTMLInputElement).files)" />
      <button
        type="button"
        class="ghost mini"
        :class="{ on: planMode }"
        :aria-pressed="planMode"
        :title="t('composer.planMode')"
        @click="patchSessionField({ plan_mode: !planMode })"
      >
        {{ t('composer.planMode') }}
      </button>
      <select
        class="mini-select"
        :value="permission"
        :aria-label="t('composer.permission')"
        :title="t('composer.permission')"
        @change="patchSessionField({ permission_mode: ($event.target as HTMLSelectElement).value })"
      >
        <option value="manual">{{ t('composer.permission.manual') }}</option>
        <option value="auto">{{ t('composer.permission.auto') }}</option>
        <option value="yolo">{{ t('composer.permission.yolo') }}</option>
      </select>
      <select
        v-if="modelAliases.length"
        class="mini-select model-select"
        :value="currentModel"
        :aria-label="t('composer.model')"
        :title="t('composer.model')"
        @change="changeModel"
      >
        <option v-if="!currentModel" value="">—</option>
        <option v-for="alias in modelAliases" :key="alias" :value="alias">{{ alias }}</option>
      </select>
      <span class="spacer" />
      <span v-if="contextTokens !== undefined" class="context-chip" :title="t('composer.context')">
        {{ t('chat.tokens', { count: contextTokens.toLocaleString() }) }}
      </span>
      <button v-if="running" type="button" class="ghost mini" :class="{ on: steerMode }" :aria-pressed="steerMode" :title="t('composer.busyHint')" @click="steerMode = !steerMode">
        {{ steerMode ? t('composer.steerMode') : t('composer.queueMode') }}
      </button>
      <button v-if="running" type="button" class="danger mini" :title="t('composer.stopHint')" @click="stop">
        <AppIcon name="stop" :size="12" /> {{ t('chat.cancel') }}
      </button>
      <button type="submit" class="primary send-button" :disabled="busy || !ui.draft.trim()">
        <AppIcon :name="running ? (steerMode ? 'send' : 'layers') : 'send'" :size="14" />
        {{ running ? (steerMode ? t('composer.steer') : t('composer.queue')) : t('composer.send') }}
      </button>
    </div>
    <div class="composer-foot">
      <span v-if="error" class="error" role="alert">{{ error }}</span>
      <span v-else-if="chat.chat.lastSeq" class="meta">{{ t('composer.seq', { seq: chat.chat.lastSeq }) }}</span>
      <span v-if="running" class="meta">{{ t('composer.busy') }} · {{ t('composer.busyHint') }}</span>
      <span v-else class="meta">{{ t('composer.slashHint') }}</span>
    </div>
  </form>
</template>

<style scoped>
.composer {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 10px 14px 12px;
  margin: 0 8px 8px;
  border: 1px solid var(--line);
  border-radius: var(--radius-dock);
  background: var(--composer-bg);
  box-shadow: var(--shadow-xs);
}
.composer:focus-within {
  border-color: var(--composer-focus);
}
.composer.dragging {
  border-color: var(--accent);
  background: var(--accent-soft);
}
textarea {
  resize: none;
  min-height: 64px;
  max-height: 260px;
  padding: 4px 2px;
  border: none;
  background: transparent;
  outline: none;
  line-height: 1.5;
}
.composer-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
}
.spacer {
  flex: 1;
}
.icon-button {
  padding: 4px 6px;
  color: var(--text-muted);
}
.mini {
  font-size: 11px;
  padding: 3px 7px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.mini.on {
  border-color: var(--accent);
  color: var(--accent);
  background: var(--accent-soft);
}
.mini-select {
  font-size: 11px;
  padding: 3px 6px;
  max-width: 150px;
}
.model-select {
  max-width: 220px;
}
.context-chip {
  font-size: 11px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}
.send-button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 6px 12px;
}
.composer-foot {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  min-height: 16px;
}
.attachment-row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.attachment-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 4px 2px 7px;
  border: 1px solid var(--line);
  border-radius: 999px;
  font-size: 11px;
  background: var(--surface-inset);
}
.attachment-chip button {
  padding: 0 4px;
  font-size: 10px;
}
.composer-menu {
  position: absolute;
  left: 12px;
  bottom: 100%;
  margin-bottom: 6px;
  z-index: 30;
  min-width: 280px;
  max-height: 260px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  padding: 4px;
  border: 1px solid var(--line-strong);
  border-radius: var(--radius-lg);
  background: var(--surface-2);
  box-shadow: var(--shadow-md);
}
.menu-item {
  text-align: left;
  border: none;
  background: transparent;
  border-radius: var(--radius-sm);
  padding: 5px 8px;
  font-family: var(--font-family-mono);
  font-size: 12px;
}
.menu-item.active,
.menu-item:hover {
  background: var(--accent-soft);
}
</style>
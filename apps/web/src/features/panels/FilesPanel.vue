<script setup lang="ts">
// Files panel (WEB-15): workspace browser, policy-checked preview and editor
// save through `PUT …/fs/file`, root selector and diff hand-off.

import { computed, onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { DaemonError } from '../../api/daemon';
import { t } from '../../i18n';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';

interface FsEntry {
  name: string;
  path: string;
  kind: string;
  size: number;
  sensitive: boolean;
}
interface FsListing {
  path: string;
  entries: FsEntry[];
  truncated: boolean;
}
interface FsFile {
  path: string;
  content: string;
  bytes: number;
}
interface PanelError {
  message: string;
  verdict?: string;
  code?: string;
}

const props = defineProps<{ client: DaemonClient; payload?: string }>();
const ui = useUiStore();
const toasts = useToastsStore();
const listing = ref<FsListing>();
const file = ref<FsFile>();
const error = ref<PanelError>();
const loading = ref(false);
const editing = ref(false);
const editContent = ref('');
const saving = ref(false);
const roots = ref<string[]>([]);
const rootBase = ref<string>(props.payload ?? '');

const canUp = computed(() => {
  const path = listing.value?.path ?? '.';
  return path !== '.' && path !== '' && path !== '/' && !rootBase.value;
});

function joinRoot(base: string, path: string): string {
  if (!base) return path;
  if (!path || path === '.') return base;
  if (path === base || path.startsWith(`${base}/`)) return path;
  return `${base}/${path}`;
}

function report(cause: unknown) {
  if (cause instanceof DaemonError) {
    const details = cause.details as { verdict?: string } | undefined;
    error.value = { message: cause.message, verdict: details?.verdict, code: cause.code };
  } else {
    error.value = { message: cause instanceof Error ? cause.message : String(cause) };
  }
}

async function loadListing(target = '.'): Promise<void> {
  const id = ui.currentSession;
  if (!id) {
    listing.value = undefined;
    file.value = undefined;
    return;
  }
  loading.value = true;
  error.value = undefined;
  editing.value = false;
  try {
    const query = new URLSearchParams({ path: joinRoot(rootBase.value, target) });
    const data = await props.client.request<FsListing>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/fs?${query}`,
    );
    listing.value = data;
    file.value = undefined;
  } catch (cause) {
    report(cause);
    listing.value = undefined;
    file.value = undefined;
  } finally {
    loading.value = false;
  }
}

async function loadRoots() {
  const id = ui.currentSession;
  if (!id) return;
  try {
    const data = await props.client.request<{ work_dir?: string; additional_dirs?: string[] }>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/workspaces`,
    );
    if (data?.work_dir) roots.value = [data.work_dir, ...(data.additional_dirs ?? [])];
  } catch {
    roots.value = [];
  }
}

async function openFile(entry: FsEntry): Promise<void> {
  const id = ui.currentSession;
  if (!id) return;
  loading.value = true;
  error.value = undefined;
  editing.value = false;
  try {
    const query = new URLSearchParams({ path: entry.path });
    file.value = await props.client.request<FsFile>(
      'GET',
      `/api/v1/sessions/${encodeURIComponent(id)}/fs/file?${query}`,
    );
  } catch (cause) {
    report(cause);
    file.value = undefined;
  } finally {
    loading.value = false;
  }
}

function enter(entry: FsEntry): void {
  if (entry.kind === 'dir') void loadListing(entry.path);
  else void openFile(entry);
}

function up(): void {
  const path = listing.value?.path ?? '.';
  const parts = path.split('/').filter(Boolean);
  parts.pop();
  void loadListing(parts.length ? parts.join('/') : '.');
}

function startEdit() {
  if (!file.value) return;
  editContent.value = file.value.content;
  editing.value = true;
}

async function saveFile() {
  const id = ui.currentSession;
  if (!id || !file.value) return;
  saving.value = true;
  error.value = undefined;
  try {
    await props.client.request('PUT', `/api/v1/sessions/${encodeURIComponent(id)}/fs/file`, {
      path: file.value.path,
      content: editContent.value,
      overwrite: true,
    });
    file.value = { ...file.value, content: editContent.value, bytes: editContent.value.length };
    editing.value = false;
    toasts.success(t('files.saved', { path: file.value.path }));
  } catch (cause) {
    toasts.error(
      t('files.saveFailed', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  } finally {
    saving.value = false;
  }
}

function kindLabel(kind: string): string {
  return t(`files.kind.${kind}`);
}

onMounted(() => {
  void loadRoots();
  void loadListing('.');
});
watch(
  () => [ui.currentSession, props.payload],
  () => {
    rootBase.value = props.payload ?? '';
    void loadRoots();
    void loadListing('.');
  },
);
</script>

<template>
  <section class="files-panel">
    <header class="panel-header">
      <h1>{{ t('files.title') }}</h1>
      <button type="button" :disabled="!canUp || loading" @click="up">{{ t('files.up') }}</button>
      <button type="button" :disabled="loading" @click="loadListing(listing?.path ?? '.')">
        {{ t('common.refresh') }}
      </button>
      <select
        v-if="roots.length > 1"
        :value="rootBase"
        :aria-label="t('files.roots')"
        @change="rootBase = ($event.target as HTMLSelectElement).value; loadListing('.')"
      >
        <option value="">{{ t('files.root') }}</option>
        <option v-for="root in roots" :key="root" :value="root">{{ root }}</option>
      </select>
      <code v-if="listing" class="path">{{ listing.path }}</code>
    </header>
    <div class="panel-body">
      <p v-if="!ui.currentSession" class="empty">{{ t('files.openSession') }}</p>
      <template v-else>
        <p v-if="error" class="error" role="alert">
          <span v-if="error.verdict">{{ t('files.policy', { verdict: error.verdict }) }} — </span>
          {{ error.message }}
        </p>
        <div class="columns">
          <div class="entries">
            <ul v-if="listing" :aria-label="t('files.entries')">
              <li v-for="entry in listing.entries" :key="entry.path">
                <button
                  type="button"
                  class="entry"
                  :data-kind="entry.kind"
                  :class="{ active: file?.path === entry.path }"
                  @click="enter(entry)"
                >
                  <span class="name">{{ entry.name }}</span>
                  <span class="kind">{{ kindLabel(entry.kind) }}</span>
                  <span v-if="entry.sensitive" class="badge">{{ t('files.sensitive') }}</span>
                  <span v-if="entry.kind === 'file'" class="size">
                    {{ t('files.bytes', { count: entry.size }) }}
                  </span>
                </button>
              </li>
              <li v-if="!listing.entries.length && !loading" class="empty">{{ t('files.empty') }}</li>
            </ul>
            <p v-if="listing?.truncated" class="meta">{{ t('files.truncated') }}</p>
          </div>
          <div class="preview">
            <template v-if="file">
              <div class="preview-head">
                <strong>{{ file.path }}</strong>
                <span class="meta">{{ t('files.bytes', { count: file.bytes }) }}</span>
                <span class="spacer" />
                <button v-if="!editing" type="button" class="mini" @click="startEdit">{{ t('files.edit') }}</button>
                <template v-else>
                  <button type="button" class="primary mini" :disabled="saving" @click="saveFile">{{ t('files.save') }}</button>
                  <button type="button" class="ghost mini" @click="editing = false">{{ t('files.cancelEdit') }}</button>
                </template>
              </div>
              <textarea
                v-if="editing"
                v-model="editContent"
                class="editor"
                :aria-label="t('files.editContent')"
                spellcheck="false"
              />
              <pre v-else class="content" :aria-label="t('files.preview')">{{ file.content }}</pre>
            </template>
            <p v-else class="empty">{{ t('files.noPreview') }}</p>
          </div>
        </div>
      </template>
    </div>
  </section>
</template>

<style scoped>
.files-panel {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}
.path {
  opacity: 0.7;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.columns {
  display: grid;
  grid-template-columns: minmax(180px, 1fr) minmax(0, 2fr);
  gap: 12px;
  min-height: 320px;
  height: 100%;
}
.entries {
  overflow-y: auto;
  min-height: 0;
}
ul {
  list-style: none;
  padding: 0;
  margin: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.entry {
  display: flex;
  width: 100%;
  align-items: center;
  gap: 8px;
  text-align: left;
  border-color: transparent;
  background: transparent;
  padding: 4px 6px;
}
.entry.active {
  border-color: var(--accent);
  background: var(--surface-2);
}
.entry .name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.kind,
.size,
.badge,
.meta {
  font-size: 11px;
  opacity: 0.65;
}
.preview {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  border: 1px solid var(--line);
  border-radius: var(--radius-lg);
  background: var(--surface-inset);
  padding: 8px;
}
.preview-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}
.spacer {
  flex: 1;
}
.content {
  flex: 1;
  margin: 0;
  overflow: auto;
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 12px;
}
.editor {
  flex: 1;
  min-height: 260px;
  resize: vertical;
  font-family: var(--font-family-mono);
  font-size: 12px;
  line-height: 1.5;
}
.empty {
  opacity: 0.6;
  font-size: var(--font-size-small);
  margin: 0;
}
.mini {
  font-size: 11px;
  padding: 2px 6px;
}
@media (max-width: 860px) {
  .columns {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr);
  }
}
</style>

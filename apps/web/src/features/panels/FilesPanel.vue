<script setup lang="ts">
// Files panel (spec 0026c): browse the open session's workspace through the
// policy-checked FS routes. A refused path shows the daemon's policy verdict
// (outside / hard_denied / sensitive) instead of hiding the failure.

import { computed, onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { DaemonError } from '../../api/daemon';
import { t } from '../../i18n';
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
  truncated?: boolean;
}

interface PanelError {
  message: string;
  verdict?: string;
  code?: string;
}

const props = defineProps<{ client: DaemonClient }>();
const ui = useUiStore();
const listing = ref<FsListing>();
const file = ref<FsFile>();
const error = ref<PanelError>();
const loading = ref(false);

const canUp = computed(() => {
  const path = listing.value?.path ?? '.';
  return path !== '.' && path !== '' && path !== '/';
});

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
  try {
    const query = new URLSearchParams({ path: target });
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

async function openFile(entry: FsEntry): Promise<void> {
  const id = ui.currentSession;
  if (!id) return;
  loading.value = true;
  error.value = undefined;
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

function kindLabel(kind: string): string {
  return t(`files.kind.${kind}`);
}

onMounted(() => void loadListing('.'));
watch(
  () => ui.currentSession,
  () => void loadListing('.'),
);
</script>

<template>
  <section class="files-panel">
    <header>
      <h1>{{ t('files.title') }}</h1>
      <button type="button" :disabled="!canUp || loading" @click="up">{{ t('files.up') }}</button>
      <button type="button" :disabled="loading" @click="loadListing(listing?.path ?? '.')">
        {{ t('common.refresh') }}
      </button>
      <code v-if="listing" class="path">{{ listing.path }}</code>
    </header>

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
            <li v-if="!listing.entries.length && !loading" class="empty">
              {{ t('files.empty') }}
            </li>
          </ul>
          <p v-if="listing?.truncated" class="meta">{{ t('files.truncated') }}</p>
        </div>
        <div class="preview">
          <template v-if="file">
            <div class="preview-head">
              <strong>{{ file.path }}</strong>
              <span class="meta">{{ t('files.bytes', { count: file.bytes }) }}</span>
            </div>
            <pre class="content" :aria-label="t('files.preview')">{{ file.content }}</pre>
          </template>
          <p v-else class="empty">{{ t('files.noPreview') }}</p>
        </div>
      </div>
    </template>
  </section>
</template>

<style scoped>
.files-panel {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  padding: 12px 16px;
  gap: 8px;
  overflow: hidden;
}
header {
  display: flex;
  align-items: center;
  gap: 8px;
}
h1 {
  font-size: var(--font-size-large);
  font-weight: var(--font-weight-medium);
  margin: 0;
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
  flex: 1;
  min-height: 0;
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
  border-color: var(--border-focus);
  background: var(--surface-raised);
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
.badge {
  color: var(--palette-warning);
  opacity: 1;
}
.preview {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-lg);
  background: var(--surface-base);
  padding: 8px;
}
.preview-head {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 6px;
}
.content {
  flex: 1;
  margin: 0;
  overflow: auto;
  white-space: pre-wrap;
  word-break: break-word;
}
.empty {
  opacity: 0.6;
  font-size: var(--font-size-small);
  margin: 0;
}
.error {
  color: var(--palette-error);
  margin: 0;
}
@media (max-width: 860px) {
  .columns {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr);
  }
}
</style>

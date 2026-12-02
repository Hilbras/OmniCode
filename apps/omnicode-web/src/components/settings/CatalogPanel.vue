<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Badge, Button, Dialog, Icon, IconButton, Input, Spinner, Switch } from '@vendor/app-ui';
import { useOmniWebClient, getKimiWebApi } from '@vendor/app-client/client';
import { copyTextToClipboard } from '@vendor/app-core/lib';
import { useConfirmDialog } from '@vendor/app-client/composables';
import type { AppCatalogEntry } from '../../api/types';

const props = defineProps<{ kind: 'skills' | 'agents' }>();

const { t } = useI18n();
const client = useOmniWebClient();
const { confirm } = useConfirmDialog();

const loading = ref(false);
const loaded = ref(false);
const loadError = ref('');
const entries = ref<AppCatalogEntry[]>([]);
const query = ref('');
const selectedKey = ref<string | null>(null);
const copied = ref(false);
const busy = ref<string | null>(null);
const content = ref<string | null>(null);
const contentLoading = ref(false);
const contentError = ref('');
const contentCopied = ref(false);
const notice = ref('');
const createOpen = ref(false);
const createName = ref('');
const createDescription = ref('');
const createWhenToUse = ref('');
const createContent = ref('');
const creating = ref(false);
const createError = ref('');
const importInput = ref<HTMLInputElement | null>(null);
const newLabel = computed(() =>
  t(props.kind === 'skills' ? 'settings.catalog.newSkill' : 'settings.catalog.newAgent'),
);

const titleKey = computed(() => `settings.catalog.${props.kind}Title`);
const descKey = computed(() => `settings.catalog.${props.kind}Desc`);
const searchKey = computed(() => `settings.catalog.${props.kind}Search`);
const emptyKey = computed(() => `settings.catalog.${props.kind}Empty`);
const iconName = computed(() => (props.kind === 'skills' ? 'skill' : 'sparkles'));

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase();
  if (q === '') return entries.value;
  return entries.value.filter((entry) => {
    const haystack = [entry.name, entry.description, entry.whenToUse ?? '', entry.source, entry.path ?? '']
      .join('\n')
      .toLowerCase();
    return haystack.includes(q);
  });
});

const selected = computed(
  () => entries.value.find((entry) => keyOf(entry) === selectedKey.value) ?? null,
);

function keyOf(entry: AppCatalogEntry): string {
  return `${entry.source}:${entry.name}`;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function openDetails(entry: AppCatalogEntry): void {
  selectedKey.value = keyOf(entry);
  copied.value = false;
  contentCopied.value = false;
  void loadContent(entry);
}

function closeDetails(): void {
  selectedKey.value = null;
  copied.value = false;
  content.value = null;
  contentError.value = '';
  contentLoading.value = false;
}

let contentGeneration = 0;

async function loadContent(entry: AppCatalogEntry): Promise<void> {
  const generation = ++contentGeneration;
  content.value = null;
  contentError.value = '';
  contentLoading.value = true;
  contentCopied.value = false;
  try {
    const data = await getKimiWebApi().getCatalogContent(
      props.kind,
      entry.name,
      client.visibleWorkspace.value?.root,
    );
    if (generation !== contentGeneration) return;
    content.value = data?.content ?? null;
  } catch (error) {
    if (generation === contentGeneration) contentError.value = errorText(error);
  } finally {
    if (generation === contentGeneration) contentLoading.value = false;
  }
}

function copyContent(): void {
  if (content.value === null) return;
  void copyTextToClipboard(content.value).then((ok) => {
    if (!ok) return;
    contentCopied.value = true;
    setTimeout(() => {
      contentCopied.value = false;
    }, 1500);
  });
}

async function toggleSkill(entry: AppCatalogEntry): Promise<void> {
  if (busy.value !== null) return;
  busy.value = entry.name;
  loadError.value = '';
  try {
    const disabled = await getKimiWebApi().setCatalogSkillEnabled(entry.name, entry.disabled === true);
    entry.disabled = disabled.some((name) => name.toLowerCase() === entry.name.toLowerCase());
  } catch (error) {
    loadError.value = errorText(error);
  } finally {
    busy.value = null;
  }
}

function openCreate(): void {
  createOpen.value = true;
  createName.value = '';
  createDescription.value = '';
  createWhenToUse.value = '';
  createContent.value = '';
  createError.value = '';
}

async function submitCreate(): Promise<void> {
  if (creating.value) return;
  const name = createName.value.trim();
  const description = createDescription.value.trim();
  const content = createContent.value.trim();
  if (name === '') {
    createError.value = t('settings.catalog.nameRequired');
    return;
  }
  if (description === '') {
    createError.value = t('settings.catalog.descriptionRequired');
    return;
  }
  if (content === '') {
    createError.value = t('settings.catalog.contentRequired');
    return;
  }
  createError.value = '';
  creating.value = true;
  try {
    const whenToUse = createWhenToUse.value.trim();
    const created = await getKimiWebApi().createCatalogEntry(props.kind, {
      name,
      description,
      content,
      ...(whenToUse === '' ? {} : { whenToUse }),
    });
    await refresh();
    createOpen.value = false;
    notice.value = t('settings.catalog.created', { name: created.name });
    selectedKey.value = keyOf(created);
  } catch (error) {
    createError.value = errorText(error);
  } finally {
    creating.value = false;
  }
}

function pickImport(): void {
  importInput.value?.click();
}

function downloadBlob(fileName: string, blob: Blob): void {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = fileName;
  anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}

async function exportEntries(): Promise<void> {
  notice.value = '';
  try {
    const blob = await getKimiWebApi().exportCatalogEntries(props.kind);
    downloadBlob(`omnicode-${props.kind}.zip`, blob);
  } catch (error) {
    loadError.value = errorText(error);
  }
}

async function onImportFile(event: Event): Promise<void> {
  const target = event.target as HTMLInputElement;
  const file = target.files?.[0];
  target.value = '';
  if (file === undefined) return;
  notice.value = '';
  loadError.value = '';
  try {
    const summary = await getKimiWebApi().importCatalogEntries(
      props.kind,
      file,
      client.visibleWorkspace.value?.root,
    );
    await refresh();
    notice.value = t('settings.catalog.importSummary', {
      imported: summary.imported.length,
      skipped: summary.skipped.length,
    });
    if (summary.errors.length > 0) loadError.value = summary.errors.join('\n');
  } catch {
    loadError.value = t('settings.catalog.importInvalid');
  }
}

async function removeEntry(entry: AppCatalogEntry): Promise<void> {
  const confirmed = await confirm({
    title: t('settings.catalog.deleteTitle', { name: entry.name }),
    message: t('settings.catalog.deleteHint', { name: entry.name }),
    confirmLabel: t('settings.catalog.delete'),
    cancelLabel: t('common.cancel'),
  });
  if (!confirmed) return;
  busy.value = entry.name;
  loadError.value = '';
  try {
    const deleted = await getKimiWebApi().deleteCatalogEntry(
      props.kind,
      entry.name,
      client.visibleWorkspace.value?.root,
    );
    if (!deleted) {
      loadError.value = t('settings.catalog.deleteRefused');
      return;
    }
    await refresh();
    closeDetails();
    notice.value = t('settings.catalog.deleted', { name: entry.name });
  } catch (error) {
    loadError.value = errorText(error);
  } finally {
    busy.value = null;
  }
}

function copyPath(entry: AppCatalogEntry): void {
  if (entry.path === undefined) return;
  void copyTextToClipboard(entry.path).then((ok) => {
    if (!ok) return;
    copied.value = true;
    setTimeout(() => {
      copied.value = false;
    }, 1500);
  });
}

async function refresh(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const api = getKimiWebApi();
    const cwd = client.visibleWorkspace.value?.root;
    entries.value =
      props.kind === 'skills'
        ? await api.listCatalogSkills(cwd)
        : await api.listCatalogAgents(cwd);
    loaded.value = true;
  } catch (error) {
    loadError.value = errorText(error);
  } finally {
    loading.value = false;
  }
}

onMounted(() => {
  void refresh();
});
</script>

<template>
  <section class="cp">
    <div class="panel-head">
      <h4 class="panel-title">{{ t(titleKey) }}</h4>
      <p class="panel-desc">{{ t(descKey) }}</p>
    </div>

    <div class="cp-toolbar">
      <label class="cp-search">
        <Icon name="search" size="sm" />
        <Input v-model="query" size="sm" :placeholder="t(searchKey)" />
      </label>
      <span v-if="loaded" class="cp-count">{{ t('settings.catalog.count', { count: filtered.length }) }}</span>
      <Button variant="secondary" size="sm" @click="pickImport">{{ t('settings.catalog.import') }}</Button>
      <Button variant="secondary" size="sm" @click="exportEntries">{{ t('settings.catalog.export') }}</Button>
      <Button variant="secondary" size="sm" :loading="loading" @click="refresh">
        {{ t('settings.catalog.refresh') }}
      </Button>
      <Button variant="primary" size="sm" @click="openCreate">{{ newLabel }}</Button>
      <input
        ref="importInput"
        type="file"
        accept="application/zip,.zip"
        class="cp-file"
        @change="onImportFile"
      />
    </div>

    <p v-if="notice" class="cp-notice">{{ notice }}</p>

    <div v-if="loading && !loaded" class="cp-state">
      <Spinner size="sm" />
      <span>{{ t('settings.catalog.loading') }}</span>
    </div>

    <div v-else-if="loadError !== ''" class="cp-state cp-error">
      <span>{{ t('settings.catalog.loadError', { message: loadError }) }}</span>
      <Button variant="secondary" size="sm" @click="refresh">{{ t('settings.catalog.retry') }}</Button>
    </div>

    <p v-else-if="entries.length === 0" class="cp-state">{{ t(emptyKey) }}</p>
    <p v-else-if="filtered.length === 0" class="cp-state">{{ t('settings.catalog.noMatch') }}</p>

    <div v-else class="cp-grid">
      <button
        v-for="entry in filtered"
        :key="keyOf(entry)"
        type="button"
        class="cp-card"
        @click="openDetails(entry)"
      >
        <span class="cp-avatar" aria-hidden="true">
          <Icon :name="iconName" size="md" />
        </span>
        <span class="cp-title-row">
          <span class="cp-name">{{ entry.name }}</span>
          <Badge variant="neutral" size="sm">{{ entry.source }}</Badge>
          <Badge v-if="entry.disabled" variant="warning" size="sm">{{ t('settings.catalog.disabled') }}</Badge>
        </span>
        <span class="cp-desc">{{ entry.description || t('settings.catalog.noDescription') }}</span>
        <span class="cp-foot">
          <span class="cp-path">{{ entry.path ?? t('settings.catalog.builtIn') }}</span>
          <Icon class="cp-chevron" name="chevron-right" size="sm" />
        </span>
      </button>
    </div>

    <Dialog :open="selected !== null" :title="selected?.name" size="md" @update:open="closeDetails">
      <div v-if="selected" class="cp-detail">
        <div class="cp-detail-badges">
          <Badge variant="neutral" size="sm">{{ selected.source }}</Badge>
          <Badge v-if="selected.disabled" variant="warning" size="sm">{{ t('settings.catalog.disabled') }}</Badge>
        </div>
        <div v-if="kind === 'skills'" class="cp-detail-toggle">
          <span class="cp-detail-label">{{ t('settings.catalog.enabled') }}</span>
          <Switch
            :model-value="selected.disabled !== true"
            :disabled="busy === selected.name"
            :label="t('settings.catalog.enabled')"
            @update:model-value="toggleSkill(selected)"
          />
        </div>
        <section v-if="selected.tools && selected.tools.length > 0" class="cp-detail-section">
          <h5>{{ t('settings.catalog.tools') }}</h5>
          <div class="cp-chips">
            <code v-for="tool in selected.tools" :key="tool">{{ tool }}</code>
          </div>
        </section>
        <section v-if="selected.disallowedTools && selected.disallowedTools.length > 0" class="cp-detail-section">
          <h5>{{ t('settings.catalog.disallowedTools') }}</h5>
          <div class="cp-chips">
            <code v-for="tool in selected.disallowedTools" :key="tool">{{ tool }}</code>
          </div>
        </section>
        <section v-if="selected.description" class="cp-detail-section">
          <h5>{{ t('settings.catalog.description') }}</h5>
          <p>{{ selected.description }}</p>
        </section>
        <section v-if="selected.whenToUse" class="cp-detail-section">
          <h5>{{ t('settings.catalog.whenToUse') }}</h5>
          <p>{{ selected.whenToUse }}</p>
        </section>
        <section class="cp-detail-section">
          <div class="cp-detail-section-head">
            <h5>{{ t('settings.catalog.content') }}</h5>
            <IconButton
              v-if="content !== null"
              size="sm"
              :label="contentCopied ? t('settings.copied') : t('common.copy')"
              :tooltip="contentCopied ? t('settings.copied') : t('common.copy')"
              @click="copyContent"
            >
              <Icon :name="contentCopied ? 'check' : 'copy'" size="sm" />
            </IconButton>
          </div>
          <div v-if="contentLoading" class="cp-content-state">
            <Spinner size="sm" />
          </div>
          <p v-else-if="contentError !== ''" class="cp-content-state">{{ contentError }}</p>
          <pre v-else class="cp-content">{{ content ?? t('settings.catalog.contentUnavailable') }}</pre>
        </section>
        <section v-if="selected.path" class="cp-detail-section">
          <h5>{{ t('settings.catalog.path') }}</h5>
          <div class="cp-detail-path">
            <code>{{ selected.path }}</code>
            <IconButton
              size="sm"
              :label="copied ? t('settings.copied') : t('common.copy')"
              :tooltip="copied ? t('settings.copied') : t('common.copy')"
              @click="copyPath(selected)"
            >
              <Icon :name="copied ? 'check' : 'copy'" size="sm" />
            </IconButton>
          </div>
        </section>
      </div>
      <template #foot>
        <Button
          v-if="selected?.source === 'user'"
          variant="danger"
          size="sm"
          :disabled="busy === selected.name"
          @click="selected && removeEntry(selected)"
        >
          {{ t('settings.catalog.delete') }}
        </Button>
        <Button variant="secondary" size="sm" @click="closeDetails">{{ t('common.close') }}</Button>
      </template>
    </Dialog>

    <Dialog :open="createOpen" :title="newLabel" :description="t('settings.catalog.createDesc')" size="md" @update:open="createOpen = false">
      <div class="cp-form">
        <label class="cp-field">
          <span>{{ t('settings.catalog.name') }}</span>
          <Input v-model="createName" size="sm" :placeholder="t('settings.catalog.namePlaceholder')" />
        </label>
        <label class="cp-field">
          <span>{{ t('settings.catalog.description') }}</span>
          <Input v-model="createDescription" size="sm" :placeholder="t('settings.catalog.descriptionPlaceholder')" />
        </label>
        <label class="cp-field">
          <span>{{ t('settings.catalog.whenToUse') }}</span>
          <Input v-model="createWhenToUse" size="sm" :placeholder="t('settings.catalog.whenToUsePlaceholder')" />
        </label>
        <label class="cp-field">
          <span>{{ t('settings.catalog.content') }}</span>
          <textarea
            v-model="createContent"
            class="cp-textarea"
            rows="8"
            :placeholder="t('settings.catalog.contentPlaceholder')"
          />
        </label>
        <p v-if="createError" class="cp-form-error">{{ createError }}</p>
      </div>
      <template #foot>
        <Button variant="secondary" size="sm" :disabled="creating" @click="createOpen = false">
          {{ t('common.cancel') }}
        </Button>
        <Button variant="primary" size="sm" :loading="creating" @click="submitCreate">
          {{ t('settings.catalog.create') }}
        </Button>
      </template>
    </Dialog>
  </section>
</template>

<style scoped>
.cp {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  min-height: 0;
}
.cp-toolbar {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.cp-search {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex: 1;
  min-width: 0;
  color: var(--color-text-faint);
}
.cp-search :deep(.ui-input) {
  flex: 1;
}
.cp-count {
  flex: none;
  color: var(--color-text-faint);
  font-size: var(--text-xs);
}
.cp-file {
  display: none;
}
.cp-notice {
  margin: 0;
  color: var(--color-accent);
  font-size: var(--text-xs);
}
.cp-form {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.cp-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
}
.cp-textarea {
  padding: var(--space-2) var(--space-3);
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  resize: vertical;
}
.cp-textarea:focus {
  outline: none;
  box-shadow: inset var(--p-focus-ring);
}
.cp-form-error {
  margin: 0;
  color: var(--color-danger, var(--color-text-muted));
  font-size: var(--text-xs);
}
.cp-state {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin: 0;
  padding: var(--space-4) 0;
  color: var(--color-text-muted);
  font-size: var(--text-xs);
}
.cp-error {
  color: var(--color-danger, var(--color-text-muted));
  flex-direction: column;
  align-items: flex-start;
}
.cp-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: var(--space-2);
  overflow-y: auto;
  min-height: 0;
  padding: 2px;
}
.cp-card {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: var(--space-2);
  padding: var(--space-3);
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-xl);
  background: var(--color-surface);
  text-align: start;
  cursor: pointer;
  transition:
    background-color var(--duration-slow) var(--ease-out),
    border-color var(--duration-slow) var(--ease-out),
    box-shadow var(--duration-slow) var(--ease-out);
}
.cp-card:hover {
  background: var(--color-hover);
  border-color: var(--color-accent-bd);
  box-shadow: var(--shadow-sm);
}
.cp-card:focus-visible {
  outline: none;
  box-shadow: inset var(--p-focus-ring);
}
.cp-avatar {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  flex: none;
  border-radius: var(--radius-md);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.cp-title-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}
.cp-name {
  flex: 0 1 auto;
  min-width: 0;
  color: var(--color-text);
  font-size: var(--text-sm);
  font-weight: var(--weight-medium);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.cp-desc {
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  min-height: calc(var(--text-xs) * var(--leading-normal) * 2);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
}
.cp-foot {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin-top: auto;
  padding-top: var(--space-1);
  min-width: 0;
  color: var(--color-text-quaternary);
}
.cp-path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
  font-size: var(--text-xs);
}
.cp-chevron {
  flex: none;
  opacity: 0.5;
  transition:
    transform var(--duration-slow) var(--ease-out),
    opacity var(--duration-slow) var(--ease-out);
}
.cp-card:hover .cp-chevron {
  opacity: 1;
  transform: translateX(2px);
}
.cp-detail {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}
.cp-detail-badges {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.cp-detail-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.cp-content-state {
  display: flex;
  align-items: center;
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--text-xs);
}
.cp-content {
  margin: 0;
  max-height: 260px;
  overflow: auto;
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.cp-detail-section h5 {
  margin: 0 0 var(--space-1);
  color: var(--color-text-faint);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.cp-detail-section p {
  margin: 0;
  color: var(--color-text);
  font-size: var(--text-sm);
  line-height: var(--leading-normal);
  white-space: pre-wrap;
}
.cp-detail-path {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-md);
  background: var(--color-surface);
}
.cp-detail-toggle {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  min-height: 44px;
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-md);
  background: var(--color-surface);
}
.cp-detail-label {
  color: var(--color-text);
  font-size: var(--text-sm);
}
.cp-chips {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1);
}
.cp-chips code {
  padding: 2px 6px;
  border-radius: var(--radius-sm);
  background: var(--color-surface);
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--text-xs);
}
.cp-detail-path code {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
@media (prefers-reduced-motion: reduce) {
  .cp-card,
  .cp-chevron {
    transition: none;
  }
}
</style>

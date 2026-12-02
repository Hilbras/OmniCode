<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Badge, Button, Dialog, Icon, IconButton, Input, Select, Spinner, Switch } from '@vendor/app-ui';
import { getKimiWebApi, useOmniWebClient } from '@vendor/app-client/client';
import { copyTextToClipboard } from '@vendor/app-core/lib';
import { useConfirmDialog } from '@vendor/app-client/composables';
import type {
  AppMcpAuthState,
  AppMcpServerEntry,
  AppMcpServerInput,
  AppMcpServerLocator,
  AppMcpServerTools,
} from '../../api/types';

const { t } = useI18n();
const client = useOmniWebClient();
const { confirm } = useConfirmDialog();

const loading = ref(false);
const loaded = ref(false);
const loadError = ref('');
const servers = ref<AppMcpServerEntry[]>([]);
const busy = ref<string | null>(null);
const query = ref('');
const selectedName = ref<string | null>(null);
const copied = ref(false);
const notice = ref('');
const addOpen = ref(false);
const addName = ref('');
const addTransport = ref<'stdio' | 'http' | 'sse'>('stdio');
const addCommand = ref('');
const addArgs = ref('');
const addUrl = ref('');
const adding = ref(false);
const addError = ref('');
const importInput = ref<HTMLInputElement | null>(null);
const testingName = ref<string | null>(null);
const testResult = ref<{ success: boolean; output: string } | null>(null);
const toolsResult = ref<AppMcpServerTools | null>(null);
const toolsLoading = ref(false);
const authStatuses = ref<Record<string, AppMcpAuthState>>({});
const authPhase = ref<'idle' | 'starting' | 'waiting'>('idle');
const authFlowId = ref<string | null>(null);
const authError = ref('');

const transportOptions = computed(() => [
  { value: 'stdio', label: 'stdio' },
  { value: 'http', label: 'http' },
  { value: 'sse', label: 'sse' },
]);

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function commandLine(entry: AppMcpServerEntry): string | null {
  const command = entry.config['command'];
  if (typeof command !== 'string') return null;
  const args = Array.isArray(entry.config['args'])
    ? entry.config['args'].filter((arg): arg is string => typeof arg === 'string')
    : [];
  return [command, ...args].join(' ');
}

function endpoint(entry: AppMcpServerEntry): string | null {
  const url = entry.config['url'];
  return typeof url === 'string' ? url : null;
}

function transportLabel(entry: AppMcpServerEntry): string {
  const transport = entry.config['transport'];
  if (transport === 'stdio') return commandLine(entry) ?? 'stdio';
  if (transport === 'sse' || transport === 'http') return endpoint(entry) ?? String(transport);
  return commandLine(entry) ?? endpoint(entry) ?? '-';
}

function enabledFlag(entry: AppMcpServerEntry): boolean {
  return entry.config['enabled'] !== false;
}

function deferredFlag(entry: AppMcpServerEntry): boolean {
  return entry.config['deferred'] === true;
}

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase();
  const sorted = [...servers.value].sort((a, b) => a.name.localeCompare(b.name));
  if (q === '') return sorted;
  return sorted.filter((entry) => {
    const haystack = [entry.name, entry.source, transportLabel(entry)].join('\n').toLowerCase();
    return haystack.includes(q);
  });
});

const selected = computed(
  () => servers.value.find((entry) => entry.name === selectedName.value) ?? null,
);

function openDetails(entry: AppMcpServerEntry): void {
  selectedName.value = entry.name;
  copied.value = false;
  testResult.value = null;
  toolsResult.value = null;
  authError.value = '';
  void loadAuthStatuses();
}

function locatorOf(entry: AppMcpServerEntry): AppMcpServerLocator {
  return entry.plugin === undefined
    ? { source: 'global', name: entry.name }
    : { source: 'plugin', pluginId: entry.plugin.id, serverName: entry.name };
}

function authOf(entry: AppMcpServerEntry): AppMcpAuthState | undefined {
  return authStatuses.value[entry.name];
}

function showAuth(entry: AppMcpServerEntry): boolean {
  const status = authOf(entry);
  return status === 'oauth-required' || status === 'oauth-expired' || status === 'oauth-authorized';
}

function authLabel(entry: AppMcpServerEntry): string {
  switch (authOf(entry)) {
    case 'oauth-authorized':
      return t('settings.mcp.authAuthorized');
    case 'oauth-expired':
      return t('settings.mcp.authExpired');
    default:
      return t('settings.mcp.authRequired');
  }
}

async function loadAuthStatuses(): Promise<void> {
  try {
    const root = client.visibleWorkspace.value?.root;
    const statuses = await getKimiWebApi().getMcpAuthStatuses(
      root === undefined ? undefined : { cwd: root },
    );
    const next: Record<string, AppMcpAuthState> = {};
    for (const item of statuses) next[item.name] = item.authStatus;
    authStatuses.value = next;
  } catch {
    authStatuses.value = {};
  }
}

function openExternalUrl(target: string): void {
  const desktop = (window as { kimiDesktop?: { openExternal?: (url: string) => Promise<boolean> } })
    .kimiDesktop;
  if (desktop?.openExternal !== undefined) {
    void desktop.openExternal(target);
    return;
  }
  window.open(target, '_blank', 'noopener');
}

async function loadTools(entry: AppMcpServerEntry): Promise<void> {
  if (toolsLoading.value) return;
  toolsLoading.value = true;
  toolsResult.value = null;
  try {
    toolsResult.value = await getKimiWebApi().listMcpServerTools(
      entry.name,
      client.visibleWorkspace.value?.root,
    );
  } catch (error) {
    toolsResult.value = {
      name: entry.name,
      connected: false,
      tools: [],
      error: errorText(error),
    };
  } finally {
    toolsLoading.value = false;
  }
}

async function signIn(entry: AppMcpServerEntry): Promise<void> {
  if (authPhase.value !== 'idle') return;
  authPhase.value = 'starting';
  authError.value = '';
  try {
    const root = client.visibleWorkspace.value?.root;
    const begin = await getKimiWebApi().beginMcpAuth(
      locatorOf(entry),
      root === undefined ? undefined : { cwd: root },
    );
    if (begin.status === 'already-authorized') {
      authStatuses.value = { ...authStatuses.value, [entry.name]: 'oauth-authorized' };
      return;
    }
    authFlowId.value = begin.flowId;
    authPhase.value = 'waiting';
    openExternalUrl(begin.authorizationUrl);
    await getKimiWebApi().completeMcpAuth({ flowId: begin.flowId, timeoutMs: 900_000 });
    authStatuses.value = { ...authStatuses.value, [entry.name]: 'oauth-authorized' };
  } catch (error) {
    authError.value = errorText(error);
  } finally {
    authPhase.value = 'idle';
    authFlowId.value = null;
  }
}

async function cancelAuth(): Promise<void> {
  const flowId = authFlowId.value;
  if (flowId === null) return;
  await getKimiWebApi().cancelMcpAuth(flowId).catch(() => undefined);
}

async function signOut(entry: AppMcpServerEntry): Promise<void> {
  authError.value = '';
  try {
    const root = client.visibleWorkspace.value?.root;
    await getKimiWebApi().resetMcpAuth(
      locatorOf(entry),
      root === undefined ? undefined : { cwd: root },
    );
    authStatuses.value = { ...authStatuses.value, [entry.name]: 'oauth-required' };
  } catch (error) {
    authError.value = errorText(error);
  }
}

function closeDetails(): void {
  selectedName.value = null;
  copied.value = false;
  testResult.value = null;
  toolsResult.value = null;
}

function openAdd(): void {
  addOpen.value = true;
  addName.value = '';
  addTransport.value = 'stdio';
  addCommand.value = '';
  addArgs.value = '';
  addUrl.value = '';
  addError.value = '';
}

async function submitAdd(): Promise<void> {
  if (adding.value) return;
  const name = addName.value.trim();
  if (name === '') {
    addError.value = t('settings.mcp.nameRequired');
    return;
  }
  const input: AppMcpServerInput = { name, transport: addTransport.value };
  if (addTransport.value === 'stdio') {
    const command = addCommand.value.trim();
    if (command === '') {
      addError.value = t('settings.mcp.commandRequired');
      return;
    }
    input.command = command;
    const args = addArgs.value
      .split('\n')
      .map((arg) => arg.trim())
      .filter((arg) => arg !== '');
    if (args.length > 0) input.args = args;
  } else {
    const url = addUrl.value.trim();
    if (!/^https?:\/\//.test(url)) {
      addError.value = t('settings.mcp.urlRequired');
      return;
    }
    input.url = url;
  }
  addError.value = '';
  adding.value = true;
  try {
    servers.value = await getKimiWebApi().addMcpServer(input, client.visibleWorkspace.value?.root);
    addOpen.value = false;
    notice.value = t('settings.mcp.added', { name });
  } catch (error) {
    addError.value = errorText(error);
  } finally {
    adding.value = false;
  }
}

function pickImport(): void {
  importInput.value?.click();
}

function downloadJson(fileName: string, data: unknown): void {
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = fileName;
  anchor.click();
  setTimeout(() => URL.revokeObjectURL(url), 0);
}

async function exportServers(): Promise<void> {
  notice.value = '';
  try {
    const data = await getKimiWebApi().exportMcpServers(client.visibleWorkspace.value?.root);
    downloadJson('omnicode-mcp-servers.json', data);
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
    const parsed = JSON.parse(await file.text()) as unknown;
    const raw =
      parsed !== null && typeof parsed === 'object' && !Array.isArray(parsed)
        ? (parsed as { mcpServers?: unknown }).mcpServers
        : undefined;
    if (raw === null || typeof raw !== 'object' || Array.isArray(raw)) {
      throw new Error('invalid export');
    }
    const summary = await getKimiWebApi().importMcpServers(
      raw as Record<string, Record<string, unknown>>,
      client.visibleWorkspace.value?.root,
    );
    await refresh();
    notice.value = t('settings.mcp.importSummary', {
      imported: summary.imported.length,
      skipped: summary.skipped.length,
    });
    if (summary.errors.length > 0) loadError.value = summary.errors.join('\n');
  } catch {
    loadError.value = t('settings.mcp.importInvalid');
  }
}

async function runTest(entry: AppMcpServerEntry): Promise<void> {
  if (testingName.value !== null) return;
  testingName.value = entry.name;
  testResult.value = null;
  try {
    const root = client.visibleWorkspace.value?.root;
    testResult.value = await getKimiWebApi().testMcpServer({
      name: entry.name,
      ...(root === undefined ? {} : { cwd: root }),
    });
  } catch (error) {
    testResult.value = { success: false, output: errorText(error) };
  } finally {
    testingName.value = null;
  }
}

function copyValue(value: string): void {
  void copyTextToClipboard(value).then((ok) => {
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
    servers.value = await getKimiWebApi().listMcpServers(client.visibleWorkspace.value?.root);
    loaded.value = true;
  } catch (error) {
    loadError.value = errorText(error);
  } finally {
    loading.value = false;
  }
}

async function patch(
  entry: AppMcpServerEntry,
  key: 'enabled' | 'deferred',
  value: boolean,
): Promise<void> {
  if (busy.value !== null) return;
  busy.value = entry.name;
  loadError.value = '';
  try {
    servers.value = await getKimiWebApi().updateMcpServer(
      entry.name,
      { ...entry.config, [key]: value },
      client.visibleWorkspace.value?.root,
    );
  } catch (error) {
    loadError.value = errorText(error);
  } finally {
    busy.value = null;
  }
}

async function remove(entry: AppMcpServerEntry): Promise<void> {
  const confirmed = await confirm({
    title: t('settings.mcp.removeTitle', { name: entry.name }),
    message: t('settings.mcp.removeHint', { name: entry.name }),
    confirmLabel: t('settings.mcp.remove'),
    cancelLabel: t('common.cancel'),
  });
  if (!confirmed) return;
  busy.value = entry.name;
  loadError.value = '';
  try {
    servers.value = await getKimiWebApi().removeMcpServer(
      entry.name,
      client.visibleWorkspace.value?.root,
    );
    if (selectedName.value === entry.name) closeDetails();
  } catch (error) {
    loadError.value = errorText(error);
  } finally {
    busy.value = null;
  }
}

onMounted(() => {
  void refresh();
  void loadAuthStatuses();
});
</script>

<template>
  <section class="mp">
    <div class="panel-head">
      <h4 class="panel-title">{{ t('settings.mcp.title') }}</h4>
      <p class="panel-desc">{{ t('settings.mcp.desc') }}</p>
    </div>

    <div class="mp-toolbar">
      <label class="mp-search">
        <Icon name="search" size="sm" />
        <Input v-model="query" size="sm" :placeholder="t('settings.mcp.search')" />
      </label>
      <span v-if="loaded" class="mp-count">{{ t('settings.mcp.count', { count: filtered.length }) }}</span>
      <Button variant="secondary" size="sm" @click="pickImport">{{ t('settings.mcp.import') }}</Button>
      <Button variant="secondary" size="sm" @click="exportServers">{{ t('settings.mcp.export') }}</Button>
      <Button variant="secondary" size="sm" :loading="loading" @click="refresh">
        {{ t('settings.mcp.refresh') }}
      </Button>
      <Button variant="primary" size="sm" @click="openAdd">{{ t('settings.mcp.add') }}</Button>
      <input
        ref="importInput"
        type="file"
        accept="application/json,.json"
        class="mp-file"
        @change="onImportFile"
      />
    </div>

    <p v-if="notice" class="mp-notice">{{ notice }}</p>

    <div v-if="loading && !loaded" class="mp-state">
      <Spinner size="sm" />
      <span>{{ t('settings.mcp.loading') }}</span>
    </div>

    <div v-else-if="loadError !== ''" class="mp-state mp-error">
      <span>{{ t('settings.mcp.loadError', { message: loadError }) }}</span>
      <Button variant="secondary" size="sm" @click="refresh">{{ t('settings.mcp.retry') }}</Button>
    </div>

    <p v-else-if="servers.length === 0" class="mp-state">{{ t('settings.mcp.empty') }}</p>
    <p v-else-if="filtered.length === 0" class="mp-state">{{ t('settings.mcp.noMatch') }}</p>

    <div v-else class="mp-grid">
      <button
        v-for="entry in filtered"
        :key="`${entry.source}:${entry.name}`"
        type="button"
        class="mp-card"
        @click="openDetails(entry)"
      >
        <span class="mp-avatar" aria-hidden="true"><Icon name="tool" size="md" /></span>
        <span class="mp-title-row">
          <span class="mp-name">{{ entry.name }}</span>
          <Badge variant="neutral" size="sm">{{ entry.source }}</Badge>
        </span>
        <span class="mp-transport">{{ transportLabel(entry) }}</span>
        <span class="mp-foot">
          <Badge :variant="enabledFlag(entry) ? 'success' : 'neutral'" size="sm" dot>
            {{ enabledFlag(entry) ? t('settings.mcp.stateOn') : t('settings.mcp.stateOff') }}
          </Badge>
          <Badge :variant="deferredFlag(entry) ? 'info' : 'neutral'" size="sm">
            {{ deferredFlag(entry) ? t('settings.mcp.stateDeferred') : t('settings.mcp.stateInline') }}
          </Badge>
          <Badge v-if="!entry.mutable" variant="warning" size="sm">{{ t('settings.mcp.readOnly') }}</Badge>
          <Icon class="mp-chevron" name="chevron-right" size="sm" />
        </span>
      </button>
    </div>

    <Dialog :open="selected !== null" :title="selected?.name" size="md" @update:open="closeDetails">
      <div v-if="selected" class="mp-detail">
        <div class="mp-detail-badges">
          <Badge variant="neutral" size="sm">{{ selected.source }}</Badge>
          <Badge v-if="!selected.mutable" variant="warning" size="sm">{{ t('settings.mcp.readOnly') }}</Badge>
        </div>

        <section v-if="showAuth(selected)" class="mp-detail-section">
          <h5>{{ t('settings.mcp.auth') }}</h5>
          <div class="mp-auth-row">
            <Badge
              :variant="authOf(selected) === 'oauth-authorized' ? 'success' : 'warning'"
              size="sm"
            >
              {{ authLabel(selected) }}
            </Badge>
            <Button
              v-if="authOf(selected) === 'oauth-authorized'"
              variant="secondary"
              size="sm"
              @click="signOut(selected)"
            >
              {{ t('settings.mcp.authSignOut') }}
            </Button>
            <template v-else>
              <Button
                variant="secondary"
                size="sm"
                :loading="authPhase === 'starting'"
                :disabled="authPhase !== 'idle'"
                @click="signIn(selected)"
              >
                {{ t('settings.mcp.authSignIn') }}
              </Button>
              <Button v-if="authPhase === 'waiting'" variant="ghost" size="sm" @click="cancelAuth">
                {{ t('common.cancel') }}
              </Button>
            </template>
          </div>
          <p v-if="authPhase === 'waiting'" class="mp-auth-hint">
            {{ t('settings.mcp.authWaitingHint') }}
          </p>
          <p v-if="authError" class="mp-form-error">{{ authError }}</p>
        </section>

        <div class="mp-detail-rows">
          <label class="mp-detail-row">
            <span class="mp-detail-label">{{ t('settings.mcp.enabled') }}</span>
            <Switch
              :model-value="enabledFlag(selected)"
              :disabled="!selected.mutable || busy === selected.name"
              :label="t('settings.mcp.enabled')"
              @update:model-value="patch(selected, 'enabled', $event)"
            />
          </label>
          <label class="mp-detail-row">
            <span class="mp-detail-label">
              {{ t('settings.mcp.deferred') }}
              <span class="mp-detail-hint">{{ t('settings.mcp.deferredHint') }}</span>
            </span>
            <Switch
              :model-value="deferredFlag(selected)"
              :disabled="!selected.mutable || busy === selected.name"
              :label="t('settings.mcp.deferred')"
              @update:model-value="patch(selected, 'deferred', $event)"
            />
          </label>
        </div>

        <section class="mp-detail-section">
          <h5>{{ t('settings.mcp.connection') }}</h5>
          <div class="mp-test-row">
            <Button
              variant="secondary"
              size="sm"
              :loading="testingName === selected.name"
              @click="runTest(selected)"
            >
              {{ t('settings.mcp.test') }}
            </Button>
            <span
              v-if="testResult"
              class="mp-test-result"
              :class="testResult.success ? 'is-ok' : 'is-fail'"
            >{{ testResult.output }}</span>
          </div>
        </section>
        <section class="mp-detail-section">
          <div class="mp-detail-section-head">
            <h5>{{ t('settings.mcp.tools') }}</h5>
            <Button
              variant="secondary"
              size="sm"
              :loading="toolsLoading"
              @click="loadTools(selected)"
            >
              {{ t('settings.mcp.toolsShow') }}
            </Button>
          </div>
          <template v-if="toolsResult">
            <p v-if="!toolsResult.connected" class="mp-test-result is-fail">
              {{ toolsResult.error ?? t('settings.mcp.toolsFailed') }}
            </p>
            <template v-else>
              <p class="mp-tools-count">
                {{ t('settings.mcp.toolsCount', { count: toolsResult.tools.length }) }}
              </p>
              <p v-if="toolsResult.tools.length === 0" class="mp-test-result">
                {{ t('settings.mcp.toolsEmpty') }}
              </p>
              <ul v-else class="mp-tools">
                <li v-for="tool in toolsResult.tools" :key="tool.name">
                  <code>{{ tool.name }}</code>
                  <span v-if="tool.description">{{ tool.description }}</span>
                </li>
              </ul>
            </template>
          </template>
        </section>

        <section v-if="commandLine(selected)" class="mp-detail-section">
          <h5>{{ t('settings.mcp.command') }}</h5>
          <div class="mp-detail-value">
            <code>{{ commandLine(selected) }}</code>
            <IconButton
              size="sm"
              :label="copied ? t('settings.copied') : t('common.copy')"
              :tooltip="copied ? t('settings.copied') : t('common.copy')"
              @click="copyValue(commandLine(selected) ?? '')"
            >
              <Icon :name="copied ? 'check' : 'copy'" size="sm" />
            </IconButton>
          </div>
        </section>
        <section v-if="endpoint(selected)" class="mp-detail-section">
          <h5>{{ t('settings.mcp.endpoint') }}</h5>
          <div class="mp-detail-value">
            <code>{{ endpoint(selected) }}</code>
            <IconButton
              size="sm"
              :label="copied ? t('settings.copied') : t('common.copy')"
              :tooltip="copied ? t('settings.copied') : t('common.copy')"
              @click="copyValue(endpoint(selected) ?? '')"
            >
              <Icon :name="copied ? 'check' : 'copy'" size="sm" />
            </IconButton>
          </div>
        </section>
      </div>
      <template #foot>
        <Button
          v-if="selected?.mutable"
          variant="danger"
          size="sm"
          :disabled="busy === selected.name"
          @click="selected && remove(selected)"
        >
          {{ t('settings.mcp.remove') }}
        </Button>
        <Button variant="secondary" size="sm" @click="closeDetails">{{ t('common.close') }}</Button>
      </template>
    </Dialog>

    <Dialog :open="addOpen" :title="t('settings.mcp.addTitle')" :description="t('settings.mcp.addDesc')" size="md" @update:open="addOpen = false">
      <div class="mp-form">
        <label class="mp-field">
          <span>{{ t('settings.mcp.name') }}</span>
          <Input v-model="addName" size="sm" :placeholder="t('settings.mcp.namePlaceholder')" />
        </label>
        <label class="mp-field">
          <span>{{ t('settings.mcp.transport') }}</span>
          <Select v-model="addTransport" :options="transportOptions" size="sm" />
        </label>
        <template v-if="addTransport === 'stdio'">
          <label class="mp-field">
            <span>{{ t('settings.mcp.command') }}</span>
            <Input v-model="addCommand" size="sm" :placeholder="t('settings.mcp.commandPlaceholder')" />
          </label>
          <label class="mp-field">
            <span>{{ t('settings.mcp.args') }}</span>
            <textarea v-model="addArgs" class="mp-textarea" rows="3" :placeholder="t('settings.mcp.argsPlaceholder')" />
          </label>
        </template>
        <label v-else class="mp-field">
          <span>{{ t('settings.mcp.url') }}</span>
          <Input v-model="addUrl" size="sm" :placeholder="t('settings.mcp.urlPlaceholder')" />
        </label>
        <p v-if="addError" class="mp-form-error">{{ addError }}</p>
      </div>
      <template #foot>
        <Button variant="secondary" size="sm" :disabled="adding" @click="addOpen = false">
          {{ t('common.cancel') }}
        </Button>
        <Button variant="primary" size="sm" :loading="adding" @click="submitAdd">
          {{ t('settings.mcp.addAction') }}
        </Button>
      </template>
    </Dialog>
  </section>
</template>

<style scoped>
.mp {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  min-height: 0;
}
.mp-toolbar {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.mp-search {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex: 1;
  min-width: 0;
  color: var(--color-text-faint);
}
.mp-search :deep(.ui-input) {
  flex: 1;
}
.mp-count {
  flex: none;
  color: var(--color-text-faint);
  font-size: var(--text-xs);
}
.mp-file {
  display: none;
}
.mp-notice {
  margin: 0;
  color: var(--color-accent);
  font-size: var(--text-xs);
}
.mp-auth-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex-wrap: wrap;
}
.mp-auth-hint {
  margin: var(--space-1) 0 0;
  color: var(--color-text-faint);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
}
.mp-test-row {
  display: flex;
  align-items: center;
  gap: var(--space-3);
  min-height: 32px;
}
.mp-test-result {
  min-width: 0;
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  overflow-wrap: anywhere;
}
.mp-test-result.is-ok {
  color: var(--color-success, var(--color-accent));
}
.mp-test-result.is-fail {
  color: var(--color-danger, var(--color-text-muted));
}
.mp-form {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.mp-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
}
.mp-textarea {
  padding: var(--space-2) var(--space-3);
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-md);
  background: var(--color-surface);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  resize: vertical;
}
.mp-textarea:focus {
  outline: none;
  box-shadow: inset var(--p-focus-ring);
}
.mp-form-error {
  margin: 0;
  color: var(--color-danger, var(--color-text-muted));
  font-size: var(--text-xs);
}
.mp-state {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin: 0;
  padding: var(--space-4) 0;
  color: var(--color-text-muted);
  font-size: var(--text-xs);
}
.mp-error {
  color: var(--color-danger, var(--color-text-muted));
  flex-direction: column;
  align-items: flex-start;
}
.mp-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: var(--space-2);
  overflow-y: auto;
  min-height: 0;
  padding: 2px;
}
.mp-card {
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
.mp-card:hover {
  background: var(--color-hover);
  border-color: var(--color-accent-bd);
  box-shadow: var(--shadow-sm);
}
.mp-card:focus-visible {
  outline: none;
  box-shadow: inset var(--p-focus-ring);
}
.mp-avatar {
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
.mp-title-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}
.mp-name {
  flex: 0 1 auto;
  min-width: 0;
  color: var(--color-text);
  font-size: var(--text-sm);
  font-weight: var(--weight-medium);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mp-transport {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--text-xs);
}
.mp-foot {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
  margin-top: auto;
  padding-top: var(--space-1);
  min-width: 0;
}
.mp-chevron {
  flex: none;
  margin-inline-start: auto;
  color: var(--color-text-quaternary);
  opacity: 0.5;
  transition:
    transform var(--duration-slow) var(--ease-out),
    opacity var(--duration-slow) var(--ease-out);
}
.mp-card:hover .mp-chevron {
  opacity: 1;
  transform: translateX(2px);
}
.mp-detail {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}
.mp-detail-badges {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.mp-detail-rows {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  border-radius: var(--radius-md);
  background: var(--color-surface);
}
.mp-detail-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  min-height: 44px;
  padding: var(--space-2) var(--space-3);
}
.mp-detail-row + .mp-detail-row {
  border-top: var(--p-hairline) solid var(--color-line);
}
.mp-detail-label {
  min-width: 0;
  color: var(--color-text);
  font-size: var(--text-sm);
}
.mp-detail-hint {
  display: block;
  margin-top: 2px;
  max-width: 34em;
  color: var(--color-text-faint);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
}
.mp-detail-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.mp-tools-count {
  margin: 0 0 var(--space-1);
  color: var(--color-text-faint);
  font-size: var(--text-xs);
}
.mp-tools {
  list-style: none;
  margin: 0;
  padding: 0;
  max-height: 220px;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.mp-tools li {
  display: flex;
  flex-direction: column;
  gap: 1px;
  padding: var(--space-1) var(--space-2);
  border-radius: var(--radius-sm);
  background: var(--color-surface);
}
.mp-tools code {
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  color: var(--color-text);
}
.mp-tools span {
  color: var(--color-text-faint);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.mp-detail-section h5 {
  margin: 0 0 var(--space-1);
  color: var(--color-text-faint);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.mp-detail-value {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-md);
  background: var(--color-surface);
}
.mp-detail-value code {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
@media (prefers-reduced-motion: reduce) {
  .mp-card,
  .mp-chevron {
    transition: none;
  }
}
</style>

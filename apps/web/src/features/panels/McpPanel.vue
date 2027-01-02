<script setup lang="ts">
// MCP admin (WEB-20): list, add stdio/http/sse servers, edit config JSON,
// enable/disable, test, OAuth start/status/revoke and remove.

import { onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { useToastsStore } from '../../stores/toasts';
import AppIcon from '../ui/AppIcon.vue';

const props = defineProps<{ client: DaemonClient }>();
const toasts = useToastsStore();
const servers = ref<models.McpServerView[]>([]);
const error = ref<string>();
const name = ref('');
const transport = ref<'stdio' | 'http' | 'sse'>('stdio');
const target = ref('');
const editingName = ref<string>();
const editConfig = ref('');
const testResult = ref<string>();

async function refresh() {
  try {
    const data = await props.client.request<models.McpServersResponse>('GET', '/api/v2/mcp');
    servers.value = Array.isArray(data?.servers) ? data.servers : [];
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

function buildConfig(kind: string, value: string): unknown {
  if (kind === 'stdio') {
    const parts = value.trim().split(/\s+/);
    return { command: parts[0] ?? '', args: parts.slice(1) };
  }
  return { url: value.trim() };
}

async function add() {
  if (!name.value.trim() || !target.value.trim()) return;
  try {
    await props.client.request('POST', '/api/v2/mcp', {
      name: name.value.trim(),
      config: buildConfig(transport.value, target.value),
    });
    name.value = '';
    target.value = '';
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

function beginEdit(server: models.McpServerView) {
  editingName.value = server.name;
  editConfig.value = JSON.stringify(
    { transport: server.transport, target: server.target },
    null,
    2,
  );
}

async function saveEdit(server: models.McpServerView) {
  try {
    let config: unknown;
    try {
      config = JSON.parse(editConfig.value);
    } catch {
      config = { url: editConfig.value.trim() };
    }
    await props.client.request('PATCH', `/api/v2/mcp/${encodeURIComponent(server.name)}`, {
      config,
    });
    editingName.value = undefined;
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function toggle(server: models.McpServerView) {
  await props.client.request('PATCH', `/api/v2/mcp/${encodeURIComponent(server.name)}`, {
    enabled: !server.enabled,
  });
  await refresh();
}

async function remove(server: models.McpServerView) {
  await props.client.request('DELETE', `/api/v2/mcp/${encodeURIComponent(server.name)}`);
  await refresh();
}

async function test(server: models.McpServerView) {
  try {
    const result = await props.client.request<models.McpTestResult>(
      'POST',
      `/api/v2/mcp/${encodeURIComponent(server.name)}/test`,
    );
    testResult.value = result.ok
      ? t('mcp.testOk', {
          name: server.name,
          count: result.tools?.length ?? 0,
          ms: result.latency_ms,
        })
      : t('mcp.testFailed', { name: server.name, error: result.error ?? t('mcp.failedGeneric') });
  } catch (cause) {
    testResult.value = t('mcp.testFailed', {
      name: server.name,
      error: cause instanceof Error ? cause.message : String(cause),
    });
  }
}

async function startAuth(server: models.McpServerView) {
  try {
    const data = await props.client.request<models.McpAuthStart>(
      'POST',
      `/api/v2/mcp/${encodeURIComponent(server.name)}/auth`,
    );
    window.open(data.authorization_url, '_blank', 'noopener');
    toasts.success(t('mcp.loginStarted', { name: server.name }));
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function revoke(server: models.McpServerView) {
  try {
    await props.client.request('DELETE', `/api/v2/mcp/${encodeURIComponent(server.name)}/auth`);
    toasts.success(t('mcp.revoked', { name: server.name }));
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

onMounted(refresh);
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('mcp.title') }}</h1>
      <span class="spacer" />
      <button type="button" @click="refresh">{{ t('common.refresh') }}</button>
    </header>
    <div class="panel-body">
      <form class="add-row" @submit.prevent="add">
        <input v-model="name" type="text" :placeholder="t('mcp.namePlaceholder')" :aria-label="t('mcp.namePlaceholder')" />
        <select v-model="transport" :aria-label="t('mcp.transport')">
          <option value="stdio">stdio</option>
          <option value="http">http</option>
          <option value="sse">sse</option>
        </select>
        <input v-model="target" type="text" :placeholder="t('mcp.targetPlaceholder')" :aria-label="t('mcp.target')" />
        <button type="submit" class="primary" :disabled="!name.trim() || !target.trim()">{{ t('mcp.add') }}</button>
      </form>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <p v-if="testResult" class="meta" role="status">{{ testResult }}</p>
      <div v-for="server in servers" :key="server.name" class="server-card">
        <div class="server-head">
          <strong>{{ server.name }}</strong>
          <span class="badge">{{ server.transport }}</span>
          <span v-if="server.pending" class="badge accent">{{ t('mcp.oauthPending') }}</span>
          <span v-if="server.auth === 'oauth'" class="badge ok">{{ t('mcp.oauthReady') }}</span>
          <code class="target">{{ server.target }}</code>
          <span class="spacer" />
          <label class="toggle"><input type="checkbox" :checked="server.enabled" :aria-label="`${t('mcp.enabled')} ${server.name}`" @change="toggle(server)" /> {{ t('mcp.enabled') }}</label>
          <button type="button" class="mini" @click="test(server)">{{ t('mcp.test') }}</button>
          <button v-if="server.transport !== 'stdio'" type="button" class="mini" @click="startAuth(server)">{{ t('mcp.startLogin') }}</button>
          <button v-if="server.auth === 'oauth'" type="button" class="mini" @click="revoke(server)">{{ t('mcp.revoke') }}</button>
          <button type="button" class="mini" @click="beginEdit(server)">{{ t('mcp.edit') }}</button>
          <button type="button" class="danger mini" @click="remove(server)"><AppIcon name="trash" :size="12" /> {{ t('mcp.remove') }}</button>
        </div>
        <div v-if="editingName === server.name" class="edit-row">
          <textarea v-model="editConfig" rows="4" :aria-label="t('mcp.config')" />
          <div class="row">
            <button type="button" class="primary mini" @click="saveEdit(server)">{{ t('mcp.save') }}</button>
            <button type="button" class="ghost mini" @click="editingName = undefined">{{ t('mcp.cancelEdit') }}</button>
          </div>
        </div>
      </div>
      <p v-if="!servers.length" class="empty">{{ t('mcp.noServers') }}</p>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
.add-row { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 10px; }
.add-row input[type='text'] { flex: 1; min-width: 140px; }
.server-card { border: 1px solid var(--line); border-radius: var(--radius-lg); padding: 8px; margin-bottom: 8px; background: var(--surface-inset); }
.server-head { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.target { font-size: 11px; color: var(--text-muted); max-width: 320px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.toggle { font-size: 11px; color: var(--text-muted); display: inline-flex; align-items: center; gap: 3px; }
.mini { font-size: 11px; padding: 2px 6px; display: inline-flex; align-items: center; gap: 3px; }
.edit-row { margin-top: 8px; display: flex; flex-direction: column; gap: 6px; }
.edit-row textarea { width: 100%; font-family: var(--font-family-mono); font-size: 12px; }
</style>

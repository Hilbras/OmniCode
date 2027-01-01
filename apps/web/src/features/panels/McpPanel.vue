<script setup lang="ts">
// MCP manager (spec 0026b): list servers with status, test one, start/revoke
// OAuth and add/remove entries.

import { onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';

interface McpServer {
  name: string;
  transport: string;
  enabled: boolean;
  target: string;
  auth?: string | null;
  oauth?: unknown;
  pending: boolean;
}

const props = defineProps<{ client: DaemonClient }>();
const servers = ref<McpServer[]>([]);
const error = ref<string>();
const name = ref('');
const command = ref('');
const testResult = ref<string>();

async function refresh() {
  try {
    const data = await props.client.request<{ servers: McpServer[] }>('GET', '/api/v2/mcp');
    servers.value = data.servers;
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function add() {
  if (!name.value.trim() || !command.value.trim()) return;
  try {
    await props.client.request('POST', '/api/v2/mcp', {
      name: name.value.trim(),
      config: { command: command.value.trim(), args: [] },
    });
    name.value = '';
    command.value = '';
    await refresh();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function toggle(server: McpServer) {
  await props.client.request('PATCH', `/api/v2/mcp/${encodeURIComponent(server.name)}`, {
    enabled: !server.enabled,
  });
  await refresh();
}

async function remove(server: McpServer) {
  await props.client.request('DELETE', `/api/v2/mcp/${encodeURIComponent(server.name)}`);
  await refresh();
}

async function test(server: McpServer) {
  try {
    const result = await props.client.request<{ ok: boolean; error?: string; tools: unknown[] }>(
      'POST',
      `/api/v2/mcp/${encodeURIComponent(server.name)}/test`,
    );
    testResult.value = result.ok
      ? t('mcp.ok', { name: server.name, count: result.tools.length })
      : t('mcp.failed', { name: server.name, error: result.error ?? t('mcp.failedGeneric') });
  } catch (cause) {
    testResult.value = t('mcp.failed', {
      name: server.name,
      error: cause instanceof Error ? cause.message : String(cause),
    });
  }
}

async function startAuth(server: McpServer) {
  const data = await props.client.request<{ authorization_url: string }>(
    'POST',
    `/api/v2/mcp/${encodeURIComponent(server.name)}/auth`,
  );
  window.open(data.authorization_url, '_blank', 'noopener');
  await refresh();
}

onMounted(refresh);
</script>

<template>
  <section class="mcp-panel">
    <header>
      <h1>{{ t('mcp.title') }}</h1>
      <button type="button" @click="refresh">{{ t('common.refresh') }}</button>
    </header>
    <form @submit.prevent="add">
      <input
        v-model="name"
        type="text"
        :placeholder="t('mcp.namePlaceholder')"
        :aria-label="t('mcp.namePlaceholder')"
      />
      <input
        v-model="command"
        type="text"
        :placeholder="t('mcp.commandPlaceholder')"
        :aria-label="t('mcp.commandPlaceholder')"
      />
      <button type="submit" class="primary" :disabled="!name.trim() || !command.trim()">
        {{ t('mcp.add') }}
      </button>
    </form>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <p v-if="testResult" class="meta" role="status">{{ testResult }}</p>
    <table>
      <thead>
        <tr>
          <th>{{ t('mcp.name') }}</th>
          <th>{{ t('mcp.transport') }}</th>
          <th>{{ t('mcp.enabled') }}</th>
          <th />
        </tr>
      </thead>
      <tbody>
        <tr v-for="server in servers" :key="server.name">
          <td>
            {{ server.name }}
            <span v-if="server.pending" class="badge">{{ t('mcp.pending') }}</span>
          </td>
          <td><code>{{ server.transport }}</code></td>
          <td>
            <input
              type="checkbox"
              :checked="server.enabled"
              :aria-label="`${t('mcp.enabled')} ${server.name}`"
              @change="toggle(server)"
            />
          </td>
          <td class="actions">
            <button type="button" @click="test(server)">{{ t('mcp.test') }}</button>
            <button v-if="server.auth === 'oauth'" type="button" @click="startAuth(server)">
              {{ t('mcp.login') }}
            </button>
            <button type="button" class="danger" @click="remove(server)">
              {{ t('mcp.remove') }}
            </button>
          </td>
        </tr>
        <tr v-if="!servers.length">
          <td colspan="4" class="empty">{{ t('mcp.empty') }}</td>
        </tr>
      </tbody>
    </table>
  </section>
</template>

<style scoped>
.mcp-panel {
  padding: 12px 16px;
  overflow-y: auto;
}
header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
}
h1 {
  font-size: var(--font-size-large);
  font-weight: var(--font-weight-medium);
}
form {
  display: flex;
  gap: 8px;
  margin: 8px 0 12px;
}
form input {
  flex: 1;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: var(--font-size-small);
}
th,
td {
  text-align: left;
  padding: 6px 8px;
  border-bottom: 1px solid var(--border-muted);
}
.actions {
  display: flex;
  gap: 6px;
}
button.danger {
  border-color: var(--palette-error);
  color: var(--palette-error);
}
.badge {
  margin-left: 6px;
  font-size: 10px;
  opacity: 0.7;
}
.meta,
.empty {
  font-size: var(--font-size-small);
  opacity: 0.7;
}
.error {
  color: var(--palette-error);
}
</style>

<script setup lang="ts">
// Search panel (spec 0026b/c): kernel index search with kind and session
// scope filters, honest completeness and opening a hit's session.

import { ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useChatStore } from '../../stores/chat';
import { useUiStore } from '../../stores/ui';

interface Hit {
  session_id: string;
  message_id: string;
  role: string;
  snippet: string;
  ts?: number;
}

interface SearchResponse {
  hits: Hit[];
  total: number | null;
  complete: boolean;
  reason?: string | null;
}

const props = defineProps<{ client: DaemonClient }>();
const ui = useUiStore();
const chat = useChatStore();
const text = ref('');
const kind = ref('');
const scope = ref<'all' | 'session'>(ui.currentSession ? 'session' : 'all');
const hits = ref<Hit[]>([]);
const total = ref<number | null>(null);
const complete = ref(true);
const reason = ref<string | null>(null);
const error = ref<string>();
const busy = ref(false);

async function search() {
  const query = text.value.trim();
  if (!query) return;
  busy.value = true;
  try {
    const params = new URLSearchParams({ text: query, limit: '50' });
    if (kind.value) params.set('kind', kind.value);
    if (scope.value === 'session' && ui.currentSession) {
      params.set('session_id', ui.currentSession);
    }
    const data = await props.client.request<SearchResponse>('GET', `/api/v1/search?${params}`);
    hits.value = data.hits;
    total.value = data.total;
    complete.value = data.complete;
    reason.value = data.reason ?? null;
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}

async function openHit(hit: Hit) {
  ui.openSession(hit.session_id);
  await chat.open(props.client, hit.session_id);
}
</script>

<template>
  <section class="search-panel">
    <form @submit.prevent="search">
      <input
        v-model="text"
        type="search"
        :placeholder="t('search.placeholder')"
        :aria-label="t('search.placeholder')"
      />
      <select v-model="scope" :aria-label="t('search.scopeLabel')">
        <option value="all">{{ t('search.scope.all') }}</option>
        <option value="session">{{ t('search.scope.session') }}</option>
      </select>
      <select v-model="kind" :aria-label="t('search.kindLabel')">
        <option value="">{{ t('search.kind.any') }}</option>
        <option value="user">{{ t('search.kind.user') }}</option>
        <option value="assistant">{{ t('search.kind.assistant') }}</option>
        <option value="tool">{{ t('search.kind.tool') }}</option>
      </select>
      <button type="submit" class="primary" :disabled="busy || !text.trim()">
        {{ t('search.submit') }}
      </button>
    </form>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <p v-else-if="total !== null" class="meta">
      {{
        total !== null
          ? t('search.results', { shown: hits.length, total })
          : t('search.resultsUnknown', { shown: hits.length })
      }}
      {{ complete ? '' : reason ? t('search.incompleteReason', { reason }) : t('search.incomplete') }}
    </p>
    <ul :aria-label="t('search.hits')">
      <li v-for="(hit, index) in hits" :key="`${hit.message_id}-${hit.ts ?? 0}-${index}`">
        <span class="role">{{ hit.role }}</span>
        <span class="snippet">{{ hit.snippet }}</span>
        <span class="meta-row">
          <code class="session">{{ hit.session_id }}</code>
          <button type="button" class="ghost" @click="openHit(hit)">
            {{ t('search.open') }}
          </button>
        </span>
      </li>
      <li v-if="!hits.length && !busy" class="empty">{{ t('search.empty') }}</li>
    </ul>
  </section>
</template>

<style scoped>
.search-panel {
  padding: 12px 16px;
  overflow-y: auto;
}
form {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
form input {
  flex: 1;
  min-width: 160px;
}
select {
  background: var(--surface-base);
  color: inherit;
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-md);
  padding: 4px 8px;
  font: inherit;
}
ul {
  list-style: none;
  padding: 0;
  margin: 12px 0 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
li {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 2px 8px;
  font-size: var(--font-size-small);
  border-bottom: 1px solid var(--border-muted);
  padding-bottom: 6px;
}
.role {
  text-transform: uppercase;
  font-size: 10px;
  opacity: 0.7;
}
.snippet {
  white-space: pre-wrap;
}
.meta-row {
  grid-column: 2;
  display: flex;
  align-items: center;
  gap: 8px;
}
.session {
  opacity: 0.6;
}
.meta-row button {
  font-size: 11px;
  padding: 2px 6px;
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

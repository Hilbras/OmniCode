<script setup lang="ts">
// Search panel (spec 0026b): kernel index search with kind filters.

import { ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';

interface Hit {
  session_id: string;
  message_id: string;
  role: string;
  snippet: string;
  ts?: number;
}

const props = defineProps<{ client: DaemonClient }>();
const text = ref('');
const kind = ref('');
const hits = ref<Hit[]>([]);
const total = ref<number | null>(null);
const complete = ref(true);
const error = ref<string>();
const busy = ref(false);

async function search() {
  const query = text.value.trim();
  if (!query) return;
  busy.value = true;
  try {
    const params = new URLSearchParams({ text: query, limit: '50' });
    if (kind.value) params.set('kind', kind.value);
    const data = await props.client.request<{
      hits: Hit[];
      total: number | null;
      complete: boolean;
    }>('GET', `/api/v1/search?${params}`);
    hits.value = data.hits;
    total.value = data.total;
    complete.value = data.complete;
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <section class="search-panel">
    <form @submit.prevent="search">
      <input v-model="text" type="search" placeholder="Search transcripts…" />
      <select v-model="kind">
        <option value="">any</option>
        <option value="user">user</option>
        <option value="assistant">assistant</option>
        <option value="tool">tool</option>
      </select>
      <button type="submit" class="primary" :disabled="busy || !text.trim()">Search</button>
    </form>
    <p v-if="error" class="error">{{ error }}</p>
    <p v-else-if="total !== null" class="meta">
      {{ hits.length }} hit(s){{ total !== null ? ` of ${total}` : '' }}
      {{ complete ? '' : '(scan budget reached)' }}
    </p>
    <ul>
      <li v-for="hit in hits" :key="`${hit.message_id}-${hit.ts}`">
        <span class="role">{{ hit.role }}</span>
        <span class="snippet">{{ hit.snippet }}</span>
        <code class="session">{{ hit.session_id }}</code>
      </li>
      <li v-if="!hits.length && !busy" class="empty">No results yet.</li>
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
  gap: 8px;
}
form input {
  flex: 1;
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
.session {
  grid-column: 2;
  opacity: 0.6;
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

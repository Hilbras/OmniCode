<script setup lang="ts">
import { computed } from 'vue';
import { useConfigStore } from '../../stores/config';
import { useUiStore } from '../../stores/ui';

const config = useConfigStore();
const ui = useUiStore();
const providers = computed(() => config.providers);
</script>

<template>
  <section class="panel">
    <h1>Settings</h1>
    <fieldset>
      <legend>Theme</legend>
      <label><input v-model="ui.theme" type="radio" value="dark" @change="ui.setTheme('dark')" /> dark</label>
      <label><input v-model="ui.theme" type="radio" value="light" @change="ui.setTheme('light')" /> light</label>
    </fieldset>
    <p class="meta">
      Default model: <code>{{ config.defaultModel ?? 'unset' }}</code> ·
      {{ config.configuredCount }} configured provider(s)
    </p>
    <p v-if="config.error" class="error">{{ config.error }}</p>
    <table>
      <thead>
        <tr>
          <th>provider</th>
          <th>wire</th>
          <th>key</th>
          <th>models</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="provider in providers.slice(0, 40)" :key="provider.id">
          <td>{{ provider.label }}</td>
          <td><code>{{ provider.wire }}</code></td>
          <td>{{ provider.has_key ? 'yes' : '—' }}</td>
          <td>{{ provider.models.length }}</td>
        </tr>
      </tbody>
    </table>
    <p class="meta">
      Provider editing, MCP, skills and memory management land with the later panels (0026b/c).
    </p>
  </section>
</template>

<style scoped>
.panel {
  padding: 16px;
  overflow-y: auto;
}
h1 {
  font-size: 15px;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}
th,
td {
  text-align: left;
  padding: 6px 8px;
  border-bottom: 1px solid var(--border, #2a2a2a);
}
.meta {
  font-size: 12px;
  opacity: 0.7;
}
.error {
  color: var(--err, #b23a48);
}
</style>

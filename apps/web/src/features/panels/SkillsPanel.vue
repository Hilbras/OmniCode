<script setup lang="ts">
// Skills + plugins catalog panels (spec 0026b).

import { onMounted, ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';

interface Skill {
  name: string;
  description: string;
  source: string;
  trust: string;
  path: string;
}

interface Plugin {
  id: string;
  version?: string | null;
  source: string;
  enabled: boolean;
}

const props = defineProps<{ client: DaemonClient }>();
const skills = ref<Skill[]>([]);
const plugins = ref<Plugin[]>([]);
const diagnostics = ref<string[]>([]);
const error = ref<string>();

async function refresh() {
  try {
    const skillData = await props.client.request<{ skills: Skill[] }>('GET', '/api/v1/skills');
    skills.value = skillData.skills;
    const pluginData = await props.client.request<{ plugins: Plugin[]; diagnostics: string[] }>(
      'GET',
      '/api/v1/plugins',
    );
    plugins.value = pluginData.plugins;
    diagnostics.value = pluginData.diagnostics;
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function toggle(plugin: Plugin) {
  await props.client.request('PATCH', `/api/v1/plugins/${encodeURIComponent(plugin.id)}`, {
    enabled: !plugin.enabled,
  });
  await refresh();
}

onMounted(refresh);
</script>

<template>
  <section class="catalog-panel">
    <header>
      <h1>{{ t('skills.title') }}</h1>
      <button type="button" @click="refresh">{{ t('common.refresh') }}</button>
    </header>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <h2>{{ t('skills.skills', { count: skills.length }) }}</h2>
    <table>
      <thead>
        <tr>
          <th>{{ t('skills.name') }}</th>
          <th>{{ t('skills.source') }}</th>
          <th>{{ t('skills.trust') }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="skill in skills" :key="skill.name">
          <td>
            {{ skill.name }}
            <div class="description">{{ skill.description }}</div>
          </td>
          <td><code>{{ skill.source }}</code></td>
          <td>{{ skill.trust }}</td>
        </tr>
        <tr v-if="!skills.length">
          <td colspan="3" class="empty">{{ t('skills.emptySkills') }}</td>
        </tr>
      </tbody>
    </table>
    <h2>{{ t('skills.plugins', { count: plugins.length }) }}</h2>
    <table>
      <thead>
        <tr>
          <th>{{ t('skills.name') }}</th>
          <th>{{ t('skills.version') }}</th>
          <th>{{ t('skills.enabled') }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="plugin in plugins" :key="plugin.id">
          <td>{{ plugin.id }}</td>
          <td>{{ plugin.version ?? '—' }}</td>
          <td>
            <input
              type="checkbox"
              :checked="plugin.enabled"
              :aria-label="`${t('skills.enabled')} ${plugin.id}`"
              @change="toggle(plugin)"
            />
          </td>
        </tr>
        <tr v-if="!plugins.length">
          <td colspan="3" class="empty">{{ t('skills.emptyPlugins') }}</td>
        </tr>
      </tbody>
    </table>
    <ul v-if="diagnostics.length" class="diagnostics">
      <li v-for="line in diagnostics" :key="line">{{ line }}</li>
    </ul>
  </section>
</template>

<style scoped>
.catalog-panel {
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
h2 {
  font-size: var(--font-size-base);
  font-weight: var(--font-weight-medium);
  margin: 14px 0 4px;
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
.description {
  font-size: 11px;
  color: var(--text-muted);
}
.diagnostics {
  font-size: var(--font-size-small);
  color: var(--palette-warning);
}
.empty {
  opacity: 0.6;
}
.error {
  color: var(--palette-error);
}
</style>

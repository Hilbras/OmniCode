<script setup lang="ts">
// Skills & plugins catalog (WEB-20): skill detail/activation and plugin
// install/enable/disable/remove with diagnostics.

import { computed, onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { useToastsStore } from '../../stores/toasts';

const props = defineProps<{ client: DaemonClient; initial?: 'skills' | 'plugins' }>();
const toasts = useToastsStore();
const skills = ref<models.SkillView[]>([]);
const plugins = ref<models.InstalledPlugin[]>([]);
const diagnostics = ref<string[]>([]);
const hostVersion = ref('');
const selectedSkill = ref<models.SkillDetail>();
const sourceDir = ref('');
const error = ref<string>();
const tab = ref<'skills' | 'plugins'>(props.initial ?? 'skills');

const diagnosticsCount = computed(() => diagnostics.value.length);

async function refresh() {
  try {
    const skillData = await props.client.request<models.SkillsResponse>('GET', '/api/v1/skills');
    skills.value = Array.isArray(skillData?.skills) ? skillData.skills : [];
    const pluginData = await props.client.request<models.PluginsResponse>('GET', '/api/v1/plugins');
    plugins.value = Array.isArray(pluginData?.plugins) ? pluginData.plugins : [];
    diagnostics.value = Array.isArray(pluginData?.diagnostics) ? pluginData.diagnostics : [];
    hostVersion.value = pluginData?.engine_host_version ?? '';
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function openSkill(skill: models.SkillView) {
  try {
    selectedSkill.value = await props.client.request<models.SkillDetail>(
      'GET',
      `/api/v1/skills/${encodeURIComponent(skill.name)}`,
    );
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function activateSkill(skill: { name: string }) {
  try {
    await props.client.request(
      'POST',
      `/api/v1/skills/${encodeURIComponent(skill.name)}/activate`,
      {},
    );
    toasts.success(t('skills.activated', { name: skill.name }));
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function togglePlugin(plugin: models.InstalledPlugin) {
  try {
    await props.client.request('PATCH', `/api/v1/plugins/${encodeURIComponent(plugin.id)}`, {
      enabled: !plugin.enabled,
    });
    toasts.success(
      plugin.enabled
        ? t('skills.disabledAction', { name: plugin.id })
        : t('skills.enabledAction', { name: plugin.id }),
    );
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function removePlugin(plugin: models.InstalledPlugin) {
  try {
    await props.client.request('DELETE', `/api/v1/plugins/${encodeURIComponent(plugin.id)}`);
    toasts.success(t('skills.removed', { name: plugin.id }));
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function installPlugin() {
  if (!sourceDir.value.trim()) return;
  try {
    const data = await props.client.request<models.PluginsResponse>('POST', '/api/v1/plugins', {
      source_dir: sourceDir.value.trim(),
    });
    plugins.value = data.plugins ?? [];
    diagnostics.value = data.diagnostics ?? [];
    sourceDir.value = '';
    toasts.success(t('skills.installed', { name: 'plugin' }));
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

onMounted(refresh);
watch(
  () => props.initial,
  (next) => {
    if (next) tab.value = next;
  },
);
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('skills.title') }}</h1>
      <button type="button" class="ghost mini" :class="{ on: tab === 'skills' }" @click="tab = 'skills'">{{ t('skills.skills', { count: skills.length }) }}</button>
      <button type="button" class="ghost mini" :class="{ on: tab === 'plugins' }" @click="tab = 'plugins'">{{ t('skills.plugins', { count: plugins.length }) }}</button>
      <span class="spacer" />
      <button type="button" @click="refresh">{{ t('common.refresh') }}</button>
    </header>
    <div class="panel-body">
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <template v-if="tab === 'skills'">
        <div class="split">
          <table class="data">
            <thead><tr><th>{{ t('skills.name') }}</th><th>{{ t('skills.source') }}</th><th>{{ t('skills.trust') }}</th><th /></tr></thead>
            <tbody>
              <tr v-for="skill in skills" :key="skill.name" :class="{ selected: selectedSkill?.skill.name === skill.name }">
                <td><button type="button" class="link" @click="openSkill(skill)">{{ skill.name }}</button><div class="meta">{{ skill.description }}</div></td>
                <td><code>{{ skill.source }}</code></td>
                <td>{{ skill.trust }}</td>
                <td><button type="button" class="mini" @click="activateSkill(skill)">{{ t('skills.activate') }}</button></td>
              </tr>
              <tr v-if="!skills.length"><td colspan="4" class="empty">{{ t('skills.emptySkills') }}</td></tr>
            </tbody>
          </table>
          <aside class="detail">
            <template v-if="selectedSkill">
              <h2>{{ selectedSkill.skill.name }}</h2>
              <p class="meta">{{ selectedSkill.skill.path }}</p>
              <pre class="body">{{ selectedSkill.body }}</pre>
              <button type="button" class="primary mini" @click="activateSkill(selectedSkill.skill)">{{ t('skills.activate') }}</button>
            </template>
            <p v-else class="empty">{{ t('skills.noDetail') }}</p>
          </aside>
        </div>
      </template>
      <template v-else>
        <form class="install-row" @submit.prevent="installPlugin">
          <input v-model="sourceDir" type="text" :placeholder="t('skills.installPlaceholder')" :aria-label="t('skills.installPlaceholder')" />
          <button type="submit" class="primary" :disabled="!sourceDir.trim()">{{ t('skills.install') }}</button>
        </form>
        <p v-if="hostVersion" class="meta">{{ t('skills.hostVersion', { version: hostVersion }) }}</p>
        <table class="data">
          <thead><tr><th>{{ t('skills.name') }}</th><th>{{ t('skills.version') }}</th><th>{{ t('skills.source') }}</th><th>{{ t('skills.enabled') }}</th><th /></tr></thead>
          <tbody>
            <tr v-for="plugin in plugins" :key="plugin.id">
              <td>{{ plugin.id }}</td>
              <td>{{ plugin.version ?? '—' }}</td>
              <td><code>{{ plugin.source }}</code></td>
              <td><input type="checkbox" :checked="plugin.enabled" :aria-label="`${t('skills.enabled')} ${plugin.id}`" @change="togglePlugin(plugin)" /></td>
              <td><button type="button" class="danger mini" @click="removePlugin(plugin)">{{ t('common.remove') }}</button></td>
            </tr>
            <tr v-if="!plugins.length"><td colspan="5" class="empty">{{ t('skills.noPlugins') }}</td></tr>
          </tbody>
        </table>
        <div v-if="diagnosticsCount" class="diagnostics">
          <h2>{{ t('skills.diagnostics', { count: diagnosticsCount }) }}</h2>
          <ul><li v-for="line in diagnostics" :key="line">{{ line }}</li></ul>
        </div>
      </template>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
.mini { font-size: 11px; padding: 2px 6px; }
.mini.on { border-color: var(--accent); color: var(--accent); background: var(--accent-soft); }
.split { display: grid; grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr); gap: 12px; }
tr.selected { background: var(--surface-inset); }
.link { border: none; background: transparent; padding: 0; color: var(--accent); font-weight: var(--font-weight-medium); }
.detail { border-left: 1px solid var(--line); padding-left: 12px; min-width: 0; }
.detail h2 { margin: 0 0 4px; font-size: 14px; }
.body { white-space: pre-wrap; max-height: 50vh; overflow: auto; font-size: 12px; background: var(--surface-inset); padding: 8px; border-radius: var(--radius-md); }
.install-row { display: flex; gap: 8px; margin-bottom: 8px; }
.install-row input { flex: 1; }
.diagnostics h2 { font-size: 13px; color: var(--warn); }
.diagnostics ul { font-size: 12px; color: var(--warn); }
@media (max-width: 860px) { .split { grid-template-columns: 1fr; } .detail { border-left: none; padding-left: 0; } }
</style>

<script setup lang="ts">
// Settings shell (WEB-18): searchable tabbed settings over typed daemon
// routes — general/appearance, providers, account, agent/config, skills, MCP,
// plugins, connectors, shortcuts, advanced/experiments, archived and about.

import { computed, onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { isLocale, LOCALES, locale, setLocale, t } from '../../i18n';
import { useConfigStore } from '../../stores/config';
import { useRuntimeStore } from '../../stores/runtime';
import { useSessionsStore } from '../../stores/sessions';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';
import McpPanel from '../panels/McpPanel.vue';
import SkillsPanel from '../panels/SkillsPanel.vue';
import AccountTab from '../settings/AccountTab.vue';
import ConfigTab from '../settings/ConfigTab.vue';
import ProvidersTab from '../settings/ProvidersTab.vue';
import ShortcutsTab from '../settings/ShortcutsTab.vue';
import AppIcon from '../ui/AppIcon.vue';
import type { IconName } from '../ui/icons';

const props = defineProps<{ client: DaemonClient; payload?: string }>();
const config = useConfigStore();
const runtime = useRuntimeStore();
const ui = useUiStore();
const sessions = useSessionsStore();
const toasts = useToastsStore();

type SettingsTab =
  | 'general'
  | 'providers'
  | 'account'
  | 'agent'
  | 'skills'
  | 'mcp'
  | 'plugins'
  | 'connectors'
  | 'shortcuts'
  | 'advanced'
  | 'experiments'
  | 'archived'
  | 'about';

const tabs: { id: SettingsTab; labelKey: string; icon: IconName }[] = [
  { id: 'general', labelKey: 'settings.tab.general', icon: 'settings' },
  { id: 'providers', labelKey: 'settings.tab.providers', icon: 'bot' },
  { id: 'account', labelKey: 'settings.tab.account', icon: 'user' },
  { id: 'agent', labelKey: 'settings.tab.agent', icon: 'sparkles' },
  { id: 'skills', labelKey: 'settings.tab.skills', icon: 'skill' },
  { id: 'mcp', labelKey: 'settings.tab.mcp', icon: 'mcp' },
  { id: 'plugins', labelKey: 'settings.tab.plugins', icon: 'plugin' },
  { id: 'connectors', labelKey: 'settings.tab.connectors', icon: 'layers' },
  { id: 'shortcuts', labelKey: 'settings.tab.shortcuts', icon: 'command' },
  { id: 'advanced', labelKey: 'settings.tab.advanced', icon: 'code' },
  { id: 'experiments', labelKey: 'settings.tab.experiments', icon: 'sparkles' },
  { id: 'archived', labelKey: 'settings.tab.archived', icon: 'archive' },
  { id: 'about', labelKey: 'settings.tab.about', icon: 'info' },
];

const active = ref<SettingsTab>('general');
const search = ref('');
const connections = ref<models.ConnectionsResponse>();
const connectionsError = ref<string>();

const visibleTabs = computed(() => {
  const needle = search.value.trim().toLowerCase();
  if (!needle) return tabs;
  return tabs.filter(
    (tab) => t(tab.labelKey).toLowerCase().includes(needle) || tab.id.includes(needle),
  );
});
const currentLocale = computed(() => locale.value);
const capabilities = computed(() => runtime.meta?.capabilities);

function onLocale(value: string) {
  if (isLocale(value)) setLocale(value);
}

async function loadConnections() {
  try {
    connections.value = await props.client.request<models.ConnectionsResponse>(
      'GET',
      '/api/v1/connections',
    );
    connectionsError.value = undefined;
  } catch (cause) {
    connectionsError.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function refreshArchived() {
  await sessions.refreshAll(props.client);
}

async function restoreArchived(session: models.SessionSummary) {
  try {
    await sessions.archive(props.client, session.id, false);
    toasts.success(t('toast.restored'));
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

onMounted(() => {
  void config.refresh(props.client);
  void runtime.loadMeta(props.client);
});

watch(active, (tab) => {
  if (tab === 'connectors' && !connections.value) void loadConnections();
  if (tab === 'archived') void refreshArchived();
});
</script>

<template>
  <section class="panel settings-panel">
    <header class="panel-header">
      <h1>{{ t('settings.title') }}</h1>
      <input v-model="search" type="search" class="tab-search" :placeholder="t('common.search')" :aria-label="t('common.search')" />
      <span class="spacer" />
      <span class="meta">{{ t('settings.providersConfigured', { count: config.configuredCount }) }}</span>
    </header>
    <div class="settings-body">
      <nav class="settings-tabs" role="tablist" :aria-label="t('settings.title')">
        <button
          v-for="tab in visibleTabs"
          :key="tab.id"
          type="button"
          role="tab"
          class="settings-tab"
          :class="{ active: active === tab.id }"
          :aria-selected="active === tab.id"
          @click="active = tab.id"
        >
          <AppIcon :name="tab.icon" :size="14" />
          <span>{{ t(tab.labelKey) }}</span>
        </button>
      </nav>
      <div class="settings-content">
        <template v-if="active === 'general'">
          <h2>{{ t('settings.generalTitle') }}</h2>
          <fieldset>
            <legend>{{ t('settings.theme') }}</legend>
            <label>
              <input v-model="ui.theme" type="radio" value="dark" data-testid="theme-dark" @change="ui.setTheme('dark')" />
              {{ t('settings.theme.dark') }}
            </label>
            <label>
              <input v-model="ui.theme" type="radio" value="light" data-testid="theme-light" @change="ui.setTheme('light')" />
              {{ t('settings.theme.light') }}
            </label>
          </fieldset>
          <fieldset>
            <legend>{{ t('settings.style') }}</legend>
            <select :value="ui.style" :aria-label="t('settings.style')" @change="ui.setStyle(($event.target as HTMLSelectElement).value === 'oc2' ? 'oc2' : 'studio')">
              <option value="studio">{{ t('settings.style.studio') }}</option>
              <option value="oc2">{{ t('settings.style.oc2') }}</option>
            </select>
          </fieldset>
          <fieldset>
            <legend>{{ t('settings.language') }}</legend>
            <select :value="currentLocale" data-testid="locale-select" :aria-label="t('settings.language')" @change="onLocale(($event.target as HTMLSelectElement).value)">
              <option v-for="code in LOCALES" :key="code" :value="code">{{ t(`settings.language.${code}`) }}</option>
            </select>
          </fieldset>
          <fieldset v-if="runtime.meta">
            <legend>{{ t('settings.connection') }}</legend>
            <dl class="kv">
              <dt>{{ t('settings.version') }}</dt><dd><code>{{ runtime.meta.version.package }} · wire {{ runtime.meta.version.wire }}</code></dd>
              <dt>{{ t('settings.grant') }}</dt><dd><span class="badge">{{ runtime.meta.grant }}</span></dd>
              <dt>{{ t('settings.home') }}</dt><dd><code>{{ runtime.meta.home }}</code></dd>
              <dt>{{ t('settings.capabilities') }}</dt>
              <dd class="caps">
                <span v-for="(enabled, name) in capabilities" :key="name" class="badge" :class="{ ok: enabled }">{{ name }}</span>
              </dd>
            </dl>
          </fieldset>
          <p class="meta">{{ t('settings.defaultModel') }}: <code>{{ config.defaultModel ?? t('settings.unset') }}</code></p>
          <p v-if="config.error" class="error" role="alert">{{ config.error }}</p>
          <p class="meta">{{ t('settings.noteUpdated') }}</p>
        </template>
        <ProvidersTab v-else-if="active === 'providers'" :client="props.client" />
        <AccountTab v-else-if="active === 'account'" :client="props.client" />
        <ConfigTab v-else-if="active === 'agent' || active === 'advanced' || active === 'experiments'" :client="props.client" />
        <SkillsPanel v-else-if="active === 'skills'" :client="props.client" initial="skills" />
        <McpPanel v-else-if="active === 'mcp'" :client="props.client" />
        <SkillsPanel v-else-if="active === 'plugins'" :client="props.client" initial="plugins" />
        <ShortcutsTab v-else-if="active === 'shortcuts'" />
        <template v-else-if="active === 'connectors'">
          <h2>{{ t('settings.tab.connectors') }}</h2>
          <p v-if="connectionsError" class="error" role="alert">{{ connectionsError }}</p>
          <button type="button" @click="loadConnections">{{ t('common.refresh') }}</button>
          <template v-if="connections">
            <h3>{{ t('settings.tab.providers') }} ({{ connections.providers.length }})</h3>
            <ul class="conn-list">
              <li v-for="row in connections.providers" :key="row.id"><strong>{{ row.label }}</strong> <code>{{ row.base_url }}</code> <span v-if="row.has_key" class="badge ok">{{ t('settings.hasKey') }}</span></li>
            </ul>
            <h3>{{ t('settings.tab.mcp') }} ({{ connections.mcp.length }})</h3>
            <ul class="conn-list">
              <li v-for="row in connections.mcp" :key="row.name"><strong>{{ row.name }}</strong> <span class="badge">{{ row.transport }}</span> <span v-if="row.enabled" class="badge ok">{{ t('skills.enabled') }}</span></li>
            </ul>
            <h3>{{ t('settings.tab.account') }}</h3>
            <p v-if="connections.account" class="meta">
              {{ connections.account.region }} · token: {{ connections.account.has_token ? t('common.yes') : t('common.no') }} · key: {{ connections.account.has_api_key ? t('common.yes') : t('common.no') }}
            </p>
            <p v-else class="meta">{{ t('settings.unset') }}</p>
          </template>
        </template>
        <template v-else-if="active === 'archived'">
          <h2>{{ t('settings.archivedSessions') }}</h2>
          <p v-if="!sessions.archivedSessions.length" class="empty">{{ t('settings.noArchived') }}</p>
          <ul class="conn-list">
            <li v-for="session in sessions.archivedSessions" :key="session.id">
              <strong>{{ session.title || session.id }}</strong>
              <span class="meta">{{ session.work_dir }}</span>
              <button type="button" class="mini" @click="restoreArchived(session)">{{ t('sidebar.restore') }}</button>
            </li>
          </ul>
          <button type="button" class="ghost" @click="refreshArchived">{{ t('common.refresh') }}</button>
        </template>
        <template v-else-if="active === 'about'">
          <h2>{{ t('settings.tab.about') }}</h2>
          <p>{{ t('settings.aboutBody') }}</p>
          <p v-if="runtime.meta" class="meta">
            {{ runtime.meta.version.package }} · protocol {{ runtime.meta.version.protocol }} · wire {{ runtime.meta.version.wire }}
          </p>
          <p class="meta">{{ t('settings.note') }}</p>
        </template>
      </div>
    </div>
  </section>
</template>

<style scoped>
.tab-search { max-width: 220px; }
.spacer { flex: 1; }
.settings-body { display: grid; grid-template-columns: 190px minmax(0, 1fr); flex: 1; min-height: 0; }
.settings-tabs { display: flex; flex-direction: column; gap: 2px; padding: 8px 6px; border-right: 1px solid var(--line); overflow-y: auto; background: var(--surface-inset); }
.settings-tab { display: flex; align-items: center; gap: 7px; text-align: left; border: 1px solid transparent; background: transparent; padding: 6px 8px; font-size: 12px; color: var(--text-muted); }
.settings-tab.active { background: var(--accent-soft); color: var(--accent); border-color: color-mix(in srgb, var(--accent) 35%, transparent); }
.settings-content { padding: 12px 16px; overflow-y: auto; min-width: 0; }
.settings-content h2 { font-size: 15px; margin: 0 0 8px; color: var(--text-strong); }
.settings-content h3 { font-size: 13px; margin: 12px 0 4px; color: var(--text-strong); }
fieldset { border: 1px solid var(--line); border-radius: var(--radius-lg); margin: 0 0 10px; padding: 8px 10px; display: flex; flex-wrap: wrap; gap: 12px; align-items: center; }
legend { font-size: 12px; padding: 0 4px; color: var(--text-muted); }
.kv { display: grid; grid-template-columns: 130px 1fr; gap: 4px 8px; margin: 0; font-size: 12px; }
.kv dt { color: var(--text-muted); }
.kv dd { margin: 0; overflow-wrap: anywhere; }
.caps { display: flex; flex-wrap: wrap; gap: 4px; }
.conn-list { list-style: none; padding: 0; margin: 0 0 8px; display: flex; flex-direction: column; gap: 4px; font-size: 12px; }
.conn-list li { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 5px 7px; border: 1px solid var(--line); border-radius: var(--radius-md); background: var(--surface-inset); }
.mini { font-size: 11px; padding: 2px 6px; }
@media (max-width: 860px) {
  .settings-body { grid-template-columns: 1fr; }
  .settings-tabs { flex-direction: row; flex-wrap: wrap; border-right: none; border-bottom: 1px solid var(--line); }
}
</style>

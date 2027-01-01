<script setup lang="ts">
import { computed } from 'vue';
import { isLocale, LOCALES, locale, setLocale, t } from '../../i18n';
import { useConfigStore } from '../../stores/config';
import { useUiStore } from '../../stores/ui';

const config = useConfigStore();
const ui = useUiStore();
const providers = computed(() => config.providers);
const currentLocale = computed(() => locale.value);

function onLocale(value: string) {
  if (isLocale(value)) setLocale(value);
}
</script>

<template>
  <section class="panel">
    <h1>{{ t('settings.title') }}</h1>
    <fieldset>
      <legend>{{ t('settings.theme') }}</legend>
      <label>
        <input
          v-model="ui.theme"
          type="radio"
          value="dark"
          data-testid="theme-dark"
          @change="ui.setTheme('dark')"
        />
        {{ t('settings.theme.dark') }}
      </label>
      <label>
        <input
          v-model="ui.theme"
          type="radio"
          value="light"
          data-testid="theme-light"
          @change="ui.setTheme('light')"
        />
        {{ t('settings.theme.light') }}
      </label>
    </fieldset>
    <fieldset>
      <legend>{{ t('settings.language') }}</legend>
      <select
        :value="currentLocale"
        data-testid="locale-select"
        :aria-label="t('settings.language')"
        @change="onLocale(($event.target as HTMLSelectElement).value)"
      >
        <option v-for="code in LOCALES" :key="code" :value="code">
          {{ t(`settings.language.${code}`) }}
        </option>
      </select>
    </fieldset>
    <p class="meta">
      {{ t('settings.defaultModel') }}: <code>{{ config.defaultModel ?? t('settings.unset') }}</code> ·
      {{ t('settings.providersConfigured', { count: config.configuredCount }) }}
    </p>
    <p v-if="config.error" class="error">{{ config.error }}</p>
    <table>
      <thead>
        <tr>
          <th>{{ t('settings.provider') }}</th>
          <th>{{ t('settings.wire') }}</th>
          <th>{{ t('settings.key') }}</th>
          <th>{{ t('settings.models') }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="provider in providers.slice(0, 40)" :key="provider.id">
          <td>{{ provider.label }}</td>
          <td><code>{{ provider.wire }}</code></td>
          <td>{{ provider.has_key ? t('common.yes') : '—' }}</td>
          <td>{{ provider.models.length }}</td>
        </tr>
      </tbody>
    </table>
    <p class="meta">{{ t('settings.note') }}</p>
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
fieldset {
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-lg);
  margin: 0 0 10px;
  padding: 8px 10px;
  display: flex;
  gap: 12px;
  align-items: center;
}
legend {
  font-size: 12px;
  padding: 0 4px;
  color: var(--text-muted);
}
select {
  background: var(--surface-base);
  color: inherit;
  border: 1px solid var(--border-muted);
  border-radius: var(--radius-md);
  padding: 4px 8px;
  font: inherit;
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

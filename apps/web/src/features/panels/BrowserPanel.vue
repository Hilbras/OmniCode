<script setup lang="ts">
// Capability-gated browser panel (WEB-17): the embedded browser engine is a
// Wave 5 backend; until it exists the panel states that plainly.

import { t } from '../../i18n';

defineProps<{ client: unknown }>();
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('browser.title') }}</h1>
    </header>
    <div class="panel-body">
      <p class="empty">{{ t('browser.unavailable') }}</p>
    </div>
  </section>
</template>

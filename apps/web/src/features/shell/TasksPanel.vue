<script setup lang="ts">
import { t } from '../../i18n';
import { useTasksStore } from '../../stores/tasks';

const tasks = useTasksStore();
</script>

<template>
  <section class="panel">
    <h1>{{ t('tasks.title') }}</h1>
    <p v-if="tasks.error" class="error" role="alert">{{ tasks.error }}</p>
    <table>
      <thead>
        <tr>
          <th>{{ t('tasks.id') }}</th>
          <th>{{ t('tasks.state') }}</th>
          <th>{{ t('tasks.command') }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="task in tasks.tasks" :key="task.id">
          <td><code>{{ task.id }}</code></td>
          <td>{{ task.state ?? t('tasks.unknown') }}</td>
          <td><code>{{ task.command ?? '' }}</code></td>
        </tr>
        <tr v-if="!tasks.tasks.length">
          <td colspan="3" class="empty">{{ t('tasks.empty') }}</td>
        </tr>
      </tbody>
    </table>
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
  border-bottom: 1px solid var(--border-muted);
}
.empty {
  opacity: 0.5;
}
.error {
  color: var(--err, #b23a48);
}
</style>

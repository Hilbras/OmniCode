<script setup lang="ts">
import { useTasksStore } from '../../stores/tasks';

const tasks = useTasksStore();
</script>

<template>
  <section class="panel">
    <h1>Tasks</h1>
    <p v-if="tasks.error" class="error">{{ tasks.error }}</p>
    <table>
      <thead>
        <tr>
          <th>id</th>
          <th>state</th>
          <th>command</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="task in tasks.tasks" :key="task.id">
          <td><code>{{ task.id }}</code></td>
          <td>{{ task.state ?? 'unknown' }}</td>
          <td><code>{{ task.command ?? '' }}</code></td>
        </tr>
        <tr v-if="!tasks.tasks.length">
          <td colspan="3" class="empty">No background tasks.</td>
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
  border-bottom: 1px solid var(--border, #2a2a2a);
}
.empty {
  opacity: 0.5;
}
.error {
  color: var(--err, #b23a48);
}
</style>

<script setup lang="ts">
// Tasks + cron panel (WEB-17): background tasks with stop, cron jobs with
// add/remove, all through the typed daemon routes.

import { onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import type { models } from '../../api/generated';
import { t } from '../../i18n';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';

const props = defineProps<{ client: DaemonClient; initial?: 'tasks' | 'cron' }>();
const ui = useUiStore();
const toasts = useToastsStore();
const tasks = ref<models.TaskRecord[]>([]);
const jobs = ref<models.CronJobView[]>([]);
const nextFire = ref<string | null>(null);
const error = ref<string>();
const tab = ref<'tasks' | 'cron'>(props.initial ?? 'tasks');
const schedule = ref('');
const prompt = ref('');
const recurring = ref(true);
const busy = ref(false);

async function refresh() {
  const id = ui.currentSession;
  if (!id) {
    tasks.value = [];
    jobs.value = [];
    return;
  }
  try {
    const [taskData, cronData] = await Promise.all([
      props.client.request<models.TasksResponse>(
        'GET',
        `/api/v1/sessions/${encodeURIComponent(id)}/tasks`,
      ),
      props.client.request<models.CronListResponse>(
        'GET',
        `/api/v1/sessions/${encodeURIComponent(id)}/cron`,
      ),
    ]);
    tasks.value = Array.isArray(taskData?.tasks) ? taskData.tasks : [];
    jobs.value = Array.isArray(cronData?.jobs) ? cronData.jobs : [];
    nextFire.value = cronData?.next_fire_at ?? null;
    error.value = undefined;
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : String(cause);
  }
}

async function stopTask(task: models.TaskRecord) {
  const id = ui.currentSession;
  if (!id) return;
  try {
    await props.client.request(
      'POST',
      `/api/v1/sessions/${encodeURIComponent(id)}/tasks/${encodeURIComponent(task.id)}/stop`,
    );
    toasts.success(t('tasks.stopped'));
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

async function addJob() {
  const id = ui.currentSession;
  if (!id || !schedule.value.trim() || !prompt.value.trim()) return;
  busy.value = true;
  try {
    await props.client.request('POST', `/api/v1/sessions/${encodeURIComponent(id)}/cron`, {
      schedule: schedule.value.trim(),
      prompt: prompt.value.trim(),
      recurring: recurring.value,
    });
    schedule.value = '';
    prompt.value = '';
    toasts.success(t('cron.created'));
    await refresh();
  } catch (cause) {
    toasts.error(
      t('cron.createFailed', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  } finally {
    busy.value = false;
  }
}

async function removeJob(job: models.CronJobView) {
  const id = ui.currentSession;
  if (!id) return;
  try {
    await props.client.request(
      'DELETE',
      `/api/v1/sessions/${encodeURIComponent(id)}/cron/${encodeURIComponent(job.id)}`,
    );
    toasts.success(t('cron.deleted'));
    await refresh();
  } catch (cause) {
    toasts.error(
      t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
    );
  }
}

onMounted(refresh);
watch(() => ui.currentSession, refresh);
</script>

<template>
  <section class="panel">
    <header class="panel-header">
      <h1>{{ t('tasks.title') }}</h1>
      <button type="button" class="ghost mini" :class="{ on: tab === 'tasks' }" @click="tab = 'tasks'">{{ t('tasks.title') }} ({{ tasks.length }})</button>
      <button type="button" class="ghost mini" :class="{ on: tab === 'cron' }" @click="tab = 'cron'">{{ t('panel.cron') }} ({{ jobs.length }})</button>
      <span class="spacer" />
      <button type="button" @click="refresh">{{ t('common.refresh') }}</button>
    </header>
    <div class="panel-body">
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <p v-if="!ui.currentSession" class="empty">{{ t('files.openSession') }}</p>
      <template v-else-if="tab === 'tasks'">
        <table class="data">
          <thead><tr><th>{{ t('tasks.id') }}</th><th>{{ t('tasks.state') }}</th><th>{{ t('tasks.kind') }}</th><th>{{ t('tasks.command') }}</th><th /></tr></thead>
          <tbody>
            <tr v-for="task in tasks" :key="task.id">
              <td><code>{{ task.id }}</code></td>
              <td><span class="badge" :class="{ ok: task.status === 'completed', err: task.status === 'failed' || task.status === 'killed' }">{{ task.status ?? t('tasks.unknown') }}</span></td>
              <td>{{ task.kind ?? '—' }}</td>
              <td><code class="cmd">{{ task.command ?? task.description ?? '' }}</code></td>
              <td><button v-if="task.status === 'running' || task.status === 'pending'" type="button" class="danger mini" @click="stopTask(task)">{{ t('tasks.stop') }}</button></td>
            </tr>
            <tr v-if="!tasks.length"><td colspan="5" class="empty">{{ t('tasks.empty') }}</td></tr>
          </tbody>
        </table>
      </template>
      <template v-else>
        <form class="cron-form" @submit.prevent="addJob">
          <div class="field">
            <label>{{ t('cron.schedule') }}</label>
            <input v-model="schedule" type="text" :placeholder="t('cron.placeholderSchedule')" required />
          </div>
          <div class="field grow">
            <label>{{ t('cron.prompt') }}</label>
            <input v-model="prompt" type="text" :placeholder="t('cron.placeholderPrompt')" required />
          </div>
          <label class="check"><input v-model="recurring" type="checkbox" /> {{ t('cron.recurring') }}</label>
          <button type="submit" class="primary" :disabled="busy || !schedule.trim() || !prompt.trim()">{{ t('cron.add') }}</button>
        </form>
        <p v-if="nextFire" class="meta">{{ t('cron.next', { time: nextFire }) }}</p>
        <table class="data">
          <thead><tr><th>{{ t('cron.schedule') }}</th><th>{{ t('cron.prompt') }}</th><th>{{ t('chat.running') }}</th><th /></tr></thead>
          <tbody>
            <tr v-for="job in jobs" :key="job.id">
              <td><code>{{ job.cron }}</code><div class="meta">{{ job.human_schedule }}</div></td>
              <td>{{ job.prompt }}</td>
              <td><span class="meta">{{ job.next_fire_at ?? '—' }}</span></td>
              <td><button type="button" class="danger mini" @click="removeJob(job)">{{ t('common.delete') }}</button></td>
            </tr>
            <tr v-if="!jobs.length"><td colspan="4" class="empty">{{ t('tasks.noCron') }}</td></tr>
          </tbody>
        </table>
      </template>
    </div>
  </section>
</template>

<style scoped>
.spacer { flex: 1; }
.mini { font-size: 11px; padding: 2px 6px; }
.mini.on { border-color: var(--accent); color: var(--accent); background: var(--accent-soft); }
.cmd { white-space: pre-wrap; overflow-wrap: anywhere; }
.cron-form { display: flex; flex-wrap: wrap; align-items: flex-end; gap: 8px; margin-bottom: 10px; }
.grow { flex: 1; min-width: 180px; }
.check { font-size: 12px; color: var(--text-muted); display: inline-flex; align-items: center; gap: 4px; }
</style>

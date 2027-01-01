<script setup lang="ts">
import { onMounted } from 'vue';
import { DaemonClient } from './api/daemon';
import AppShell from './features/shell/AppShell.vue';
import { readBoot } from './lib/boot';
import { useChatStore } from './stores/chat';
import { useConfigStore } from './stores/config';
import { useInteractionsStore } from './stores/interactions';
import { useSessionsStore } from './stores/sessions';
import { useUiStore } from './stores/ui';

const boot = readBoot();
const client = new DaemonClient({ baseUrl: boot.baseUrl, token: boot.token });
const ui = useUiStore();
const sessions = useSessionsStore();
const config = useConfigStore();
const chat = useChatStore();
const interactions = useInteractionsStore();

client.onStatus((connected) => chat.setConnected(connected));

onMounted(async () => {
  if (!boot.token) return;
  interactions.listen(client);
  await Promise.all([
    sessions.refresh(client),
    config.refresh(client),
    interactions.refresh(client),
  ]);
  const first = sessions.sessions[0];
  if (first) {
    ui.openSession(first.id);
    await chat.open(client, first.id);
  }
});
</script>

<template>
  <AppShell :client="client" :has-token="Boolean(boot.token)" />
</template>

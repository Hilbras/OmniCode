<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { DaemonClient } from './api/daemon';
import AppShell from './features/shell/AppShell.vue';
import { exchangeBootToken, readBoot } from './lib/boot';
import { PREF_ONBOARDING, readPref } from './lib/prefs';
import { useChatStore } from './stores/chat';
import { useConfigStore } from './stores/config';
import { useInteractionsStore } from './stores/interactions';
import { useRuntimeStore } from './stores/runtime';
import { useSessionsStore } from './stores/sessions';
import { useUiStore } from './stores/ui';

const boot = readBoot();
const client = new DaemonClient({
  baseUrl: boot.baseUrl,
  token: boot.token,
  clientVersion: 'web',
});
const authReady = ref(Boolean(boot.token) && !boot.sameOrigin);
const bootError = ref<string>();
const ui = useUiStore();
const sessions = useSessionsStore();
const config = useConfigStore();
const chat = useChatStore();
const interactions = useInteractionsStore();
const runtime = useRuntimeStore();

client.onStatus((connected) => chat.setConnected(connected));

onMounted(async () => {
  if (boot.sameOrigin) {
    // Served by the daemon: exchange a fragment token for the HttpOnly
    // session cookie once, then always talk through the cookie.
    if (boot.token) {
      const ok = await exchangeBootToken(boot.token);
      if (!ok) {
        bootError.value = 'Authentication failed. Reopen the bootstrap URL from `omnicode web`.';
        return;
      }
      client.useCookie();
    }
    authReady.value = true;
  } else if (!boot.token) {
    return;
  }
  interactions.listen(client);
  await Promise.all([
    sessions.refresh(client),
    config.refresh(client),
    interactions.refresh(client),
  ]);
  void runtime.loadMeta(client);
  const first = sessions.sessions[0];
  if (first) {
    ui.openSession(first.id);
    await chat.open(client, first.id);
  } else if (readPref(PREF_ONBOARDING) !== '1') {
    ui.openOnboarding(true);
  }
});
</script>

<template>
  <AppShell :client="client" :has-token="authReady" :boot-error="bootError" />
</template>

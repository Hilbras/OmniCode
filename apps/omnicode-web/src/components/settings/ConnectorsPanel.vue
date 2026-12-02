<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Badge, Button, Icon, IconButton, Input, Spinner } from '@vendor/app-ui';
import { copyTextToClipboard } from '@vendor/app-core/lib';
import { useOmniWebClient } from '@vendor/app-client/client';
import {
  createTelegramPairing,
  getTelegramStatus,
  listConnectors,
  saveTelegramSettings,
  startTelegramBot,
  stopTelegramBot,
  verifyTelegram,
  type ConnectorEntry,
  type TelegramPairing,
  type TelegramStatus,
} from '../../api/connectors';

const { t } = useI18n();
const client = useOmniWebClient();

const loading = ref(false);
const loaded = ref(false);
const loadError = ref('');
const actionError = ref('');
const connectors = ref<ConnectorEntry[]>([]);
const telegram = ref<TelegramStatus | null>(null);

const tokenDraft = ref('');
const chatDraft = ref('');
const pairing = ref<TelegramPairing | null>(null);
const saving = ref(false);
const starting = ref(false);
const stopping = ref(false);
const pairingBusy = ref(false);

const others = computed(() => connectors.value.filter((entry) => entry.id !== 'telegram'));

const telegramStateLabel = computed(() => {
  const state = telegram.value?.state ?? 'not-configured';
  if (state === 'ready') return t('settings.connectors.stateReady');
  if (state === 'awaiting-chat') return t('settings.connectors.stateAwaitingChat');
  return t('settings.connectors.stateNotConfigured');
});

const telegramStateVariant = computed(() => {
  const state = telegram.value?.state ?? 'not-configured';
  if (state === 'ready') return 'success';
  if (state === 'awaiting-chat') return 'warning';
  return 'neutral';
});

function statusVariant(status: ConnectorEntry['status']): 'neutral' | 'success' | 'warning' | 'danger' | 'info' {
  if (status === 'active') return 'success';
  if (status === 'needs-auth' || status === 'needs-trust' || status === 'not-configured' || status === 'expired') {
    return 'warning';
  }
  if (status === 'error' || status === 'unavailable') return 'danger';
  return 'neutral';
}

function statusLabel(status: ConnectorEntry['status']): string {
  return t(`settings.connectors.status.${status.replaceAll('-', '')}`);
}

function kindLabel(kind: ConnectorEntry['kind']): string {
  if (kind === 'mcp') return t('settings.connectors.kindMcp');
  if (kind === 'plugin') return t('settings.connectors.kindPlugin');
  return t('settings.connectors.kindService');
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function notifyError(error: unknown): void {
  actionError.value = errorText(error);
  client.notify({ severity: 'error', title: actionError.value });
}

async function refresh(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const [list, status] = await Promise.all([listConnectors(), getTelegramStatus()]);
    connectors.value = list;
    telegram.value = status;
    loaded.value = true;
  } catch (error) {
    loadError.value = errorText(error);
  } finally {
    loading.value = false;
  }
}

async function saveToken(): Promise<void> {
  const token = tokenDraft.value.trim();
  if (token === '') return;
  saving.value = true;
  actionError.value = '';
  try {
    telegram.value = await saveTelegramSettings({ botToken: token });
    tokenDraft.value = '';
    telegram.value = await verifyTelegram();
    client.notify({ severity: 'info', title: t('settings.connectors.tokenSaved') });
    await refresh();
  } catch (error) {
    notifyError(error);
  } finally {
    saving.value = false;
  }
}

async function startBot(): Promise<void> {
  starting.value = true;
  actionError.value = '';
  try {
    telegram.value = await startTelegramBot();
    client.notify({ severity: 'info', title: t('settings.connectors.botStarted') });
    await refresh();
  } catch (error) {
    notifyError(error);
  } finally {
    starting.value = false;
  }
}

async function stopBot(): Promise<void> {
  stopping.value = true;
  actionError.value = '';
  try {
    telegram.value = await stopTelegramBot();
    client.notify({ severity: 'info', title: t('settings.connectors.botStopped') });
    await refresh();
  } catch (error) {
    notifyError(error);
  } finally {
    stopping.value = false;
  }
}

async function pair(): Promise<void> {
  pairingBusy.value = true;
  actionError.value = '';
  try {
    pairing.value = await createTelegramPairing();
  } catch (error) {
    notifyError(error);
  } finally {
    pairingBusy.value = false;
  }
}

async function copyText(text: string): Promise<void> {
  await copyTextToClipboard(text);
}

async function addChat(): Promise<void> {
  const parsed = Number(chatDraft.value.trim());
  if (!Number.isSafeInteger(parsed)) {
    notifyError(t('settings.connectors.invalidChatId'));
    return;
  }
  const current = telegram.value?.allowed_chat_ids ?? [];
  if (current.includes(parsed)) {
    chatDraft.value = '';
    return;
  }
  actionError.value = '';
  try {
    telegram.value = await saveTelegramSettings({ allowedChatIds: [...current, parsed] });
    chatDraft.value = '';
    client.notify({ severity: 'info', title: t('settings.connectors.chatAdded') });
  } catch (error) {
    notifyError(error);
  }
}

async function removeChat(chatId: number): Promise<void> {
  const current = telegram.value?.allowed_chat_ids ?? [];
  actionError.value = '';
  try {
    telegram.value = await saveTelegramSettings({
      allowedChatIds: current.filter((id) => id !== chatId),
    });
    client.notify({ severity: 'info', title: t('settings.connectors.chatRemoved') });
  } catch (error) {
    notifyError(error);
  }
}

onMounted(() => {
  void refresh();
});
</script>

<template>
  <section class="cn">
    <header class="cn-head">
      <div class="cn-head-main">
        <h3 class="cn-title">{{ t('settings.connectors.title') }}</h3>
        <p class="cn-hint">{{ t('settings.connectors.hint') }}</p>
      </div>
      <Button
        variant="secondary"
        size="sm"
        icon="refresh"
        :loading="loading"
        @click="refresh"
      >
        {{ t('settings.connectors.refresh') }}
      </Button>
    </header>

    <div v-if="loadError" class="cn-error">
      <span>{{ t('settings.connectors.loadFailed') }} — {{ loadError }}</span>
      <Button variant="secondary" size="xs" @click="refresh">{{ t('settings.connectors.retry') }}</Button>
    </div>
    <div v-else-if="loading && !loaded" class="cn-loading">
      <Spinner size="md" :label="t('settings.connectors.loading')" />
    </div>

    <template v-else>
      <div class="cn-card">
        <div class="cn-card-head">
          <span class="cn-logo"><Icon name="send" size="md" /></span>
          <div class="cn-card-title">
            <span class="cn-name">Telegram</span>
            <Badge :variant="telegramStateVariant" size="sm" dot>{{ telegramStateLabel }}</Badge>
            <Badge v-if="telegram?.running" variant="success" size="sm" dot>
              {{ t('settings.connectors.running') }}
            </Badge>
            <Badge v-else-if="telegram?.has_token" variant="neutral" size="sm">
              {{ t('settings.connectors.stopped') }}
            </Badge>
          </div>
          <span v-if="telegram?.bot" class="cn-bot">@{{ telegram.bot.username }}</span>
        </div>

        <div v-if="telegram?.error ?? telegram?.last_error" class="cn-warn">
          {{ telegram?.error ?? telegram?.last_error }}
        </div>

        <div class="cn-body">
          <label class="cn-field">
            <span class="cn-label">{{ t('settings.connectors.botToken') }}</span>
            <div class="cn-inline">
              <Input
                v-model="tokenDraft"
                type="password"
                size="sm"
                :placeholder="t('settings.connectors.botTokenPlaceholder')"
              />
              <Button
                size="sm"
                :loading="saving"
                :disabled="tokenDraft.trim() === ''"
                @click="saveToken"
              >
                {{ t('settings.connectors.saveToken') }}
              </Button>
            </div>
            <span class="cn-sub">
              {{ telegram?.has_token ? t('settings.connectors.tokenStored') : t('settings.connectors.tokenMissing') }}
            </span>
          </label>

          <div class="cn-actions">
            <Button
              variant="secondary"
              size="sm"
              :disabled="telegram?.has_token !== true || telegram?.running === true"
              :loading="starting"
              @click="startBot"
            >
              {{ t('settings.connectors.start') }}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              :disabled="telegram?.running !== true"
              :loading="stopping"
              @click="stopBot"
            >
              {{ t('settings.connectors.stop') }}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              :disabled="telegram?.has_token !== true"
              :loading="pairingBusy"
              @click="pair"
            >
              {{ t('settings.connectors.pair') }}
            </Button>
          </div>

          <div v-if="pairing" class="cn-pair">
            <div class="cn-pair-row">
              <span class="cn-label">{{ t('settings.connectors.pairingCode') }}</span>
              <code class="cn-code">{{ pairing.code }}</code>
              <IconButton
                size="sm"
                :label="t('settings.connectors.copy')"
                @click="copyText(pairing.code)"
              >
                <Icon name="copy" size="sm" />
              </IconButton>
            </div>
            <p class="cn-sub">{{ t('settings.connectors.pairingHint', { code: pairing.code }) }}</p>
            <a
              v-if="pairing.deep_link"
              :href="pairing.deep_link"
              target="_blank"
              rel="noreferrer"
              class="cn-link"
            >{{ pairing.deep_link }}</a>
            <p class="cn-sub">{{ t('settings.connectors.pairingExpires') }}</p>
          </div>

          <div class="cn-chats">
            <span class="cn-label">{{ t('settings.connectors.allowedChats') }}</span>
            <div
              v-for="id in telegram?.allowed_chat_ids ?? []"
              :key="id"
              class="cn-chat-row"
            >
              <code class="cn-code">{{ id }}</code>
              <IconButton
                size="sm"
                :label="t('settings.connectors.removeChat', { id })"
                @click="removeChat(id)"
              >
                <Icon name="trash" size="sm" />
              </IconButton>
            </div>
            <p v-if="(telegram?.allowed_chat_ids.length ?? 0) === 0" class="cn-sub">
              {{ t('settings.connectors.noChats') }}
            </p>
            <div class="cn-inline">
              <Input
                v-model="chatDraft"
                size="sm"
                :placeholder="t('settings.connectors.addChatPlaceholder')"
              />
              <Button
                variant="secondary"
                size="sm"
                :disabled="chatDraft.trim() === ''"
                @click="addChat"
              >
                {{ t('settings.connectors.addChat') }}
              </Button>
            </div>
          </div>

          <p v-if="actionError" class="cn-warn">{{ actionError }}</p>
        </div>
      </div>

      <section v-if="others.length > 0" class="cn-others">
        <h4 class="cn-subtitle">{{ t('settings.connectors.otherConnectors') }}</h4>
        <div v-for="entry in others" :key="entry.id" class="cn-row">
          <span class="cn-row-icon"><Icon name="link" size="md" /></span>
          <div class="cn-row-main">
            <span class="cn-row-name">{{ entry.name }}<span class="cn-row-kind">· {{ kindLabel(entry.kind) }}</span></span>
            <span v-if="entry.description" class="cn-sub">{{ entry.description }}</span>
          </div>
          <Badge :variant="statusVariant(entry.status)" size="sm">{{ statusLabel(entry.status) }}</Badge>
        </div>
        <p class="cn-sub">{{ t('settings.connectors.othersHint') }}</p>
      </section>
    </template>
  </section>
</template>

<style scoped>
.cn {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
  padding: var(--space-5);
}
.cn-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--space-4);
}
.cn-head-main {
  min-width: 0;
}
.cn-title {
  margin: 0;
  font-size: var(--text-lg);
  font-weight: var(--weight-semibold);
  color: var(--color-text-strong);
}
.cn-hint {
  margin: var(--space-1) 0 0;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}
.cn-loading {
  display: flex;
  justify-content: center;
  padding: var(--space-6);
}
.cn-error,
.cn-warn {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-md);
  font-size: var(--text-sm);
}
.cn-error {
  color: var(--color-danger);
  background: var(--color-danger-soft);
}
.cn-warn {
  color: var(--color-warning);
  background: var(--color-warning-soft);
}
.cn-card {
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-lg);
  background: var(--color-surface-raised);
  overflow: hidden;
}
.cn-card-head {
  display: flex;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-3) var(--space-4);
  border-bottom: var(--p-hairline) solid var(--color-line);
  background: var(--color-surface);
}
.cn-logo {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: var(--radius-md);
  background: var(--color-accent-soft);
  color: var(--color-accent);
  flex: none;
}
.cn-card-title {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
  flex-wrap: wrap;
}
.cn-name {
  font-weight: var(--weight-semibold);
  color: var(--color-text-strong);
}
.cn-bot {
  margin-left: auto;
  font-family: var(--font-mono);
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}
.cn-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
  padding: var(--space-4);
}
.cn-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.cn-label {
  font-size: var(--text-sm);
  font-weight: var(--weight-medium);
  color: var(--color-text);
}
.cn-sub {
  margin: 0;
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  overflow-wrap: anywhere;
}
.cn-inline {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.cn-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
}
.cn-code {
  font-family: var(--font-mono);
  font-size: var(--text-sm);
  padding: 2px 8px;
  border-radius: var(--radius-sm);
  background: var(--color-surface-sunken);
  color: var(--color-text);
}
.cn-pair {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border: var(--p-hairline) solid var(--color-accent-bd);
  border-radius: var(--radius-md);
  background: var(--color-accent-soft);
}
.cn-pair-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.cn-link {
  font-size: var(--text-sm);
  color: var(--color-accent);
  overflow-wrap: anywhere;
}
.cn-chats {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.cn-chat-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}
.cn-others {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.cn-subtitle {
  margin: 0;
  font-size: var(--text-base);
  font-weight: var(--weight-semibold);
  color: var(--color-text-strong);
}
.cn-row {
  display: flex;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-2) var(--space-3);
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-md);
  background: var(--color-surface-raised);
}
.cn-row-icon {
  display: inline-flex;
  color: var(--color-text-muted);
  flex: none;
}
.cn-row-main {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}
.cn-row-name {
  font-size: var(--text-base);
  color: var(--color-text);
}
.cn-row-kind {
  margin-left: var(--space-1);
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}
</style>

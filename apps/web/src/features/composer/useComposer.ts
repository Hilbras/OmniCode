// Composer state and actions extracted from Composer.vue (keeps every file
// under the repository 400-line limit).

import { computed, nextTick, onMounted, ref, watch } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import { useBtwStore } from '../../stores/btw';
import { useChatStore } from '../../stores/chat';
import { useConfigStore } from '../../stores/config';
import { useRuntimeStore } from '../../stores/runtime';
import { useSessionsStore } from '../../stores/sessions';
import { useToastsStore } from '../../stores/toasts';
import { useUiStore } from '../../stores/ui';
import { type ComposerAttachment, createAttachmentHandlers } from './composerAttachments';
import { SLASH_COMMANDS } from './composerCommands';

export function useComposer(props: { client: DaemonClient }) {
  const ui = useUiStore();
  const chat = useChatStore();
  const runtime = useRuntimeStore();
  const config = useConfigStore();
  const sessions = useSessionsStore();
  const toasts = useToastsStore();
  const btw = useBtwStore();

  const textarea = ref<HTMLTextAreaElement>();
  const fileInput = ref<HTMLInputElement>();
  const error = ref<string>();
  const busy = ref(false);
  const steerMode = ref(false);
  const menuIndex = ref(0);
  const history = ref<string[]>([]);
  const historyIndex = ref(-1);
  const attachments = ref<ComposerAttachment[]>([]);
  const mentionFiles = ref<string[]>([]);
  const dragging = ref(false);
  const { uploadFiles, onPaste, onDrop } = createAttachmentHandlers({
    client: props.client,
    currentSession: () => ui.currentSession,
    attachments,
    dragging,
    toasts,
  });

  function openFilePicker() {
    fileInput.value?.click();
  }

  const running = computed(
    () =>
      chat.chat.promptRunning ||
      Boolean(runtime.session?.prompt_running) ||
      Boolean(runtime.runtime?.prompt_running),
  );
  const permission = computed(
    () => runtime.session?.permission_mode ?? runtime.runtime?.permission_mode ?? 'manual',
  );
  const planMode = computed(
    () => runtime.session?.plan_mode ?? runtime.runtime?.plan_mode ?? false,
  );
  const modelAliases = computed(() => {
    const aliases = config.models.map((model) => model.alias);
    return Array.from(new Set(aliases));
  });
  const currentModel = computed(() => config.defaultModel ?? modelAliases.value[0] ?? '');
  const slashOpen = computed(() => /^\/\S*$/.test(ui.draft.trim()) && !ui.draft.includes('\n'));
  const slashMatches = computed(() => {
    if (!slashOpen.value) return [];
    const query = ui.draft.trim().slice(1).toLowerCase();
    return SLASH_COMMANDS.filter((cmd) => cmd.name.startsWith(query));
  });
  const mentionMatch = computed(() => {
    const match = /(^|\s)@([^\s@]*)$/.exec(ui.draft);
    return match ? (match[2] ?? '') : null;
  });
  const mentionOpen = computed(() => mentionMatch.value !== null && mentionFiles.value.length > 0);
  const mentionMatches = computed(() => {
    const query = (mentionMatch.value ?? '').toLowerCase();
    return mentionFiles.value.filter((path) => path.toLowerCase().includes(query)).slice(0, 8);
  });
  const menuOpen = computed(() => slashOpen.value || mentionOpen.value);
  const menuItems = computed(() =>
    slashOpen.value ? slashMatches.value.map((cmd) => cmd.usage) : mentionMatches.value,
  );
  const contextTokens = computed(() => chat.chat.contextTokens);

  function closeMenus() {
    menuIndex.value = 0;
  }

  watch([slashOpen, mentionOpen], () => {
    menuIndex.value = 0;
  });

  function autosize() {
    const el = textarea.value;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(260, Math.max(64, el.scrollHeight))}px`;
  }

  watch(
    () => ui.draft,
    () => void nextTick(autosize),
  );

  function insertText(value: string) {
    ui.draft = value;
    void nextTick(() => {
      autosize();
      textarea.value?.focus();
    });
  }

  function selectMenu(index: number) {
    const item = menuItems.value[index];
    if (!item) return;
    if (slashOpen.value) {
      const name =
        SLASH_COMMANDS.find((cmd) => cmd.usage === item)?.name ??
        item.replace(/^\//, '').split(' ')[0] ??
        '';
      insertText(`/${name} `);
    } else {
      const replaced = ui.draft.replace(
        /(^|\s)@([^\s@]*)$/,
        (_m, prefix: string) => `${prefix}@${item} `,
      );
      insertText(replaced);
    }
  }

  async function loadMentions() {
    const id = ui.currentSession;
    if (!id) return;
    try {
      const data = await props.client.request<{ entries?: { path: string; kind: string }[] }>(
        'GET',
        `/api/v1/sessions/${encodeURIComponent(id)}/fs?path=.`,
      );
      if (Array.isArray(data?.entries)) {
        mentionFiles.value = data.entries.slice(0, 200).map((entry) => entry.path);
      }
    } catch {
      /* mentions are optional */
    }
  }

  onMounted(() => void loadMentions());

  watch(
    () => ui.currentSession,
    () => {
      attachments.value = [];
      void loadMentions();
    },
  );

  function onKeydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (menuOpen.value && menuItems.value.length) {
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        menuIndex.value = (menuIndex.value + 1) % menuItems.value.length;
        return;
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        menuIndex.value = (menuIndex.value - 1 + menuItems.value.length) % menuItems.value.length;
        return;
      }
      if (event.key === 'Enter' || event.key === 'Tab') {
        event.preventDefault();
        selectMenu(menuIndex.value);
        return;
      }
      if (event.key === 'Escape') {
        event.preventDefault();
        ui.draft = '';
        closeMenus();
        return;
      }
    }
    if (event.key === 'Enter' && !event.shiftKey && !event.altKey) {
      event.preventDefault();
      void send();
      return;
    }
    if (event.key === 'ArrowUp' && !ui.draft && history.value.length) {
      event.preventDefault();
      historyIndex.value =
        historyIndex.value < 0 ? history.value.length - 1 : Math.max(0, historyIndex.value - 1);
      ui.draft = history.value[historyIndex.value] ?? '';
    }
    if (event.key === 'ArrowDown' && historyIndex.value >= 0) {
      event.preventDefault();
      historyIndex.value += 1;
      if (historyIndex.value >= history.value.length) {
        historyIndex.value = -1;
        ui.draft = '';
      } else ui.draft = history.value[historyIndex.value] ?? '';
    }
  }

  async function stop() {
    const id = ui.currentSession;
    if (!id) return;
    try {
      await props.client.cancel(id);
    } catch (cause) {
      toasts.error(
        t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
      );
    }
  }

  async function executeSlash(sessionId: string, text: string): Promise<boolean> {
    const match = /^\/(\S+)(?:\s+([\s\S]*))?$/.exec(text.trim());
    if (!match) return false;
    const name = match[1] ?? '';
    const args = (match[2] ?? '').trim();
    const known = SLASH_COMMANDS.some((cmd) => cmd.name === name);
    if (!known) return false;
    try {
      switch (name) {
        case 'compact':
          await props.client.compact(sessionId, args || undefined);
          toasts.success(t('composer.commandDone', { name }));
          break;
        case 'btw':
          if (!args) throw new Error(t('btw.placeholder'));
          ui.setPanel('btw');
          void btw.ask(props.client, sessionId, args);
          break;
        case 'goal': {
          const replace = args.startsWith('replace ');
          const objective = replace ? args.slice('replace '.length).trim() : args;
          if (!objective) throw new Error(t('goal.placeholder'));
          await props.client.goalCreate(sessionId, objective, undefined, replace);
          await runtime.refreshGoal(props.client, sessionId);
          toasts.success(t('goal.created'));
          break;
        }
        case 'model':
          if (!args) throw new Error(t('composer.model'));
          await runtime.patchSession(props.client, sessionId, { model: args });
          toasts.success(t('composer.commandDone', { name }));
          break;
        case 'plan':
          await runtime.patchSession(props.client, sessionId, { plan_mode: !planMode.value });
          break;
        case 'permissions':
          if (!['manual', 'auto', 'yolo'].includes(args)) throw new Error(t('composer.permission'));
          await runtime.patchSession(props.client, sessionId, { permission_mode: args });
          break;
        case 'new': {
          const created = await sessions.create(props.client, 'New Session');
          ui.openSession(created.id);
          void chat.open(props.client, created.id);
          void runtime.load(props.client, created.id);
          break;
        }
        case 'fork': {
          const forked = await sessions.fork(props.client, sessionId);
          if (forked?.id) {
            ui.openSession(forked.id);
            void chat.open(props.client, forked.id);
            void runtime.load(props.client, forked.id);
          }
          break;
        }
        case 'undo':
          await sessions.undo(props.client, sessionId);
          await chat.open(props.client, sessionId);
          break;
        case 'help':
          ui.setPanel('settings');
          break;
        default:
          return false;
      }
      return true;
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
      return true;
    }
  }

  async function send() {
    const sessionId = ui.currentSession;
    const raw = ui.draft.trim();
    error.value = undefined;
    if (!sessionId) {
      error.value = t('chat.empty');
      return;
    }
    if (!raw) {
      error.value = t('composer.empty');
      return;
    }
    busy.value = true;
    try {
      if (raw.startsWith('/') && (await executeSlash(sessionId, raw))) {
        ui.draft = '';
        history.value = [...history.value, raw].slice(-50);
        attachments.value = [];
        return;
      }
      const uploads = attachments.value.length
        ? `\n\n[Attached uploads: ${attachments.value.map((file) => `${file.name}${file.uploadId ? ` (${file.uploadId})` : ''}`).join(', ')}]`
        : '';
      const text = `${raw}${uploads}`;
      if (running.value) {
        if (steerMode.value) await props.client.steer(sessionId, text);
        else await props.client.queuePrompt(sessionId, text);
        toasts.success(steerMode.value ? t('composer.steer') : t('composer.queue'));
        void runtime.refreshQueue(props.client, sessionId);
      } else {
        await props.client.prompt(sessionId, text);
      }
      history.value = [...history.value, raw].slice(-50);
      historyIndex.value = -1;
      ui.draft = '';
      attachments.value = [];
      void nextTick(autosize);
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
    } finally {
      busy.value = false;
    }
  }

  async function patchSessionField(patch: Record<string, unknown>) {
    const id = ui.currentSession;
    if (!id) return;
    try {
      await runtime.patchSession(props.client, id, patch);
    } catch (cause) {
      toasts.error(
        t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
      );
    }
  }

  async function changeModel(event: Event) {
    const value = (event.target as HTMLSelectElement).value;
    if (!value) return;
    try {
      if (ui.currentSession)
        await runtime.patchSession(props.client, ui.currentSession, { model: value });
      await config.setDefaultModel(props.client, value);
      toasts.success(t('settings.defaultSaved', { model: value }));
    } catch (cause) {
      toasts.error(
        t('toast.error', { error: cause instanceof Error ? cause.message : String(cause) }),
      );
    }
  }
  return {
    ui,
    chat,
    textarea,
    fileInput,
    error,
    busy,
    steerMode,
    menuIndex,
    attachments,
    dragging,
    running,
    permission,
    planMode,
    modelAliases,
    currentModel,
    slashOpen,
    slashMatches,
    mentionOpen,
    mentionMatches,
    menuOpen,
    menuItems,
    contextTokens,
    onKeydown,
    selectMenu,
    send,
    openFilePicker,
    uploadFiles,
    onPaste,
    onDrop,
    patchSessionField,
    changeModel,
    stop,
  };
}

<script setup lang="ts">
// Accessible modal shell (WEB-06/22): aria-modal dialog, Escape to close,
// focus trap across focusable children and focus restore on unmount.

import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';

const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    wide?: boolean;
    labelId?: string;
    closeOnBackdrop?: boolean;
  }>(),
  { wide: false, closeOnBackdrop: true },
);
const emit = defineEmits<{ close: [] }>();
const panel = ref<HTMLElement>();
const headingId = props.labelId ?? `modal-title-${Math.random().toString(36).slice(2, 8)}`;
let previouslyFocused: HTMLElement | null = null;

function focusables(): HTMLElement[] {
  if (!panel.value) return [];
  return Array.from(
    panel.value.querySelectorAll<HTMLElement>(
      'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    ),
  ).filter((el) => el.offsetParent !== null || el === document.activeElement);
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open) return;
  if (event.key === 'Escape') {
    event.stopPropagation();
    emit('close');
    return;
  }
  if (event.key !== 'Tab') return;
  const items = focusables();
  if (!items.length) return;
  const first = items[0];
  const last = items[items.length - 1];
  if (!first || !last) return;
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}

watch(
  () => props.open,
  async (open) => {
    if (open) {
      previouslyFocused = document.activeElement as HTMLElement | null;
      await nextTick();
      const items = focusables();
      (items[0] ?? panel.value)?.focus();
    } else if (previouslyFocused) {
      previouslyFocused.focus?.();
      previouslyFocused = null;
    }
  },
);

onMounted(() => document.addEventListener('keydown', onKeydown, true));
onBeforeUnmount(() => {
  document.removeEventListener('keydown', onKeydown, true);
  previouslyFocused?.focus?.();
});
</script>

<template>
  <div
    v-if="open"
    class="modal-backdrop"
    role="presentation"
    @mousedown.self="closeOnBackdrop && emit('close')"
  >
    <section
      ref="panel"
      class="modal-panel"
      :class="{ wide }"
      role="dialog"
      aria-modal="true"
      :aria-labelledby="headingId"
      tabindex="-1"
    >
      <header class="modal-head">
        <h2 :id="headingId">{{ title }}</h2>
        <button type="button" class="ghost icon-button" aria-label="Close" @click="emit('close')">
          ✕
        </button>
      </header>
      <div class="modal-body">
        <slot />
      </div>
      <footer v-if="$slots.footer" class="modal-foot">
        <slot name="footer" />
      </footer>
    </section>
  </div>
</template>

<style scoped>
.modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 80;
  background: rgba(0, 0, 0, 0.55);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 16px;
}
.modal-panel {
  width: min(560px, 100%);
  max-height: min(86vh, 860px);
  display: flex;
  flex-direction: column;
  background: var(--surface);
  border: 1px solid var(--line-strong);
  border-radius: var(--radius-dock);
  box-shadow: var(--shadow-md);
  overflow: hidden;
}
.modal-panel.wide {
  width: min(860px, 100%);
}
.modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--line);
}
.modal-head h2 {
  margin: 0;
  font-size: var(--font-size-large);
  color: var(--text-strong);
}
.icon-button {
  padding: 4px 8px;
}
.modal-body {
  padding: 14px 16px;
  overflow-y: auto;
  min-height: 0;
}
.modal-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 10px 16px;
  border-top: 1px solid var(--line);
}
</style>

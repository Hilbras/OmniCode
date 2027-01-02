<script setup lang="ts">
import { useToastsStore } from '../../stores/toasts';

const toasts = useToastsStore();
</script>

<template>
  <div class="toast-host" aria-live="polite" aria-atomic="false">
    <div v-for="toast in toasts.toasts" :key="toast.id" class="toast" :class="toast.kind" role="status">
      <span>{{ toast.message }}</span>
      <button type="button" class="ghost" aria-label="Dismiss" @click="toasts.dismiss(toast.id)">✕</button>
    </div>
  </div>
</template>

<style scoped>
.toast-host {
  position: fixed;
  right: 16px;
  bottom: 16px;
  z-index: 120;
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-width: min(420px, calc(100vw - 32px));
}
.toast {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 10px 8px 12px;
  border-radius: var(--radius-lg);
  border: 1px solid var(--line-strong);
  background: var(--surface-2);
  color: var(--text);
  font-size: var(--font-size-small);
  box-shadow: var(--shadow-md);
}
.toast.success {
  border-color: color-mix(in srgb, var(--ok) 50%, var(--line));
}
.toast.warn {
  border-color: color-mix(in srgb, var(--warn) 50%, var(--line));
}
.toast.error {
  border-color: color-mix(in srgb, var(--err) 55%, var(--line));
  color: var(--err);
}
</style>

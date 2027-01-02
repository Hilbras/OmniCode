<script setup lang="ts">
import { computed } from 'vue';
import { type IconName, iconPath } from './icons';

const props = withDefaults(defineProps<{ name: IconName; size?: number; label?: string }>(), {
  size: 16,
});

const d = computed(() => iconPath(props.name));
</script>

<template>
  <svg
    class="app-icon"
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.7"
    stroke-linecap="round"
    stroke-linejoin="round"
    :aria-hidden="label ? undefined : 'true'"
    :aria-label="label"
    :role="label ? 'img' : undefined"
  >
    <path :d="d" />
  </svg>
</template>

<style scoped>
.app-icon {
  flex: none;
  display: inline-block;
  vertical-align: middle;
}
</style>

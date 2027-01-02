<script setup lang="ts">
// Lightweight windowed list (WEB-10/21): renders everything for small
// transcripts and windows larger ones by estimated row height while keeping
// the scroll container and bottom anchoring under ChatPane's control.

import { computed, onBeforeUnmount, onMounted, ref } from 'vue';

const props = withDefaults(
  defineProps<{
    items: readonly unknown[];
    keyFn: (item: unknown, index: number) => string;
    estimate?: number;
    threshold?: number;
    scrollTop?: number;
    viewport?: number;
  }>(),
  { estimate: 140, threshold: 60, scrollTop: 0, viewport: 640 },
);

const windowed = computed(() => props.items.length > props.threshold);
const overscan = 4;
const range = computed(() => {
  if (!windowed.value) return { start: 0, end: props.items.length, padTop: 0, padBottom: 0 };
  const start = Math.max(0, Math.floor(props.scrollTop / props.estimate) - overscan);
  const visible = Math.ceil(props.viewport / props.estimate) + overscan * 2;
  const end = Math.min(props.items.length, start + visible);
  return {
    start,
    end,
    padTop: start * props.estimate,
    padBottom: Math.max(0, (props.items.length - end) * props.estimate),
  };
});

const visible = computed(() => props.items.slice(range.value.start, range.value.end));
</script>

<template>
  <div class="virtual-list">
    <div v-if="windowed && range.padTop > 0" :style="{ height: `${range.padTop}px` }" aria-hidden="true" />
    <slot
      v-for="(item, offset) in visible"
      :key="keyFn(item, range.start + offset)"
      :item="item"
      :index="range.start + offset"
    />
    <div v-if="windowed && range.padBottom > 0" :style="{ height: `${range.padBottom}px` }" aria-hidden="true" />
  </div>
</template>

<style scoped>
.virtual-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
}
</style>

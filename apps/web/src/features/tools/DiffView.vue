<script setup lang="ts">
import type { DiffLine } from '../../lib/diff';

defineProps<{ lines: DiffLine[]; emptyText?: string }>();
</script>

<template>
  <div v-if="lines.length" class="diff-view" role="group" aria-label="Diff">
    <div
      v-for="(line, index) in lines"
      :key="`${index}-${line.kind}`"
      class="diff-line"
      :class="line.kind"
    >
      <span class="marker">{{ line.kind === 'add' ? '+' : line.kind === 'del' ? '-' : line.kind === 'hunk' ? '@' : ' ' }}</span>{{ line.text }}
    </div>
  </div>
  <p v-else-if="emptyText" class="meta">{{ emptyText }}</p>
</template>

<style scoped>
.marker {
  display: inline-block;
  width: 12px;
  user-select: none;
  opacity: 0.7;
}
</style>

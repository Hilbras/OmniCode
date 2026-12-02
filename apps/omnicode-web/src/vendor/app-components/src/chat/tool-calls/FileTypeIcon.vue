<script setup lang="ts">
import { computed } from 'vue';

import { fileIconUrl } from './fileIcon';

const props = withDefaults(defineProps<{ path: string; size?: number }>(), { size: 16 });

const src = computed(() => fileIconUrl(props.path));
</script>

<template>
  <img
    class="file-type-icon"
    :src="src"
    :width="size"
    :height="size"
    alt=""
    aria-hidden="true"
    draggable="false"
    decoding="async"
    loading="lazy"
  />
</template>

<style scoped>
.file-type-icon {
  flex: none;
  display: inline-block;
  object-fit: contain;
  vertical-align: -0.15em;
  user-select: none;
}
</style>

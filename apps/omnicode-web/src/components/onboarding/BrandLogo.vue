<script setup lang="ts">
withDefaults(defineProps<{ size?: number; variant?: 'system' | 'light' | 'dark' | 'theme'; canary?: boolean }>(), {
  size: 64,
  variant: 'system',
  canary: false,
});
</script>

<template>
  <span
    class="brand-logo"
    :class="[`bl-variant-${variant}`]"
    :style="{ width: `${size}px`, height: `${size}px` }"
    role="img"
    aria-label="OmniCode"
  >
    <img class="bl-icon bl-icon-light" src="/brand/icon-light.svg" alt="" />
    <img class="bl-icon bl-icon-dark" src="/brand/icon-dark.svg" alt="" />
  </span>
</template>

<style scoped>
.brand-logo {
  display: block;
  flex: none;
  user-select: none;
  touch-action: manipulation;
}
.bl-icon {
  display: block;
  width: 100%;
  height: 100%;
}
.bl-icon-dark { display: none; }
.bl-variant-light .bl-icon-light { display: block; }
.bl-variant-light .bl-icon-dark { display: none; }
.bl-variant-dark .bl-icon-light { display: none; }
.bl-variant-dark .bl-icon-dark { display: block; }
html[data-color-scheme="dark"] .bl-variant-system .bl-icon-light,
html[data-color-scheme="dark"] .bl-variant-theme .bl-icon-light { display: none; }
html[data-color-scheme="dark"] .bl-variant-system .bl-icon-dark,
html[data-color-scheme="dark"] .bl-variant-theme .bl-icon-dark { display: block; }
@media (prefers-color-scheme: dark) {
  html[data-color-scheme="system"] .bl-variant-system .bl-icon-light,
  html[data-color-scheme="system"] .bl-variant-theme .bl-icon-light { display: none; }
  html[data-color-scheme="system"] .bl-variant-system .bl-icon-dark,
  html[data-color-scheme="system"] .bl-variant-theme .bl-icon-dark { display: block; }
}
</style>

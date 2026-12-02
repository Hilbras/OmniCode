<script setup lang="ts">
defineProps<{
  label?: string;
  idle?: boolean;
}>();
</script>

<template>
  <div class="working-indicator" :class="{ idle }" role="status">
    <span class="wi-mark" aria-hidden="true">
      <img class="wi-logo wi-logo--light" src="/brand/icon-light.svg" alt="" />
      <img class="wi-logo wi-logo--dark" src="/brand/icon-dark.svg" alt="" />
    </span>
    <span v-if="label" class="wi-label">{{ label }}</span>
  </div>
</template>

<style scoped>
.working-indicator {
  display: inline-flex;
  align-items: center;
  gap: var(--space-3);
  align-self: flex-start;
  font-family: var(--markdown-font-family);
  font-size: var(--markdown-body-font-size);
  line-height: var(--markdown-body-line-height);
  color: var(--color-text-muted);
}

.wi-mark {
  display: inline-flex;
  flex: none;
  width: 1.25em;
  height: 1.25em;
  transform-origin: 50% 50%;
  animation: wi-look 3.2s var(--ease-in-out) infinite;
}
.wi-logo {
  width: 100%;
  height: 100%;
  object-fit: contain;
  display: none;
}
.wi-logo--light {
  display: block;
}
html[data-color-scheme='dark'] .wi-logo--light {
  display: none;
}
html[data-color-scheme='dark'] .wi-logo--dark {
  display: block;
}
@media (prefers-color-scheme: dark) {
  html[data-color-scheme='system'] .wi-logo--light {
    display: none;
  }
  html[data-color-scheme='system'] .wi-logo--dark {
    display: block;
  }
}

.wi-label {
  animation: wi-breathe 1.6s var(--ease-in-out) infinite;
}

.working-indicator.idle .wi-mark,
.working-indicator.idle .wi-label {
  animation: none;
}

@keyframes wi-look {
  0%,
  22% {
    transform: translateX(0) rotate(0deg);
  }
  34%,
  48% {
    transform: translateX(-0.09em) rotate(-7deg);
  }
  60%,
  76% {
    transform: translateX(0.09em) rotate(7deg);
  }
  88%,
  100% {
    transform: translateX(0) rotate(0deg);
  }
}
@keyframes wi-breathe {
  0%,
  100% {
    opacity: 1;
  }
  50% {
    opacity: 0.45;
  }
}
@media (prefers-reduced-motion: reduce) {
  .wi-mark,
  .wi-label {
    animation: none;
  }
}
</style>

<script setup lang="ts"></script>

<template>
  <span class="wordmark" role="img" aria-label="OmniCode">
    <svg
      class="wordmark-mark"
      viewBox="0 0 32 22"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      aria-hidden="true"
    >
      <defs>
        <mask id="omnicodeWordmarkEyes" maskUnits="userSpaceOnUse">
          <rect x="0" y="0" width="32" height="22" fill="#fff" />
          <rect x="11.6" y="6.8" width="3" height="8.4" rx="1.5" fill="#000" />
          <rect x="17.4" y="6.8" width="3" height="8.4" rx="1.5" fill="#000" />
        </mask>
      </defs>
      <rect
        x="1"
        y="1"
        width="30"
        height="20"
        rx="6"
        fill="currentColor"
        mask="url(#omnicodeWordmarkEyes)"
      />
    </svg>
    <span class="wordmark-text">Omni<span class="wordmark-accent">Code</span></span>
  </span>
</template>

<style scoped>
.wordmark {
  display: inline-flex;
  align-items: center;
  gap: 0.36em;
  color: var(--color-text-strong, currentColor);
  font-family: var(--font-ui);
  font-size: 22px;
  font-weight: var(--weight-semibold, 600);
  letter-spacing: -0.03em;
  line-height: 1;
  white-space: nowrap;
}

.wordmark-mark {
  width: 1.5em;
  height: auto;
  flex: none;
  color: #1783ff;
}

.wordmark-text {
  display: inline-flex;
  min-width: 0;
}

.wordmark-accent {
  color: #1783ff;
}
</style>

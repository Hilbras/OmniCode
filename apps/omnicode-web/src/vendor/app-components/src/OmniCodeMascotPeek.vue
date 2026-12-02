<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue';

const svgRef = ref<SVGSVGElement | null>(null);
let blinkTimer: ReturnType<typeof setTimeout> | undefined;
let enterTimer: ReturnType<typeof setTimeout> | undefined;

function blinkOnce(): void {
  const el = svgRef.value;
  if (!el) return;
  el.classList.remove('blink-now');
  void el.getBoundingClientRect();
  el.classList.add('blink-now');
  clearTimeout(blinkTimer);
  blinkTimer = setTimeout(() => el.classList.remove('blink-now'), 300);
}

function playEntrance(): void {
  const el = svgRef.value;
  if (!el) return;
  el.classList.remove('peek-enter');
  void el.getBoundingClientRect();
  el.classList.add('peek-enter');
  clearTimeout(enterTimer);
  enterTimer = setTimeout(() => el.classList.remove('peek-enter'), 1400);
}

defineExpose({ playEntrance });

onBeforeUnmount(() => {
  clearTimeout(blinkTimer);
  clearTimeout(enterTimer);
});
</script>

<template>
  <svg
    ref="svgRef"
    class="mascot-peek"
    viewBox="0 0 96 64"
    preserveAspectRatio="xMidYMin meet"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    aria-hidden="true"
    @click="blinkOnce"
  >
    <defs>
      <linearGradient id="peek-tile" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" style="stop-color: var(--peek-tile-a)" />
        <stop offset="1" style="stop-color: var(--peek-tile-b)" />
      </linearGradient>
      <linearGradient id="peek-face" x1="0" y1="0" x2="0.4" y2="1">
        <stop offset="0" style="stop-color: var(--peek-face-a)" />
        <stop offset="1" style="stop-color: var(--peek-face-b)" />
      </linearGradient>
      <radialGradient id="peek-glow" cx="0.5" cy="0.52" r="0.5">
        <stop offset="0" style="stop-color: var(--peek-glow); stop-opacity: 0.22" />
        <stop offset="1" style="stop-color: var(--peek-glow); stop-opacity: 0" />
      </radialGradient>
    </defs>
    <g class="peek-tile-g">
      <rect x="6" y="-36" width="84" height="100" rx="18" fill="url(#peek-tile)" />
      <rect x="6.5" y="-35.5" width="83" height="99" rx="17.5" style="stroke: var(--peek-line)" stroke-width="1" fill="none" />
      <circle cx="48" cy="26" r="34" fill="url(#peek-glow)" />
      <rect x="20" y="6" width="56" height="38" rx="15" fill="url(#peek-face)" />
      <g class="peek-eyes-look">
        <g class="peek-eyes-blink">
          <rect class="peek-eye" x="38.7" y="16.5" width="6.7" height="16.9" rx="3.35" />
          <rect class="peek-eye" x="50.6" y="16.5" width="6.7" height="16.9" rx="3.35" />
        </g>
      </g>
    </g>
  </svg>
</template>

<style scoped>
.mascot-peek {
  --peek-tile-a: #fbf7ee;
  --peek-tile-b: #efe6d2;
  --peek-face-a: #e9bd4f;
  --peek-face-b: #c9922a;
  --peek-glow: #e5b94a;
  --peek-line: rgba(80, 60, 20, 0.1);
  --peek-eye: #f7f2e6;
  display: block;
  width: 100%;
  height: auto;
  cursor: pointer;
  user-select: none;
  touch-action: manipulation;
}
html[data-color-scheme="dark"] .mascot-peek {
  --peek-tile-a: #1b160e;
  --peek-tile-b: #0d0b08;
  --peek-face-a: #f2cb63;
  --peek-face-b: #d9a83a;
  --peek-glow: #e5b94a;
  --peek-line: rgba(243, 239, 227, 0.08);
  --peek-eye: #141109;
}
@media (prefers-color-scheme: dark) {
  html[data-color-scheme="system"] .mascot-peek {
    --peek-tile-a: #1b160e;
    --peek-tile-b: #0d0b08;
    --peek-face-a: #f2cb63;
    --peek-face-b: #d9a83a;
    --peek-glow: #e5b94a;
    --peek-line: rgba(243, 239, 227, 0.08);
    --peek-eye: #141109;
  }
}
.peek-eye {
  fill: var(--peek-eye);
}
.peek-eyes-look {
  animation: peek-look 7s ease infinite;
}
.peek-eyes-blink {
  transform-box: fill-box;
  transform-origin: center;
  transition: transform 0.15s ease-out;
}
.mascot-peek.blink-now .peek-eyes-blink {
  transform: scaleY(0.08);
}
.mascot-peek.peek-enter {
  animation: peek-enter-rise 1.4s ease both;
}
.mascot-peek.peek-enter .peek-eyes-look {
  animation: peek-enter-look 1.4s ease both;
}
@keyframes peek-look {
  0%, 18% { transform: translateX(0); }
  28%, 42% { transform: translateX(-6px); }
  52%, 62% { transform: translateX(0); }
  72%, 86% { transform: translateX(6px); }
  96%, 100% { transform: translateX(0); }
}
@keyframes peek-enter-rise {
  0% { transform: translateY(26%); opacity: 0; }
  55% { transform: translateY(-4%); opacity: 1; }
  100% { transform: translateY(0); opacity: 1; }
}
@keyframes peek-enter-look {
  0% { transform: translateX(0); }
  30% { transform: translateX(-6px); }
  60% { transform: translateX(6px); }
  100% { transform: translateX(0); }
}
@media (prefers-reduced-motion: reduce) {
  .peek-eyes-look { animation: none; }
  .mascot-peek.peek-enter { animation: none; }
  .mascot-peek.peek-enter .peek-eyes-look { animation: none; }
}
</style>

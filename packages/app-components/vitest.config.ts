import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    name: 'app-components',
    include: ['test/**/*.test.ts'],
    environment: 'node',
    // The worker fixture is plain TS and exercised by turn-diff-worker.test.ts.
    // ActivityRun.vue is documented in AGENTS.md "Validation": this package has
    // no Vue SFC transform or DOM harness, so the v8 provider cannot map its
    // script/template lines.
    coverage: {
      provider: 'v8',
      include: ['src/chat/turnDiff.worker.ts'],
      reporter: ['text', 'html'],
    },
  },
});

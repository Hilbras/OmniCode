import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    name: 'omnicode-sdk-only-consumer',
    include: ['test/fixtures/sdk-only-consumer.test.ts'],
    testTimeout: 15_000,
  },
});

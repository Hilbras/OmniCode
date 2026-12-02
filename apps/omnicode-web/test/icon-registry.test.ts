import { describe, expect, it } from 'vitest';

import { getIcon } from '../src/vendor/app-client/src/icons/icons';

describe('vendored icon registry', () => {
  it('exposes the chat surface icons the renderer references', () => {
    for (const name of ['send', 'copy', 'close', 'chevron-down'] as const) {
      expect(getIcon(name).component, name).toBeDefined();
    }
  });
});

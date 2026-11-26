import { describe, expect, it } from 'vitest';
import { activateOmnicodeBuiltIns } from '@hilbras/omnicode-sdk';

import { activateSdkOnlyBuiltIns, createSdkOnlyHarness } from './sdk-only-consumer';

describe('SDK-only consumer', () => {
  it('fails startup clearly until built-ins are explicitly activated', () => {
    expect(() => createSdkOnlyHarness()).toThrow(/activateOmnicodeBuiltIns/);
  });

  it('reports every missing built-in package instead of running reduced', () => {
    let thrown: unknown;
    try {
      activateOmnicodeBuiltIns();
    } catch (error) {
      thrown = error;
    }

    expect(thrown).toMatchObject({ code: 'not_implemented' });
    expect(String(thrown)).toMatch(/tools/);
    expect(String(thrown)).toMatch(/addons/);
    expect(String(thrown)).toMatch(/memory/);

    activateSdkOnlyBuiltIns();
    expect(() => createSdkOnlyHarness()).not.toThrow();
  });
});

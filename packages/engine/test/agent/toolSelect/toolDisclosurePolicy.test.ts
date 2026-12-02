import { describe, expect, it } from 'vitest';

import { toolDisclosureEnabled } from '../../../src/agent/toolSelect/toolDisclosurePolicy';

describe('toolDisclosureEnabled', () => {
  it('honors explicit per-server deferral even when the model lacks the dynamic-tool capability', () => {
    expect(
      toolDisclosureEnabled({
        toolUse: true,
        dynamicallyLoadedTools: false,
        flagEnabled: false,
        hasDeferredTools: true,
      }),
    ).toBe(true);
  });

  it('keeps the feature off without deferred tools or the opt-in flag', () => {
    expect(
      toolDisclosureEnabled({
        toolUse: true,
        dynamicallyLoadedTools: true,
        flagEnabled: false,
        hasDeferredTools: false,
      }),
    ).toBe(false);
  });

  it('requires the global flag and model capability when no server is explicitly deferred', () => {
    expect(
      toolDisclosureEnabled({
        toolUse: true,
        dynamicallyLoadedTools: true,
        flagEnabled: true,
        hasDeferredTools: false,
      }),
    ).toBe(true);
    expect(
      toolDisclosureEnabled({
        toolUse: true,
        dynamicallyLoadedTools: false,
        flagEnabled: true,
        hasDeferredTools: false,
      }),
    ).toBe(false);
  });

  it('never enables disclosure for a model without tool use', () => {
    expect(
      toolDisclosureEnabled({
        toolUse: false,
        dynamicallyLoadedTools: true,
        flagEnabled: true,
        hasDeferredTools: true,
      }),
    ).toBe(false);
  });
});

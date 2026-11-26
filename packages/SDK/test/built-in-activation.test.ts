import '@hilbras/omnicode-addons';
import '@hilbras/omnicode-memory';
import '@hilbras/omnicode-tools';

import { describe, expect, it } from 'vitest';

import {
  activateOmnicodeBuiltIns,
  OmnicodeAuthFacade,
  OmnicodeHarness,
  resetOmnicodeBuiltInsForTest,
  SDKRpcClientBase,
} from '@hilbras/omnicode-sdk';

function harness(): OmnicodeHarness {
  const rpc = Object.create(SDKRpcClientBase.prototype) as SDKRpcClientBase;
  return new OmnicodeHarness(rpc, {
    homeDir: '/tmp/omnicode-sdk-activation',
    configPath: '/tmp/omnicode-sdk-activation/config.toml',
    auth: {} as OmnicodeAuthFacade,
    telemetry: { track: () => {} },
    ensureConfigFile: () => Promise.resolve(),
    onClose: () => {},
  });
}

describe('SDK built-in activation', () => {
  it('activates the documented built-ins and is idempotent', () => {
    resetOmnicodeBuiltInsForTest();
    expect(() => harness()).toThrow(/activateOmnicodeBuiltIns/);

    activateOmnicodeBuiltIns({
      tools: () => {},
      addons: () => {},
      memory: () => {},
    });
    activateOmnicodeBuiltIns({
      tools: () => {},
      addons: () => {},
      memory: () => {},
    });

    expect(() => harness()).not.toThrow();
  });
});

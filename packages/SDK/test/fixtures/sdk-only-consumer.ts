import {
  activateOmnicodeBuiltIns,
  OmnicodeAuthFacade,
  OmnicodeHarness,
  SDKRpcClientBase,
} from '@hilbras/omnicode-sdk';

export function activateSdkOnlyBuiltIns(): void {
  activateOmnicodeBuiltIns({
    tools: () => {},
    addons: () => {},
    memory: () => {},
  });
}

export function createSdkOnlyHarness(): OmnicodeHarness {
  const rpc = Object.create(SDKRpcClientBase.prototype) as SDKRpcClientBase;
  return new OmnicodeHarness(rpc, {
    homeDir: '/tmp/omnicode-sdk-only-consumer',
    configPath: '/tmp/omnicode-sdk-only-consumer/config.toml',
    auth: {} as OmnicodeAuthFacade,
    telemetry: { track: () => {} },
    ensureConfigFile: () => Promise.resolve(),
    onClose: () => {},
  });
}

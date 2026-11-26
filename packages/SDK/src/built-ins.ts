import { ErrorCodes, OmnicodeError } from '#/errors';

export const OMNICODE_BUILT_IN_PACKAGES = ['tools', 'addons', 'memory'] as const;

export type OmnicodeBuiltInPackage = (typeof OMNICODE_BUILT_IN_PACKAGES)[number];

export type OmnicodeBuiltInActivation = {
  readonly [Package in OmnicodeBuiltInPackage]: () => void;
};

let builtInsActivated = false;

export function activateOmnicodeBuiltIns(activation: Partial<OmnicodeBuiltInActivation> = {}): void {
  const missing = OMNICODE_BUILT_IN_PACKAGES.filter(
    (packageName) => typeof activation[packageName] !== 'function',
  );
  if (missing.length > 0) {
    throw new OmnicodeError(
      ErrorCodes.NOT_IMPLEMENTED,
      `OmniCode built-ins are not activated: ${missing.join(', ')}. Call activateOmnicodeBuiltIns({ tools, addons, memory }) from the SDK composition root after importing those packages.`,
      { details: { missing } },
    );
  }
  for (const packageName of OMNICODE_BUILT_IN_PACKAGES) {
    activation[packageName]?.();
  }
  builtInsActivated = true;
}

export function assertOmnicodeBuiltInsActivated(): void {
  if (builtInsActivated) return;
  throw new OmnicodeError(
    ErrorCodes.NOT_IMPLEMENTED,
    'OmniCode built-ins are not activated. Call activateOmnicodeBuiltIns({ tools, addons, memory }) from the SDK composition root before creating OmnicodeHarness.',
    { details: { missing: [...OMNICODE_BUILT_IN_PACKAGES] } },
  );
}

export function resetOmnicodeBuiltInsForTest(): void {
  builtInsActivated = false;
}

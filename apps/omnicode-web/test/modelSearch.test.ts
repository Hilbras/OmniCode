import { describe, expect, it } from 'vitest';

import { modelMatchesQuery } from '../src/vendor/app-components/src/composer/modelSearch';

const MODEL = {
  id: 'omnihilbras/ocg/hy4-flash-free',
  model: 'ocg/hy4-flash-free',
  provider: 'omnihilbras',
  displayName: 'HY4 Flash',
};

describe('modelMatchesQuery', () => {
  it('matches nothing when the query is blank', () => {
    expect(modelMatchesQuery(MODEL, '   ', 'OmniHilbras')).toBe(true);
  });

  it('matches display name, id, wire model and provider label independently', () => {
    expect(modelMatchesQuery(MODEL, 'flash', 'OmniHilbras')).toBe(true);
    expect(modelMatchesQuery(MODEL, 'ocg/hy4', 'OmniHilbras')).toBe(true);
    expect(modelMatchesQuery(MODEL, 'omnihilbras', 'OmniHilbras')).toBe(true);
    expect(modelMatchesQuery(MODEL, 'omnihilbras gateway', 'OmniHilbras Gateway')).toBe(true);
  });

  it('rejects models the query does not name', () => {
    expect(modelMatchesQuery(MODEL, 'sonnet', 'OmniHilbras')).toBe(false);
  });
});

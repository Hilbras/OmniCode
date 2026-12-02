import { describe, expect, it } from 'vitest';

import {
  kapPermissionToOmnicode,
  omnicodePermissionToKap,
} from '../src/routes/kapPermissionDialect';

describe('KAP permission dialect', () => {
  it('maps KAP modes onto engine modes', () => {
    expect(kapPermissionToOmnicode('manual')).toBe('manual');
    expect(kapPermissionToOmnicode('yolo')).toBe('auto');
    expect(kapPermissionToOmnicode('auto')).toBe('yolo');
  });

  it('maps engine modes back onto KAP modes', () => {
    expect(omnicodePermissionToKap('manual')).toBe('manual');
    expect(omnicodePermissionToKap('auto')).toBe('yolo');
    expect(omnicodePermissionToKap('yolo')).toBe('auto');
  });

  it('round-trips both directions', () => {
    for (const mode of ['manual', 'auto', 'yolo'] as const) {
      expect(omnicodePermissionToKap(kapPermissionToOmnicode(mode))).toBe(mode);
    }
  });
});

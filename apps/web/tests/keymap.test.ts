// Keymap parsing/matching/persistence (WEB-08).

import { beforeEach, describe, expect, it } from 'vitest';
import {
  bindingFromEvent,
  bindingLabel,
  loadOverrides,
  matchBinding,
  parseBinding,
  resolvedBindings,
  saveOverrides,
  serializeBinding,
  validateBinding,
} from '../src/lib/keymap';
import { PREF_SHORTCUTS } from '../src/lib/prefs';

describe('keymap', () => {
  beforeEach(() => localStorage.clear());

  it('parses and round-trips modifier bindings', () => {
    const parsed = parseBinding('shift+mod+space');
    expect(parsed).toEqual({ mod: true, ctrl: false, alt: false, shift: true, key: 'space' });
    expect(parsed && serializeBinding(parsed)).toBe('mod+shift+space');
    expect(parseBinding('hyper+x')).toBeNull();
  });

  it('matches Ctrl bindings on non-Apple platforms', () => {
    const event = {
      key: 'n',
      code: 'KeyN',
      metaKey: false,
      ctrlKey: true,
      altKey: false,
      shiftKey: false,
    };
    expect(matchBinding(event, 'mod+n')).toBe(matchBinding(event, 'ctrl+n'));
    expect(matchBinding(event, 'mod+shift+n')).toBe(false);
    const captured = bindingFromEvent({ ...event, ctrlKey: true });
    expect(captured === 'mod+n' || captured === 'ctrl+n').toBe(true);
  });

  it('validates scopes and persists overrides', () => {
    expect(validateBinding('global', 'mod+k')).toBe(true);
    expect(validateBinding('global', 'a')).toBe(false);
    expect(validateBinding('composer', 'enter')).toBe(true);
    saveOverrides({ searchSessions: 'mod+p' });
    expect(loadOverrides()).toEqual({ searchSessions: 'mod+p' });
    expect(resolvedBindings().searchSessions).toBe('mod+p');
    localStorage.setItem(PREF_SHORTCUTS, '{"searchSessions":"bogus"}');
    expect(loadOverrides()).toEqual({});
  });

  it('formats human labels', () => {
    expect(bindingLabel('mod+k')).toContain('K');
    expect(bindingLabel('ctrl+backquote')).toContain('`');
  });
});

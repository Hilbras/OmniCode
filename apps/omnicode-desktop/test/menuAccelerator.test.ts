import { describe, expect, it } from 'vitest';

import {
  parseMenuShortcutBindings,
  resolveMenuAccelerator,
  toElectronAccelerator,
} from '../src/main/menuAccelerator';

describe('toElectronAccelerator', () => {
  it('converts canonical bindings to Electron accelerators', () => {
    expect(toElectronAccelerator('mod+n')).toBe('CmdOrCtrl+N');
    expect(toElectronAccelerator('ctrl+`')).toBe('Ctrl+`');
    expect(toElectronAccelerator('alt+mod+a')).toBe('Alt+CmdOrCtrl+A');
    expect(toElectronAccelerator('mod+,')).toBe('CmdOrCtrl+,');
  });

  it('normalizes modifier order regardless of token order', () => {
    expect(toElectronAccelerator('mod+alt+a')).toBe('Alt+CmdOrCtrl+A');
    expect(toElectronAccelerator('shift+mod+o')).toBe('Shift+CmdOrCtrl+O');
    expect(toElectronAccelerator('shift+ctrl+tab')).toBe('Ctrl+Shift+Tab');
  });

  it('maps named keys to Electron key codes', () => {
    expect(toElectronAccelerator('mod+space')).toBe('CmdOrCtrl+Space');
    expect(toElectronAccelerator('alt+enter')).toBe('Alt+Enter');
    expect(toElectronAccelerator('ctrl+arrowup')).toBe('Ctrl+Up');
    expect(toElectronAccelerator('mod+pagedown')).toBe('CmdOrCtrl+PageDown');
  });

  it('returns undefined for unknown keys and malformed bindings', () => {
    expect(toElectronAccelerator('mod+unknown')).toBeUndefined();
    expect(toElectronAccelerator('mod+')).toBeUndefined();
    expect(toElectronAccelerator('mod+a+b')).toBeUndefined();
    expect(toElectronAccelerator('mod+mod+a')).toBeUndefined();
    expect(toElectronAccelerator('')).toBeUndefined();
  });
});

describe('resolveMenuAccelerator', () => {
  it('keeps the default until the renderer pushes a binding', () => {
    expect(resolveMenuAccelerator(undefined, 'CmdOrCtrl+N')).toBe('CmdOrCtrl+N');
  });

  it('removes the accelerator for a pushed null instead of reusing the default', () => {
    expect(resolveMenuAccelerator(null, 'CmdOrCtrl+N')).toBeUndefined();
  });

  it('removes the accelerator for an unconvertible binding', () => {
    expect(resolveMenuAccelerator('mod+unknown', 'CmdOrCtrl+N')).toBeUndefined();
  });
});

describe('parseMenuShortcutBindings', () => {
  it('accepts the five known action ids with string or null values', () => {
    const payload = {
      openSettings: 'mod+,',
      newSession: 'mod+n',
      closeSessionView: null,
      openFolder: 'mod+o',
      toggleTerminal: 'ctrl+`',
    };
    expect(parseMenuShortcutBindings(payload)).toEqual(payload);
  });

  it('accepts a partial map', () => {
    expect(parseMenuShortcutBindings({ newSession: null })).toEqual({ newSession: null });
  });

  it('rejects malformed payloads and unknown action ids', () => {
    expect(parseMenuShortcutBindings(null)).toBeNull();
    expect(parseMenuShortcutBindings('mod+n')).toBeNull();
    expect(parseMenuShortcutBindings([])).toBeNull();
    expect(parseMenuShortcutBindings({ newSession: 42 })).toBeNull();
    expect(parseMenuShortcutBindings({ newSession: 'mod+n', unknownAction: null })).toBeNull();
  });
});

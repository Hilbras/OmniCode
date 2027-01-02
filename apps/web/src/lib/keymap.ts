// Keymap service (WEB-08): platform-aware bindings, parsing, matching and
// persisted overrides for global/composer shortcuts.

import { PREF_SHORTCUTS, readPref, writePref } from './prefs';

export type ShortcutScope = 'global' | 'composer';

export interface ShortcutAction {
  id: string;
  scope: ShortcutScope;
  labelKey: string;
  defaultBinding: string;
  requiresSession?: boolean;
}

export const SHORTCUT_ACTIONS: readonly ShortcutAction[] = [
  { id: 'newSession', scope: 'global', labelKey: 'shortcuts.newSession', defaultBinding: 'mod+n' },
  {
    id: 'searchSessions',
    scope: 'global',
    labelKey: 'shortcuts.searchSessions',
    defaultBinding: 'mod+k',
  },
  {
    id: 'toggleSidebar',
    scope: 'global',
    labelKey: 'shortcuts.toggleSidebar',
    defaultBinding: 'mod+b',
  },
  {
    id: 'toggleDock',
    scope: 'global',
    labelKey: 'shortcuts.toggleDock',
    defaultBinding: 'shift+mod+b',
    requiresSession: true,
  },
  {
    id: 'toggleTerminal',
    scope: 'global',
    labelKey: 'shortcuts.toggleTerminal',
    defaultBinding: 'ctrl+backquote',
    requiresSession: true,
  },
  {
    id: 'openSettings',
    scope: 'global',
    labelKey: 'shortcuts.openSettings',
    defaultBinding: 'mod+comma',
  },
  {
    id: 'openFiles',
    scope: 'global',
    labelKey: 'shortcuts.openFiles',
    defaultBinding: 'shift+mod+e',
    requiresSession: true,
  },
  {
    id: 'openDiff',
    scope: 'global',
    labelKey: 'shortcuts.openDiff',
    defaultBinding: 'ctrl+shift+g',
    requiresSession: true,
  },
  {
    id: 'nextPanelTab',
    scope: 'global',
    labelKey: 'shortcuts.nextPanelTab',
    defaultBinding: 'ctrl+tab',
  },
  {
    id: 'previousPanelTab',
    scope: 'global',
    labelKey: 'shortcuts.previousPanelTab',
    defaultBinding: 'ctrl+shift+tab',
  },
  {
    id: 'cancelTurn',
    scope: 'global',
    labelKey: 'shortcuts.cancelTurn',
    defaultBinding: 'escape',
    requiresSession: true,
  },
  { id: 'composer.send', scope: 'composer', labelKey: 'shortcuts.send', defaultBinding: 'enter' },
  {
    id: 'composer.newline',
    scope: 'composer',
    labelKey: 'shortcuts.newline',
    defaultBinding: 'shift+enter',
  },
];

export interface ParsedBinding {
  mod: boolean;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  key: string;
}

const ALIASES: Record<string, string> = {
  ' ': 'space',
  space: 'space',
  plus: 'plus',
  '+': 'plus',
  esc: 'escape',
  escape: 'escape',
  enter: 'enter',
  return: 'enter',
  tab: 'tab',
  backspace: 'backspace',
  delete: 'delete',
  up: 'arrowup',
  down: 'arrowdown',
  left: 'arrowleft',
  right: 'arrowright',
  pageup: 'pageup',
  pagedown: 'pagedown',
  home: 'home',
  end: 'end',
  '`': 'backquote',
  backquote: 'backquote',
  ',': 'comma',
  comma: 'comma',
};

export function normalizeKey(key: string): string | null {
  if (['Meta', 'Control', 'Shift', 'Alt'].includes(key)) return null;
  const lower = key.toLowerCase();
  if (ALIASES[lower]) return ALIASES[lower];
  if (key.length === 1) return lower;
  if (/^f([1-9]|1[0-2])$/.test(lower)) return lower;
  return null;
}

export function parseBinding(binding: string): ParsedBinding | null {
  const tokens = binding
    .split('+')
    .map((part) => part.trim())
    .filter(Boolean);
  if (!tokens.length) return null;
  const parsed: ParsedBinding = { mod: false, ctrl: false, alt: false, shift: false, key: '' };
  for (const token of tokens) {
    const lower = token.toLowerCase();
    if (lower === 'mod' || lower === 'ctrl' || lower === 'alt' || lower === 'shift') {
      if (parsed[lower]) return null;
      parsed[lower] = true;
      continue;
    }
    if (parsed.key) return null;
    const key = normalizeKey(token);
    if (!key) return null;
    parsed.key = key;
  }
  return parsed.key ? parsed : null;
}

export function serializeBinding(parsed: ParsedBinding): string {
  const tokens: string[] = [];
  if (parsed.mod) tokens.push('mod');
  if (parsed.ctrl) tokens.push('ctrl');
  if (parsed.alt) tokens.push('alt');
  if (parsed.shift) tokens.push('shift');
  tokens.push(parsed.key);
  return tokens.join('+');
}

export interface KeyEventLike {
  key: string;
  code?: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

function codeKey(event: KeyEventLike): string | null {
  const code = event.code;
  if (!code) return null;
  const letter = /^Key([A-Z])$/.exec(code);
  if (letter?.[1]) return letter[1].toLowerCase();
  const digit = /^(?:Digit|Numpad)([0-9])$/.exec(code);
  if (digit?.[1]) return digit[1];
  const map: Record<string, string> = {
    Comma: 'comma',
    Period: 'period',
    Slash: 'slash',
    Backquote: 'backquote',
    BracketLeft: 'bracketleft',
    BracketRight: 'bracketright',
    Minus: 'minus',
    Equal: 'equal',
    Backspace: 'backspace',
    Delete: 'delete',
    Enter: 'enter',
    Tab: 'tab',
    Escape: 'escape',
    ArrowUp: 'arrowup',
    ArrowDown: 'arrowdown',
    ArrowLeft: 'arrowleft',
    ArrowRight: 'arrowright',
  };
  return map[code] ?? null;
}

export function isApplePlatform(): boolean {
  if (typeof navigator === 'undefined') return false;
  return /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent || '');
}

export function matchBinding(event: KeyEventLike, binding: string): boolean {
  const parsed = parseBinding(binding);
  if (!parsed) return false;
  const key = codeKey(event) ?? normalizeKey(event.key);
  if (!key || key !== parsed.key) return false;
  const apple = isApplePlatform();
  const needMeta = apple ? parsed.mod : false;
  const needCtrl = apple ? parsed.ctrl : parsed.mod || parsed.ctrl;
  return (
    event.metaKey === needMeta &&
    event.ctrlKey === needCtrl &&
    event.altKey === parsed.alt &&
    event.shiftKey === parsed.shift
  );
}

export function bindingFromEvent(event: KeyEventLike): string | null {
  const key = codeKey(event) ?? normalizeKey(event.key);
  if (!key) return null;
  const apple = isApplePlatform();
  return serializeBinding({
    mod: apple ? event.metaKey : event.ctrlKey,
    ctrl: apple ? event.ctrlKey : false,
    alt: event.altKey,
    shift: event.shiftKey,
    key,
  });
}

const BLOCKED_BARE = new Set(['escape', 'enter', 'tab', 'backspace', 'delete']);

/** Validate a user-entered binding for one action. */
export function validateBinding(scope: ShortcutScope, binding: string): boolean {
  const parsed = parseBinding(binding);
  if (!parsed) return false;
  if (scope === 'composer') return true;
  if (!parsed.mod && !parsed.ctrl && !parsed.alt && !parsed.shift) {
    return !BLOCKED_BARE.has(parsed.key) && parsed.key.startsWith('f');
  }
  return true;
}

export function loadOverrides(): Record<string, string> {
  try {
    const raw = readPref(PREF_SHORTCUTS);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) return {};
    const out: Record<string, string> = {};
    for (const action of SHORTCUT_ACTIONS) {
      const value = (parsed as Record<string, unknown>)[action.id];
      if (typeof value === 'string' && validateBinding(action.scope, value)) out[action.id] = value;
    }
    return out;
  } catch {
    return {};
  }
}

export function saveOverrides(overrides: Record<string, string>): void {
  writePref(PREF_SHORTCUTS, JSON.stringify(overrides));
}

export function resolvedBindings(
  overrides: Record<string, string> = loadOverrides(),
): Record<string, string> {
  const out: Record<string, string> = {};
  for (const action of SHORTCUT_ACTIONS) {
    out[action.id] = overrides[action.id] ?? action.defaultBinding;
  }
  return out;
}

export function bindingLabel(binding: string): string {
  const parsed = parseBinding(binding);
  if (!parsed) return binding;
  const apple = isApplePlatform();
  const parts: string[] = [];
  if (parsed.mod) parts.push(apple ? '⌘' : 'Ctrl');
  if (parsed.ctrl) parts.push(apple ? '⌃' : 'Ctrl');
  if (parsed.alt) parts.push(apple ? '⌥' : 'Alt');
  if (parsed.shift) parts.push(apple ? '⇧' : 'Shift');
  const keyNames: Record<string, string> = {
    arrowup: '↑',
    arrowdown: '↓',
    arrowleft: '←',
    arrowright: '→',
    enter: '↵',
    escape: 'Esc',
    tab: 'Tab',
    backspace: '⌫',
    delete: 'Del',
    space: 'Space',
    comma: ',',
    backquote: '`',
  };
  parts.push(keyNames[parsed.key] ?? parsed.key.toUpperCase());
  return parts.join(apple ? '' : '+');
}

export function matchAction(
  event: KeyEventLike,
  actionId: string,
  overrides: Record<string, string> = loadOverrides(),
): boolean {
  const binding =
    overrides[actionId] ??
    SHORTCUT_ACTIONS.find((action) => action.id === actionId)?.defaultBinding;
  return binding ? matchBinding(event, binding) : false;
}

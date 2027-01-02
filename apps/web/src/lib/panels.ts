// Panel registry (WEB-07): every dock panel declares its title, icon,
// whether it needs an open session, and the daemon capability it depends on.

import type { IconName } from '../features/ui/icons';
import type { DockPanel } from '../stores/ui';

export interface PanelDef {
  type: DockPanel;
  titleKey: string;
  icon: IconName;
  requiresSession: boolean;
  /** Capability flag from `/meta`; omitted means always available. */
  capability?: 'terminals' | 'plugins' | 'mcp' | 'account' | 'btw' | 'browser' | 'goals';
}

export const PANEL_REGISTRY: Record<DockPanel, PanelDef> = {
  chat: { type: 'chat', titleKey: 'panel.chat', icon: 'chat', requiresSession: true },
  terminal: {
    type: 'terminal',
    titleKey: 'panel.terminal',
    icon: 'terminal',
    requiresSession: true,
    capability: 'terminals',
  },
  tasks: { type: 'tasks', titleKey: 'panel.tasks', icon: 'tasks', requiresSession: true },
  cron: { type: 'cron', titleKey: 'panel.cron', icon: 'clock', requiresSession: true },
  files: { type: 'files', titleKey: 'panel.files', icon: 'files', requiresSession: true },
  diff: { type: 'diff', titleKey: 'panel.diff', icon: 'diff', requiresSession: true },
  history: { type: 'history', titleKey: 'panel.history', icon: 'history', requiresSession: true },
  search: { type: 'search', titleKey: 'panel.search', icon: 'search', requiresSession: false },
  usage: { type: 'usage', titleKey: 'panel.usage', icon: 'usage', requiresSession: true },
  mcp: {
    type: 'mcp',
    titleKey: 'panel.mcp',
    icon: 'mcp',
    requiresSession: false,
    capability: 'mcp',
  },
  skills: { type: 'skills', titleKey: 'panel.skills', icon: 'skill', requiresSession: false },
  plugins: {
    type: 'plugins',
    titleKey: 'panel.plugins',
    icon: 'plugin',
    requiresSession: false,
    capability: 'plugins',
  },
  memory: { type: 'memory', titleKey: 'panel.memory', icon: 'memory', requiresSession: true },
  btw: {
    type: 'btw',
    titleKey: 'panel.btw',
    icon: 'message',
    requiresSession: true,
    capability: 'btw',
  },
  goal: {
    type: 'goal',
    titleKey: 'panel.goal',
    icon: 'target',
    requiresSession: true,
    capability: 'goals',
  },
  debug: { type: 'debug', titleKey: 'panel.debug', icon: 'bug', requiresSession: false },
  browser: {
    type: 'browser',
    titleKey: 'panel.browser',
    icon: 'globe',
    requiresSession: true,
    capability: 'browser',
  },
  settings: {
    type: 'settings',
    titleKey: 'panel.settings',
    icon: 'settings',
    requiresSession: false,
  },
};

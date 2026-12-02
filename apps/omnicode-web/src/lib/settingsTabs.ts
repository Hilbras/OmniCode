import type { IconName } from '@vendor/app-client/icons';
import { MANAGED_AUTH_ENABLED } from '@vendor/app-core/lib';

export type SettingsTab =
  | 'general'
  | 'browser'
  | 'agent'
  | 'skills'
  | 'subagents'
  | 'mcp'
  | 'account'
  | 'providers'
  | 'hosts'
  | 'connectors'
  | 'remoteControl'
  | 'plugins'
  | 'advanced'
  | 'lab'
  | 'archived'
  | 'shortcuts';

export interface SettingsTabDef {
  id: SettingsTab;
  labelKey: string;
  icon: IconName;
}

export const SETTINGS_TABS: readonly SettingsTabDef[] = [
  { id: 'general', labelKey: 'settings.tabs.general', icon: 'sliders' },
  { id: 'account', labelKey: 'settings.tabs.account', icon: 'user' },
  { id: 'agent', labelKey: 'settings.tabs.agent', icon: 'robot' },
  { id: 'skills', labelKey: 'settings.tabs.skills', icon: 'skill' },
  { id: 'subagents', labelKey: 'settings.tabs.subagents', icon: 'sparkles' },
  { id: 'mcp', labelKey: 'settings.tabs.mcp', icon: 'tool' },
  { id: 'providers', labelKey: 'settings.tabs.providers', icon: 'bolt' },
  { id: 'hosts', labelKey: 'settings.tabs.hosts', icon: 'server' },
  { id: 'connectors', labelKey: 'settings.tabs.connectors', icon: 'link' },
  { id: 'remoteControl', labelKey: 'settings.tabs.remoteControl', icon: 'device-mobile' },
  { id: 'browser', labelKey: 'settings.tabs.browser', icon: 'browser' },
  { id: 'plugins', labelKey: 'settings.tabs.plugins', icon: 'plugin' },
  { id: 'shortcuts', labelKey: 'settings.tabs.shortcuts', icon: 'keyboard' },
  { id: 'advanced', labelKey: 'settings.tabs.advanced', icon: 'info' },
  { id: 'lab', labelKey: 'settings.tabs.lab', icon: 'flask' },
  { id: 'archived', labelKey: 'settings.tabs.archived', icon: 'archive' },
];

export function visibleSettingsTabs(
  desktopBridge: boolean,
  pluginsUnsupported: boolean,
): SettingsTabDef[] {
  return SETTINGS_TABS.filter(
    (tab) =>
      (tab.id !== 'plugins' || !pluginsUnsupported) &&
      (MANAGED_AUTH_ENABLED || (tab.id !== 'account' && tab.id !== 'remoteControl')) &&
      (desktopBridge ||
        (tab.id !== 'browser' && tab.id !== 'shortcuts' && tab.id !== 'remoteControl')),
  );
}

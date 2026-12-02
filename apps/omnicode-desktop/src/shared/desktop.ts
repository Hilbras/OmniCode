export type WindowsMenuId = 'file' | 'edit' | 'view' | 'help';

export interface MenuPopupRequest {
  readonly id: WindowsMenuId;
  readonly x: number;
  readonly y: number;
}

export type ColorScheme = 'light' | 'dark' | 'system';

export type DesktopLocale = 'en' | 'zh';

export interface DialogFilter {
  readonly name: string;
  readonly extensions: readonly string[];
}

export interface DialogOptions {
  readonly title?: string;
  readonly defaultPath?: string;
  readonly buttonLabel?: string;
  readonly filters?: readonly DialogFilter[];
  readonly properties?: readonly string[];
  readonly message?: string;
  readonly nameFieldLabel?: string;
  readonly showsTagField?: boolean;
}

export interface OpenDialogResult {
  readonly canceled: boolean;
  readonly filePaths: string[];
}

export interface SaveDialogResult {
  readonly canceled: boolean;
  readonly filePath?: string;
}

export type SleepPreventionMode =
  | 'allow-sleep'
  | 'prevent-app-suspension'
  | 'prevent-display-sleep';

export interface PreventSleepState {
  readonly system: SleepPreventionMode;
  readonly lid: boolean;
  readonly lidSupported: boolean;
  readonly lidNeedsRepair?: boolean;
}

export interface LinuxNativeTitleBarResult {
  readonly status: 'relaunching' | 'unavailable';
}

export type UpdateState = 'idle' | 'available' | 'downloading' | 'downloaded' | 'error';

export interface UpdateStatus {
  readonly state: UpdateState;
  readonly version?: string;
  readonly percent?: number;
  readonly transferred?: number;
  readonly total?: number;
  readonly bytesPerSecond?: number;
  readonly message?: string;
  readonly releaseDate?: string;
  readonly releaseNotes?: { readonly zh?: string; readonly en?: string };
}

export type UpdateCheckResult =
  | { readonly outcome: 'available'; readonly version?: string }
  | { readonly outcome: 'latest' }
  | { readonly outcome: 'unsupported' }
  | { readonly outcome: 'error'; readonly message: string };

export interface TrayAttentionItem {
  readonly sessionId: string;
  readonly title: string;
  readonly unread: boolean;
  readonly approvals: number;
  readonly questions: number;
}

export interface TrayAttention {
  readonly unread: number;
  readonly approvals: number;
  readonly questions: number;
  readonly items: readonly TrayAttentionItem[];
}

export interface ProviderModelsFetchRequest {
  readonly url: string;
  readonly headers: Record<string, string>;
  readonly timeoutMs: number;
}

export type ProviderModelsFetchResult =
  | { readonly ok: true; readonly status: number; readonly body: string }
  | { readonly ok: false; readonly kind: 'timeout' | 'network' }
  | null;

export interface LaunchActionPayload {
  readonly action: string;
  readonly root?: string;
  readonly newChat?: boolean;
}

export type MenuActionListener = (id: string) => void;
export type Unsubscribe = () => void;

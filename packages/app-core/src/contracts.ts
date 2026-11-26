// app-core contracts — small, dependency-free surfaces that the consumer
// application implements to plug its runtime into the api transport.
//
// The api layer (DaemonHttpClient / DaemonEventSocket / DaemonOmnicodeWebApi) never
// imports a concrete tracer or credential store; both are injected via the
// constructor. The shapes below mirror the consumer's trace + credential
// surfaces so a thin, allocation-free wrapper can bridge them through.

import type { InjectionKey, Ref, ShallowRef } from 'vue';
import type {
  AnchorPath,
  AuxKind,
  LayoutModel,
  NavigateOptions,
  ScrollController,
} from './lib/transcriptScroll';

// ---------------------------------------------------------------------------
// Transcript scroll host (the conversation pane provides it; panel and search
// surfaces inject it to drive scrolling and anchor navigation)
// ---------------------------------------------------------------------------

export const HistoryStateKey: InjectionKey<Map<string, unknown>> = Symbol('history-state');

export type TranscriptRefreshSource = 'scroll' | 'model';

export interface TranscriptListHandle {
  readonly root: HTMLElement;
  applyLayout(): void;
  refresh(source: TranscriptRefreshSource, defer?: boolean): void;
}

export interface TranscriptScrollHost {
  readonly model: LayoutModel;
  readonly scroller: Readonly<Ref<HTMLElement | null>>;
  readonly controller: Readonly<ShallowRef<ScrollController | null>>;
  touch(): boolean;
  attachList(handle: TranscriptListHandle): () => void;
  observeRow(key: string, el: HTMLElement | null): void;
  observeAux(kind: AuxKind, el: HTMLElement | null, id?: string): void;
  resolveAnchor(path: AnchorPath): HTMLElement | null;
  navigate(path: AnchorPath, options?: NavigateOptions): Promise<void>;
  sync(): void;
}

export const TranscriptScrollKey: InjectionKey<TranscriptScrollHost> = Symbol('transcript-scroll');

export interface ClientIdentity {
  readonly clientId: string;
  readonly clientName: string;
  readonly clientVersion: string;
  readonly clientUiMode: string;
}

export interface RestRequestInfo {
  method: string;
  path: string;
  url: string;
  requestId: string;
  body?: unknown;
}

export interface RestResponseInfo {
  method: string;
  path: string;
  requestId: string;
  status: number;
  durationMs: number;
  code: number;
  msg: string;
  envelopeRequestId?: string;
  data?: unknown;
}

export interface RestFailureInfo {
  method: string;
  path: string;
  requestId: string;
  phase: 'fetch' | 'parse';
  durationMs: number;
  status?: number;
  error: unknown;
}

export type WsTraceEvent =
  | { kind: 'lifecycle'; event: string; detail?: unknown }
  | { kind: 'in'; frame: unknown }
  | { kind: 'out'; frame: unknown };

export interface Tracer {
  restRequest?(info: RestRequestInfo): void;
  restResponse?(info: RestResponseInfo): void;
  restFailure?(info: RestFailureInfo): void;
  wsEvent?(info: WsTraceEvent): void;
  /** Low-frequency product-path lifecycle event (e.g. `session:snapshot:start`). */
  traceKeyEvent?(event: string, info?: Record<string, unknown>): void;
}

export const noopTracer: Tracer = {};

/**
 * Translation function injected by the consumer (usually its vue-i18n global
 * `t`, wrapped). Package modules never import a concrete i18n instance; text
 * builders receive this as their first parameter.
 */
export type Translator = (key: string, params?: Record<string, unknown>) => string;

export interface CredentialStore {
  getToken(): string | undefined;
  markAuthRequired?(): void;
}

export interface ResolveImage {
  (src: string): Promise<string>;
}

/** Provide/inject key for the app-level markdown image resolver (auth-bearing
    blob fetch). Lives here — next to the ResolveImage contract — so
    app-markdown can inject without depending on a higher-layer package. */
export const ResolveImageKey: InjectionKey<ResolveImage> = Symbol('resolveImage');

/** Trace record for an aborted REST request (caller cancelled or timed out). */
export interface RestAbortInfo {
  method: string;
  path: string;
  requestId: string;
  durationMs: number;
  queueMs?: number;
}

// ---------------------------------------------------------------------------
// Link / local-file / image opening contracts
//
// The host app implements these; markdown and file-tree surfaces inject them so
// a click can open a file link, a local HTML file, or an image viewer without
// the package knowing about panels or the browser.
// ---------------------------------------------------------------------------

export type OpenSidebarBrowserUrl = (url: string) => void;

export type ResolveOpenSidebarBrowserUrl = () => OpenSidebarBrowserUrl | undefined;

export const OpenSidebarBrowserUrlKey: InjectionKey<ResolveOpenSidebarBrowserUrl> = Symbol('openSidebarBrowserUrl');

export type OpenLocalHtmlFile = (fileUrl: string) => void;

export type ResolveOpenLocalHtmlFile = () => OpenLocalHtmlFile | undefined;

export const OpenLocalHtmlFileKey: InjectionKey<ResolveOpenLocalHtmlFile> = Symbol('openLocalHtmlFile');

export interface FileLinkTarget {
  path: string;
  line?: number;
  urlSuffix?: string;
}

export type OpenFileLink = (target: FileLinkTarget, open: (target: FileLinkTarget) => void) => void;

export const OpenFileLinkKey: InjectionKey<OpenFileLink | undefined> = Symbol('openFileLink');

export type OpenHtmlFileInPanel = (target: FileLinkTarget) => void;

export type ResolveOpenHtmlFileInPanel = () => OpenHtmlFileInPanel | undefined;

export const OpenHtmlFileInPanelKey: InjectionKey<ResolveOpenHtmlFileInPanel> = Symbol('openHtmlFileInPanel');

export interface OpenMarkdownImagePayload {
  src: string;
  alt?: string;
  originImg?: HTMLImageElement | null;
}

export type OpenMarkdownImage = (payload: OpenMarkdownImagePayload) => void;

export const OpenMarkdownImageKey: InjectionKey<OpenMarkdownImage | undefined> = Symbol('openMarkdownImage');

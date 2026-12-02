// apps/omnicode-web/src/api/types.ts
// App-facing camelCase model + OmnicodeWebApi interface.
// No daemon wire details here — Vue components consume only these types.

import type {
  AgentDescriptor,
  AgentRef,
  AgentTranscriptSnapshot,
  TranscriptOperation,
} from '@hilbras/omnicode-transcript';
import type { ConversationTurnsPage } from '../conversation/types';
import type { RcDeviceList } from '../lib/rcDevicesApi';

export type { ConversationTurnsPage };

// ---------------------------------------------------------------------------
// Pagination
// ---------------------------------------------------------------------------

export interface Page<T> {
  items: T[];
  hasMore: boolean;
}

export interface PageRequest {
  beforeId?: string;
  afterId?: string;
  pageSize?: number;
}

// ---------------------------------------------------------------------------
// Notices
// ---------------------------------------------------------------------------

export type AppNoticeSeverity = 'info' | 'success' | 'warning' | 'error';

export interface AppNoticeDetail {
  label: string;
  value: string;
}

export type AppNoticePosition = 'top-center' | 'top-right' | 'bottom-center' | 'bottom-right';

export interface AppNoticeCopyLink {
  label: string;
  copiedLabel: string;
  url: string;
}

export interface AppNotice {
  severity: AppNoticeSeverity;
  title: string;
  message?: string;
  details?: AppNoticeDetail[];
  copyLink?: AppNoticeCopyLink;
  position?: AppNoticePosition;
}

export type AppWarning = string | AppNotice;

/** An SSH target the launcher can open a workspace on. OmniCode runs a single
    local daemon today, so these shapes exist for the ported UI (host display
    helpers, workspace editor) rather than for a live multi-host router. */
export interface AppHostDefinition {
  host: string;
  identityFile?: string;
  remoteBin?: string;
  name?: string;
  enabled?: boolean;
}

export type AppHostConnectFailure =
  | 'host_not_found'
  | 'connection_refused'
  | 'host_unreachable'
  | 'connect_timeout'
  | 'authentication_failed'
  | 'host_key_changed'
  | 'executor_not_found'
  | 'executor_outdated'
  | 'remote_busy'
  | 'remote_start_failed'
  | 'unknown';

export interface AppHost extends AppHostDefinition {
  id: string;
  status: 'pending' | 'connecting' | 'ready' | 'disconnected';
  remoteVersion?: string;
  connectError?: string;
  connectFailure?: AppHostConnectFailure;
}

export interface AppHostTestResult {
  connected: boolean;
  remoteVersion?: string;
  connectError?: string;
  connectFailure?: AppHostConnectFailure;
}

export interface AppSshConfigHost {
  alias: string;
  hostName?: string;
  user?: string;
  port?: number;
}

export interface AppSshConfigHosts {
  configPath: string;
  exists: boolean;
  hosts: AppSshConfigHost[];
}

/**
 * The latest main-turn terminal error of a session (e.g. a provider 429 after
 * step retries are exhausted). Recorded from the agent's session-scoped `error`
 * event so the conversation can render a persistent failed-turn card; cleared
 * when the next main turn starts. Not persisted — after a reload the card
 * falls back to the generic copy driven by `lastTurnReason` alone.
 */
export interface AppTurnError {
  code?: string;
  message?: string;
  name?: string;
  retryable?: boolean;
  /** HTTP status from the provider (details.statusCode), when present. */
  statusCode?: number;
  /** Provider request id (details.requestId), when present. */
  requestId?: string;
  /** Why the daemon ended the turn (conversation frames carry this). */
  endReason?: string;
}

/** Live retry state of the main turn's current step (the loop's stepRetry
 *  backoff). Mirrors the wire `agent.status.updated` phase 'retrying'. */
export interface AppTurnRetry {
  failedAttempt: number;
  nextAttempt: number;
  maxAttempts: number;
  delayMs: number;
  errorName?: string;
  statusCode?: number;
  /** The turn this backoff belongs to — snapshot rebuilds keep the slice
   *  only while the in-flight turn still matches it. */
  turnId?: number;
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

export interface AppSessionUsage {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheCreationTokens: number;
  totalCostUsd: number;
  contextTokens: number;
  contextLimit: number;
  turnCount: number;
}

export interface AppSession {
  id: string;
  title: string;
  createdAt: string;
  updatedAt: string;
  /** Remote host the session lives on (undefined for the local daemon). */
  hostId?: string;
  /** Any agent in the session holds an active turn or background lease.
   *  Awaiting states ride the approval/question channels; turn outcomes ride
   *  turn.ended. */
  busy: boolean;
  /** Whether the main agent has an active turn. Unlike busy, this excludes
   *  background tasks and sub-agent work. */
  mainTurnActive?: boolean;
  /** List-level fallback for the action-required badge. */
  pendingInteraction?: 'none' | 'approval' | 'question';
  /** Outcome of the main agent's most recent turn (when the server reports
   *  one). Presentation rule for the "aborted" tag:
   *  `!busy && (cancelled | failed)`. */
  lastTurnReason?: 'completed' | 'cancelled' | 'failed';
  archived: boolean;
  /** Archive moment (ISO). Absent for sessions archived before the daemon
   *  shipped the field — the archived list falls back to `updatedAt`. */
  archivedAt?: string;
  currentPromptId?: string;
  /** Text of the most recent user prompt, for search/preview. */
  lastPrompt?: string;
  cwd: string;
  model: string;
  usage: AppSessionUsage;
  messageCount: number;
  lastSeq: number;
  /**
   * The workspace this session belongs to. Present once the daemon ships the
   * workspace registry (returns `workspace_id` on Session). Until then it is
   * undefined and the composable maps sessions to workspaces by cwd === root.
   */
  workspaceId?: string;
  /**
   * Set on a child ("side chat") session — the id of the parent it was forked
   * from. Used to keep child sessions out of the main session list.
   */
  parentSessionId?: string;
  /**
   * PR association from the v2 sessions git domain (include=git). Only the v2
   * list path sets this (seed/page upserts); v1 list/status paths leave it
   * undefined. null = checked, no PR (or git unavailable — the doc's null
   * degradation); undefined = never checked.
   */
  pullRequest?: { number: number; state: 'open' | 'closed' | 'merged'; url: string } | null;
}

// ---------------------------------------------------------------------------
// GET /api/v2/sessions — domain-grouped session list query
// ---------------------------------------------------------------------------
// Contract: Session List Query API 接口说明（飞书 wiki，本地副本见仓库
// .tmp/v2-sessions-api.md）。响应按 domain 分组（workspace/meta/activity 恒返，
// git 仅 include=git 时返回 —— 平铺列表用不到，类型里暂不建模）。
// 注意 v2 的字段命名保持 snake_case 原样（domain 结构即 wire 结构），不再走
// mappers 的大小写转换；toAppSessionFromV2 负责折回 AppSession。

export type V2SessionActivityStatus = 'running' | 'approval' | 'question' | 'failed' | 'idle';

export interface V2SessionPullRequest {
  number: number;
  state: 'open' | 'closed' | 'merged';
  url: string;
}

/** git domain — 仅在 include=git 时返回；非 git 目录 / gh 不可用 / 查询失败时
 *  字段为 null（文档的降级约定：按 null 渲染，无需重试）。 */
export interface V2SessionGit {
  branch: string | null;
  pull_request: V2SessionPullRequest | null;
}

export interface V2Session {
  id: string;
  workspace: {
    id: string;
    /** 工作目录绝对路径；文档明确要求假设 cwd 有不存在的场景。 */
    cwd: string | null;
  };
  meta: {
    /** null 时前端按 title → last_prompt → id 前 12 位 fallback。 */
    title: string | null;
    last_prompt: string | null;
    /** Unix 毫秒。 */
    created_at: number;
    /** Unix 毫秒。 */
    updated_at: number;
    archived: boolean;
    /** Unix 毫秒；null/缺省 = 未归档、归档于该字段上线前、或 daemon 尚未透出
     *  （展示回退 updated_at）。 */
    archived_at?: number | null;
  };
  activity: {
    status: V2SessionActivityStatus;
  };
  git?: V2SessionGit;
}

export type V2SessionsSort = 'meta.updated_at_desc' | 'meta.updated_at_asc' | 'meta.created_at_desc';

export interface ListSessionsV2Input {
  /** 按工作区过滤（OR 语义）；可传 workspace 别名（别名解析由服务端负责）。 */
  workspaceIds?: string[];
  /** 按状态过滤（OR 语义）。 */
  statuses?: V2SessionActivityStatus[];
  /** 只返回 updated_at >= 该值的 session（Unix 毫秒）。 */
  updatedAfter?: number;
  /** 只返回 updated_at <= 该值的 session（Unix 毫秒）。 */
  updatedBefore?: number;
  /** 默认 false（排除已归档）；true 只看已归档；'all' 全部。 */
  archived?: boolean | 'all';
  /** 默认 meta.updated_at_desc。 */
  sort?: V2SessionsSort;
  /** 按需开启的昂贵 domain，当前仅支持 'git'。 */
  include?: 'git';
  /** 默认 50，范围 1–100。 */
  pageSize?: number;
  /** 翻页游标；翻页时其余参数必须与首页一致，否则 409 page_token_mismatch。
   *  与 page 互斥（同传 40001）。 */
  pageToken?: string;
  /** 页码模式（1-based）：无状态切片，不签发 pageToken，每次请求自带完整
   *  条件——管理页的跳页入口。与 pageToken 互斥（同传 40001）。 */
  page?: number;
}

export interface V2SessionsPage {
  items: V2Session[];
  hasMore: boolean;
  /** hasMore=false 时为 null。 */
  nextPageToken: string | null;
  /** 过滤排序后的全集长度（页码模式的总数来源；游标模式同样返回）。 */
  total: number;
}

/** view=by_workspace 的一组：一个工作区排序后的前 groupPageSize 条 + 该
 *  工作区的完整匹配 total（≥ sessions.length，hasMore 的判定来源）。 */
export interface V2SessionGroup {
  workspace: { id: string; cwd: string | null };
  sessions: V2Session[];
  total: number;
}

export interface V2SessionGroupsPage {
  groups: V2SessionGroup[];
  hasMore: boolean;
  /** hasMore=false 时为 null。 */
  nextPageToken: string | null;
  /** 组数（≠ 会话数——与 flat 页的 total 语义不同）。 */
  total: number;
}

export interface ListSessionGroupsV2Input {
  /** 每组返回的会话数，默认 5（服务端默认），范围同 flat 的 pageSize 上限。 */
  groupPageSize?: number;
  /** 对应 v1 exclude_empty：true 只要带 prompt 的会话。 */
  hasPrompt?: boolean;
  /** 按工作区过滤（OR 语义）。 */
  workspaceIds?: string[];
  /** 按状态过滤（OR 语义）。 */
  statuses?: V2SessionActivityStatus[];
  /** 默认 false（排除已归档）。 */
  archived?: boolean | 'all';
  /** 默认 meta.updated_at_desc；组内与组间共用同一排序。 */
  sort?: V2SessionsSort;
  /** 每页的组数，默认 50。 */
  pageSize?: number;
  /** 组翻页游标；绑定首页全部查询条件，漂移即 409 page_token_mismatch。 */
  pageToken?: string;
}

/** `fields=id,archived` 投影返回的单项（全选匹配物化的最小形状）。 */
export interface V2SessionIdProjection {
  id: string;
  archived: boolean;
}

/** ids 投影的输入：过滤/排序与 ListSessionsV2Input 一致（无 include——git
 *  不可投影）；pageSize 上限放宽至 10000。 */
export type ListSessionIdsV2Input = Omit<ListSessionsV2Input, 'include'>;

export interface V2SessionIdsPage {
  items: V2SessionIdProjection[];
  hasMore: boolean;
  nextPageToken: string | null;
  total: number;
}

/** POST /api/v2/sessions:archive | :restore 的 per-item 结果。 */
export interface V2BatchSessionResult {
  id: string;
  ok: boolean;
  error?: { code: number; message: string };
}

export interface V2BatchSessionResponse {
  /** 按输入顺序。 */
  results: V2BatchSessionResult[];
  succeeded: number;
  failed: number;
}

/**
 * Live runtime state from GET /sessions/{id}/status — the source of truth for
 * the current model + context usage (Session.agent_config.model can be "").
 */
export interface AppSessionRuntimeStatus {
  /** Current model alias, or null if the daemon couldn't resolve it. */
  model: string | null;
  thinkingEffort: string;
  permission: string;
  planMode: boolean;
  swarmMode: boolean;
  contextTokens: number;
  maxContextTokens: number;
  contextUsage: number;
}

// ---------------------------------------------------------------------------
// Workspace — a real folder the client organizes sessions by.
// 1 Workspace : N Sessions. A session inherits the workspace's root as its cwd.
// ---------------------------------------------------------------------------

export interface AppWorkspace {
  /** Stable id. In fallback mode (derived from session cwds) this IS the root. */
  id: string;
  /** Absolute path to the project root. */
  root: string;
  /** Remote host the workspace lives on. Always undefined on this daemon —
      kept so the ported workspace UI keeps one shape across hosts. */
  hostId?: string;
  /** Display name — defaults to basename(root), may be renamed on the daemon. */
  name: string;
  /** How the workspace came to exist. This daemon registers explicitly, so new
      rows report 'managed'; sessions derived from a bare cwd report
      'implicit'. */
  kind: 'managed' | 'implicit';
  /** Extra directories attached with `POST /workspaces/{id}/add-dir`. The
      workspace row does not report them yet, so this is [] until it does. */
  additionalDirs: string[];
  /** ISO timestamp of when this workspace was last opened. */
  lastOpenedAt?: string;
  /** Number of sessions belonging to this workspace. */
  sessionCount: number;
}

/** One directory entry from the daemon folder browser (fs:browse). */
export interface FsBrowseEntry {
  name: string;
  path: string;
  isDir: boolean;
}

export interface FsBrowseResult {
  path: string;
  parent: string | null;
  entries: FsBrowseEntry[];
}

// ---------------------------------------------------------------------------
// Message
// ---------------------------------------------------------------------------

export type AppMessageRole = 'user' | 'assistant' | 'tool' | 'system';

export type AppMessageContent =
  | { type: 'text'; text: string }
  | {
      type: 'toolUse';
      toolCallId: string;
      toolName: string;
      input: unknown;
      outputLines?: string[];
      agentRefs?: readonly AgentRef[];
    }
  | { type: 'toolResult'; toolCallId: string; output: unknown; isError?: boolean }
  | { type: 'image'; source: ImageSource }
  | { type: 'video'; source: ImageSource }
  | { type: 'file'; fileId: string; name: string; mediaType: string; size: number }
  | {
      type: 'thinking';
      thinking: string;
      signature?: string;
      /** Renderer-measured timing (client-side only, never persisted): when this
          thinking part opened (ISO) and how long it streamed (ms). Absent on
          history-loaded or snapshot-restored parts. */
      startedAt?: string;
      durationMs?: number;
    }
  | { type: 'unknown'; raw: unknown };

export type ImageSource =
  | { kind: 'url'; url: string }
  | { kind: 'base64'; mediaType: string; data: string }
  | { kind: 'file'; fileId: string }
  // A daemon-referenced upload materialized into the session's own media
  // store: the bytes are fetched from the session-scoped media route (the
  // session id travels on the enclosing message/attachment), not the global
  // /files store. It can be submitted back to its owning session; the daemon
  // rejects the reference when the target session does not own it.
  | { kind: 'sessionMedia'; fileId: string };

/** Attachment parts a prompt or skill activation can carry — the text and
    media/file subset of AppMessageContent. Text parts let a caller attach
    inline text alongside the uploaded files (browser-reference submissions
    interleave both). */
export type AppSkillAttachment = Extract<
  AppMessageContent,
  { type: 'text' | 'image' | 'video' | 'file' }
>;

export interface AppMessage {
  id: string;
  sessionId: string;
  role: AppMessageRole;
  content: AppMessageContent[];
  createdAt: string;
  promptId?: string;
  /** Authoritative daemon id for a user message whose client-side optimistic
      id is intentionally kept as `id` to avoid remounting the visible turn. */
  userMessageId?: string;
  parentMessageId?: string;
  /** Client-side measured duration from turn.started to turn.ended (ms). */
  durationMs?: number;
  /** Live-settle stamp: the reducer sets it when the daemon's turn duration
      lands (turn.ended) — the true turn end even for a resync-seeded message
      whose createdAt is the resync time, not the turn start. History-loaded
      messages lack it. */
  endedAt?: string;
  metadata?: Record<string, unknown>;
}

/**
 * Metadata key of the client-side compaction marker message appended on
 * compactionCompleted. The transcript keeps all prior messages (TUI parity);
 * this marker renders as a "context compacted" divider. Snapshot-loaded
 * summary messages (origin kind 'compaction_summary') render the same way
 * but carry no token stats.
 */
export const COMPACTION_MARKER_METADATA_KEY = 'omnicodeWeb.compaction';

export interface CompactionMarkerMetadata {
  trigger: 'manual' | 'auto';
  tokensBefore?: number;
  tokensAfter?: number;
}

// ---------------------------------------------------------------------------
// Prompt
// ---------------------------------------------------------------------------

/**
 * Runtime thinking level. 'off' disables extended thinking; 'on' is the
 * enable signal for legacy boolean models (those without `support_efforts`);
 * any other string is a model-declared effort level (e.g. 'low'/'high'/'max').
 *
 * `support_efforts` is the single source of truth for which concrete levels a
 * model accepts; providers silently drop unknown efforts rather than erroring.
 * Collapses to `string` at runtime — this is a semantic marker, not a closed
 * enum. Mirrors kosong's `ThinkingEffort`.
 */
export type ThinkingLevel = 'off' | 'on' | (string & {});

export interface PromptSubmission {
  content: AppMessageContent[];
  metadata?: Record<string, unknown>;
  /** Optional non-main agent id, used by BTW side-channel prompts. */
  agentId?: string;
  /** The daemon requires these on every prompt (per-prompt, not session-level). */
  model?: string;
  /** Omit to leave the session profile's thinking untouched — the daemon then
   *  resolves the config/model default (same as an unset [thinking] in the TUI). */
  thinking?: ThinkingLevel;
  permissionMode?: 'manual' | 'auto' | 'yolo';
  planMode?: boolean;
  swarmMode?: boolean;
  goalObjective?: string;
  goalControl?: 'pause' | 'resume' | 'cancel';
}

export interface PromptSubmitResult {
  promptId: string;
  userMessageId: string;
  /** 'running' when the prompt started a turn immediately; 'queued' when
      another prompt is active and the daemon parked it (steerable). */
  status?: 'running' | 'queued';
}

// ---------------------------------------------------------------------------
// Approval
// ---------------------------------------------------------------------------

export type ApprovalDecision = 'approved' | 'rejected' | 'cancelled';

export interface ApprovalResponse {
  decision: ApprovalDecision;
  scope?: 'session';
  feedback?: string;
  selectedLabel?: string;
}

export interface AppApprovalRequest {
  approvalId: string;
  sessionId: string;
  turnId?: number;
  toolCallId: string;
  toolName: string;
  action: string;
  display: unknown; // ToolInputDisplay — Web renders what it knows, falls back to generic
  expiresAt: string;
  createdAt: string;
}

// ---------------------------------------------------------------------------
// Question
// ---------------------------------------------------------------------------

export interface QuestionOption {
  id: string;
  label: string;
  description?: string;
  recommended?: boolean;
}

export interface QuestionItem {
  id: string;
  question: string;
  header?: string;
  body?: string;
  options: QuestionOption[];
  multiSelect?: boolean;
  allowOther?: boolean;
  otherLabel?: string;
  otherDescription?: string;
}

export interface AppQuestionRequest {
  questionId: string;
  sessionId: string;
  turnId?: number;
  toolCallId?: string;
  questions: QuestionItem[];
  createdAt: string;
}

export type QuestionAnswer =
  | { kind: 'single'; optionId: string }
  | { kind: 'multi'; optionIds: string[] }
  | { kind: 'other'; text: string }
  | { kind: 'multiWithOther'; optionIds: string[]; otherText: string }
  | { kind: 'skipped' };

export interface QuestionResponse {
  answers: Record<string, QuestionAnswer>;
  method?: 'enter' | 'space' | 'number_key' | 'click';
  note?: string;
}

// ---------------------------------------------------------------------------
// Background Task
// ---------------------------------------------------------------------------

export type AppTaskStatus = 'running' | 'completed' | 'failed' | 'cancelled';
export type AppSubagentPhase = 'queued' | 'working' | 'suspended' | 'completed' | 'failed' | 'cancelled';

/** Daemon-side background task row (shell/subagent/other) as the session task
    feed reports it. AppTask is the display projection of this row. */
export interface SessionTask {
  readonly taskId: string;
  readonly kind: 'shell' | 'subagent' | 'other';
  readonly state: 'running' | 'completed' | 'failed' | 'timed_out' | 'killed' | 'lost';
  readonly phase?: 'working' | 'suspended';
  readonly detached: boolean;
  readonly description?: string;
  readonly agentId?: string;
  readonly parentToolCallId?: string;
  readonly swarmIndex?: number;
  readonly command?: string;
  readonly startedAt?: string;
  readonly endedAt?: string;
  readonly resultSummary?: string;
  readonly stateReason?: string;
  readonly model?: string;
  readonly thinkingEffort?: string;
}

export interface AppTask {
  id: string;
  /** Stable child-agent id for Transcript reads/subscriptions. Background-task
   *  REST rows omit this because their `id` belongs to the task store. */
  agentId?: string;
  sessionId: string;
  kind: 'subagent' | 'bash' | 'tool';
  description: string;
  status: AppTaskStatus;
  command?: string;
  createdAt: string;
  startedAt?: string;
  completedAt?: string;
  /** Set when completedAt was stamped by the client observing the terminal
      transition (old daemons omit it) — sort-only, never a duration input. */
  completedAtEstimated?: boolean;
  outputPreview?: string;
  outputBytes?: number;
  outputLines?: string[]; // accumulated by eventReducer from task.progress chunks
  /** The subagent's concatenated live output (assistant.delta), accumulated by
   *  the event reducer from `taskProgress` chunks of kind `text`. Grows in the
   *  right-side detail panel like a thinking block. */
  text?: string;
  subagentPhase?: AppSubagentPhase;
  subagentType?: string;
  /** Display-normalized model alias the subagent is bound to (from
   *  `subagent.spawned` or the restored snapshot roster / REST task row).
   *  Subagent tasks only. */
  model?: string;
  /** The subagent's effective thinking effort, same provenance as `model`. */
  thinkingEffort?: string;
  parentToolCallId?: string;
  suspendedReason?: string;
  swarmIndex?: number;
  /** True only for subagents detached into the background task store. Drives
   *  the dock: the dock lists background subagents, while foreground subagents
   *  render inline in the message flow as the `Agent` tool card. */
  runInBackground?: boolean;
  /** The id this same subagent has in the server's background-task store
   *  (REST `/tasks`), learned from the `task.started` registration event. The
   *  WS event stream keys the agent by agent id while REST keys it by task id;
   *  this links the two so the REST copy can be folded into this row and so
   *  cancel can target the id REST actually knows. */
  backgroundTaskId?: string;
}

// ---------------------------------------------------------------------------
// Goal
// ---------------------------------------------------------------------------

export type AppGoalStatus = 'active' | 'paused' | 'blocked' | 'complete';

export interface AppGoal {
  goalId: string;
  objective: string;
  completionCriterion?: string;
  status: AppGoalStatus;
  turnsUsed: number;
  tokensUsed: number;
  wallClockMs: number;
  terminalReason?: string;
  budget: {
    tokenBudget: number | null;
    remainingTokens: number | null;
    turnBudget: number | null;
    remainingTurns: number | null;
    wallClockBudgetMs: number | null;
    remainingWallClockMs: number | null;
    overBudget: boolean;
  };
}

// ---------------------------------------------------------------------------
// Plan history
// ---------------------------------------------------------------------------

export type SessionPlanReviewState = 'pending' | 'approved' | 'rejected' | 'cancelled';

export interface SessionPlanReview {
  state: SessionPlanReviewState;
  selectedOption?: string;
  feedback?: string;
}

export interface SessionPlanOption {
  label: string;
  description?: string;
}

/** Persisted ExitPlanMode payload and its eventual review outcome. */
export interface SessionPlan {
  agentId: string;
  toolCallId: string;
  turnId: string;
  source: 'interaction' | 'display' | 'output';
  plan: string;
  path?: string;
  options?: SessionPlanOption[];
  review?: SessionPlanReview;
}

export interface SessionPlanQuery {
  agentId: string;
  toolCallId?: string;
}

// ---------------------------------------------------------------------------
// Terminal
// ---------------------------------------------------------------------------

export type AppTerminalStatus = 'running' | 'exited';

export interface AppTerminal {
  id: string;
  sessionId: string;
  cwd: string;
  shell: string;
  cols: number;
  rows: number;
  status: AppTerminalStatus;
  createdAt: string;
  exitedAt?: string;
  exitCode?: number | null;
}

// ---------------------------------------------------------------------------
// File System
// ---------------------------------------------------------------------------

export type FsKind = 'file' | 'directory' | 'symlink';

export interface FsEntry {
  path: string;
  name: string;
  kind: FsKind;
  size?: number;
  modifiedAt: string;
  etag?: string;
  mime?: string;
  languageId?: string;
  isBinary?: boolean;
  isSymlinkTo?: string;
  gitStatus?: string;
  childCount?: number;
}

// ---------------------------------------------------------------------------
// Events (app-facing, camelCase)
// ---------------------------------------------------------------------------

export type AppEvent =
  | { type: 'sessionCreated'; session: AppSession }
  | { type: 'workspaceCreated'; workspace: AppWorkspace }
  | { type: 'workspaceUpdated'; workspace: AppWorkspace }
  | { type: 'workspaceDeleted'; workspaceId: string; root: string }
  | { type: 'sessionUpdated'; session: AppSession; changedFields: string[] }
  | { type: 'sessionDeleted'; sessionId: string }
  | { type: 'sessionArchived'; sessionId: string; workspaceId?: string }
  | {
      type: 'sessionWorkChanged';
      sessionId: string;
      busy: boolean;
      mainTurnActive?: boolean;
      pendingInteraction?: 'none' | 'approval' | 'question';
      lastTurnReason?: 'completed' | 'cancelled' | 'failed';
    }
  | { type: 'sessionMetaUpdated'; sessionId: string; title?: string; lastPrompt?: string }
  | { type: 'sessionUsageUpdated'; sessionId: string; usage: AppSessionUsage; model?: string; swarmMode?: boolean; planMode?: boolean; thinking?: string }
  | { type: 'historyCompacted'; sessionId: string; beforeSeq: number; reason: string; summaryMessageId?: string }
  | { type: 'compactionStarted'; sessionId: string; trigger: 'manual' | 'auto'; instruction?: string }
  | { type: 'compactionCompleted'; sessionId: string; tokensBefore?: number; tokensAfter?: number; summary?: string }
  | { type: 'compactionCancelled'; sessionId: string }
  | {
      type: 'messageCreated';
      message: AppMessage;
      /** Present for raw prompt.submitted frames so non-main prompts can be
          routed to their agent-scoped transcript before touching main state. */
      agentId?: string;
    }
  | { type: 'messageUpdated'; sessionId: string; messageId: string; content: AppMessageContent[]; status: 'pending' | 'completed' | 'error'; durationMs?: number }
  | { type: 'assistantDelta'; sessionId: string; messageId: string; contentIndex: number; delta: { text?: string; thinking?: string } }
  // Side-channel / non-main-agent streaming: carries text/thinking deltas for a
  // specific agent (e.g. a BTW side chat) without folding them into the parent
  // transcript. The web layer routes these to the side-chat panel.
  | { type: 'agentDelta'; sessionId: string; agentId: string; delta: { text?: string; thinking?: string } }
  | { type: 'agentTurnEnded'; sessionId: string; agentId: string; reason?: string }
  | { type: 'toolOutput'; sessionId: string; toolCallId: string; outputChunk: string; stream: 'stdout' | 'stderr';
      /** True when the chunk rewrites the previously emitted line in place
          (a `replace` tool-progress update, e.g. WaitFor's per-second status
          tick) instead of appending a new one. Absent/false = append. */
      replace?: boolean }
  | { type: 'approvalRequested'; sessionId: string; approval: AppApprovalRequest }
  | { type: 'approvalResolved'; sessionId: string; approvalId: string; decision: ApprovalDecision; resolvedAt: string; feedback?: string; selectedLabel?: string }
  | { type: 'approvalExpired'; sessionId: string; approvalId: string }
  | { type: 'questionRequested'; sessionId: string; question: AppQuestionRequest }
  | { type: 'questionAnswered'; sessionId: string; questionId: string; resolvedAt: string }
  | { type: 'questionDismissed'; sessionId: string; questionId: string; dismissedAt: string }
  | { type: 'taskCreated'; sessionId: string; task: AppTask }
  | {
      type: 'taskProgress';
      sessionId: string;
      taskId: string;
      outputChunk: string;
      stream: 'stdout' | 'stderr';
      /**
       * `line` (default) appends a new progress line (tool-call / tool-progress).
       * `text` concatenates onto the subagent's growing streamed output
       * (`AppTask.text`), shown live in the detail panel like a thinking block.
       */
      kind?: 'line' | 'text';
      /** True when a line-kind chunk rewrites the previously emitted progress
          line in place (a `replace` tool-progress update, e.g. a subagent's
          WaitFor tick) instead of appending a new one. Absent/false = append. */
      replace?: boolean;
    }
  | { type: 'taskCompleted'; sessionId: string; taskId: string; status: AppTaskStatus; outputPreview?: string; outputBytes?: number }
  // Prompt-level lifecycle (distinct from turn-level): a prompt that never
  // produced a turn — blocked by a pre-submit hook, or aborted while queued —
  // gets no turn.ended and no session status flip, so these are the web layer's
  // only signal to clear the per-session in-flight state. A normal turn's
  // prompt.completed is a no-op for state (the status_changed ahead of it
  // already finished the prompt).
  | { type: 'promptCompleted'; sessionId: string; promptId: string; reason: string }
  | { type: 'promptAborted'; sessionId: string; promptId: string }
  // The MAIN agent's turn boundary — the single source of truth for "the main
  // conversation has a turn in flight" (half of the working moon, and the
  // streaming reveal). Deliberately NOT derived from session status: a
  // background subagent or BTW side chat keeps the session busy but must not
  // light up the main conversation's moon. `reason` rides on deactivation.
  | {
      type: 'turnActiveChanged';
      sessionId: string;
      active: boolean;
      reason?: string;
      /** Present on deactivation: the prompt this turn served. Lets the
       *  reducer tell an active-turn abort (prompt.aborted for a prompt whose
       *  turn already ended — not a second recency moment) from a queued abort
       *  (no turn ever started — the recency moment turn.ended never gave). */
      promptId?: string;
    }
  | { type: 'goalUpdated'; sessionId: string; goal: AppGoal | null }
  /** The main turn's current step is backing off before a retry (provider
   *  429/5xx, connection, timeout). `retry` present = retrying phase entered;
   *  undefined = left (next attempt started / step completed / turn ended).
   *  Drives the working indicator's retry label. */
  | { type: 'turnRetry'; sessionId: string; retry?: AppTurnRetry }
  | { type: 'configChanged'; changedFields: string[]; config: AppConfig }
  | { type: 'pluginsChanged' }
  | { type: 'capabilityChanged'; capabilityId: string; install: AppCapabilityInstallProgress }
  | {
      type: 'modelCatalogChanged';
      changed: { providerId: string; providerName: string; added: number; removed: number }[];
      unchanged: string[];
      failed: { provider: string; reason: string }[];
    }
  | { type: 'unknown'; raw: unknown };

// ---------------------------------------------------------------------------
// WebSocket connection helpers
// ---------------------------------------------------------------------------

export interface SessionTranscriptPage extends AgentTranscriptSnapshot {
  agentId: string;
  agents: AgentDescriptor[];
  pendingInteractions: string[];
  seq?: number;
}

export interface SessionTranscriptQuery {
  agentId: string;
  beforeTurn?: string;
  afterTurn?: string;
  pageSize?: number;
}

/** Output retained by the daemon no longer covers the client's cursor.
 *  `oldestSeq` is the oldest frame still available; `currentSeq` is the
 *  terminal's latest sequence. Consumers should resync deliberately instead of
 *  assuming the replay was complete. */
export interface TerminalReplayGap {
  oldestSeq: number;
  currentSeq: number;
}

export interface OmnicodeEventHandlers {
  onEvent(event: AppEvent, meta: OmnicodeEventMeta): void;
  onResync(sessionId: string, currentSeq: number, epoch?: string): void;
  onError(code: number, msg: string, fatal: boolean): void;
  onConnectionChange(connected: boolean): void;
  /** Fires after reconnect replay is complete and client_hello is acknowledged. */
  onReplayComplete?(): void;
  onTerminalOutput?(sessionId: string, terminalId: string, data: string, seq: number): void;
  onTerminalExit?(sessionId: string, terminalId: string, exitCode: number | null): void;
  /** Fires when an attach ack reports evicted terminal output. */
  onTerminalReplayGap?(
    sessionId: string,
    terminalId: string,
    gap: TerminalReplayGap,
  ): void;
  onTranscriptReset?(
    sessionId: string,
    agentId: string,
    snapshot: AgentTranscriptSnapshot,
    seq?: number,
  ): void;
  onTranscriptOps?(
    sessionId: string,
    agentId: string,
    ops: readonly TranscriptOperation[],
    seq?: number,
  ): boolean;
}

/** Raw stream coordinates are present only for kap-server assistant/thinking
    deltas. They let the render queue merge chunks without guessing continuity. */
export interface OmnicodeEventMeta {
  sessionId: string;
  seq: number;
  stream?: {
    turnId: number;
    offset: number;
    kind: 'text' | 'thinking';
  };
}

export interface OmnicodeEventConnection {
  subscribe(sessionId: string, cursor?: { seq: number; epoch?: string }): void;
  unsubscribe(sessionId: string): void;
  /** Subscribe to a conversation-feed agent. The OmniCode daemon has no
   *  conversation-frame WS channel; the method exists so the ported renderer's
   *  conversation pool can request its feed, and is a no-op on this transport
   *  (transcript streams are the live source). */
  subscribeConversation(sessionId: string, agentId: string): void;
  /** Release one conversation-feed agent, or the whole session feed. */
  unsubscribeConversation(sessionId: string, agentIds?: string[]): void;
  /** Watch a task's live output stream. No-op here: the daemon exposes task
   *  output through REST reads, not a WS output channel. */
  watchTaskOutput(sessionId: string, agentId: string, taskId: string): void;
  unwatchTaskOutput(sessionId: string, agentId: string, taskId: string): void;
  /** Stop a task and report the daemon's result code.
   *  The daemon serves this over REST (POST /sessions/{id}/tasks/{taskId}:cancel). */
  stopTask(sessionId: string, agentId: string, taskId: string): Promise<TaskCommandResult>;
  /** Move a running task to the background (POST ...:detach). */
  backgroundTask(sessionId: string, agentId: string, taskId: string): Promise<TaskCommandResult>;
  /** Add one agent's Transcript stream to this session. Subscriptions are
   *  additive: switching away from an agent requires an explicit
   *  `unsubscribeTranscript` for it, or it keeps streaming (and re-subscribing
   *  on reconnect). */
  subscribeTranscript(sessionId: string, agentId: string, sinceSeq?: number): void;
  /** Remove selected agents, or the whole Transcript stream when omitted. */
  unsubscribeTranscript(sessionId: string, agentIds?: string[]): void;
  /**
   * Bind the real daemon prompt_id to the next turn for a session, so the
   * client-side projector stops synthesizing a random promptId on turn.started.
   * Call right after submitPrompt() returns.
   */
  bindNextPromptId(sessionId: string, promptId: string): void;
  abort(sessionId: string, promptId: string): void;
  terminalAttach(sessionId: string, terminalId: string, sinceSeq?: number): void;
  terminalInput(sessionId: string, terminalId: string, data: string): void;
  terminalResize(sessionId: string, terminalId: string, cols: number, rows: number): void;
  terminalDetach(sessionId: string, terminalId: string): void;
  terminalClose(sessionId: string, terminalId: string): void;
  /**
   * Mark an agent as a side-channel (e.g. BTW side chat). The client-side
   * projector will then emit its text/thinking deltas as agent-scoped events
   * instead of dropping them like background subagents, and main-only raw
   * subscriptions will keep that agent in the parent session's filter.
   */
  markSideChannelAgent(sessionId: string, agentId: string): void;
  /**
   * Report the underlying socket's health. Used to detect a silent-half-open
   * connection after the tab was frozen in the background: the browser still
   * reports OPEN (so no auto-reconnect) yet no frames have arrived for a while.
   */
  health(): { connected: boolean; open: boolean; stale: boolean };
  /**
   * Force a clean reconnect of the underlying socket. Used to recover from a
   * silent-half-open (background-tab freeze) where onclose never fires. The
   * reconnect handshake re-subscribes at the last durable cursor. No-op after
   * close().
   */
  reconnect(): void;
  close(): void;
}

// ---------------------------------------------------------------------------
// Model + Provider (app-facing, camelCase)
// PRESUMED — not in current daemon docs; isolated in adapter, swap when backend defines them.
// ---------------------------------------------------------------------------

export interface AppModel {
  /** Unique identifier for this model (the string passed to PATCH session agent_config.model) */
  id: string;
  /** Provider id this model belongs to */
  provider: string;
  /** Raw model name (e.g. "moonshot-v1-128k") */
  model: string;
  /** Optional human-readable display name */
  displayName?: string;
  /** Maximum context size in tokens */
  maxContextSize: number;
  /** Optional capability tags (e.g. ["vision", "thinking"]) */
  capabilities?: string[];
  /** Effort levels this model supports for extended thinking (e.g. ["low", "high", "max"]).
      Sourced from the model catalog (managed) or config [models.<id>.overrides]. */
  supportEfforts?: readonly string[];
  /** Catalog-declared default effort for extended thinking. */
  defaultEffort?: string;
}

export interface AppProvider {
  /** Provider id */
  id: string;
  /** Provider wire protocol (one of PROVIDER_TYPES: omnicode / openai /
      openai_responses / anthropic / google-genai / vertexai) */
  type: string;
  /** Optional custom base URL */
  baseUrl?: string;
  /** Optional default model alias */
  defaultModel?: string;
  /** Whether an API key is stored for this provider */
  hasApiKey: boolean;
  /** Provider connectivity status */
  status: 'connected' | 'error' | 'unconfigured';
  /** Model ids available from this provider */
  models?: string[];
}

/** Single-provider GET result: the only response that reveals the stored key. */
export interface AppProviderDetail extends AppProvider {
  /** Stored API key in plaintext (absent when none is set) */
  apiKey?: string;
}

export interface ProviderRefreshResult {
  changed: Array<{
    providerId: string;
    providerName: string;
    added: number;
    removed: number;
  }>;
  unchanged: string[];
  failed: Array<{ provider: string; reason: string }>;
}

/** One model entry of a manually added provider (POST /providers, design §4.1). */
export interface AddProviderModelInput {
  /** Model id; written as the `<id>/<model>` alias */
  model: string;
  /** Maximum context size in tokens */
  maxContextSize: number;
  /** Optional human-readable display name */
  displayName?: string;
  /** Optional capability tags (e.g. ["vision"]) */
  capabilities?: string[];
  /** Optional max output tokens */
  maxOutputSize?: number;
  /** Optional thinking efforts the model supports (e.g. ["low","high","max"]) */
  supportEfforts?: string[];
  /** Optional adaptive-thinking override (Anthropic wire; undefined = infer) */
  adaptiveThinking?: boolean;
}

/** Manual add-provider request (POST /providers, design §4.1).
 *  `id` and `models` are required by the server (400 otherwise); they are
 *  optional in the type only so the not-yet-synced apps/web copy, which still
 *  calls this with the legacy { type, apiKey? } shape, keeps type-checking. */
export interface AddProviderInput {
  /** Provider id: Unicode letters/digits plus "-", "_" and spaces (409 on conflict) */
  id?: string;
  /** Wire protocol: omnicode / openai / openai_responses / anthropic / google-genai / vertexai */
  type: string;
  /** Optional — providers that read credentials from the env may omit it */
  apiKey?: string;
  /** Optional; protocol default endpoint applies when omitted */
  baseUrl?: string;
  /** Optional; must be one of `models` when set */
  defaultModel?: string;
  /** At least one model */
  models?: AddProviderModelInput[];
}

/** Delete-provider outcome (DELETE /providers/{id} — always a bare 204; the
 *  global default pointers are never modified server-side). */
export interface DeleteProviderResult {
  deleted: string;
}

/** Update-provider request (PUT /providers/{id}) — replace semantics: the body
 *  is the provider's new config. `newId` renames the provider (providers key,
 *  model aliases and default pointers migrate server-side). `apiKey` is
 *  three-state: undefined = keep the stored key, '' = clear it, non-empty =
 *  set a new one. */
export interface UpdateProviderInput {
  /** Optional rename target; must pass the server id pattern and be free */
  newId?: string;
  /** Wire protocol: omnicode / openai / openai_responses / anthropic / google-genai / vertexai */
  type: string;
  /** Three-state: keep / clear / set (see above) */
  apiKey?: string;
  /** Optional; omitted unsets under replace semantics */
  baseUrl?: string;
  /** Optional; must be one of `models` when set */
  defaultModel?: string;
  /** At least one model */
  models: AddProviderModelInput[];
}

/** Update-provider outcome (PUT /providers/{id} 200 body). */
export interface UpdateProviderResult {
  provider: AppProvider;
}

/** One model in the browsable models.dev directory (design §4.3). */
export interface AppCatalogModel {
  id: string;
  name?: string;
  maxContextSize: number;
  capabilities?: string[];
  reasoning: boolean;
}

/** A browsable models.dev directory entry with server-resolved import eligibility. */
export interface AppCatalogProvider {
  /** Catalog entry id (the default local provider id on import) */
  id: string;
  name: string;
  /** Resolved wire protocol; null when the entry is rejected */
  wireType: string | null;
  /** Vendor API base URL carried by the catalog entry (null when absent) */
  baseUrl: string | null;
  /** True when the wire came from the OpenAI-compatible fallback */
  guessed: boolean;
  /** True when the import form must collect a base URL */
  needsBaseUrl: boolean;
  /** True when this server version cannot import the entry at all */
  rejected: boolean;
  rejectReason: string | null;
  /** Credential env var the vendor conventionally uses (hint only) */
  envKey: string | null;
  models: AppCatalogModel[];
}

/** Catalog-import request (POST /providers:import_catalog, design §4.4).
 *  Re-importing an existing id is a refresh; the global default pointers are
 *  never modified server-side. */
export interface ImportCatalogProviderInput {
  catalogId: string;
  apiKey?: string;
  baseUrl?: string;
  /** Optional local provider id override (defaults to the catalog id) */
  id?: string;
}

/** Catalog-import outcome (POST /providers:import_catalog 201 body). */
export interface ImportCatalogProviderResult {
  provider: AppProvider;
  modelsImported: number;
}

/** Custom-registry import request (POST /providers:import_registry, design
 *  §4.5): a models.dev-shaped api.json URL plus its optional Bearer key.
 *  Re-importing the same URL is a refresh — providers that disappeared
 *  upstream are removed; the global default pointers are never modified. */
export interface ImportCustomRegistryInput {
  url: string;
  apiKey?: string;
}

/** Custom-registry import outcome (201 body): one item per imported provider. */
export interface ImportCustomRegistryResult {
  providers: AppProvider[];
  modelsImported: number;
}

export interface AppConfigProvider {
  type: string;
  baseUrl?: string;
  defaultModel?: string;
  hasApiKey: boolean;
}

export interface AppConfig {
  providers: Record<string, AppConfigProvider>;
  defaultProvider?: string;
  defaultModel?: string;
  /** Secondary model recipe: the model subagents (Agent/AgentSwarm tools) bind
      by default when the server's `secondary-model` experimental flag is on.
      Read/write via GET/POST /config (`secondary_model` wire field). */
  secondaryModel?: { model?: string; defaultEffort?: string } | null;
  models?: Record<string, unknown>;
  thinking?: { enabled?: boolean; effort?: string };
  planMode?: boolean;
  yolo?: boolean;
  defaultPermissionMode?: string;
  defaultPlanMode?: boolean;
  /** Managed AI session titles: the daemon generates a title after the first
      turn unless this is false (config `auto_session_title`). */
  autoSessionTitle?: boolean;
  /** Desktop renderer parity: suppress the post-turn rating prompt. */
  disableFeedbackSurvey?: boolean;
  permission?: unknown;
  hooks?: unknown[];
  services?: unknown;
  mergeAllAvailableSkills?: boolean;
  extraSkillDirs?: string[];
  loopControl?: unknown;
  background?: unknown;
  experimental?: Record<string, boolean>;
  telemetry?: boolean;
  raw?: Record<string, unknown>;
}

/** A session-scoped skill the user can invoke from the slash menu. */
export interface AppSkill {
  name: string;
  description: string;
  /** Absolute path to the skill's SKILL.md — used by the mention pill's
   *  "open" affordance (sidebar preview). */
  path: string;
  /** Skill source (e.g. 'builtin' | 'project' | 'plugin') for grouping/labels. */
  source: string;
}

/** A skill, agent profile or MCP server as listed by the catalog-management APIs. */
export interface AppCatalogEntry {
  name: string;
  description: string;
  /** Origin label ('user' | 'project' | 'plugin' | 'builtin' | 'extra' | …). */
  source: string;
  /** Absolute path of the definition file (skills and agent profiles only). */
  path?: string;
  /** Optional when-to-use hint (agent profiles). */
  whenToUse?: string;
  /** Whether the entry lives in a user-editable location. */
  editable: boolean;
}

export interface AppCatalogCreateInput {
  name: string;
  description: string;
  /** Markdown body; a leading `---` frontmatter block is merged, not replaced. */
  content: string;
  whenToUse?: string;
}

/** Per-item outcome of a bulk import; conflicts are skipped, never overwritten. */
export interface AppCatalogImportSummary {
  imported: string[];
  skipped: string[];
  errors: string[];
}

/** An MCP server as listed by GET /mcp/servers (v2). Read-only entries carry
 *  redacted configs — env/header values never leave the daemon. */
export interface AppMcpServerEntry {
  name: string;
  config: Record<string, unknown>;
  /** 'global' (user file) | 'plugin' | 'caller' (project layer). */
  source: string;
  origin: string;
  mutable: boolean;
  plugin?: { id: string; name: string };
}

export interface AppCatalogDownload {
  blob: Blob;
  fileName: string;
}

// ---------------------------------------------------------------------------
// Capabilities — built-in product capabilities (omnicode-cu, omnicode-webbridge)
// GET  /capabilities               → { capabilities: WireCapabilityStatus[] }
// GET  /capabilities/{id}          → WireCapabilityStatus
// POST /capabilities/{id}:install  → WireCapabilityStatus (install running)
// ---------------------------------------------------------------------------

export type AppCapabilityId = 'omnicode-cu' | 'omnicode-webbridge';

export type AppCapabilityReadiness = 'not_installed' | 'partial' | 'ready' | 'unsupported';

export interface AppCapabilityStep {
  id: string;
  state: 'ok' | 'missing' | 'failed';
  detail?: string;
  /** Optional steps never block readiness (e.g. the browser extension soft gate). */
  optional?: boolean;
}

export interface AppCapabilityInstallProgress {
  running: boolean;
  step?: string;
  percent?: number;
  error?: string;
  /** Machine-key note from the last install (e.g. 'user-skill-migrated'). */
  note?: string;
  /** Set when the install paused because running processes must be stopped
   *  before it can continue; the caller retries with
   *  `installCapability(id, { stopRunningProcesses: true })`. */
  confirmationRequired?: 'stop-processes';
}

export interface AppCapabilityStatus {
  id: string;
  /** Wiring plugin providing this capability's agent layer (e.g. 'omnicode-webbridge'). */
  pluginId?: string;
  displayName: string;
  description: string;
  supported: boolean;
  state: AppCapabilityReadiness;
  version?: string;
  steps: AppCapabilityStep[];
  install: AppCapabilityInstallProgress;
}

// ---------------------------------------------------------------------------
// Plugins — installed plugins + marketplace catalog
// GET  /plugins                     → { plugins: WirePluginSummary[] }
// GET  /plugins/marketplace         → { entries: WireMarketplaceEntry[] }
// POST /plugins {source}            → WirePluginSummary
// POST /plugins/{id}:{enable|disable|remove}
// ---------------------------------------------------------------------------

export type AppPluginSource = 'local-path' | 'zip-url' | 'github';

export interface AppPluginSummary {
  id: string;
  displayName: string;
  /** Long-form copy. The daemon reports one description; the ported plugin
      panel reads the three kimi fields, so they alias it when present. */
  description?: string;
  shortDescription?: string;
  longDescription?: string;
  version?: string;
  enabled: boolean;
  state: 'ok' | 'error';
  skillCount: number;
  mcpServerCount: number;
  enabledMcpServerCount: number;
  hookCount: number;
  commandCount: number;
  hasErrors: boolean;
  source: AppPluginSource;
  originalSource?: string;
  /** Where the installed plugin came from (marketplace vs local path). */
  origin?: AppPluginOrigin;
  installedAt?: string;
  catalogId?: string;
}

export type AppPluginTier = 'official' | 'curated' | 'third-party';

export interface AppPluginMarketplaceEntry {
  id: string;
  tier: AppPluginTier;
  displayName: string;
  description?: string;
  shortDescription?: string;
  longDescription?: string;
  cliDescription?: string;
  homepage?: string;
  keywords?: string[];
  version?: string;
  sha256sum?: string;
  source: string;
  /** Set (default catalog only) when the entry is a capability's wiring
   *  plugin — install via the capability route, never as a plain plugin. */
  capabilityId?: string;
  installed?: { version?: string; enabled: boolean };
  updateAvailable?: boolean;
  iconUrl?: string;
  defaultLocale?: string;
  locale?: Record<string, unknown>;
  platforms?: string[];
  distribution?: {
    category?: string;
    region?: string;
    defaultInstall?: boolean;
    weight?: number;
    userLevel?: unknown;
  };
  billing?: string;
}

// ---------------------------------------------------------------------------
// OmnicodeWebApi — the app-facing interface
// ---------------------------------------------------------------------------

export interface AppSessionWarning {
  code: string;
  message: string;
  severity: 'info' | 'warning' | 'error';
}

/** Product surfaces a daemon may or may not host. Consumers hide the matching
 *  affordance; the direct API call still rejects with
 *  `UnsupportedCapabilityError` when the flag is false. */
export type UiCapability = 'sessionTakeover' | 'sessionRating' | 'remoteHosts';

export interface UiCapabilities {
  readonly sessionTakeover: boolean;
  readonly sessionRating: boolean;
  readonly remoteHosts: boolean;
}

export interface OmnicodeWebApi {
  getHealth(): Promise<{ status: 'ok'; uptimeSec: number }>;
  /** `homeDir` is the daemon user's home directory ('' when the server does
      not report it, e.g. an older v1 server). */
  getMeta(): Promise<{ serverVersion: string; serverId: string; startedAt: string; homeDir: string; capabilities: Record<string, boolean>; openInApps: string[]; dangerousBypassAuth: boolean; experimentalFlags: Record<string, boolean>; backend: 'v1' | 'v2'; webTitle: string }>;
  /** Capabilities of the ported UI surface, so renderers can hide actions the
   *  daemon cannot perform instead of showing a button that only fails. */
  uiCapabilities(): UiCapabilities;
  getRemoteControlStatus(): Promise<RemoteControlStatus>;
  setRemoteControlEnabled(enabled: boolean): Promise<RemoteControlStatus>;
  listRemoteControlDevices(): Promise<RcDeviceList>;
  renameRemoteControlDevice(deviceId: string, alias: string): Promise<void>;
  deactivateRemoteControlDevice(deviceId: string): Promise<void>;
  deleteRemoteControlDevice(deviceId: string): Promise<void>;
  listSessions(input?: PageRequest & { busy?: boolean; workspaceId?: string; includeArchive?: boolean; archivedOnly?: boolean; excludeEmpty?: boolean }): Promise<SessionsPage>;
  /** GET /api/v2/sessions — domain 分组的 session 列表查询（契约见 types.ts 的
      v2 注释块）。当前由 mock 实现（见 client.ts 的 V2_SESSIONS_SOURCE）。 */
  listSessionsV2(input?: ListSessionsV2Input): Promise<V2SessionsPage>;
  /** GET /api/v2/sessions?fields=id,archived — ids 投影（全选匹配的物化来源，
      pageSize 上限 10000）。 */
  listSessionIdsV2(input?: ListSessionIdsV2Input): Promise<V2SessionIdsPage>;
  /** GET /api/v2/sessions?view=by_workspace — 按工作区分组的会话列表（侧栏
      分组视图首屏）。 */
  listSessionGroupsV2(input?: ListSessionGroupsV2Input): Promise<V2SessionGroupsPage>;
  createSession(input: { title?: string; cwd?: string; model?: string; workspaceId?: string }): Promise<AppSession>;
  /** Fetch one session by id (deep links beyond the first listSessions page). */
  getSession(sessionId: string): Promise<AppSession>;
  updateSession(sessionId: string, input: { title?: string; cwd?: string; model?: string; permissionMode?: string; planMode?: boolean; swarmMode?: boolean; goalObjective?: string; goalControl?: 'pause' | 'resume' | 'cancel'; thinking?: string }): Promise<AppSession>;
  getSessionStatus(sessionId: string): Promise<AppSessionRuntimeStatus>;
  /** Current goal snapshot, or null when the session has no active goal. */
  getSessionGoal(sessionId: string): Promise<AppGoal | null>;
  /** Persisted ExitPlanMode payloads, including final review state. */
  getSessionPlans(sessionId: string, input: SessionPlanQuery): Promise<SessionPlan[]>;
  getSessionWarnings(sessionId: string): Promise<AppSessionWarning[]>;
  archiveSession(sessionId: string): Promise<{ archived: true }>;
  restoreSession(sessionId: string): Promise<AppSession>;
  /** POST /api/v2/sessions:archive — 批量归档（管理页）。per-item 结果，
   *  只有 body 校验失败才整请求抛错。 */
  archiveSessions(ids: string[]): Promise<V2BatchSessionResponse>;
  /** POST /api/v2/sessions:restore — 批量取消归档。 */
  restoreSessions(ids: string[]): Promise<V2BatchSessionResponse>;
  listMessages(sessionId: string, input?: PageRequest & { role?: AppMessageRole }): Promise<Page<AppMessage>>;
  getSessionTranscript(
    sessionId: string,
    input: SessionTranscriptQuery,
  ): Promise<SessionTranscriptPage>;
  /** Export the session archive, optionally including the bounded Web JSONL
   *  log. `options.desktop` asks the server to bundle the on-disk desktop app
   *  log (desktop hosts only; older servers are retried without the flag). */
  exportSession(
    sessionId: string,
    webLog?: string,
    options?: { desktop?: boolean },
  ): Promise<{ blob: Blob; fileName: string }>;
  submitPrompt(sessionId: string, input: PromptSubmission): Promise<PromptSubmitResult>;
  /** Steer daemon-queued prompts into the active turn (TUI ctrl+s). */
  steerPrompts(sessionId: string, promptIds: string[]): Promise<{ steered: boolean; promptIds: string[] }>;
  abortPrompt(sessionId: string, promptId: string): Promise<{ aborted: boolean; atSeq?: number }>;
  /** Cancel whatever is running in the session, including skill activations. */
  abortSession(sessionId: string): Promise<{ aborted: boolean }>;
  compactSession(sessionId: string, instruction?: string): Promise<void>;
  undoSession(sessionId: string, count?: number): Promise<void>;
  /** POST /sessions/{id}/title/generate — AI 生成标题（managed chat_title）。
      返回生成的标题；不可用（40923：未登录 managed / 无 prompt / 生成失败）、
      旧 server 无此路由（404）或网络错误时返回 null，调用方静默降级。
      标题落地以 sessionMetaUpdated 事件回流为准，返回值仅供即时使用。
      `force: true` 覆盖用户手动标题；`source` 选择喂给后端的对话摘录
      （`first_turn` 首轮问答 / `digest` 首尾混合，默认 user_prompts）。 */
  generateSessionTitle(
    sessionId: string,
    input?: { force?: boolean; source?: 'user_prompts' | 'first_turn' | 'digest' },
  ): Promise<string | null>;
  forkSession(sessionId: string, input?: { title?: string }): Promise<AppSession>;
  /** Create a child session under a parent — POST /sessions/{id}/children. */
  createChildSession(sessionId: string, input?: { title?: string }): Promise<AppSession>;
  /** List a session's child sessions — GET /sessions/{id}/children. */
  listChildSessions(sessionId: string): Promise<AppSession[]>;
  /** Start a BTW side-channel agent under the session — POST /sessions/{id}:btw. */
  startBtw(sessionId: string): Promise<{ agentId: string }>;
  respondApproval(sessionId: string, approvalId: string, response: ApprovalResponse): Promise<{ resolved: true; resolvedAt: string }>;
  respondQuestion(sessionId: string, questionId: string, response: QuestionResponse): Promise<{ resolved: true; resolvedAt: string }>;
  dismissQuestion(sessionId: string, questionId: string): Promise<{ dismissed: true; dismissedAt: string }>;
  listSkills(sessionId: string): Promise<AppSkill[]>;
  /** List skills for a workspace (no session required) — GET /workspaces/{id}/skills. */
  listSkillsForWorkspace(workspaceId: string): Promise<AppSkill[]>;
  activateSkill(sessionId: string, skillName: string, args?: string, attachments?: AppSkillAttachment[]): Promise<{ activated: true; skillName: string }>;
  /** Manage the skill catalog — GET/POST /skills (v2); `cwd` adds project entries. */
  listCatalogSkills(cwd?: string): Promise<AppCatalogEntry[]>;
  createCatalogSkill(input: AppCatalogCreateInput): Promise<AppCatalogEntry>;
  importCatalogSkills(file: Blob | File): Promise<AppCatalogImportSummary>;
  exportCatalogSkills(): Promise<AppCatalogDownload>;
  /** Manage agent (subagent) profiles — GET/POST /agents (v2). */
  listCatalogAgents(cwd?: string): Promise<AppCatalogEntry[]>;
  createCatalogAgent(input: AppCatalogCreateInput): Promise<AppCatalogEntry>;
  importCatalogAgents(file: Blob | File): Promise<AppCatalogImportSummary>;
  exportCatalogAgents(): Promise<AppCatalogDownload>;
  /** List/add user-level MCP servers — GET/POST /mcp/servers (v2). */
  listMcpServers(cwd?: string): Promise<AppMcpServerEntry[]>;
  addMcpServer(config: Record<string, unknown> & { name: string }, cwd?: string): Promise<AppMcpServerEntry[]>;
  /** Bulk MCP server import/export — POST /mcp/servers:import, GET /mcp/servers:export (v2). */
  importMcpServers(input: { mcpServers: Record<string, Record<string, unknown>>; cwd?: string }): Promise<AppCatalogImportSummary>;
  exportMcpServers(cwd?: string): Promise<AppCatalogDownload>;
  listCapabilities(): Promise<AppCapabilityStatus[]>;
  getCapability(capabilityId: string): Promise<AppCapabilityStatus>;
  /** Start an idempotent install; poll getCapability for progress.
   *  `stopRunningProcesses` answers the `confirmationRequired:
   *  'stop-processes'` pause. */
  installCapability(
    capabilityId: string,
    options?: AppCapabilityInstallOptions,
  ): Promise<AppCapabilityStatus>;
  listPlugins(): Promise<AppPluginSummary[]>;
  listPluginMarketplace(): Promise<AppPluginMarketplaceEntry[]>;
  /** Install a plugin from a source URL/path, or from a marketplace catalog
   *  entry (the entry's `source` is resolved against the catalog). */
  installPlugin(
    input: string | { marketplaceId: string; expectedVersion?: string; expectedSha256?: string },
  ): Promise<AppPluginSummary>;
  setPluginEnabled(pluginId: string, enabled: boolean): Promise<{ ok: true }>;
  removePlugin(pluginId: string): Promise<{ ok: true }>;
  listTasks(sessionId: string, status?: AppTaskStatus): Promise<AppTask[]>;
  getTask(sessionId: string, taskId: string, input?: { withOutput?: boolean; outputBytes?: number }): Promise<AppTask>;
  cancelTask(sessionId: string, taskId: string): Promise<{ cancelled: true }>;
  listTerminals(sessionId: string): Promise<AppTerminal[]>;
  createTerminal(sessionId: string, input?: { cwd?: string; shell?: string; cols?: number; rows?: number }): Promise<AppTerminal>;
  getTerminal(sessionId: string, terminalId: string): Promise<AppTerminal>;
  closeTerminal(sessionId: string, terminalId: string): Promise<{ closed: true }>;
  listDirectory(sessionId: string, input: { path?: string; depth?: number; includeGitStatus?: boolean }): Promise<{ items: FsEntry[]; childrenByPath?: Record<string, FsEntry[]>; truncated: boolean }>;
  readFile(sessionId: string, input: { path: string; offset?: number; length?: number }): Promise<{ path: string; content: string; encoding: 'utf-8' | 'base64'; size: number; truncated: boolean; etag: string; mime: string; languageId?: string; lineCount?: number; isBinary: boolean }>;
  /** Search files in a workspace (no session required) — POST /workspace/fs:search. `workspace` accepts a registered workspace id or an absolute root. */
  searchFiles(workspace: string, input: { query: string; limit?: number }): Promise<{ items: Array<{ path: string; name: string; kind: FsKind; score: number; matchPositions: number[] }>; truncated: boolean }>;
  /** Completion candidates in a workspace (no session required) — POST /workspace/fs:suggest. Same wire shape as searchFiles, but path-aware matching (`src/comp` matches path segments), tiered ranking, and rg-accelerated. Added in later daemon versions — callers should tolerate a 404. */
  suggestFiles(workspace: string, input: { query: string; limit?: number }): Promise<{ items: Array<{ path: string; name: string; kind: FsKind; score: number; matchPositions: number[] }>; truncated: boolean }>;
  /** Completion candidates across absolute roots without a session or a
   *  registered workspace — POST /fs:suggest. The first root is primary: its
   *  candidates come back relative, additional roots' candidates absolute. */
  suggestFilesAtRoots(
    roots: readonly string[],
    input: { query: string; limit?: number; showHidden?: boolean },
    opts?: { signal?: AbortSignal },
  ): Promise<{ items: Array<{ path: string; name: string; kind: FsKind; score: number; matchPositions: number[] }>; truncated: boolean }>;
  grepFiles(sessionId: string, input: { pattern: string; regex?: boolean; caseSensitive?: boolean }): Promise<{ files: Array<{ path: string; matches: Array<{ line: number; col: number; text: string; before: string[]; after: string[] }> }>; filesScanned: number; truncated: boolean; elapsedMs: number }>;
  getGitStatus(sessionId: string, paths?: string[]): Promise<{ branch: string; ahead: number; behind: number; entries: Record<string, string>; additions: number; deletions: number; pullRequest: { number: number; state: string; url: string } | null }>;
  getFileDiff(sessionId: string, path: string): Promise<{ path: string; diff: string; truncated: boolean }>;
  getFileDownloadUrl(sessionId: string, path: string): string;
  openFile(sessionId: string, input: { path: string; line?: number }): Promise<{ opened: true }>;
  revealFile(sessionId: string, input: { path: string }): Promise<{ revealed: true }>;
  /** Open the session working directory (or a session-relative path) in an external application. */
  openInApp(sessionId: string, appId: string, path: string, line?: number): Promise<void>;
  connectEvents(handlers: OmnicodeEventHandlers): OmnicodeEventConnection;
  /** A transcript-only companion connection (distinct `-transcript` client
   *  id): its per-agent transcript grades never suppress session_event frames
   *  on the legacy connection. Used by the main-flow migration's shadow
   *  channel. */
  connectTranscriptChannel(handlers: {
    onTranscriptReset?: (
      sessionId: string,
      agentId: string,
      snapshot: import('../transcript').AgentTranscriptSnapshot,
      seq?: number,
    ) => void;
    onTranscriptOps?: (
      sessionId: string,
      agentId: string,
      ops: readonly import('../transcript').TranscriptOperation[],
      seq?: number,
    ) => boolean;
    onConnectionState?: (connected: boolean) => void;
    onError?: (code: number, msg: string, fatal: boolean) => void;
  }): OmnicodeEventConnection;

  // Workspaces + daemon folder browser. /workspaces now ships and includes
  // derived workspaces (cwds with sessions that were never explicitly registered).
  listWorkspaces(): Promise<AppWorkspace[]>;
  /** Register a workspace by root. `idempotencyKey` makes a retried create
   *  safe: the daemon is idempotent on root, so a second call returns the same
   *  workspace rather than creating a duplicate. */
  addWorkspace(input: {
    root: string;
    name?: string;
    additionalDirs?: string[];
    idempotencyKey: string;
    hostId?: string;
  }): Promise<AppWorkspace>;
  /** Patch a workspace. Both fields are optional: a rename sends `name`, a
   *  multi-root edit sends `additionalDirs`. */
  updateWorkspace(
    id: string,
    input: { name?: string; additionalDirs?: string[] },
  ): Promise<AppWorkspace>;
  /** Additional roots the workspace's project config declares for `root`
   *  (`.omnicode/config.toml` [workspace] additional_dirs). */
  getWorkspaceProjectConfigDirs(root: string): Promise<string[]>;
  deleteWorkspace(id: string): Promise<void>;
  browseFs(path?: string): Promise<FsBrowseResult>;
  getFsHome(): Promise<{ home: string; recentRoots: string[] }>;
  /** Create a directory by absolute path — POST /fs:mkdir. */
  mkdirFs(path: string): Promise<{ path: string }>;
  /** Read a workspace/host file's bytes by absolute path with auth (the Blob
   *  counterpart of readHostFileContent, for previews that decode media). */
  readWorkspaceFileBlob(path: string): Promise<Blob>;

  // Models + providers — list/refresh are REAL endpoints; add/update/delete
  // follow design §4.1/§4.2 (POST /providers, PUT/DELETE /providers/{id}).
  listModels(): Promise<AppModel[]>;
  listProviders(): Promise<AppProvider[]>;
  /** REAL endpoint: GET /v1/providers/{id} — the only response carrying the
      plaintext api_key (the list stays redacted). */
  getProvider(id: string): Promise<AppProviderDetail>;
  addProvider(input: AddProviderInput): Promise<AppProvider>;
  updateProvider(id: string, input: UpdateProviderInput): Promise<UpdateProviderResult>;
  deleteProvider(id: string): Promise<DeleteProviderResult>;
  refreshProvider(id: string): Promise<ProviderRefreshResult>;
  refreshAllProviders(): Promise<ProviderRefreshResult>;
  refreshOAuthProviderModels(): Promise<ProviderRefreshResult>;
  // models.dev directory (design §4.3/§4.4) — server-proxied browse + import.
  listCatalogProviders(): Promise<AppCatalogProvider[]>;
  getCatalogProvider(catalogId: string): Promise<AppCatalogProvider>;
  importCatalogProvider(input: ImportCatalogProviderInput): Promise<ImportCatalogProviderResult>;
  // Custom registry (design §4.5) — models.dev-shaped api.json import.
  importCustomRegistry(input: ImportCustomRegistryInput): Promise<ImportCustomRegistryResult>;

  // File upload / download
  uploadFile(input: { file: Blob; name?: string }): Promise<{ id: string; name: string; mediaType: string; size: number }>;
  getFileUrl(fileId: string): string;
  /** Fetch a file's bytes with auth — feed the resulting Blob to a blob URL for <video>/<img> src. */
  getFileBlob(fileId: string): Promise<Blob>;
  /** Session-owned canonical media copy (a `session_media` projection source). */
  getSessionMediaUrl(sessionId: string, fileId: string): string;
  /** Same auth rule as getFileBlob — a bare URL 401s when fed to <video>/<img> src. */
  getSessionMediaBlob(sessionId: string, fileId: string): Promise<Blob>;

  /** Read any host file by ABSOLUTE path via the daemon's global fs:content.
   *  No workspace prefix gate (unlike session fs:read); a missing file surfaces
   *  the daemon's real not-found. Text decodes utf-8, binary returns base64.
   *  Throws FileTooLargeError when the file exceeds the client-side read cap. */
  readHostFileContent(path: string): Promise<{ path: string; content: string; encoding: 'utf-8' | 'base64'; mime: string; isBinary: boolean; size: number }>;

  // Config — REAL endpoints
  getConfig(): Promise<AppConfig>;
  setConfig(patch: Partial<AppConfig>): Promise<AppConfig>;

  // Auth — REAL endpoints
  getAuth(): Promise<{
    /** `models_ready`: a provider and a default model resolve. Aliased as
        `ready` for the pre-existing consumers. */
    ready: boolean;
    modelsReady: boolean;
    providersCount: number;
    defaultModel: string | null;
    managedProvider: { status: string } | null;
  }>;
  /** `region` pins the OAuth host region for this flow; omitted = the server
      falls back to its own config/env resolution. */
  startOAuthLogin(region?: OAuthRegion): Promise<OAuthLoginStartResult>;
  pollOAuthLogin(): Promise<{
    flowId: string;
    status: 'pending' | 'authenticated' | 'expired' | 'cancelled';
    resolvedAt?: string;
  } | null>;
  cancelOAuthLogin(): Promise<{ cancelled: boolean; status: string }>;
  logout(): Promise<{ loggedOut: boolean }>;
  getUsage(): Promise<ManagedUsageResult>;
  getUserInfo(): Promise<ManagedUserInfoResult>;
  /** Server-resolved region (GET /oauth/region). `null` when the endpoint is
      absent (older daemon), unreachable, or returns an unexpected payload —
      callers degrade to their own default. */
  getOAuthRegion(): Promise<OAuthRegion | null>;

  // -------------------------------------------------------------------------
  // Ported UI surface (kimi renderer compatibility layer).
  //
  // These members exist because the ported stores/composables are written
  // against kimi's daemon client. Supported ones map onto real daemon routes;
  // the rest degrade explicitly instead of silently doing nothing — see each
  // member's daemon note in daemon/client.ts.
  // -------------------------------------------------------------------------

  /** Workspace-grouped session list (GET /api/v2/sessions?view=by_workspace). */
  listSessionGroups(input?: ListSessionGroupsInput, options?: ReadRequestOptions): Promise<SessionGroupsPage>;
  /** Turn-level file history: the files a turn changed, or 'unrecorded'. */
  getTurnFileChanges(
    sessionId: string,
    turnNumber: number,
    options?: ReadRequestOptions,
  ): Promise<TurnFileHistoryChange[] | 'unrecorded'>;
  /** A file's content at a turn's file-history checkpoint (null when absent). */
  getTurnFileContent(
    sessionId: string,
    turnNumber: number,
    path: string,
    phase?: 'start' | 'end',
  ): Promise<TurnFileHistoryContent | null>;
  /** Re-read one session row from the daemon. */
  reloadSession(sessionId: string): Promise<AppSession>;
  /** Archive a session (the daemon has no hard delete). */
  deleteSession(sessionId: string): Promise<{ deleted: true }>;
  /** Abort whatever runs in the session. */
  cancelSession(sessionId: string, options?: { agentId?: string; includeBackground?: boolean }): Promise<{ cancelled: boolean }>;
  /** Submit a prompt that steers the active turn. */
  steerPrompt(sessionId: string, input: PromptSubmission): Promise<PromptSubmitResult>;
  /** Continue the last turn (no daemon route — rejects explicitly). */
  continueSession(sessionId: string): Promise<{ continued: true }>;
  /** No cross-client lock exists on this daemon: rejects with
   *  `UnsupportedCapabilityError` (`sessionTakeover`). */
  takeoverSessionLock(sessionId: string): Promise<void>;
  /** Child-agent turns (no daemon route — rejects explicitly). */
  getAgentTurns(
    sessionId: string,
    agentId: string,
    input?: AgentTurnsQuery,
    options?: ReadRequestOptions,
  ): Promise<ConversationTurnsPage>;
  /** Context-breakdown card summary. This daemon has no context-summary route:
   *  rejects explicitly with a no-route error the UI reports as a degraded
   *  card. */
  getSessionContextItems(sessionId: string, query?: { agentId?: string; role?: string; roles?: readonly string[]; offset?: number; limit?: number }, options?: ReadRequestOptions): Promise<SessionContextItemsResponse>;
  getSessionContextItem(sessionId: string, itemId: string, agentId?: string): Promise<SessionContextItemDetail>;
  getSessionContextSummary(
    sessionId: string,
    agentId?: string,
    options?: ReadRequestOptions,
  ): Promise<SessionContextSummary>;
  /** Git status for several roots, one fs:git_status call per root. */
  getGitStatusBatch(sessionId: string, input: { roots: string[]; includePullRequest?: boolean }, options?: ReadRequestOptions): Promise<GitStatusBatchResult>;
  /** Pull-request state per root (no daemon route — returns nulls). */
  getPullRequestBatch(sessionId: string, input: { roots: string[] }, options?: ReadRequestOptions): Promise<PullRequestBatchResult>;

  getWorkspaceTrust(workspaceId: string, options?: ReadRequestOptions): Promise<{ trusted: boolean }>;
  trustWorkspace(workspaceId: string): Promise<{ trusted: boolean }>;
  /** Register an extra directory under a workspace. */
  setWorkspacePrimary(id: string, path: string): Promise<AppWorkspace>;

  getMcpAuthStatuses(options?: { cwd?: string }): Promise<AppMcpAuthStatus[]>;
  beginMcpAuth(locator: AppMcpServerLocator, options?: { cwd?: string }): Promise<AppMcpAuthBeginResult>;
  completeMcpAuth(input: { flowId: string; timeoutMs?: number; signal?: AbortSignal }): Promise<null>;
  cancelMcpAuth(flowId: string): Promise<null>;
  resetMcpAuth(locator: AppMcpServerLocator, options?: { cwd?: string }): Promise<null>;

  getPluginInfo(pluginId: string, locale?: string): Promise<AppPluginCapabilities>;
  previewPlugin(input: { marketplaceId: string; expectedVersion?: string; expectedSha256?: string; locale?: string }): Promise<AppPluginCapabilities>;

  /** Named client config blob (no daemon route — resolves null). */
  getClientConfig(name: string, options?: ReadRequestOptions): Promise<unknown>;

  /** Turn ratings are a kimi-managed feature this daemon does not host
   *  (`sessionRating` capability is false). */
  evaluateSessionRating(sessionId: string, turnId: string): Promise<AppSessionRatingOffer | null>;
  /** Rejects with `UnsupportedCapabilityError` (`sessionRating`). */
  reportSessionRating(sessionId: string, report: AppSessionRatingReport): Promise<void>;

  /** SSH hosts are not part of this daemon (`remoteHosts` is false); the read
   *  lists return empty and every mutating/connection call rejects with
   *  `UnsupportedCapabilityError`. */
  listHosts(): Promise<AppHost[]>;
  listHostSshConfig(): Promise<AppSshConfigHosts>;
  connectHost(hostId: string): Promise<AppHostTestResult>;
  testHost(input: { host: string; identityFile?: string; remoteBin?: string }): Promise<AppHostTestResult>;
  putHost(input: { id?: string; host: string; name?: string; identityFile?: string; remoteBin?: string; enabled?: boolean }): Promise<AppHost>;
  deleteHost(hostId: string): Promise<void>;
  copyProvidersToHost(hostId: string): Promise<AppProviderCopyResult>;
}

/** Server-side account region, resolved by the daemon (env override →
    persisted login host → install-channel marker → default 'mainland-cn'). */
export type OAuthRegion = 'mainland-cn' | 'global';

/** Result of `startOAuthLogin()`, mirroring the wire discriminated union. */
export type OAuthLoginStartResult =
  | {
      flowId: string;
      provider: string;
      status: 'pending';
      verificationUri: string;
      verificationUriComplete: string;
      userCode: string;
      expiresIn: number;
      interval: number;
      expiresAt: string;
    }
  | {
      flowId: string;
      provider: string;
      status: 'authenticated';
    };

// ---------------------------------------------------------------------------
// Managed-account plan usage (GET /api/v1/oauth/usage)
// ---------------------------------------------------------------------------

export interface UsageWindow {
  duration: number;
  unit: 'minute' | 'hour' | 'day' | 'week';
}

export interface UsageRow {
  /** Server-supplied custom name, passed through verbatim. */
  name?: string;
  window?: UsageWindow;
  used: number;
  limit: number;
  /** Absolute ISO timestamp of the next reset. */
  resetAt?: string;
}

export interface BoosterWallet {
  balanceCents: number;
  totalCents: number;
  monthlyChargeLimitEnabled: boolean;
  monthlyChargeLimitCents: number;
  monthlyUsedCents: number;
  currency: string;
}

/** Discriminated by `kind` so the settings UI can render inline states
    (not signed in / endpoint unavailable / fetch failed) without a throw. */
export type ManagedUsageResult =
  | { kind: 'ok'; summary: UsageRow | null; limits: UsageRow[]; extraUsage: BoosterWallet | null }
  | { kind: 'error'; message: string; status?: number };

// ---------------------------------------------------------------------------
// Managed-account profile (GET /api/v1/oauth/userinfo)
// ---------------------------------------------------------------------------

export interface ManagedUserInfo {
  userId: string;
  nickname: string;
  status: string;
  region: string;
  userLevel: number;
  userLevelName: string;
  goodsVersion?: number;
  domain: number;
  domainName: string;
  globalId?: string;
  bio?: string;
  avatar?: string;
  username?: string;
  email?: string;
  phone?: { countryCode: string; number: string };
  createdTime?: string;
  lastLoginTime?: string;
}

/** Same `kind` discrimination as ManagedUsageResult — an older daemon without
    the endpoint surfaces as the `error` shape, not a throw. */
export type ManagedUserInfoResult =
  | { kind: 'ok'; userInfo: ManagedUserInfo }
  | { kind: 'error'; message: string; status?: number };

// ---------------------------------------------------------------------------
// Ported kimi UI contracts (additive; the adapted OmnicodeWebApi above is the
// live surface). Types the ported stores/composables reference but this client
// does not implement yet live here so their shapes stay documented.
// ---------------------------------------------------------------------------

export type SessionActivity = 'idle' | 'turn' | 'background';

export type SessionsSort = 'updated_at_desc' | 'updated_at_asc' | 'created_at_desc';

export interface GitStatusEntry {
  branch: string;
  ahead: number;
  behind: number;
  entries: Record<string, string>;
  additions: number;
  deletions: number;
  pullRequest: { number: number; state: string; url: string } | null;
}

export interface GitStatusQuery {
  root?: string;
  paths?: string[];
  includePullRequest?: boolean;
}

export interface GitBatchError {
  code: number;
  msg: string;
}

export interface GitStatusBatchResult {
  results: Record<string, GitStatusEntry>;
  errors: Record<string, GitBatchError>;
}

export interface PullRequestBatchResult {
  results: Record<string, GitStatusEntry['pullRequest']>;
  errors: Record<string, GitBatchError>;
}

export interface ListSessionsInput extends PageRequest {
  workspaceId?: string;
  workspaceIds?: string[];
  busy?: boolean;
  activities?: SessionActivity[];
  updatedAfter?: string;
  updatedBefore?: string;
  archived?: boolean | 'all';
  hasPrompt?: boolean;
  query?: string;
  localOnly?: boolean;
  sort?: SessionsSort;
  include?: 'git';
  pageToken?: string;
  page?: number;
}

export interface SessionsPage extends Page<AppSession> {
  nextPageToken: string | null;
  total: number;
  unavailableHosts?: string[];
}

export interface SessionGroup {
  workspaceId: string;
  sessions: AppSession[];
  total: number;
}

export interface SessionGroupsPage {
  groups: SessionGroup[];
  hasMore: boolean;
  nextPageToken: string | null;
  total: number;
  unavailableHosts?: string[];
}

export interface ListSessionGroupsInput {
  groupPageSize?: number;
  hasPrompt?: boolean;
  workspaceIds?: string[];
  busy?: boolean;
  activities?: SessionActivity[];
  archived?: boolean | 'all';
  sort?: SessionsSort;
  include?: 'git';
  pageSize?: number;
  pageToken?: string;
  page?: number;
}

export interface SessionIdProjection {
  id: string;
  archived: boolean;
  host_id?: string;
}

export interface ListSessionIdsInput {
  workspaceIds?: string[];
  busy?: boolean;
  activities?: SessionActivity[];
  updatedAfter?: string;
  updatedBefore?: string;
  archived?: boolean | 'all';
  hasPrompt?: boolean;
  sort?: SessionsSort;
  pageSize?: number;
  pageToken?: string;
  page?: number;
}

export interface SessionIdsPage {
  items: SessionIdProjection[];
  hasMore: boolean;
  nextPageToken: string | null;
  total: number;
  unavailableHosts?: string[];
}

export interface BatchSessionResult {
  id: string;
  ok: boolean;
  error?: { code: number; message: string };
}

export interface BatchSessionResponse {
  results: BatchSessionResult[];
  succeeded: number;
  failed: number;
}

export interface AppSkillActivationOptions {
  metadata?: Record<string, unknown>;
  skillPath?: string;
  promptId?: string;
}

export type InteractionOutcome = ApprovalDecision | 'answered' | 'dismissed';

export interface InteractionRespondResult {
  outcome: InteractionOutcome;
  endedAt: string;
}

export type AppSessionRatingSurvey = 'session' | 'long_context';

export type AppSessionRatingResponse = 'bad' | 'fine' | 'good';

export interface AppSessionRatingOffer {
  appearanceId: string;
  survey: AppSessionRatingSurvey;
}

export type AppSessionRatingView =
  | { phase: 'closed' }
  | (AppSessionRatingOffer & { phase: 'open' })
  | (AppSessionRatingOffer & { phase: 'pending' | 'thanks'; response: AppSessionRatingResponse });

export type AppSessionRatingReport =
  | { op: 'shown' | 'abandon'; appearanceId: string }
  | { op: 'respond'; appearanceId: string; response: AppSessionRatingResponse | 'dismissed' };

export interface AppAgentState {
  status: 'idle' | 'running' | 'ended';
  compacting: boolean;
  model?: string;
  thinking?: string;
  permissionMode?: 'manual' | 'yolo' | 'auto';
  planMode: boolean;
  swarmMode: boolean;
  towerMode: boolean;
}

export interface AppAgentUsage {
  contextTokens: number;
  contextLimit?: number;
}

export interface AppTodoItem {
  title: string;
  status: 'pending' | 'in_progress' | 'done';
}

export const GOAL_OBJECTIVE_MAX_LENGTH = 4000;

export interface TurnFileHistoryChange {
  path: string;
  status: 'added' | 'modified' | 'deleted';
  additions: number;
  deletions: number;
  binary?: boolean;
  oversize?: boolean;
}

export interface TurnFileHistoryContent {
  version: number;
  content?: string;
  binary?: boolean;
}

export interface AgentTurnsQuery {
  beforeOrdinal?: number;
  pageSize?: number;
}

export interface TaskCommandResult {
  code: number;
  msg?: string;
}

export interface AppProviderCopyResult {
  providers: string[];
}

export interface AppCapabilityInstallOptions {
  stopRunningProcesses?: boolean;
}

export type AppPluginOrigin = 'marketplace' | 'custom' | 'unknown';

export interface AppPluginSkillInfo {
  name: string;
  displayName?: string;
  description?: string;
}

export interface AppPluginMcpServerInfo {
  name: string;
  displayName?: string;
  description?: string;
  iconUrl?: string;
  runtimeName: string;
  enabled: boolean;
  transport: 'stdio' | 'http' | 'sse';
  command?: string;
  args?: string[];
  cwd?: string;
  url?: string;
  envKeys?: string[];
  headerKeys?: string[];
}

export interface AppPluginCapabilities {
  skills: AppPluginSkillInfo[];
  mcpServers: AppPluginMcpServerInfo[];
}

export type AppMcpAuthState =
  | 'not-applicable'
  | 'bearer-token'
  | 'oauth-required'
  | 'oauth-authorized'
  | 'oauth-expired'
  | 'unavailable';

export interface AppMcpAuthStatus {
  name: string;
  authStatus: AppMcpAuthState;
}

export type AppMcpServerLocator =
  | { source: 'global'; name: string }
  | { source: 'plugin'; pluginId: string; serverName: string };

export type AppMcpAuthBeginResult =
  | { status: 'authorization-required'; flowId: string; authorizationUrl: string }
  | { status: 'already-authorized' };

export interface MediaBlobOptions {
  prefixBytes?: number;
  signal?: AbortSignal;
}

export interface ReadRequestOptions {
  background?: boolean;
  signal?: AbortSignal;
}

export interface RemoteControlStatus {
  enabled: boolean;
  state: 'off' | 'starting' | 'on' | 'stopping';
  url?: string;
  device_id?: string;
  device_name?: string;
  error?: string;
  conflict?: {
    pid: number;
    local_origin: string;
    device_id: string;
    url: string;
    started_at: number;
  };
}

export interface QuotaEntry {
  usedRatio: number;
  resetAt?: string;
}

export interface ManagedQuota {
  usages: {
    limit5h?: QuotaEntry;
    limit7d?: QuotaEntry;
    monthTotal?: QuotaEntry;
    monthCode?: QuotaEntry;
  };
  extraUsage: BoosterWallet | null;
}

export type ManagedQuotaResult =
  | { kind: 'ok'; quota: ManagedQuota }
  | { kind: 'error'; message: string; status?: number };

export const MANAGED_KIMI_CODE_PROVIDER_ID = 'managed:omnicode';

export interface SessionContextGroup {
  role: string;
  count: number;
  tokens: number;
}

export interface SessionContextSummary {
  session_id: string;
  agent_id: string;
  captured_at: number;
  model?: string;
  tokens: {
    used: number;
    max?: number;
  };
  groups: SessionContextGroup[];
}

export type SessionContextItemSegment = 'thinking' | 'reply' | 'tool_call';

export interface SessionContextItemSummary {
  id: string;
  role: string;
  segment?: SessionContextItemSegment;
  name?: string;
  sequence?: number;
  preview: string;
  tokens: number;
  has_media: boolean;
}

export interface SessionContextItemsResponse {
  summary: SessionContextSummary;
  tools: SessionContextItemSummary[];
  items: SessionContextItemSummary[];
  total: number;
  has_more: boolean;
}

export interface SessionContextItemPart {
  kind: 'text' | 'think' | 'definition' | 'function' | 'media';
  text?: string;
  name?: string;
  tokens?: number;
  data?: unknown;
}

export interface SessionContextItemDetail {
  id: string;
  role: string;
  segment?: SessionContextItemSegment;
  name?: string;
  sequence?: number;
  tokens: number;
  has_media: boolean;
  parts: SessionContextItemPart[];
  raw: unknown;
}

export interface AuthResult {
  modelsReady: boolean;
  providersCount: number;
  managedProvider: { status: string } | null;
}

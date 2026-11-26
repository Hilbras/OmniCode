import { computed, ref } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { AppSession } from '@hilbras/app-core/api';
import { DaemonApiError } from '@hilbras/app-core/api';
import { resetOmnicodeClientDeps, setOmnicodeClientDeps } from '../src/client/deps';
import { createSessionSelection } from '../src/client/sessionSelection';
import { useWorkspaceState } from '../src/client/useWorkspaceState';
import { noopProductTracker, setProductTracker } from '../src/contracts';
import { sessionListStore } from '../src/stores/sessionList';
import { sessionsStore } from '../src/stores/sessions';
import { warningsStore } from '../src/stores/warnings';

const getOmnicodeWebApiMock = vi.fn();
const trackMock = vi.fn();

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function session(id: string): AppSession {
  return {
    id,
    title: id,
    createdAt: '2026-01-01T00:00:00.000Z',
    updatedAt: '2026-01-01T00:00:00.000Z',
    busy: false,
    archived: false,
    cwd: '/workspace',
    model: 'omnicode',
    usage: {
      inputTokens: 0,
      outputTokens: 0,
      cacheReadTokens: 0,
      cacheCreationTokens: 0,
      totalCostUsd: 0,
      contextTokens: 0,
      contextLimit: 0,
      turnCount: 0,
    },
    messageCount: 1,
    lastSeq: 1,
    workspaceId: 'workspace',
  };
}

function createWorkspaceState(getSession: (sessionId: string) => Promise<AppSession>) {
  const rawState = {
    sessions: [] as AppSession[],
    activeSessionId: undefined as string | undefined,
    activeWorkspaceId: 'workspace',
    sessionLoading: false,
    unreadBySession: {} as Record<string, boolean>,
    gitStatusBySession: {},
    hiddenWorkspaceRoots: [],
  };
  getOmnicodeWebApiMock.mockReturnValue({
    getSession,
    getGitStatus: vi.fn().mockRejectedValue(new Error('not needed')),
  });

  const deps = {
    taskPoller: { loadTasksForSession: vi.fn() },
    sideChat: {},
    modelProvider: { skillsBySession: ref({}), loadSkillsForSession: vi.fn() },
    pushOperationFailure: vi.fn(),
    activity: computed(() => ({ state: 'idle' })),
    sessionsKnownEmpty: new Set<string>(),
    setSessions: (sessions: AppSession[]) => {
      rawState.sessions = sessions;
    },
    updateSession: vi.fn(),
    upsertSessionSorted: vi.fn(),
    appendSession: (next: AppSession) => rawState.sessions.push(next),
    forgetSession: vi.fn(),
    unpinSessions: vi.fn(),
    setActiveSessionId: (id: string | undefined) => {
      rawState.activeSessionId = id;
    },
    updateSessionMessages: vi.fn(),
    nextOptimisticMsgId: vi.fn(() => 'optimistic'),
    getEventConn: vi.fn(() => null),
    subscribeSessionEvents: vi.fn(),
    refreshMainTranscript: vi.fn(async () => {}),
    hasLoadedMessages: vi.fn(() => true),
    refreshSessionStatus: vi.fn(async () => {}),
    refreshSessionGoal: vi.fn(async () => {}),
    refreshSessionPlans: vi.fn(async () => {}),
    persistSessionProfile: vi.fn(async () => true),
    mergedWorkspaces: computed(() => []),
    workspacesView: computed(() => []),
    status: computed(() => ({ cwd: '/workspace' })),
    workspaceIdForSession: vi.fn(() => 'workspace'),
    savePermissionToStorage: vi.fn(),
    savePlanModeToStorage: vi.fn(),
    saveSwarmModeToStorage: vi.fn(),
    saveGoalModeToStorage: vi.fn(),
    draftModes: { planMode: false, swarmMode: false, goalMode: false },
    saveUnread: vi.fn(),
    saveActiveWorkspaceToStorage: vi.fn(),
    saveHiddenWorkspacesToStorage: vi.fn(),
    goalErrorMessage: vi.fn(),
    initialized: ref(true),
    connectIssue: ref(null),
  };

  return useWorkspaceState(rawState as never, deps as never);
}

describe('session selection source', () => {
  beforeEach(() => {
    getOmnicodeWebApiMock.mockReset();
    trackMock.mockReset();
    setOmnicodeClientDeps({ api: () => getOmnicodeWebApiMock(), t: (key) => key });
    setProductTracker({ track: trackMock });
  });

  afterEach(() => {
    resetOmnicodeClientDeps();
    setProductTracker(noopProductTracker);
  });

  it('keeps a source bound to its selection when a stale fetch finishes first', async () => {
    const trayFetch = deferred<AppSession>();
    const notificationFetch = deferred<AppSession>();
    const workspace = createWorkspaceState((sessionId) =>
      sessionId === 'tray-session' ? trayFetch.promise : notificationFetch.promise,
    );

    const traySelection = workspace.selectSession('tray-session', {
      urlMode: 'none',
      source: 'tray',
    });
    const notificationSelection = workspace.selectSession('notification-session', {
      urlMode: 'none',
      source: 'notification',
    });

    trayFetch.resolve(session('tray-session'));
    await traySelection;
    notificationFetch.resolve(session('notification-session'));
    await notificationSelection;

    expect(trackMock).toHaveBeenCalledTimes(1);
    expect(trackMock).toHaveBeenCalledWith('session_created', {
      kind: 'resumed',
      source: 'notification',
    });
  });
});

describe('session selection failures', () => {
  function createSelection() {
    const setSessionLoading = vi.fn();
    const writeSessionUrl = vi.fn();
    const selection = createSessionSelection({
      modelProvider: { skillsBySession: ref({}), loadSkillsForSession: vi.fn() } as never,
      hasLoadedMessages: () => true,
      markSessionStatusSettled: vi.fn(),
      appendSession: (item: AppSession) => sessionsStore().appendSession(item),
      setActiveSessionId: (id: string | undefined) => sessionsStore().setActiveSessionId(id),
      writeSessionUrl,
      setMainView: vi.fn(),
      setSessionLoading,
    });
    return { selection, setSessionLoading, writeSessionUrl };
  }

  function mockApiWith(getSession: (sessionId: string) => Promise<AppSession>): void {
    getOmnicodeWebApiMock.mockReturnValue({
      getSession,
      getGitStatus: vi.fn().mockRejectedValue(new Error('not needed')),
      getSessionWarnings: vi.fn().mockResolvedValue([]),
    });
  }

  beforeEach(() => {
    getOmnicodeWebApiMock.mockReset();
    setOmnicodeClientDeps({ api: () => getOmnicodeWebApiMock(), t: (key) => key });
    sessionsStore().setSessions([]);
    sessionsStore().setActiveSessionId(undefined);
    sessionListStore().resetSessionList();
    warningsStore().resetWarnings();
  });

  afterEach(() => {
    resetOmnicodeClientDeps();
    warningsStore().resetWarnings();
  });

  it('surfaces a deleted session as a visible warning and a URL fallback', async () => {
    mockApiWith(() =>
      Promise.reject(new DaemonApiError({ code: 40401, msg: 'not found', requestId: 'req-404' })),
    );
    const { selection, setSessionLoading, writeSessionUrl } = createSelection();

    const outcome = await selection.selectSession('deleted-session', { urlMode: 'replace' });

    expect(outcome).toEqual({ status: 'not-found' });
    expect(warningsStore().warnings).toHaveLength(1);
    expect(warningsStore().warnings[0]?.title).toBe('warnings.sessionUnavailableTitle');
    expect(setSessionLoading).toHaveBeenCalledWith(false);
    expect(writeSessionUrl).toHaveBeenCalledWith(undefined, 'replace');
    expect(sessionsStore().activeSessionId).toBeUndefined();
  });

  it('surfaces an offline fetch as a visible warning instead of an ignored click', async () => {
    mockApiWith(() => Promise.reject(new Error('network down')));
    const { selection } = createSelection();

    const outcome = await selection.selectSession('offline-session');

    expect(outcome).toEqual({ status: 'error' });
    expect(warningsStore().warnings).toHaveLength(1);
    expect(warningsStore().warnings[0]?.title).toBe('warnings.sessionUnavailableTitle');
    expect(sessionsStore().activeSessionId).toBeUndefined();
  });

  it('falls back to an existing session when the requested one is gone', async () => {
    mockApiWith(() =>
      Promise.reject(new DaemonApiError({ code: 40401, msg: 'not found', requestId: 'req-404' })),
    );
    sessionsStore().setSessions([session('fallback-session')]);
    const { selection, writeSessionUrl } = createSelection();

    const outcome = await selection.selectSession('deleted-session', { urlMode: 'replace' });

    expect(outcome).toEqual({ status: 'selected' });
    expect(sessionsStore().activeSessionId).toBe('fallback-session');
    expect(writeSessionUrl).toHaveBeenCalledWith('fallback-session', 'replace');
  });
});

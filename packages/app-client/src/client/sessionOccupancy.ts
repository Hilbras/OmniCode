import {
  isSessionOccupiedError,
  isSessionStaleError,
  sessionOccupiedHolderClient,
  unsupportedCapability,
} from '@hilbras/app-core/api';
import { isDesktop } from '@hilbras/app-core/lib';
import { track } from '../contracts';
import { useConfirmDialog } from '../composables/useConfirmDialog';
import { sessionOccupiedMessage } from '../lib/sessionConflictErrors';
import { sessionsStore } from '../stores/sessions';
import { warningsStore } from '../stores/warnings';
import { getOmnicodeWebApi, t } from './deps';

function openerClient(): 'web' | 'desktop' {
  return isDesktop ? 'desktop' : 'web';
}

function pushSessionOccupiedWarning(err: unknown): void {
  warningsStore().pushWarning({
    severity: 'warning',
    title: t('warnings.sessionOccupied.title'),
    message: sessionOccupiedMessage(err),
  });
}

export async function confirmSessionOccupied(err: unknown, sessionId: string): Promise<boolean> {
  const dialog = useConfirmDialog();
  if (dialog.isConfirmOpen.value) {
    pushSessionOccupiedWarning(err);
    return false;
  }
  track('occupied_prompt_shown', {
    holder_client: sessionOccupiedHolderClient(err),
    opener_client: openerClient(),
  });
  const ok = await dialog.confirm({
    title: t('warnings.sessionOccupied.title'),
    message: sessionOccupiedMessage(err),
    confirmLabel: t('warnings.sessionOccupied.retry'),
    variant: 'primary',
  });
  track('occupied_choice', { choice: ok ? 'retry' : 'cancel' });
  return ok && sessionsStore().activeSessionId === sessionId;
}

/** Whether this daemon can change session ownership. The takeover affordance
 *  is hidden when false; the direct call still rejects with a typed
 *  unsupported result. */
export function sessionTakeoverSupported(): boolean {
  return getOmnicodeWebApi().uiCapabilities().sessionTakeover;
}

async function confirmSessionTakeover(err: unknown, sessionId: string): Promise<boolean> {
  const dialog = useConfirmDialog();
  if (dialog.isConfirmOpen.value) {
    pushSessionOccupiedWarning(err);
    return false;
  }
  if (!sessionTakeoverSupported()) {
    warningsStore().pushOperationFailure(
      'takeoverSessionLock',
      unsupportedCapability('sessionTakeover', 'takeoverSessionLock'),
      { sessionId },
    );
    return false;
  }
  const ok = await dialog.confirm({
    title: t('warnings.sessionOccupied.stillTitle'),
    message: t('warnings.sessionOccupied.takeoverMessage'),
    confirmLabel: t('warnings.sessionOccupied.takeover'),
    variant: 'danger',
    initialFocus: 'cancel',
    action: () => getOmnicodeWebApi().takeoverSessionLock(sessionId),
  });
  track('occupied_choice', { choice: ok ? 'takeover' : 'cancel' });
  return ok && sessionsStore().activeSessionId === sessionId;
}

export async function retryWhileOccupied<T>(
  sessionId: string,
  run: () => Promise<T>,
  onRetry?: () => void,
): Promise<T> {
  let retried = false;
  for (;;) {
    try {
      return await run();
    } catch (err) {
      if (!isSessionOccupiedError(err)) throw err;
      const confirmed = retried
        ? await confirmSessionTakeover(err, sessionId)
        : await confirmSessionOccupied(err, sessionId);
      if (!confirmed) throw err;
      retried = true;
      onRetry?.();
    }
  }
}

export function notifySessionOccupied(err: unknown): boolean {
  if (!isSessionOccupiedError(err)) return false;
  pushSessionOccupiedWarning(err);
  return true;
}

export function notifySessionStale(err: unknown, origin: 'send' | 'operation'): boolean {
  if (!isSessionStaleError(err)) return false;
  track('session_stale_shown', { opener_client: openerClient() });
  warningsStore().pushWarning({
    severity: 'warning',
    title: t('warnings.sessionStale.title'),
    message: t(
      origin === 'operation'
        ? 'warnings.sessionStale.retryMessage'
        : 'warnings.sessionStale.message',
    ),
  });
  return true;
}

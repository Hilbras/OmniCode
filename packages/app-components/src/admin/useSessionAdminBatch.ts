import { ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useOmnicodeWebClient } from '@hilbras/app-client/client';
import { planAdminBatchToast, toast, type SessionAdminBatchDirection } from '@hilbras/app-client/client';

export function useSessionAdminBatch() {
  const client = useOmnicodeWebClient();
  const { t } = useI18n();

  const sessionAdminBatchRunning = ref<SessionAdminBatchDirection | null>(null);

  async function runSessionAdminBatch(direction: SessionAdminBatchDirection, ids: string[]): Promise<void> {
    if (ids.length === 0 || sessionAdminBatchRunning.value !== null) return;
    sessionAdminBatchRunning.value = direction;
    try {
      const outcome =
        direction === 'archive' ? await client.archiveSessions(ids) : await client.restoreSessions(ids);
      const plan = planAdminBatchToast(direction, outcome);
      if (plan === null) {
        client.notify({
          severity: 'error',
          title: t(
            direction === 'archive' ? 'admin.batchDoneFailedNotice' : 'admin.batchReopenFailedNotice',
            { n: outcome.failed },
          ),
        });
        return;
      }
      const undoDirection = direction === 'archive' ? 'restore' : 'archive';
      toast({
        title: t(
          direction === 'archive' ? 'admin.batchDoneToast' : 'admin.batchReopenedToast',
          { n: plan.succeeded },
        ),
        duration: 8000,
        actions: [
          {
            label: t('admin.undo'),
            onClick: ({ dismiss }) => {
              dismiss();
              void runSessionAdminBatch(undoDirection, plan.ids);
            },
          },
        ],
      });
    } finally {
      sessionAdminBatchRunning.value = null;
    }
  }

  return { sessionAdminBatchRunning, runSessionAdminBatch };
}

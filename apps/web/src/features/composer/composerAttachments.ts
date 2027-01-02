// Composer attachment upload/paste/drop handlers (WEB-12).

import type { Ref } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { t } from '../../i18n';
import type { useToastsStore } from '../../stores/toasts';

export interface ComposerAttachment {
  name: string;
  uploadId?: string;
  bytes?: number;
}

interface HandlerContext {
  client: DaemonClient;
  currentSession: () => string | undefined;
  attachments: Ref<ComposerAttachment[]>;
  dragging: Ref<boolean>;
  toasts: ReturnType<typeof useToastsStore>;
}

function readBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error('read failed'));
    reader.onload = () => {
      const result = String(reader.result ?? '');
      resolve(result.includes(',') ? result.slice(result.indexOf(',') + 1) : result);
    };
    reader.readAsDataURL(file);
  });
}

export function createAttachmentHandlers(ctx: HandlerContext) {
  async function uploadFiles(files: FileList | File[] | null) {
    const id = ctx.currentSession();
    if (!id || !files) return;
    for (const file of Array.from(files)) {
      if (file.size > 8 * 1024 * 1024) {
        ctx.toasts.error(t('composer.attachTooLarge'));
        continue;
      }
      try {
        const base64 = await readBase64(file);
        const data = await ctx.client.request<{ id: string; name: string; bytes: number }>(
          'POST',
          `/api/v1/sessions/${encodeURIComponent(id)}/uploads`,
          { name: file.name, data_base64: base64 },
        );
        ctx.attachments.value = [
          ...ctx.attachments.value,
          { name: data.name ?? file.name, uploadId: data.id, bytes: data.bytes },
        ];
        ctx.toasts.success(t('composer.uploaded', { name: file.name }));
      } catch (cause) {
        ctx.toasts.error(
          t('composer.uploadFailed', {
            error: cause instanceof Error ? cause.message : String(cause),
          }),
        );
      }
    }
  }

  function onPaste(event: ClipboardEvent) {
    const files = event.clipboardData?.files;
    if (files?.length) {
      event.preventDefault();
      void uploadFiles(files);
    }
  }

  function onDrop(event: DragEvent) {
    ctx.dragging.value = false;
    if (event.dataTransfer?.files?.length) {
      event.preventDefault();
      void uploadFiles(event.dataTransfer.files);
    }
  }

  return { uploadFiles, onPaste, onDrop };
}

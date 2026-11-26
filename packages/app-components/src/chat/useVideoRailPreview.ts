import { onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue';
import { getOmnicodeWebApi } from '@hilbras/app-client/client';
import { createVideoThumbnail } from '@hilbras/app-client/lib';

const MAX_PREVIEW_BYTES = 2 * 1024 * 1024;
export function useVideoRailPreview(
  host: Ref<HTMLElement | null>,
  props: { fileId: string; sessionId?: string },
): Ref<string | undefined> {
  const visible = ref(false);
  const thumbnail = ref<string>();
  let observer: IntersectionObserver | undefined;

  watch(() => [props.fileId, props.sessionId, visible.value] as const, async (_, __, onCleanup) => {
    thumbnail.value = undefined;
    if (!visible.value) return;
    const controller = new AbortController();
    onCleanup(() => controller.abort());
    try {
      const api = getOmnicodeWebApi();
      const blob = props.sessionId
        ? await api.getSessionMediaBlob(props.sessionId, props.fileId)
        : await api.getFileBlob(props.fileId);
      if (controller.signal.aborted) return;
      // The media-blob call no longer takes a prefix cap, so the size gate
      // moved here: decoding a multi-megabyte video for a 160px thumbnail is
      // never worth it.
      if (blob.size > MAX_PREVIEW_BYTES) return;
      const result = await createVideoThumbnail(blob, controller.signal);
      if (!controller.signal.aborted) thumbnail.value = result;
    } catch {
      if (!controller.signal.aborted) thumbnail.value = undefined;
    }
  });

  onMounted(() => {
    if (typeof IntersectionObserver !== 'function' || host.value === null) {
      visible.value = true;
      return;
    }
    observer = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      visible.value = true;
      observer?.disconnect();
      observer = undefined;
    }, { rootMargin: '200px' });
    observer.observe(host.value);
  });

  onBeforeUnmount(() => observer?.disconnect());
  return thumbnail;
}

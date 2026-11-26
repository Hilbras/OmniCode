// Pure support modules only — no .vue imports. Test environments (and any
// non-Vite consumer) import from '@hilbras/app-components/support' to
// avoid pulling the whole component graph (xterm / rive / markstream workers)
// into a node context.

export * from './chatTurnRendering';
export * from './chat/tool-calls/toolArgs';
export * from './chat/tool-calls/askUserToolParse';
export * from './admin/pageItems';
export * from './admin/formatAdminTime';
export * from './admin/adminBatchToast';
export { useAnchoredMenu as useAdminAnchoredMenu } from './admin/useAnchoredMenu';
export * from './lib/toolMeta';
export * from './lib/activitySummary';
export { useDialogFocus } from './composables/useDialogFocus';
export { planAdminBatchToast, undoBatchDirectionOf } from '@hilbras/app-client/client';
export type { AdminBatchToastPlan, SessionAdminBatchDirection } from '@hilbras/app-client/client';
export * from './composables/useAnchoredMenu';
export { default as ContextComposition } from './composer/ContextComposition.vue';
export { default as ContextSummaryBody } from './composer/ContextSummaryBody.vue';
export { default as WorkspaceIcon } from './WorkspaceIcon.vue';
export { default as HostNotice } from './HostNotice.vue';

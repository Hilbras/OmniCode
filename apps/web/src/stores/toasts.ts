// Transient status/error toasts (WEB-06): one host renders the queue, each
// toast auto-dismisses unless `sticky`.

import { defineStore } from 'pinia';

export type ToastKind = 'info' | 'success' | 'warn' | 'error';

export interface Toast {
  id: number;
  kind: ToastKind;
  message: string;
}

let nextId = 1;

export const useToastsStore = defineStore('toasts', {
  state: (): { toasts: Toast[] } => ({ toasts: [] }),
  actions: {
    push(message: string, kind: ToastKind = 'info', timeoutMs = 4000): number {
      const id = nextId++;
      this.toasts = [...this.toasts, { id, kind, message }];
      if (timeoutMs > 0) {
        setTimeout(() => this.dismiss(id), timeoutMs);
      }
      return id;
    },
    success(message: string) {
      return this.push(message, 'success');
    },
    error(message: string) {
      return this.push(message, 'error', 6000);
    },
    warn(message: string) {
      return this.push(message, 'warn', 5000);
    },
    dismiss(id: number) {
      this.toasts = this.toasts.filter((toast) => toast.id !== id);
    },
    clear() {
      this.toasts = [];
    },
  },
});

import { create } from 'zustand';

export interface Toast {
  id: number;
  title: string;
  description?: string;
  variant: 'info' | 'error';
  action?: { label: string; onClick: () => void };
}

interface ToastState {
  toasts: Toast[];
  push: (t: Omit<Toast, 'id' | 'variant'> & { variant?: Toast['variant'] }) => number;
  dismiss: (id: number) => void;
}

let next = 1;
const TIMEOUT_MS = 6000;

export const useToasts = create<ToastState>((set, get) => ({
  toasts: [],
  push: (t) => {
    const id = next++;
    set({ toasts: [...get().toasts.slice(-3), { variant: 'info', ...t, id }] });
    setTimeout(() => get().dismiss(id), TIMEOUT_MS);
    return id;
  },
  dismiss: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),
}));

export const toast = (t: Parameters<ToastState['push']>[0]) => useToasts.getState().push(t);
export const toastError = (title: string, e: unknown) =>
  toast({ title, description: e && typeof e === 'object' && 'message' in e ? String((e as { message: unknown }).message) : String(e ?? ''), variant: 'error' });

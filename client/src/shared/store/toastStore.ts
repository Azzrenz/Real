// Lightweight toast store: replaces window.alert (blocking, jarring in Tauri WebView).

import { create } from 'zustand';

export interface ToastItem {
  id: number;
  text: string;
  kind: 'error' | 'info' | 'ok';
  /** 同一文案被重复触发的次数（合并显示 ×N，避免刷屏） */
  count: number;
}

interface ToastState {
  toasts: ToastItem[];
  show: (text: string, kind?: ToastItem['kind']) => void;
  dismiss: (id: number) => void;
}

let NEXT_ID = 0;

/** 错误停留更久（12s）、成功/信息仍 4s —— 长错误一闪而过读不完。 */
const LIFETIME: Record<ToastItem['kind'], number> = { error: 12000, info: 4000, ok: 4000 };

export const useToastStore = create<ToastState>((set, get) => ({
  toasts: [],
  show: (text, kind = 'info') => {
    // 相同文案 + 相同级别合并：只在已有那条上 +1，不新开一条；计时不重置
    // （先来那条到点就消失，计数随它一起走，不会永远留一条）。
    const existing = get().toasts.find((t) => t.text === text && t.kind === kind);
    if (existing) {
      set((s) => ({
        toasts: s.toasts.map((t) => (t.id === existing.id ? { ...t, count: t.count + 1 } : t)),
      }));
      return;
    }
    const id = ++NEXT_ID;
    set({ toasts: [...get().toasts, { id, text, kind, count: 1 }] });
    window.setTimeout(() => {
      set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
    }, LIFETIME[kind]);
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));

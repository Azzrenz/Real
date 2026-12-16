import { create } from 'zustand';
import type { Attachment } from '../../features/chat/lib/attachments';

/**
 * 快捷键截屏的"中转站"：热键在 App 根部监听，截到的图先落这里；
 * 输入框（新任务页 / 会话里的 Composer）各自订阅，取走后并进自己的附件列表。
 * 为什么不在热键里去改 Composer 的 state：Composer 的 attachments 是 ChatView / App
 * 的局部 state，没有全局句柄 —— 用一个极小的 store 当信箱，比把附件状态全局化改动小得多。
 */
interface ShotState {
  shots: Attachment[];
  push: (a: Attachment) => void;
  take: () => Attachment[];
}

export const useShotStore = create<ShotState>((set, get) => ({
  shots: [],
  push: (a) => set((s) => ({ shots: [...s.shots, a] })),
  take: () => {
    const v = get().shots;
    if (v.length) set({ shots: [] });
    return v;
  },
}));

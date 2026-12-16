import { create } from 'zustand';

export interface ComposerRequest {
  id: number;
  text: string;
}

interface ComposerInputState {
  pending: ComposerRequest | null;
  /** 结果区把文件/路径塞回输入框（对话 → 结果区 的反向链路）。 */
  request: (text: string) => void;
  clear: () => void;
}

let seq = 0;

/**
 * 输入框桥：结果区在主界面的另一侧，但它要能把内容送回输入框。
 * 走一个极小的 store，而不是 window 事件——事件要自己管生命周期和重复投递。
 */
export const useComposerInput = create<ComposerInputState>()((set) => ({
  pending: null,
  request: (text) => set({ pending: { id: ++seq, text } }),
  clear: () => set({ pending: null }),
}));

import { create } from 'zustand';

/**
 * 大图查看器（lightbox）的全局队列。
 *
 * 为什么放在全局而不是某个组件的 state：能点开大图的地方不止一处 —— 回复里的
 * 产物图、正文 markdown 里的图、用户自己发来的附件。三处共用同一个查看器，
 * 才能"点开就是同一套放大/切换/复制路径"，也才能在多张图之间左右翻。
 *
 * 注意 `url` 与 `path` 的区别：`path` 是本机文件路径（能打开文件夹、复制路径、
 * 送结果区），用户发来的图只有 data URL，没有路径 —— 所以 `path` 可空。
 */
export interface LightboxItem {
  url: string;
  name: string;
  path?: string;
}

interface LightboxState {
  items: LightboxItem[];
  index: number;
  open: (items: LightboxItem[], index?: number) => void;
  close: () => void;
  step: (delta: number) => void;
  select: (index: number) => void;
}

export const useLightbox = create<LightboxState>((set, get) => ({
  items: [],
  index: 0,
  open: (items, index = 0) => {
    const list = items.filter((it) => !!it?.url);
    if (list.length === 0) return;
    set({ items: list, index: Math.max(0, Math.min(index, list.length - 1)) });
  },
  close: () => set({ items: [], index: 0 }),
  step: (delta) => {
    const { items, index } = get();
    if (items.length < 2) return;
    set({ index: (index + delta + items.length) % items.length });
  },
  select: (index) => {
    const n = get().items.length;
    if (n === 0) return;
    set({ index: Math.max(0, Math.min(index, n - 1)) });
  },
}));

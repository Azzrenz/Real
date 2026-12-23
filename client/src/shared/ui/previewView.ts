import { create } from 'zustand';

/**
 * 预览视图状态 —— 右侧结果区一次只显示一个文件预览，所以全局单份就够。
 *
 * 「⋯」菜单（FileActionsMenu）和预览本体（FilePreview）分居两处，缩放/查找/复制全文
 * 都要跨这两处读写：菜单是操作入口，预览是状态持有者。放进一个 store，两边都订阅
 * 同一份事实，不用 CustomEvent 在窗口对象上来回打乒乓。
 */
interface PreviewView {
  /** 当前预览的文件类别（FilePreview 的 kind），菜单按它显隐条目。 */
  kind: string | null;
  /** 当前预览的原始文本（markdown/文本类才有）：「复制 Markdown」直接取这份。 */
  source: string | null;
  /** 缩放百分比（50–200），作用于 markdown 预览容器。 */
  zoom: number;
  /** 查找条开关：菜单「查找页面内容」置 true，预览里按 Esc/关闭钮置 false。 */
  findOpen: boolean;
  setMeta: (kind: string | null, source: string | null) => void;
  setZoom: (z: number) => void;
  /** 步进缩放：delta 为 ±10；越界夹在 50–200。 */
  nudgeZoom: (delta: number) => void;
  resetZoom: () => void;
  setFindOpen: (open: boolean) => void;
}

export const ZOOM_MIN = 50;
export const ZOOM_MAX = 200;
/** 每次 −/+ 的步长（百分比）。 */
export const ZOOM_STEP = 10;

export const usePreviewView = create<PreviewView>((set, get) => ({
  kind: null,
  source: null,
  zoom: 100,
  findOpen: false,
  setMeta: (kind, source) => set({ kind, source, zoom: 100, findOpen: false }),
  setZoom: (z) => set({ zoom: Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, Math.round(z))) }),
  nudgeZoom: (delta) => get().setZoom(get().zoom + delta),
  resetZoom: () => set({ zoom: 100 }),
  setFindOpen: (open) => set({ findOpen: open }),
}));

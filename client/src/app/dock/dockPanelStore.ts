import { create } from 'zustand';

const WIDTH_KEY = 'real.dock-panel-width';
export const DOCK_PANEL_MIN = 260;
export const DOCK_PANEL_MAX_RATIO = 0.7;
export const DOCK_PANEL_DEFAULT = 420;
/**
 * 面板左侧至少要留下：会话侧栏（--sidebar-w: 261）+ 一条可用的聊天列（~420）。
 * 面板与侧栏、聊天列是 flex 兄弟，只给"窗口减面板"设下限仍会让聊天列被侧栏吃掉。
 */
export const MIDDLE_MIN = 680;

/** 宽度唯一口径：召回、拖拽、渲染都过这里。上限 = min(窗口 70%, 窗口 - MIDDLE_MIN)。 */
export function clampPanelWidth(w: number, winW: number): number {
  const ceiling = Math.min(winW * DOCK_PANEL_MAX_RATIO, winW - MIDDLE_MIN);
  const max = Math.max(DOCK_PANEL_MIN, Math.floor(ceiling));
  const want = Number.isFinite(w) ? Math.round(w) : DOCK_PANEL_DEFAULT;
  return Math.max(DOCK_PANEL_MIN, Math.min(max, want));
}

function recallWidth(): number {
  try {
    const n = Number(localStorage.getItem(WIDTH_KEY));
    const want = Number.isFinite(n) && n >= DOCK_PANEL_MIN ? n : DOCK_PANEL_DEFAULT;
    return clampPanelWidth(want, window.innerWidth);
  } catch {
    return DOCK_PANEL_DEFAULT;
  }
}

/**
 * 结果区页签。跟主界面共用同一份 store，不再有独立窗口那套跨窗同步。
 * 'artifacts' = 可交付产物；'web' = 网页产物；'files' = 工作区文件树；
 * 'changes' = 本轮文件改动；'progress' = 外部长活快照。
 */
export type DockTab = 'artifacts' | 'web' | 'files' | 'changes' | 'project' | 'todo';
export type ResultScope = 'round' | 'task';

/** 预览页签上限：再多的开下去就把结果区变成文件管理器了。 */
export const MAX_PREVIEW_TABS = 12;

/** 网页页签：一个页签一份独立的浏览状态（地址 + 前进/后退历史）。 */
export interface WebTab {
  id: string;
  path: string;
  history: string[];
  cursor: number;
}

let webSeq = 0;
function nextWebId(): string {
  webSeq += 1;
  return `web-${Date.now()}-${webSeq}`;
}

interface DockPanelState {
  open: boolean;
  tab: DockTab;
  /** 当前聚焦的轮次 seq；产物/变更页默认只看这一轮。 */
  roundId: string | null;
  scope: ResultScope;
  path: string | null;
  /** 预览页签：只由用户点开文件产生（不持久化、不自动登记）；切会话 / 本轮结束清空。 */
  files: string[];
  /** 网页页签（内置浏览器） */
  webTabs: WebTab[];
  webActiveId: string | null;
  width: number;
  setOpen: (v: boolean) => void;
  setTab: (t: DockTab) => void;
  setScope: (s: ResultScope) => void;
  /** 从消息里的"在右侧预览"进入：打开面板、定到本轮产物。 */
  openArtifacts: (roundId?: string) => void;
  toggle: () => void;
  /** 用户点文件：打开面板并切到预览。 */
  openFile: (p: string) => void;
  selectFile: (p: string) => void;
  closeFile: (p: string) => void;
  /** 打开（或聚焦）一个网页页签，并切到「网页」页。 */
  openWeb: (p: string) => void;
  closeWeb: (id: string) => void;
  /** 地址栏回车 / 页内跳转：写入该页签的历史。 */
  navigateWeb: (id: string, p: string) => void;
  webBack: (id: string) => void;
  webForward: (id: string) => void;
  setWidth: (w: number) => void;
}

export const useDockPanel = create<DockPanelState>()((set, get) => ({
  open: false,
  tab: 'artifacts',
  roundId: null,
  scope: 'round',
  path: null,
  files: [],
  webTabs: [],
  webActiveId: null,
  width: recallWidth(),
  setOpen: (v) => set({ open: v }),
  setTab: (t) => set({ tab: t, path: null }),
  setScope: (scope) => set({ scope }),
  openArtifacts: (roundId) =>
    set((s) => ({
      open: true,
      tab: 'artifacts',
      path: null,
      roundId: roundId ?? s.roundId,
      scope: roundId ? 'round' : s.scope,
    })),
  toggle: () => set((s) => ({ open: !s.open })),
  openFile: (p) =>
    set((s) => ({
      open: true,
      files: s.files.includes(p) ? s.files : [...s.files, p].slice(-MAX_PREVIEW_TABS),
      path: p,
    })),
  selectFile: (p) => set({ path: p, open: true }),
  closeFile: (p) => {
    const { files, path } = get();
    const idx = files.indexOf(p);
    const next = files.filter((x) => x !== p);
    set({
      files: next,
      path: path === p ? (next.length ? next[Math.min(idx, next.length - 1)] : null) : path,
    });
  },
  openWeb: (p) =>
    set((s) => {
      const hit = s.webTabs.find((w) => w.path === p);
      if (hit) {
        return { open: true, tab: 'web', path: null, webActiveId: hit.id };
      }
      const tab: WebTab = { id: nextWebId(), path: p, history: [p], cursor: 0 };
      return {
        open: true,
        tab: 'web',
        path: null,
        webTabs: [...s.webTabs, tab].slice(-12),
        webActiveId: tab.id,
      };
    }),
  closeWeb: (id) =>
    set((s) => {
      const idx = s.webTabs.findIndex((w) => w.id === id);
      if (idx < 0) return s;
      const tabs = s.webTabs.filter((w) => w.id !== id);
      const active =
        s.webActiveId === id
          ? (tabs[Math.min(idx, tabs.length - 1)]?.id ?? null)
          : s.webActiveId;
      return { webTabs: tabs, webActiveId: active };
    }),
  navigateWeb: (id, p) =>
    set((s) => ({
      webTabs: s.webTabs.map((w) => {
        if (w.id !== id) return w;
        const history = [...w.history.slice(0, w.cursor + 1), p];
        return { ...w, path: p, history, cursor: history.length - 1 };
      }),
    })),
  webBack: (id) =>
    set((s) => ({
      webTabs: s.webTabs.map((w) => {
        if (w.id !== id || w.cursor <= 0) return w;
        const cursor = w.cursor - 1;
        return { ...w, cursor, path: w.history[cursor] };
      }),
    })),
  webForward: (id) =>
    set((s) => ({
      webTabs: s.webTabs.map((w) => {
        if (w.id !== id || w.cursor >= w.history.length - 1) return w;
        const cursor = w.cursor + 1;
        return { ...w, cursor, path: w.history[cursor] };
      }),
    })),
  setWidth: (w) => {
    const clamped = clampPanelWidth(w, window.innerWidth);
    try {
      localStorage.setItem(WIDTH_KEY, String(clamped));
    } catch {
      void 0;
    }
    set({ width: clamped });
  },
}));

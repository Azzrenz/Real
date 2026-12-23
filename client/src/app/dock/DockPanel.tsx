import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { PointerEvent as ReactPointerEvent } from 'react';
import { FilePreview } from '../FilePreview';
import { Icon } from '../../shared/ui/icons';
import type { IconName } from '../../shared/ui/icons';
import { CopyButton } from '../../shared/ui/CopyButton';
import { useFileActionsMenu } from '../../shared/ui/FileActionsMenu';
import { openPathExternal, revealInFolder } from '../../shared/lib/openExternal';
import { fmtDuration, fmtTime } from '../../shared/lib/format';
import { useT } from '../../shared/i18n';
import { useToastStore } from '../../shared/store/toastStore';
import { useChatStore } from '../../features/chat/store/chatStore';
import { useSessionStore } from '../../features/sessions/store/sessionStore';
import { useComposerInput } from '../../features/chat/store/composerInputStore';
import { roundRunMs } from '../../features/chat/store/lib/live';
import { collectChangedFiles, type ChangedFile } from './changedFiles';
import {
  useDockPanel,
  DOCK_PANEL_MIN,
  clampPanelWidth,
  type DockTab,
} from './dockPanelStore';
import type { ResultSummary } from './resultTypes';
import '../dock.css';

// 面板按需加载：结果区只开一个页签，其余面板不该挤进首屏包。
const ArtifactsPanel = lazy(() =>
  import('./ArtifactsPanel').then((m) => ({ default: m.ArtifactsPanel })),
);
const WebBrowser = lazy(() => import('./WebBrowser').then((m) => ({ default: m.WebBrowser })));
const ChangesPanel = lazy(() => import('./ChangesPanel').then((m) => ({ default: m.ChangesPanel })));
const FilesPanel = lazy(() => import('./FilesPanel').then((m) => ({ default: m.FilesPanel })));
const ProjectPanel = lazy(() =>
  import('./ProjectPanel').then((m) => ({ default: m.ProjectPanel })),
);
const TodoPanel = lazy(() => import('./TodoPanel').then((m) => ({ default: m.TodoPanel })));

const TABS: { id: DockTab; label: string; icon: IconName }[] = [
  { id: 'artifacts', label: '产物', icon: 'doc' },
  { id: 'web', label: '网页', icon: 'external' },
  { id: 'files', label: '文件', icon: 'folder' },
  { id: 'changes', label: '变更', icon: 'list' },
];

/** 任务级文件清单的上限：轮次多了以后，超出的旧文件不再占着内存和列表。 */
const MAX_TASK_FILES = 300;

function baseName(p: string): string {
  const parts = p.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? p;
}

/** 主界面内嵌的结果区：与主窗口共用 store，不再有独立 webview 和跨窗同步。 */
export function DockPanel() {
  const t = useT();
  const open = useDockPanel((s) => s.open);
  const storedWidth = useDockPanel((s) => s.width);
  const setWidth = useDockPanel((s) => s.setWidth);
  const setOpen = useDockPanel((s) => s.setOpen);
  const tab = useDockPanel((s) => s.tab);
  const setTab = useDockPanel((s) => s.setTab);
  const scope = useDockPanel((s) => s.scope);
  const setScope = useDockPanel((s) => s.setScope);
  const roundId = useDockPanel((s) => s.roundId);
  const path = useDockPanel((s) => s.path);
  const files = useDockPanel((s) => s.files);
  const selectFile = useDockPanel((s) => s.selectFile);
  const openFile = useDockPanel((s) => s.openFile);
  const closeFile = useDockPanel((s) => s.closeFile);
  const openWeb = useDockPanel((s) => s.openWeb);

  // 文件页签右键 / 「⋯」按钮 / 预览右键：同一份 WorkBuddy 对齐的文件操作菜单
  // （独立窗口、默认应用、另存为、查找、缩放、复制 Markdown……）。
  const { actionsMenu, openFileActions } = useFileActionsMenu();
  const closeOtherFiles = (keep: string) => {
    useDockPanel.setState({ files: [keep], path: keep, open: true });
  };

  // 打开很多文件时页签栏横滚：隐藏滚动条靠箭头 + 拖拽；两者都按实际溢出显隐。
  const tabsRef = useRef<HTMLDivElement>(null);
  const [tabScroll, setTabScroll] = useState({ left: false, right: false });
  const dragRef = useRef<{ x: number; left: number; moved: boolean } | null>(null);
  const syncTabScroll = useCallback(() => {
    const el = tabsRef.current;
    if (!el) return;
    setTabScroll({
      left: el.scrollLeft > 1,
      right: el.scrollWidth - el.scrollLeft - el.clientWidth > 1,
    });
  }, []);
  useEffect(() => {
    syncTabScroll();
    window.addEventListener('resize', syncTabScroll);
    return () => window.removeEventListener('resize', syncTabScroll);
  }, [files.length, syncTabScroll]);

  const [vw, setVw] = useState(() => window.innerWidth);
  useEffect(() => {
    const onResize = () => setVw(window.innerWidth);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);
  const width = clampPanelWidth(storedWidth, vw);

  const [railOpen, setRailOpen] = useState(true);
  const dragFrom = useRef<{ x: number; w: number } | null>(null);

  // 结果数据直接来自主窗口已有的 store：切会话、切轮次都不需要事件搬运。
  const currentId = useSessionStore((s) => s.currentId);
  // 任务切换后，文件页签和预览属于上一个任务，不该跟过来。
  useEffect(() => {
    useDockPanel.setState({ files: [], path: null, roundId: null });
  }, [currentId]);
  const chat = useChatStore((s) => (currentId ? s.sessions[currentId] : undefined));
  const rounds = chat?.rounds ?? [];
  const live = chat?.live ?? null;
  // 从旧回复点"在右侧预览"时 roundId 指向那一轮；否则跟随当前/最新一轮。
  const selectedRound = roundId
    ? [...rounds, ...(live ? [live] : [])].find((r) => String(r.seq) === roundId)
    : null;
  const activeRound = selectedRound ?? live ?? rounds[rounds.length - 1] ?? null;

  // 「本轮」永远指当前看到的这一轮；从旧消息点进来时 openArtifacts 会另行指定 roundId。
  useEffect(() => {
    if (activeRound) useDockPanel.setState({ roundId: String(activeRound.seq) });
  }, [activeRound?.seq]);

  // 一轮结束：面板正开着就翻回产物页并定格本轮，不让用户停在上一次点开的文件预览上。
  // 运行中自动登记的文件页签（图 / 网页预览）也一起清掉 —— 预览属于过程，过程折叠就收起；
  // 面板关着时同样要清，否则下次打开还会看到上一轮挂着的页签标题。
  // 面板没开时也不抢布局，之后再打开默认就是产物页。
  const lastStatusRef = useRef<string | null>(null);
  useEffect(() => {
    const status = activeRound?.status ?? null;
    const prev = lastStatusRef.current;
    lastStatusRef.current = status;
    if (!activeRound || !prev || prev === status) return;
    if (prev === 'running' && status !== 'running') {
      if (open) {
        useDockPanel.setState({ tab: 'artifacts', scope: 'round', path: null, files: [] });
      } else {
        useDockPanel.setState({ path: null, files: [] });
      }
    }
  }, [activeRound?.status, activeRound?.seq, open]);

  const roundFiles = useMemo<ChangedFile[]>(
    () => collectChangedFiles((activeRound?.nodes ?? []) as Parameters<typeof collectChangedFiles>[0]),
    [activeRound],
  );
  const taskFiles = useMemo<ChangedFile[]>(
    () =>
      collectChangedFiles(
        ([...rounds.flatMap((r) => r.nodes as unknown[]), ...(live?.nodes ?? [])] as unknown[]) as Parameters<
          typeof collectChangedFiles
        >[0],
      ).slice(0, MAX_TASK_FILES),
    [rounds, live],
  );
  const resultFiles = scope === 'round' ? roundFiles : taskFiles;
  const webSuggestions = useMemo(
    () => resultFiles.filter((f) => /\.html?$/i.test(f.path)),
    [resultFiles],
  );

  const summary = useMemo<ResultSummary>(() => {
    if (!activeRound) return { status: 'idle', hasRound: false };
    return {
      status: activeRound.status,
      hasRound: true,
      time: fmtTime(activeRound.endedAt ?? activeRound.startedAt),
      duration: (() => { const d = roundRunMs(activeRound); return d ? fmtDuration(d) : undefined; })(),
      cost:
        typeof activeRound.totals?.cost_yuan === 'number'
          ? `¥${activeRound.totals.cost_yuan.toFixed(2)}`
          : undefined,
      toolCount: activeRound.totals?.tool_count,
    };
  }, [activeRound]);

  /** 网页进浏览器，其余进通用预览——一个入口只通向一个地方。 */
  const openResult = useCallback(
    (p: string) => {
      if (/\.html?$/i.test(p)) openWeb(p);
      else openFile(p);
    },
    [openWeb, openFile],
  );

  const addToChat = () => {
    if (!path) return;
    useComposerInput.getState().request(path);
    useToastStore.getState().show(t('已添加到对话输入框'), 'ok');
  };

  const onSeamDown = useCallback(
    (e: ReactPointerEvent) => {
      if (e.button !== 0) return;
      e.preventDefault();
      dragFrom.current = { x: e.clientX, w: width };
      e.currentTarget.setPointerCapture?.(e.pointerId);
    },
    [width],
  );
  const onSeamMove = useCallback(
    (e: ReactPointerEvent) => {
      const from = dragFrom.current;
      if (!from) return;
      setWidth(from.w + (from.x - e.clientX));
    },
    [setWidth],
  );
  const onSeamUp = useCallback((e: ReactPointerEvent) => {
    dragFrom.current = null;
    e.currentTarget.releasePointerCapture?.(e.pointerId);
  }, []);

  if (!open) return null;

  return (
    <aside className="dock-panel" style={{ width }} aria-label={t('结果区')}>
      <span
        className="dock-seam"
        role="separator"
        aria-orientation="vertical"
        aria-label={t('拖动调整宽度')}
        onPointerDown={onSeamDown}
        onPointerMove={onSeamMove}
        onPointerUp={onSeamUp}
        onDoubleClick={() => setWidth(DOCK_PANEL_MIN)}
      />
      <div className="dock-panel-head">
        <span className="dock-panel-title">{t(TABS.find((x) => x.id === tab)?.label ?? '结果区')}</span>
        <span className="dock-head-actions">
          <button
            type="button"
            className="dock-head-btn is-close"
            onClick={() => setOpen(false)}
            title={t('关闭结果区')}
            aria-label={t('关闭结果区')}
          >
            <Icon name="x" size={13} />
          </button>
        </span>
      </div>

      <div className="dock-main">
        <nav className={`dock-rail${railOpen ? '' : ' is-closed'}`} role="tablist" aria-label={t('结果区')}>
          {TABS.map((x) => (
            <button
              key={x.id}
              type="button"
              role="tab"
              aria-selected={tab === x.id}
              className={`dock-tab${tab === x.id ? ' on' : ''}`}
              onClick={() => setTab(x.id)}
            >
              <Icon name={x.icon} size={18} />
              <span className="dock-tab-label">{t(x.label)}</span>
            </button>
          ))}
          <button
            type="button"
            className="dock-rail-toggle"
            onClick={() => setRailOpen(!railOpen)}
            title={railOpen ? t('收起列表') : t('展开列表')}
            aria-label={railOpen ? t('收起列表') : t('展开列表')}
            aria-expanded={railOpen}
          >
            <Icon name="chevron" size={13} />
          </button>
        </nav>

        <main className="dock-body" role="tabpanel">
          {files.length > 0 && (
            <div className="dock-tabbar">
              {tabScroll.left && (
                <button type="button" className="dock-tab-scroll" title={t('向前查看页签')} aria-label={t('向前查看页签')}
                  onClick={() => tabsRef.current?.scrollBy({ left: -240, behavior: 'smooth' })}>
                  <Icon name="chevron" size={13} className="dock-scroll-left" />
                </button>
              )}
              <div
                ref={tabsRef}
                className="dock-tabs"
                role="tablist"
                onScroll={syncTabScroll}
                onWheel={(e) => {
                  const el = tabsRef.current;
                  if (!el || el.scrollWidth <= el.clientWidth) return;
                  if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) el.scrollLeft += e.deltaY;
                }}
                onPointerDown={(e) => {
                  if (e.button !== 0) return;
                  const el = tabsRef.current;
                  if (!el || el.scrollWidth <= el.clientWidth) return;
                  dragRef.current = { x: e.clientX, left: el.scrollLeft, moved: false };
                }}
                onPointerMove={(e) => {
                  const el = tabsRef.current;
                  const d = dragRef.current;
                  if (!el || !d) return;
                  const dx = e.clientX - d.x;
                  if (Math.abs(dx) > 4) d.moved = true;
                  if (d.moved) el.scrollLeft = d.left - dx;
                }}
                onPointerUp={() => { dragRef.current = null; }}
                onPointerCancel={() => { dragRef.current = null; }}
                onClickCapture={(e) => {
                  if (dragRef.current?.moved) {
                    e.preventDefault();
                    e.stopPropagation();
                    dragRef.current = null;
                  }
                }}
              >
                {files.map((f) => (
                  <span
                    key={f}
                    className={`dock-file-tab${f === path ? ' on' : ''}`}
                    onContextMenu={(e) =>
                      openFileActions(e, f, {
                        chat: true,
                        onClose: () => closeFile(f),
                        ...(files.length > 1 ? { onCloseOthers: () => closeOtherFiles(f) } : {}),
                      })
                    }
                  >
                    <button type="button" className="dft-name" onClick={() => selectFile(f)} title={f}>
                      {baseName(f)}
                    </button>
                    <button type="button" className="dft-x" onClick={() => closeFile(f)} title={t('关闭')} aria-label={t('关闭')}>
                      <Icon name="x" size={22} />
                    </button>
                  </span>
                ))}
              </div>
              {tabScroll.right && (
                <button type="button" className="dock-tab-scroll" title={t('向后查看页签')} aria-label={t('向后查看页签')}
                  onClick={() => tabsRef.current?.scrollBy({ left: 240, behavior: 'smooth' })}>
                  <Icon name="chevron" size={13} />
                </button>
              )}
              <span className="dock-tab-actions">
                <button
                  type="button"
                  className="dock-act"
                  disabled={!path}
                  onClick={() => { if (path) void revealInFolder(path); }}
                  title={t('打开所在文件夹')}
                  aria-label={t('打开所在文件夹')}
                >
                  <Icon name="folder" size={13} />
                </button>
                <button
                  type="button"
                  className="dock-act"
                  disabled={!path}
                  onClick={() => { if (path) void openPathExternal(path); }}
                  title={t('在外部打开')}
                  aria-label={t('在外部打开')}
                >
                  <Icon name="external" size={13} />
                </button>
                <button
                  type="button"
                  className="dock-act"
                  disabled={!path}
                  onClick={addToChat}
                  title={t('添加到对话')}
                  aria-label={t('添加到对话')}
                >
                  <Icon name="compose" size={13} />
                </button>
                {path && <CopyButton text={path} className="dock-act" title={t('复制路径')} />}
                <button
                  type="button"
                  className="dock-act"
                  disabled={!path}
                  onClick={(e) => { if (path) openFileActions(e, path, { chat: true }); }}
                  title={t('更多操作')}
                  aria-label={t('更多操作')}
                >
                  <Icon name="more" size={13} />
                </button>
              </span>
            </div>
          )}

          {tab === 'todo' ? (
            <Suspense fallback={<p className="dock-msg">{t('加载中…')}</p>}>
              <TodoPanel />
            </Suspense>
          ) : tab === 'project' ? (
            <Suspense fallback={<p className="dock-msg">{t('加载中…')}</p>}>
              <ProjectPanel />
            </Suspense>
          ) : tab === 'web' ? (
            <Suspense fallback={<p className="dock-msg">{t('加载中…')}</p>}>
              <WebBrowser suggestions={webSuggestions} />
            </Suspense>
          ) : path ? (
            <FilePreview path={path} onOpenPath={openResult} chat />
          ) : (
            <Suspense fallback={<p className="dock-msg">{t('加载中…')}</p>}>
              {tab === 'artifacts' && (
                <ArtifactsPanel files={resultFiles} summary={summary} scope={scope} onScope={setScope} onOpen={openResult} />
              )}
              {tab === 'files' && <FilesPanel activePath={path} onOpen={openResult} />}
              {tab === 'changes' && <ChangesPanel files={resultFiles} summary={summary} onOpen={openResult} />}
            </Suspense>
          )}
        </main>
      </div>
      {actionsMenu}
    </aside>
  );
}

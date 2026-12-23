import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { MouseEvent as ReactMouseEvent, ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { invoke } from '@tauri-apps/api/core';
import { Icon } from './icons';
import { useT } from '../i18n';
import { openPathExternal, revealInFolder } from '../lib/openExternal';
import { useToastStore } from '../store/toastStore';
import { useComposerInput } from '../../features/chat/store/composerInputStore';
import { usePreviewView, ZOOM_STEP } from './previewView';
import './file-menu.css';

/**
 * 文件操作菜单（WorkBuddy 对齐）—— 右侧结果区的「⋯」按钮与右键共用这一份：
 *
 *   打开所在文件夹 / 在独立窗口打开 / 在默认应用打开 / 复制路径
 *   ──
 *   添加到对话（仅结果区场景；独立预览窗口没有输入框）
 *   另存为
 *   ──
 *   查找页面内容 / 缩放 − n% + ⛶ / 复制 Markdown   ← 仅 Markdown 预览
 *
 * 缩放与查找的实际状态由预览本体（FilePreview）经 previewView store 持有，
 * 菜单只是入口。目录条目仍只给「打开所在文件夹 / 复制路径」。
 */

export interface FileActionsOpts {
  /** 结果区场景：提供「添加到对话」。独立预览窗口不传。 */
  chat?: boolean;
  /** 文件页签场景：关闭这个页签。 */
  onClose?: () => void;
  /** 文件页签场景：关闭除它之外的页签（只有一个页签时不要传）。 */
  onCloseOthers?: () => void;
}

interface Target {
  path: string;
  x: number;
  y: number;
  opts: FileActionsOpts;
}

const MARKDOWN_FILE = /\.(md|markdown)$/i;
const BROWSER_FILE = /\.(html?|xhtml|svg)$/i;

function copyText(text: string, okMsg: string, t: (zh: string) => string): void {
  void navigator.clipboard.writeText(text).then(
    () => useToastStore.getState().show(okMsg, 'ok'),
    () => useToastStore.getState().show(t('复制失败'), 'error'),
  );
}

export function useFileActionsMenu(): {
  actionsMenu: ReactNode;
  openFileActions: (e: ReactMouseEvent, path: string, opts?: FileActionsOpts) => void;
} {
  const [target, setTarget] = useState<Target | null>(null);
  const openFileActions = useCallback(
    (e: ReactMouseEvent, path: string, opts?: FileActionsOpts) => {
      const p = path?.trim();
      if (!p) return;
      // 按钮点击不阻止默认（无默认行为可阻止）；右键场景由调用方先行 preventDefault。
      setTarget({ path: p, x: e.clientX, y: e.clientY, opts: opts ?? {} });
    },
    [],
  );
  const dismiss = useCallback(() => setTarget(null), []);
  return {
    openFileActions,
    actionsMenu: target
      ? createPortal(<FileActionsMenu target={target} onDismiss={dismiss} />, document.body)
      : null,
  };
}

function FileActionsMenu({ target, onDismiss }: { target: Target; onDismiss: () => void }) {
  const t = useT();
  const ref = useRef<HTMLUListElement>(null);
  const [pos, setPos] = useState({ left: target.x, top: target.y, ready: false });
  const zoom = usePreviewView((s) => s.zoom);
  const kind = usePreviewView((s) => s.kind);
  const source = usePreviewView((s) => s.source);

  // 先按点击点渲染（不可见），量出真实尺寸后夹回视口内 —— 菜单永远不超出窗口边缘。
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const m = 8;
    setPos({
      left: Math.max(m, Math.min(target.x, window.innerWidth - r.width - m)),
      top: Math.max(m, Math.min(target.y, window.innerHeight - r.height - m)),
      ready: true,
    });
  }, [target]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onDismiss();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onDismiss();
    };
    document.addEventListener('mousedown', onDown, true);
    document.addEventListener('keydown', onKey, true);
    window.addEventListener('blur', onDismiss);
    window.addEventListener('resize', onDismiss);
    window.addEventListener('scroll', onDismiss, true);
    return () => {
      document.removeEventListener('mousedown', onDown, true);
      document.removeEventListener('keydown', onKey, true);
      window.removeEventListener('blur', onDismiss);
      window.removeEventListener('resize', onDismiss);
      window.removeEventListener('scroll', onDismiss, true);
    };
  }, [onDismiss]);

  const run = (fn: () => void) => (e: ReactMouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    onDismiss();
    fn();
  };
  // 缩放行不关菜单：连续加减是常态，关了反而打断。
  const stay = (e: ReactMouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
  };

  const { path, opts } = target;
  const isMd = MARKDOWN_FILE.test(path);
  // 目录条目（以分隔符结尾 / 无扩展名的盘符路径）只给文件夹与复制路径。
  const looksDir = /[\\/]$/.test(path) || /^[A-Za-z]:\\?$/.test(path);

  const openStandalone = () => {
    void invoke('open_file_window', { path })
      .catch((e) => useToastStore.getState().show(String(e), 'error'));
  };
  const saveAs = () => {
    void invoke<string | null>('save_file_as', { path }).then((dest) => {
      if (dest) useToastStore.getState().show(t('已保存到 {p}', { p: dest }), 'ok');
    }).catch((e) => useToastStore.getState().show(String(e), 'error'));
  };
  const addToChat = () => {
    useComposerInput.getState().request(path);
    useToastStore.getState().show(t('已添加到对话输入框'), 'ok');
  };
  const copyMarkdown = () => {
    if (!source) {
      useToastStore.getState().show(t('内容还没加载完'), 'error');
      return;
    }
    copyText(source, t('已复制 Markdown'), t);
  };

  return (
    <ul
      ref={ref}
      className="ctx-menu file-menu file-actions"
      role="menu"
      style={{ left: pos.left, top: pos.top, visibility: pos.ready ? 'visible' : 'hidden' }}
      onContextMenu={(e) => e.preventDefault()}
      onClick={(e) => e.stopPropagation()}
    >
      <li className="ctx-item" role="menuitem" onClick={run(() => { void revealInFolder(path); })}>
        <Icon name="folder" size={15} />
        {t('打开所在文件夹')}
      </li>
      {!looksDir && (
        <li className="ctx-item" role="menuitem" onClick={run(openStandalone)}>
          <Icon name="window" size={15} />
          {t('在独立窗口打开')}
        </li>
      )}
      {!looksDir && (
        <li className="ctx-item" role="menuitem" onClick={run(() => { void openPathExternal(path); })}>
          <Icon name={BROWSER_FILE.test(path) ? 'globe' : 'external'} size={15} />
          {t('在默认应用打开')}
        </li>
      )}
      <li
        className="ctx-item"
        role="menuitem"
        onClick={run(() => copyText(path, t('已复制路径'), t))}
      >
        <Icon name="copy" size={15} />
        {t('复制路径')}
      </li>

      {opts.chat && (
        <>
          <li className="ctx-sep" aria-hidden />
          <li className="ctx-item" role="menuitem" onClick={run(addToChat)}>
            <Icon name="compose" size={15} />
            {t('添加到对话')}
          </li>
        </>
      )}

      {!looksDir && (
        <>
          <li className="ctx-sep" aria-hidden />
          <li className="ctx-item" role="menuitem" onClick={run(saveAs)}>
            <Icon name="save" size={15} />
            {t('另存为')}
          </li>
        </>
      )}

      {isMd && kind === 'markdown' && (
        <>
          <li className="ctx-sep" aria-hidden />
          <li
            className="ctx-item"
            role="menuitem"
            onClick={run(() => usePreviewView.getState().setFindOpen(true))}
          >
            <Icon name="search" size={15} />
            {t('查找页面内容')}
          </li>
          <li className="ctx-item fp-zoom-row" role="menuitem" onClick={stay}>
            <Icon name="search" size={15} className="fp-zoom-lead" />
            <span className="fp-zoom-label">{t('缩放')}</span>
            <span className="fp-zoom-ctl">
              <button
                type="button"
                onClick={(e) => { e.stopPropagation(); usePreviewView.getState().nudgeZoom(-ZOOM_STEP); }}
                title={t('缩小')}
                aria-label={t('缩小')}
              >
                −
              </button>
              <span className="fp-zoom-pct">{zoom}%</span>
              <button
                type="button"
                onClick={(e) => { e.stopPropagation(); usePreviewView.getState().nudgeZoom(ZOOM_STEP); }}
                title={t('放大')}
                aria-label={t('放大')}
              >
                +
              </button>
              <button
                type="button"
                onClick={(e) => { e.stopPropagation(); usePreviewView.getState().resetZoom(); }}
                title={t('重置缩放')}
                aria-label={t('重置缩放')}
              >
                <Icon name="maximize" size={12} />
              </button>
            </span>
          </li>
          <li className="ctx-item" role="menuitem" onClick={run(copyMarkdown)}>
            <Icon name="doc" size={15} />
            {t('复制 Markdown')}
          </li>
        </>
      )}

      {opts.onClose && <li className="ctx-sep" aria-hidden />}
      {opts.onClose && (
        <li className="ctx-item" role="menuitem" onClick={run(opts.onClose)}>
          <Icon name="x" size={15} />
          {t('关闭页签')}
        </li>
      )}
      {opts.onCloseOthers && (
        <li className="ctx-item" role="menuitem" onClick={run(opts.onCloseOthers)}>
          {t('关闭其他页签')}
        </li>
      )}
    </ul>
  );
}

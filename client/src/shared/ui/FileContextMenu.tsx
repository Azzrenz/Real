import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { MouseEvent as ReactMouseEvent, ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from './icons';
import { useT } from '../i18n';
import { openPathExternal, revealInFolder } from '../lib/openExternal';
import { useToastStore } from '../store/toastStore';
import './file-menu.css';

/**
 * 文件右键菜单 —— 全应用一份，精简到「真正会用到的动作」：
 *
 *   - 在默认应用打开（HTML / SVG 这类浏览器文件显示为「在外部浏览器打开」——同一件事按语义换个说法，
 *     跟 WorkBuddy 的产物卡一致，不并列摆两条重复项）
 *   - 打开所在文件夹
 *   - 复制路径
 *   - ──（仅页签场景）关闭页签 / 关闭其他页签
 *
 * 不做的：另存为（本地文件本来就在盘上）、分享/上传云端（Real 没有这套云服务）、「在独立窗口打开」
 * （Real 的预览就在右侧结果区里）。目录条目不提供「默认应用打开」。
 *
 * 挂在 body 上（portal），并按视口夹紧位置；点外面 / Esc / 任意滚动 / 失焦都关闭。
 */

export interface FileMenuOptions {
  /** 目录条目：只给「打开所在文件夹 / 复制路径」。 */
  dir?: boolean;
  /** 文件页签场景：关闭这个页签。 */
  onClose?: () => void;
  /** 文件页签场景：关闭除它之外的页签（只有一个页签时不要传）。 */
  onCloseOthers?: () => void;
}

interface Target {
  path: string;
  x: number;
  y: number;
  opts: FileMenuOptions;
}

const BROWSER_FILE = /\.(html?|xhtml|svg)$/i;

function copyPath(path: string, t: (zh: string) => string): void {
  void navigator.clipboard.writeText(path).then(
    () => useToastStore.getState().show(t('已复制路径'), 'ok'),
    () => useToastStore.getState().show(t('复制失败'), 'error'),
  );
}

export function useFileMenu(): {
  fileMenu: ReactNode;
  openFileMenu: (e: ReactMouseEvent, path: string, opts?: FileMenuOptions) => void;
} {
  const [target, setTarget] = useState<Target | null>(null);
  const openFileMenu = useCallback(
    (e: ReactMouseEvent, path: string, opts?: FileMenuOptions) => {
      e.preventDefault();
      e.stopPropagation();
      const p = path?.trim();
      if (!p) return;
      setTarget({ path: p, x: e.clientX, y: e.clientY, opts: opts ?? {} });
    },
    [],
  );
  const dismiss = useCallback(() => setTarget(null), []);
  return {
    openFileMenu,
    fileMenu: target ? createPortal(<FileContextMenu target={target} onDismiss={dismiss} />, document.body) : null,
  };
}

function FileContextMenu({ target, onDismiss }: { target: Target; onDismiss: () => void }) {
  const t = useT();
  const ref = useRef<HTMLUListElement>(null);
  const [pos, setPos] = useState({ left: target.x, top: target.y, ready: false });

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

  const { path, opts } = target;
  const isDir = !!opts.dir;
  const inBrowser = !isDir && BROWSER_FILE.test(path);

  return (
    <ul
      ref={ref}
      className="ctx-menu file-menu"
      role="menu"
      style={{ left: pos.left, top: pos.top, visibility: pos.ready ? 'visible' : 'hidden' }}
      onContextMenu={(e) => e.preventDefault()}
      onClick={(e) => e.stopPropagation()}
    >
      {!isDir && (
        <li
          className="ctx-item"
          role="menuitem"
          onClick={run(() => {
            void openPathExternal(path);
          })}
        >
          <Icon name={inBrowser ? 'globe' : 'external'} size={15} />
          {inBrowser ? t('在外部浏览器打开') : t('在默认应用打开')}
        </li>
      )}
      <li
        className="ctx-item"
        role="menuitem"
        onClick={run(() => {
          void revealInFolder(path);
        })}
      >
        <Icon name="folder" size={15} />
        {t('打开所在文件夹')}
      </li>
      <li className="ctx-item" role="menuitem" onClick={run(() => copyPath(path, t))}>
        <Icon name="copy" size={15} />
        {t('复制路径')}
      </li>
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

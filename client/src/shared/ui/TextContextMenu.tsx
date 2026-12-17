import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { MouseEvent as ReactMouseEvent, ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from './icons';
import type { IconName } from './icons';
import { useT } from '../i18n';
import './file-menu.css';

/** 通用右键菜单：非文件条目（文本、模型名、待办、经验、网页地址…）共用一份。 */
export interface TextMenuItem {
  label: string;
  icon?: string;
  run: () => void;
  danger?: boolean;
  separatorBefore?: boolean;
}

interface Target {
  items: TextMenuItem[];
  x: number;
  y: number;
}

export function useTextMenu(): {
  textMenu: ReactNode;
  openTextMenu: (e: ReactMouseEvent, items: TextMenuItem[]) => void;
} {
  const [target, setTarget] = useState<Target | null>(null);
  const openTextMenu = useCallback((e: ReactMouseEvent, items: TextMenuItem[]) => {
    if (!items.length) return;
    e.preventDefault();
    e.stopPropagation();
    setTarget({ items, x: e.clientX, y: e.clientY });
  }, []);
  const dismiss = useCallback(() => setTarget(null), []);
  return {
    openTextMenu,
    textMenu: target ? createPortal(<TextMenu target={target} onDismiss={dismiss} />, document.body) : null,
  };
}

function TextMenu({ target, onDismiss }: { target: Target; onDismiss: () => void }) {
  const t = useT();
  const ref = useRef<HTMLUListElement>(null);
  const [pos, setPos] = useState({ left: target.x, top: target.y, ready: false });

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
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') onDismiss(); };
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

  return (
    <ul
      ref={ref}
      className="ctx-menu"
      role="menu"
      style={{ left: pos.left, top: pos.top, visibility: pos.ready ? 'visible' : 'hidden' }}
      onContextMenu={(e) => e.preventDefault()}
      onClick={(e) => e.stopPropagation()}
    >
      {target.items.map((item, i) => (
        <Fragment key={`${item.label}-${i}`}>
          {item.separatorBefore && <li className="ctx-sep" aria-hidden />}
          <li
            className={`ctx-item${item.danger ? ' danger' : ''}`}
            role="menuitem"
            onClick={(e) => {
              e.preventDefault();
              e.stopPropagation();
              onDismiss();
              item.run();
            }}
          >
            {item.icon && <Icon name={item.icon as IconName} size={15} />}
            {t(item.label)}
          </li>
        </Fragment>
      ))}
    </ul>
  );
}

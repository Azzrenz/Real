// 快捷键总览：按 ? 或 Ctrl+/ 弹出，Esc / 点遮罩关闭。
// 只列真实存在的键（与代码逐条核对过）——宁可少列，不编造不存在的快捷键。

import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useT } from '../i18n';
import { Icon } from './icons';
import './shortcut-help.css';

interface Row {
  keys: string[];
  label: string;
}

export function ShortcutHelp() {
  const t = useT();
  const [open, setOpen] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      const inField = !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable);
      // Ctrl+/ 在输入框里也能用；单独的 ? 在输入框里是打字，不当快捷键。
      const slash = (e.ctrlKey || e.metaKey) && (e.key === '/' || e.code === 'Slash');
      const question = !inField && !e.ctrlKey && !e.metaKey && !e.altKey && (e.key === '?' || (e.key === '/' && e.shiftKey));
      if (slash || question) {
        e.preventDefault();
        setOpen((v) => !v);
        return;
      }
      if (open && e.key === 'Escape') {
        e.preventDefault();
        setOpen(false);
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [open]);

  if (!open) return null;

  const groups: { title: string; rows: Row[] }[] = [
    {
      title: t('对话'),
      rows: [
        { keys: ['Enter'], label: t('发送消息') },
        { keys: ['Shift', 'Enter'], label: t('换行（不发送）') },
        { keys: ['Ctrl', 'Shift', 'A'], label: t('截屏并加到附件') },
        { keys: ['↑', '↓'], label: t('模型 / 技能菜单里切换选项') },
      ],
    },
    {
      title: t('大图查看'),
      rows: [
        { keys: ['←', '→'], label: t('上一张 / 下一张') },
        { keys: ['Esc'], label: t('关闭大图或弹层') },
      ],
    },
    {
      title: t('通用'),
      rows: [
        { keys: ['?'], label: t('打开本快捷键总览') },
        { keys: ['Ctrl', '/'], label: t('打开本快捷键总览') },
        { keys: ['Esc'], label: t('关闭弹层 / 取消重命名') },
      ],
    },
  ];

  return createPortal(
    <div className="shortcut-help" onMouseDown={(e) => e.target === e.currentTarget && setOpen(false)}>
      <div className="shortcut-help-card" role="dialog" aria-modal="true" aria-label={t('快捷键')}>
        <div className="shortcut-help-head">
          <span className="shortcut-help-title">{t('快捷键')}</span>
          <button type="button" className="shortcut-help-close" onClick={() => setOpen(false)} title={t('关闭')} aria-label={t('关闭')}>
            <Icon name="x" size={15} />
          </button>
        </div>
        <div className="shortcut-help-body">
          {groups.map((g) => (
            <div key={g.title} className="shortcut-help-group">
              <div className="shortcut-help-group-title">{g.title}</div>
              {g.rows.map((r) => (
                <div key={r.label} className="shortcut-help-row">
                  <span className="shortcut-help-keys">
                    {r.keys.map((k) => <kbd key={k}>{k}</kbd>)}
                  </span>
                  <span className="shortcut-help-label">{r.label}</span>
                </div>
              ))}
            </div>
          ))}
        </div>
      </div>
    </div>,
    document.body,
  );
}

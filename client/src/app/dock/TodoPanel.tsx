import { useCallback, useEffect, useState } from 'react';
import { useT } from '../../shared/i18n';
import { http } from '../../services/http';
import { useSessionStore } from '../../features/sessions/store/sessionStore';
import { useChatStore } from '../../features/chat/store/chatStore';
import { Icon } from '../../shared/ui/icons';
import { useTextMenu } from '../../shared/ui/TextContextMenu';

interface Item {
  text: string;
  status: string;
}

/** 结果区「待办」页：本次任务的清单（模型写、模型读、你也能勾）。 */
export function TodoPanel() {
  const t = useT();
  const sid = useSessionStore((s) => s.currentId ?? '');
  const seq = useChatStore((s) => (sid ? s.terminalSeq[sid] : undefined));
  const [items, setItems] = useState<Item[]>([]);
  const [summary, setSummary] = useState('');
  const { textMenu, openTextMenu } = useTextMenu();

  const load = useCallback(async () => {
    if (!sid) return;
    try {
      const r = await http.get<{ items: Item[]; summary: string }>(
        `/api/sessions/${encodeURIComponent(sid)}/todos`,
      );
      setItems(r.items ?? []);
      setSummary(r.summary ?? '');
    } catch {
      setItems([]);
      setSummary('');
    }
  }, [sid]);

  useEffect(() => {
    void load();
  }, [load, seq]);

  const toggle = async (idx: number) => {
    const next = items.map((it, i) =>
      i === idx ? { ...it, status: it.status === 'done' ? 'todo' : 'done' } : it,
    );
    setItems(next);
    try {
      const r = await http.put<{ items: Item[]; summary: string }>(
        `/api/sessions/${encodeURIComponent(sid)}/todos`,
        next,
      );
      setItems(r.items ?? next);
      setSummary(r.summary ?? '');
    } catch {
      void load();
    }
  };

  if (!sid) return <p className="dock-msg">{t('先选一个任务')}</p>;
  return (
    <div className="panel-pad todo-panel">
      <div className="panel-head">
        <Icon name="check" size={13} />
        <span className="panel-head-title">{t('本次待办')}</span>
      </div>
      {items.length === 0 ? (
        <p className="dock-msg">{t('这个任务还没有待办清单（多步任务时模型会建）')}</p>
      ) : (
        <>
          <p className="todo-summary">{summary}</p>
          <ul className="todo-list">
            {items.map((it, i) => (
              <li
                key={`${i}-${it.text}`}
                className={`todo-item ${it.status}`}
                onContextMenu={(e) => openTextMenu(e, [
                  { label: '复制待办', icon: 'copy', run: () => void navigator.clipboard.writeText(it.text) },
                  {
                    label: it.status === 'done' ? '标记为未完成' : '标记为完成', icon: 'check',
                    run: () => void toggle(i),
                  },
                ])}
              >
                <button type="button" className="todo-check" onClick={() => void toggle(i)} aria-label={it.text}>
                  {it.status === 'done' ? <Icon name="check" size={12} /> : it.status === 'doing' ? <span className="todo-dot" /> : null}
                </button>
                <span className="todo-text">{it.text}</span>
                {it.status === 'doing' && <span className="todo-badge">{t('进行中')}</span>}
              </li>
            ))}
          </ul>
        </>
      )}
      {textMenu}
    </div>
  );
}

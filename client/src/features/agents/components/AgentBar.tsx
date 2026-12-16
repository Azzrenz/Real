// 侧栏顶部的「以谁的身份」条：一眼看见当前任务是谁在干，点开可换人、可改卡。
//
// 两种状态的语义必须分清（界面上也要看得出区别）：
//   · 已经打开任务 → 换人 = 改这个任务的归属（PATCH sessions.agent_id，立刻生效）
//   · 还没打开任务 → 换人 = 设定下一个任务用谁（本地草稿，建会话时才写进后端）

import { useEffect, useRef, useState } from 'react';
import '../agents.css';
import { useT } from '../../../shared/i18n';
import { useSessionStore } from '../../sessions/store/sessionStore';
import { agentById, useAgentStore } from '../store/agentStore';
import { AgentDialog } from './AgentDialog';

export function AgentBar() {
  const t = useT();
  const agents = useAgentStore((s) => s.agents);
  const draftAgentId = useAgentStore((s) => s.draftAgentId);
  const load = useAgentStore((s) => s.load);
  const setDraft = useAgentStore((s) => s.setDraft);
  const currentId = useSessionStore((s) => s.currentId);
  const sessions = useSessionStore((s) => s.sessions);
  const setSessionAgent = useSessionStore((s) => s.setSessionAgent);

  const [open, setOpen] = useState(false);
  const [dialog, setDialog] = useState<{ id?: string } | null>(null);
  const box = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (box.current && !box.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false);
    window.addEventListener('mousedown', close);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', close);
      window.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const session = sessions.find((s) => s.id === currentId);
  // 有任务 → 看任务绑的是谁；没任务 → 看草稿（下一个任务用谁）
  const activeId = session ? session.agent_id ?? '' : draftAgentId;
  const active = agentById(agents, activeId);
  const enabled = agents.filter((a) => a.enabled);

  const pick = async (id: string) => {
    setOpen(false);
    if (session) {
      await setSessionAgent(session.id, id);
    } else {
      setDraft(id);
    }
  };

  return (
    <div className="agent-bar" ref={box}>
      <button
        type="button"
        className="agent-chip"
        onClick={() => setOpen((v) => !v)}
        title={session ? t('这个任务由谁执行') : t('下一个任务由谁执行')}
        aria-haspopup="listbox"
        aria-expanded={open}
      >
        <span className="agent-avatar" aria-hidden>
          {active?.avatar || '◇'}
        </span>
        <span className="agent-chip-body">
          <span className="agent-chip-name">{active?.name ?? t('默认人格')}</span>
          <span className="agent-chip-hint">
            {session ? active?.role || t('当前任务') : t('下一个任务')}
          </span>
        </span>
      </button>

      {open && (
        <div className="agent-pop" role="listbox">
          <button
            type="button"
            className={`agent-opt${activeId === '' ? ' active' : ''}`}
            onClick={() => void pick('')}
          >
            <span className="agent-avatar" aria-hidden>
              ◇
            </span>
            <span className="agent-opt-body">
              <span className="agent-opt-name">{t('默认人格')}</span>
              <span className="agent-opt-role">{t('不挂身份，用全局系统提示')}</span>
            </span>
          </button>
          {enabled.map((a) => (
            <button
              key={a.id}
              type="button"
              className={`agent-opt${activeId === a.id ? ' active' : ''}`}
              onClick={() => void pick(a.id)}
            >
              <span className="agent-avatar" aria-hidden>
                {a.avatar || '◇'}
              </span>
              <span className="agent-opt-body">
                <span className="agent-opt-name">
                  {a.name}
                  {a.card_stale && <span className="agent-stale" title={t('卡被手改过，以文件为准')}>· 已手改</span>}
                </span>
                <span className="agent-opt-role">{a.role || t('没写职责')}</span>
              </span>
            </button>
          ))}
          <div className="agent-pop-foot">
            <button type="button" className="agent-pop-btn" onClick={() => { setOpen(false); setDialog({}); }}>
              {t('新建 Agent')}
            </button>
            {active && (
              <button
                type="button"
                className="agent-pop-btn"
                onClick={() => { setOpen(false); setDialog({ id: active.id }); }}
              >
                {t('改这张卡')}
              </button>
            )}
          </div>
        </div>
      )}

      {dialog && <AgentDialog agentId={dialog.id} onClose={() => setDialog(null)} />}
    </div>
  );
}

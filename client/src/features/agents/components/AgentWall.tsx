// 「选一个自己」——把 Agent 名册做成一排卡片，而不是一个下拉条。
//
// 为什么值得单独一屏：身份是这套东西的主语。下拉条回答"这个任务用谁"，
// 卡片墙回答"我有几个自己、各自在忙什么"。前者是设置项，后者是工作台的正面。
//
// 卡片上的数字都来自后端算好的账（在做的任务数、本周花费），前端不做二次统计。

import { useAgentStore } from '../store/agentStore';
import type { Agent } from '../../../services/contracts';
import type { BoardCard } from '../../../services/contracts';
import { useT } from '../../../shared/i18n';

interface Props {
  /** 本周各 Agent 的花费（来自 /api/workspace/overview 的账本） */
  byAgent: { agent_id: string; cost_yuan: number; turns: number }[];
  /** 全部任务（用来数"这个人手上几件没做完"） */
  cards: BoardCard[];
  onOpenAgent: (agentId: string) => void;
  onNewAgent: () => void;
  /** 当前打开的任务 id；空 = 没有任务，显示不了"+（拉进房间）" */
  currentSessionId: string | null;
  /** 把这个人拉进当前任务 */
  onInvite: (agentId: string) => void;
}

function yuan(v: number): string {
  if (!v) return '¥0';
  return `¥${v.toFixed(v < 1 ? 3 : 2)}`;
}

export function AgentWall({ byAgent, cards, onOpenAgent, onNewAgent, currentSessionId, onInvite }: Props) {
  const t = useT();
  const agents = useAgentStore((s) => s.agents);
  const loading = useAgentStore((s) => s.loading);

  const costOf = (id: string) => byAgent.find((a) => a.agent_id === id)?.cost_yuan ?? 0;
  const openOf = (id: string) => cards.filter((c) => c.agent_id === id).length;

  // 停用的排最后：墙是"我现在能用谁"，不是档案柜
  const ordered = [...agents].sort((a, b) => Number(b.enabled) - Number(a.enabled));
  const def = cards.filter((c) => !c.agent_id).length;

  return (
    <div className="aw">
      <div className="aw-grid">
        {ordered.map((a: Agent) => {
          const busy = openOf(a.id);
          return (
            <button
              key={a.id}
              type="button"
              className={`aw-card${a.enabled ? '' : ' off'}`}
              onClick={() => onOpenAgent(a.id)}
              title={a.role || a.name}
            >
              <span className="aw-avatar" aria-hidden>
                {a.avatar || '◇'}
              </span>
              <span className="aw-name">
                {a.name}
                {a.card_stale && <span className="aw-stale" title={t('卡被手改过，以文件为准')}>·</span>}
              </span>
              <span className="aw-role">{a.role || t('没写职责')}</span>
              <span className="aw-meta">
                <span className={busy ? 'aw-busy' : ''}>
                  {busy ? t('{n} 件在手', { n: busy }) : t('空闲')}
                </span>
                <span className="aw-cost">{yuan(costOf(a.id))}</span>
              </span>
              {currentSessionId && (
                <span
                  className="aw-invite"
                  role="button"
                  tabIndex={0}
                  title={t('拉进当前任务（多人接活）')}
                  onClick={(e) => {
                    e.stopPropagation();
                    onInvite(a.id);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.stopPropagation();
                      onInvite(a.id);
                    }
                  }}
                >
                  ＋
                </span>
              )}
            </button>
          );
        })}

        {/* 默认人格也算"一个自己"：没有卡，但它确实在干活，账也算在它头上 */}
        <button type="button" className="aw-card aw-default" onClick={() => onOpenAgent('')} title={t('默认人格')}>
          <span className="aw-avatar" aria-hidden>
            ◇
          </span>
          <span className="aw-name">{t('默认人格')}</span>
          <span className="aw-role">{t('不挂身份，用全局系统提示')}</span>
          <span className="aw-meta">
            <span className={def ? 'aw-busy' : ''}>{def ? t('{n} 件在手', { n: def }) : t('空闲')}</span>
            <span className="aw-cost">{yuan(costOf(''))}</span>
          </span>
        </button>

        <button type="button" className="aw-card aw-new" onClick={onNewAgent}>
          <span className="aw-plus" aria-hidden>
            ＋
          </span>
          <span className="aw-name">{t('新建 Agent')}</span>
          <span className="aw-role">{t('给它一个名字和一句职责')}</span>
        </button>
      </div>
      {ordered.length === 0 && !loading && (
        <div className="ws-note">{t('还没有 Agent。点右边那张卡建一个。')}</div>
      )}
    </div>
  );
}

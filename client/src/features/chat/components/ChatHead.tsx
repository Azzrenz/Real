/** 会话头：任务标题（可点开改名）+ 中栏的 HeadDock（任务列表 / 历史提问）。
 *
 *  桌面专属：手机版这一整条让位给 `MobileStatusBar`（状态 + 当前步骤 + 花费更值那 36px），
 *  HeadDock 改塞进状态条右侧的图标位，标题上移到标题栏。
 *  抽成组件只是为了让 ChatView 不再增长（它已经很长），DOM 与类名与原来逐字一致。
 */
import { HeadDock } from './HeadDock';
import type { ChatIndexItem } from './ChatHistory';
import { useSessionStore } from '../../sessions/store/sessionStore';
import { agentById, useAgentStore } from '../../agents/store/agentStore';
import { useEffect, useState } from 'react';
import { roomsApi } from '../../../services/domains/rooms';
import type { Participant } from '../../../services/contracts';
import { useT } from '../../../shared/i18n';
import { useToastStore } from '../../../shared/store/toastStore';

interface Props {
  sessionId: string;
  sessionTitle: string;
  editingTitle: boolean;
  setEditingTitle: (v: boolean) => void;
  chatIndex: ChatIndexItem[];
  onJumpChat: (msgId: string) => void;
}

export function ChatHead({
  sessionId,
  sessionTitle,
  editingTitle,
  setEditingTitle,
  chatIndex,
  onJumpChat,
}: Props) {
  const t = useT();
  // 这条任务由谁执行。房间（P2）会有多个参与者，到那时这里换成一排 chip；
  // 现在只有一个人，也要把名字摆出来 —— "谁在回话"不该靠用户回忆。
  const boundAgentId = useSessionStore(
    (s) => s.sessions.find((x) => x.id === sessionId)?.agent_id ?? '',
  );
  const agents = useAgentStore((s) => s.agents);
  const agent = agentById(agents, boundAgentId);

  // 房间里不止一个人时，显示全员（最多 3 个 + 余数）。这个列表只在切会话时取一次：
  // 拉人发生在工作台，回到会话就已经是新名单了；轮询的收益抵不上多一条长连接。
  const [parts, setParts] = useState<Participant[]>([]);
  useEffect(() => {
    let alive = true;
    setParts([]);
    roomsApi
      .list(sessionId)
      .then((r) => {
        if (alive) setParts(r.participants);
      })
      .catch(() => {
        /* 取不到就退回单人显示，不拦聊天 */
      });
    return () => {
      alive = false;
    };
  }, [sessionId]);

  /** 拉人之前只能进不能出，房间就变成单向门了。移除只在多人房里出现。 */
  const removeMember = async (id: string) => {
    try {
      await roomsApi.remove(sessionId, id);
      setParts((cur) => cur.filter((p) => p.agent_id !== id));
    } catch (e) {
      useToastStore.getState().show(e instanceof Error ? e.message : t('移除失败'), 'error');
    }
  };

  const roster: { id: string; name: string; avatar: string; role: string }[] =
    parts.length > 1
      ? parts.map((p) => ({ id: p.agent_id, name: p.name, avatar: p.avatar || '◇', role: p.role }))
      : [
          {
            id: boundAgentId,
            name: agent?.name ?? t('默认人格'),
            avatar: agent?.avatar || '◇',
            role: agent?.role ?? '',
          },
        ];
  const shown = roster.slice(0, 3);
  const rest = roster.length - shown.length;

  return (
    <div className="chat-head">
      <span className={`chat-agent${roster.length > 1 ? ' is-room' : ''}`} title={roster[0]?.role || t('默认人格')}>
        {shown.map((p) => (
          <span className="chat-agent-face" key={p.id || 'default'} title={p.role || p.name}>
            <span className="chat-agent-avatar" aria-hidden>
              {p.avatar}
            </span>
            <span className="chat-agent-name">{p.name}</span>
            {roster.length > 1 && p.id && (
              <button
                type="button"
                className="chat-agent-x"
                title={t('把 {name} 请出这间房', { name: p.name })}
                aria-label={t('把 {name} 请出这间房', { name: p.name })}
                onClick={() => void removeMember(p.id)}
              >
                ×
              </button>
            )}
          </span>
        ))}
        {rest > 0 && <span className="chat-agent-more">{t('+{n}', { n: rest })}</span>}
      </span>
      {editingTitle ? (
        <input
          className="chat-title-input"
          defaultValue={sessionTitle}
          autoFocus
          onFocus={(e) => e.currentTarget.select()}
          onBlur={() => setEditingTitle(false)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === 'Enter') {
              const v = e.currentTarget.value.trim();
              if (v && v !== sessionTitle) void useSessionStore.getState().renameSession(sessionId, v);
              setEditingTitle(false);
            }
            if (e.key === 'Escape') setEditingTitle(false);
          }}
          onClick={(e) => e.stopPropagation()}
        />
      ) : (
        <span
          className="chat-title"
          title={sessionTitle}
          onClick={() => setEditingTitle(true)}
        >
          {sessionTitle || t('新任务')}
        </span>
      )}
      <span className="spacer" />
      <HeadDock chatIndex={chatIndex} onJumpChat={onJumpChat} />
    </div>
  );
}

// Agent 身份层的前端状态：名册 + 「下一个任务用谁」+ 卡的读写。
//
// 为什么「下一个任务用谁」存在本地而不进后端：它是**还没发生**的选择，
// 没有会话可挂。一旦会话建出来，归属就落在 sessions.agent_id 上（那是真相）。

import { create } from 'zustand';
import { agentsApi } from '../../../services/domains/agents';
import type { Agent } from '../../../services/contracts';

const DRAFT_KEY = 'real.draft-agent';

function readDraft(): string {
  try {
    return localStorage.getItem(DRAFT_KEY) ?? '';
  } catch {
    return '';
  }
}

function writeDraft(id: string): void {
  try {
    if (id) localStorage.setItem(DRAFT_KEY, id);
    else localStorage.removeItem(DRAFT_KEY);
  } catch {
    /* 存储不可用：只影响下次打开时的默认选择 */
  }
}

interface AgentState {
  agents: Agent[];
  loading: boolean;
  error: string | null;
  /** 下一个新任务用谁（空 = 默认人格）。 */
  draftAgentId: string;

  load: () => Promise<void>;
  setDraft: (id: string) => void;
  createAgent: (input: { id?: string; name: string; role?: string; avatar?: string; body?: string }) => Promise<string>;
  saveCard: (id: string, raw: string) => Promise<void>;
  setEnabled: (id: string, enabled: boolean) => Promise<void>;
  removeAgent: (id: string) => Promise<void>;
}

export const useAgentStore = create<AgentState>((set, get) => ({
  agents: [],
  loading: false,
  error: null,
  draftAgentId: readDraft(),

  load: async () => {
    set({ loading: true, error: null });
    try {
      const res = await agentsApi.list();
      const agents = res.agents ?? [];
      // 草稿选择可能已被删：回落到默认人格，别让界面显示一个不存在的身份
      let draft = get().draftAgentId;
      if (draft && !agents.some((a) => a.id === draft && a.enabled)) {
        draft = '';
        writeDraft('');
      }
      set({ agents, draftAgentId: draft, loading: false });
    } catch (e) {
      set({ loading: false, error: e instanceof Error ? e.message : String(e) });
    }
  },

  setDraft: (id) => {
    writeDraft(id);
    set({ draftAgentId: id });
  },

  createAgent: async (input) => {
    const res = await agentsApi.create(input);
    await get().load();
    return res.agent.id;
  },

  saveCard: async (id, raw) => {
    await agentsApi.saveCard(id, raw);
    await get().load();
  },

  setEnabled: async (id, enabled) => {
    await agentsApi.setEnabled(id, enabled);
    await get().load();
  },

  removeAgent: async (id) => {
    await agentsApi.remove(id);
    if (get().draftAgentId === id) {
      writeDraft('');
      set({ draftAgentId: '' });
    }
    await get().load();
  },
}));

/** 按 id 找 Agent（找不到 = 默认人格，界面直接用这个判据，不再维护第二份映射）。 */
export function agentById(agents: Agent[], id: string | undefined): Agent | undefined {
  if (!id) return undefined;
  return agents.find((a) => a.id === id);
}

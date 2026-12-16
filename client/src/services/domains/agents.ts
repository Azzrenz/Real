
import { http } from '../http';
import { EP } from '../endpoints';
import type { Agent, AgentCardDoc, CardVersion } from '../contracts';

/** 身份层：卡是真相源。改人格 = 改卡（`saveCard`），改名/换头像也一样。 */
export const agentsApi = {
  list: () => http.get<{ agents: Agent[] }>(EP.agents.list()),

  create: (body: { id?: string; name: string; role?: string; avatar?: string; body?: string }) =>
    http.post<{ agent: { id: string; name: string; role: string } }>(EP.agents.create(), body),

  card: (id: string) => http.get<AgentCardDoc>(EP.agents.card(id)),

  saveCard: (id: string, raw: string) =>
    http.put<{ ok: boolean; card: { name: string; role: string } }>(EP.agents.card(id), { raw }),

  setEnabled: (id: string, enabled: boolean) =>
    http.post<{ ok: boolean; enabled: boolean }>(EP.agents.enabled(id), { enabled }),

  remove: (id: string) => http.delete<{ ok: boolean }>(EP.agents.remove(id)),

  /** 修订史：每次改卡前自动存一份旧版（新的在前） */
  history: (id: string) => http.get<{ versions: CardVersion[] }>(EP.agents.history(id)),

  historyItem: (id: string, stamp: string) =>
    http.get<{ stamp: string; raw: string }>(EP.agents.historyItem(id, stamp)),
};

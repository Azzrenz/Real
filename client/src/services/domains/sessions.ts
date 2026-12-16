
import { http } from '../http';
import { EP } from '../endpoints';
import type { Session, SessionDetail, SseEvent } from '../contracts';

export const sessionsApi = {
  list: () => http.get<{ sessions: Session[] }>(EP.sessions.list()),

  create: (title: string, systemPrompt: string, agentId = '') =>
    http.post<{ session: Session }>(EP.sessions.create(), {
      title,
      system_prompt: systemPrompt,
      agent_id: agentId,
    }),

  detail: (id: string, withEvents = false) =>
    http.get<SessionDetail>(EP.sessions.detail(id, withEvents)),

  rename: (id: string, title: string) =>
    http.patch<{ session: Session }>(EP.sessions.patch(id), { title }),

  /** Bind (or unbind, with `''`) the agent this task runs as. */
  setAgent: (id: string, agentId: string) =>
    http.patch<{ session: Session }>(EP.sessions.patch(id), { agent_id: agentId }),

  remove: (id: string) => http.delete<{ deleted: boolean; id: string }>(EP.sessions.remove(id)),

  thinking: (id: string, from: number, to: number) =>
    http.get<{ text: string; len: number }>(EP.sessions.thinking(id, from, to)),

  /** Page back through events ("load earlier"): pass the seq of the earliest loaded one. */
  events: (id: string, before: number) =>
    http.get<{ events: SseEvent[]; has_earlier: boolean }>(EP.sessions.events(id, before)),
};

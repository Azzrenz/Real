
import { http } from '../http';
import { EP } from '../endpoints';
import type { Participant } from '../contracts';

/** 房间成员：谁在这间房里。谁先说话不归这里管（后端 speaker.rs 算）。 */
export const roomsApi = {
  list: (sessionId: string) =>
    http.get<{ participants: Participant[]; kind: string }>(EP.sessions.participants(sessionId)),

  add: (sessionId: string, agentId: string) =>
    http.post<{ ok: boolean; participants: number; kind: string }>(
      EP.sessions.participants(sessionId),
      { agent_id: agentId },
    ),

  remove: (sessionId: string, agentId: string) =>
    http.delete<{ ok: boolean; participants: number; kind: string }>(
      EP.sessions.participant(sessionId, agentId),
    ),
};

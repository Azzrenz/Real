
import { http } from '../http';
import { EP } from '../endpoints';
import type { WorkspaceOverview } from '../contracts';

export const workspaceApi = {
  /** 今日 / 看板 / 账本 / 历史，一次取全（四个请求会各自闪烁）。 */
  overview: () => http.get<WorkspaceOverview>(EP.workspace.overview()),

  /** 拖一栏：只改 board，不动 updated_at（拖动是整理，不是进展）。 */
  setBoard: (sessionId: string, board: string) =>
    http.post<{ ok: boolean; board: string }>(EP.sessions.board(sessionId), { board }),
};

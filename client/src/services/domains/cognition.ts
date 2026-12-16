import { http } from '../http';
import { EP } from '../endpoints';

/**
 * 项目进度卡（交接班）。
 *
 * 三段语义（阶段 / 接下来 / 规矩）可写；`recent` 是每轮自动追加的事实记录，
 * 只读 —— 服务端也拒收，所以这里不提供写它的入口。
 * `stale` 是"引用了、且那个文件已经改过"的条目：只做标记，不改原文。
 */
export interface CognitionStale {
  text: string;
  path: string;
  /** changed = 引用的文件改过；missing = 文件已不存在 */
  reason: 'changed' | 'missing';
}

export interface CognitionView {
  workspace: string;
  path: string;
  exists: boolean;
  stage: string;
  recent: string[];
  next: string[];
  rules: string[];
  stale: CognitionStale[];
}

export interface CognitionPatch {
  session_id: string;
  stage?: string;
  next?: string[];
  rules?: string[];
}

export const cognitionApi = {
  get: (sessionId: string) => http.get<CognitionView>(EP.cognition.get(sessionId)),
  put: (patch: CognitionPatch) => http.put<CognitionView & { ok: boolean }>(EP.cognition.put(), patch),
  /** 我确认过了：按当前代码重取指纹，清掉过期标记（不改任何文本）。 */
  rebase: (sessionId: string) =>
    http.post<CognitionView & { ok: boolean }>(EP.cognition.rebase(), { session_id: sessionId }),
};

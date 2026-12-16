// 养成层（P4）：候选经验与上下文占比。
//
// 采纳/忽略都必须打到后端：技能要真写盘、记忆要真落库，前端不自己判断"成功了"。
import { http } from '../http';
import { EP } from '../endpoints';
import type { ContextUsage, GrowthCandidate, GrowthProfile } from '../contracts';

export const growthApi = {
  /** 全库待定候选（工作台卡片用） */
  pending: () =>
    http.get<{ candidates: GrowthCandidate[]; recent_adopted: GrowthCandidate[] }>(EP.growth.pending()),

  /** 某个任务的候选账（含已采纳/已忽略） */
  session: (sessionId: string) =>
    http.get<{ candidates: GrowthCandidate[]; pending: number; adopted: number }>(
      EP.growth.session(sessionId),
    ),

  /** 采纳：技能写入技能库，记忆写入跨会话记忆（服务端落盘，前端只报结果） */
  adopt: (id: number) =>
    http.post<{ ok: boolean; status: string; kind: string; adopted_ref: string }>(
      EP.growth.adopt(id),
      {},
    ),

  /** 忽略：只改状态，留痕（下次复盘知道这条被否过） */
  reject: (id: number) =>
    http.post<{ ok: boolean; status: string }>(EP.growth.reject(id), {}),

  /** 上下文占比：来自每轮真正发出去的那一帧，字节与占比都是实数 */
  contextUsage: (sessionId: string) => http.get<ContextUsage>(EP.growth.contextUsage(sessionId)),

  /** 「像你几分」：采纳数、卡里的口径/语料、归你的记忆、前缀占比 */
  profile: () => http.get<GrowthProfile>(EP.growth.profile()),
};

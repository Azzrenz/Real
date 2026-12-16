import type { Round } from '../../types';

export function staleForLive(live: Pick<Round, 'startedAt'> | null, eventTs?: string): boolean {
  if (!live?.startedAt || !eventTs) return false;
  const lt = Date.parse(live.startedAt);
  const et = Date.parse(eventTs);
  return !Number.isNaN(lt) && !Number.isNaN(et) && et < lt;
}

/**
 * 一轮的耗时 = 结束事件时间 − 开始时间。
 * 必须用**事件自带的时间戳**，不能用 Date.now()：打开旧任务/回放历史事件时，
 * `complete` / `cancelled` / `error` 处理器会把几十天前的轮次重新走一遍，
 * 用当前时间减旧 startedAt 就会把「几小时」算成「1223 小时」。
 * 只有事件没带时间戳（纯本地实时收尾）才退回当前时间。
 */
export function runMsOf(live: Pick<Round, 'startedAt'> | null, endTs?: string): number | undefined {
  if (!live?.startedAt) return undefined;
  const s = Date.parse(live.startedAt);
  if (!Number.isFinite(s)) return undefined;
  const e = endTs ? Date.parse(endTs) : NaN;
  return Math.max(0, (Number.isFinite(e) ? e : Date.now()) - s);
}

/**
 * 展示用的轮次耗时：优先用 startedAt → endedAt（都是事件时间戳，回放也正确），
 * 旧缓存里被 Date.now() 算坏的 metrics.runMs 不再优先采信。
 */
export function roundRunMs(
  r: Pick<Round, 'startedAt' | 'endedAt' | 'metrics'>,
): number | undefined {
  const s = Date.parse(r.startedAt ?? '');
  const e = Date.parse(r.endedAt ?? '');
  if (Number.isFinite(s) && Number.isFinite(e) && e >= s) return e - s;
  return r.metrics?.runMs;
}

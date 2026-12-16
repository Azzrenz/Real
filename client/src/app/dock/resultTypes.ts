/** 一轮任务结束后的定格摘要，产物 / 变更 / 网页三页共用。 */
export interface ResultSummary {
  status: 'running' | 'completed' | 'error' | 'cancelled' | 'interrupted' | 'idle';
  time?: string;
  duration?: string;
  cost?: string;
  toolCount?: number;
  hasRound: boolean;
}

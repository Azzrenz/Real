import { useT } from '../../shared/i18n';
import type { ResultSummary } from './resultTypes';

/** 产物 / 变更 / 网页三页共用的一行完成态摘要，避免三处各写一遍状态词。 */
export function ResultSummaryBar({ summary }: { summary: ResultSummary }) {
  const t = useT();
  if (!summary.hasRound) return null;

  const label =
    summary.status === 'completed' ? t('已完成')
      : summary.status === 'running' ? t('进行中')
        : summary.status === 'error' ? t('失败')
          : summary.status === 'cancelled' || summary.status === 'interrupted' ? t('已停止') : '';

  return (
    <div className="result-summary">
      {label && <span className="result-status" data-status={summary.status}>{label}</span>}
      {summary.time && <span>{summary.time}</span>}
      {summary.duration && <span>{t('用时 {d}', { d: summary.duration })}</span>}
      {summary.cost && <span>{t('花费 {c}', { c: summary.cost })}</span>}
      {!!summary.toolCount && <span>{t('{n} 次工具', { n: summary.toolCount })}</span>}
    </div>
  );
}

// 养成层（P4）：等点头的经验 + 这一轮上下文被谁占掉。
//
// 两块都只读后端算好的账：候选的「采纳/忽略」打到养成接口（服务端真落盘），
// 占比来自每轮真正发出去的那一帧。前端不做估算，也不自己改状态。

import { useCallback, useEffect, useState } from 'react';
import { growthApi } from '../../services/domains/growth';
import type { ContextUsage, GrowthCandidate, GrowthProfile } from '../../services/contracts';
import { useT } from '../../shared/i18n';
import { useToastStore } from '../../shared/store/toastStore';
import './growth.css';

/** 段的显示顺序与配色（顺序即堆叠顺序）。颜色全走既有 token，不新造色。 */
const SEGMENTS: { key: string; label: string; color: string }[] = [
  { key: 'shared_prefix', label: '共用前缀', color: '--hl-string' },
  { key: 'tools', label: '工具定义', color: '--hl-func' },
  { key: 'history', label: '对话历史', color: '--file-fg' },
  { key: 'tool_output', label: '工具回执', color: '--hl-type' },
  { key: 'reasoning', label: '推理', color: '--hl-keyword' },
  { key: 'call_defs', label: '调用参数', color: '--faint' },
];

const KINDS={
  skill: { cls: 'is-skill', label: '技能' },
  memory: { cls: 'is-memory', label: '记忆' },
  rule: { cls: 'is-rule', label: '口径' },
} as const;

function kindClass(kind: string): string {
  return KINDS[kind as keyof typeof KINDS]?.cls ?? 'is-memory';
}

function kindLabel(kind: string, t: (k: string) => string): string {
  const label = KINDS[kind as keyof typeof KINDS]?.label;
  return label ? t(label) : kind;
}

function kb(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

function shortTime(iso: string): string {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(11, 16);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${p(d.getHours())}:${p(d.getMinutes())}`;
}

export function GrowthPanel({ currentSessionId }: { currentSessionId: string | null }) {
  const t = useT();
  const showToast = useToastStore((s) => s.show);
  const [pending, setPending] = useState<GrowthCandidate[]>([]);
  const [adopted, setAdopted] = useState<GrowthCandidate[]>([]);
  const [ctx, setCtx] = useState<ContextUsage | null>(null);
  const [profile, setProfile] = useState<GrowthProfile | null>(null);
  const [busy, setBusy] = useState<number | null>(null);
  const [err, setErr] = useState('');

  const load = useCallback(async () => {
    try {
      const res = await growthApi.pending();
      setPending(res.candidates ?? []);
      setAdopted(res.recent_adopted ?? []);
      setErr('');
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    }
    // 画像单独取：它挂了不该把候选列表一起标红
    try {
      setProfile(await growthApi.profile());
    } catch {
      setProfile(null);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (!currentSessionId) {
      setCtx(null);
      return;
    }
    let alive = true;
    growthApi
      .contextUsage(currentSessionId)
      .then((v) => alive && setCtx(v))
      .catch(() => alive && setCtx(null));
    return () => {
      alive = false;
    };
  }, [currentSessionId]);

  const act = async (c: GrowthCandidate, adopt: boolean) => {
    setBusy(c.id);
    try {
      if (adopt) {
        const r = await growthApi.adopt(c.id);
        showToast(t('已采纳：{name} → {ref}', { name: c.name, ref: r.adopted_ref }), 'ok');
      } else {
        await growthApi.reject(c.id);
        showToast(t('已忽略：{name}', { name: c.name }), 'ok');
      }
      await load();
    } catch (e) {
      showToast(e instanceof Error ? e.message : t('操作失败'), 'error');
    } finally {
      setBusy(null);
    }
  };

  const latest = ctx?.latest ?? null;
  const segs = latest?.segments ?? [];
  const hasCtx = segs.some((s) => s.bytes > 0);
  const series = ctx?.series ?? [];
  const seriesMax = Math.max(...series.map((s) => s.total_bytes), 1);
  const adoptedTotal = Object.values(profile?.adopted ?? {}).reduce((a, b) => a + b, 0);
  const rulesTotal = (profile?.agents ?? []).reduce((a, x) => a + x.rules, 0);
  const prefixPct = profile?.prefix ? Math.round(profile.prefix.share * 100) : null;

  return (
    <div className="gw">
      {/* ── 左：等点头的经验 ── */}
      <div className="gw-col">
        <div className="gw-sub-head">
          {t('等你点头的经验')}
          <span className="gw-hint">
            {pending.length > 0 ? t('{n} 条待定', { n: pending.length }) : t('采纳才进技能库/记忆')}
          </span>
        </div>

        {err && <div className="gw-note">{t('读取失败：{msg}', { msg: err })}</div>}
        {!err && pending.length === 0 && (
          <div className="gw-note">
            {t('还没有待点头的经验。跑完一个需要动手的任务，复盘会把可复用的经验放到这里。')}
          </div>
        )}

        <div className="gw-list">
          {pending.map((c) => (
            <div className="gw-row" key={c.id}>
              <div className="gw-row-top">
                <span className={'gw-kind ' + kindClass(c.kind)}>{kindLabel(c.kind, t)}</span>
                <span className="gw-name">{c.name}</span>
                {c.kind === 'skill' && c.merge_into && (
                  <span className="gw-merge">{t('并入 {n}', { n: c.merge_into })}</span>
                )}
                <span className="gw-when">{shortTime(c.created_at)}</span>
              </div>
              <p className="gw-sum">{c.summary}</p>
              <p className="gw-ev">{t('证据：{v}', { v: c.evidence })}</p>
              <div className="gw-actions">
                <button
                  type="button"
                  className="gw-btn primary"
                  disabled={busy === c.id}
                  onClick={() => void act(c, true)}
                >
                  {busy === c.id ? t('处理中…') : t('采纳')}
                </button>
                <button
                  type="button"
                  className="gw-btn"
                  disabled={busy === c.id}
                  onClick={() => void act(c, false)}
                >
                  {t('忽略')}
                </button>
              </div>
            </div>
          ))}
        </div>

        {adopted.length > 0 && (
          <div className="gw-adopted">
            <span className="gw-adopted-k">{t('最近长出来的')}</span>
            {adopted.map((c) => (
              <span className="gw-adopted-item" key={c.id} title={c.summary}>
                {c.name}
                <span className="gw-dim"> · {kindLabel(c.kind, t)}</span>
              </span>
            ))}
          </div>
        )}
      </div>

      {/* ── 右：上下文占比（真实帧） ── */}
      <div className="gw-col">
        <div className="gw-sub-head">
          {t('这一轮上下文被谁占掉')}
          <span className="gw-hint">
            {latest ? t('合计 {v}', { v: kb(latest.total_bytes) }) : t('来自真正发出去的那一帧')}
          </span>
        </div>

        {!currentSessionId && (
          <div className="gw-note">{t('打开一个任务，就能看它这一轮的上下文构成。')}</div>
        )}
        {currentSessionId && !hasCtx && (
          <div className="gw-note">{t('这个任务还没跑过一轮，先发一句话再看。')}</div>
        )}

        {hasCtx && (
          <>
            <div className="gw-bar" role="img" aria-label={t('上下文分段占比')}>
              {SEGMENTS.map((s) => {
                const seg = segs.find((x) => x.key === s.key);
                if (!seg || seg.bytes === 0) return null;
                return (
                  <span
                    key={s.key}
                    className="gw-bar-seg"
                    style={{ width: `${Math.max(seg.share * 100, 0.4)}%`, background: `var(${s.color})` }}
                    title={`${t(s.label)} · ${kb(seg.bytes)}`}
                  />
                );
              })}
            </div>
            <div className="gw-legend">
              {SEGMENTS.map((s) => {
                const seg = segs.find((x) => x.key === s.key);
                if (!seg) return null;
                return (
                  <div className="gw-legend-row" key={s.key}>
                    <span className="gw-dot" style={{ background: `var(${s.color})` }} />
                    <span className="gw-legend-k">{t(s.label)}</span>
                    <span className="gw-legend-v gw-num">{kb(seg.bytes)}</span>
                    <span className="gw-legend-p gw-num">{Math.round(seg.share * 100)}%</span>
                  </div>
                );
              })}
            </div>
            <p className="gw-foot">
              {t('前缀里装的是人设、纪律、技能与记忆——它越稳，缓存命中越高。')}
            </p>
          </>
        )}

        {ctx?.usage && (
          <div className="gw-usage">
            {t('最近一轮：输入 {i} tokens · 缓存命中 {c}', {
              i: (ctx.usage.input ?? 0).toLocaleString(),
              c: (ctx.usage.cached ?? 0).toLocaleString(),
            })}
          </div>
        )}

        {series.length > 1 && (
          <div className="gw-trend">
            <span className="gw-trend-k">{t('最近 {n} 轮', { n: series.length })}</span>
            <span className="gw-trend-bars">
              {series.map((s, i) => (
                <span
                  key={`${s.at}-${i}`}
                  className="gw-trend-bar"
                  style={{ height: `${Math.max(3, (s.total_bytes / seriesMax) * 100)}%` }}
                  title={`${shortTime(s.at)} · ${kb(s.total_bytes)}`}
                />
              ))}
            </span>
          </div>
        )}
      </div>

      {/* ── 底下一条：你的成分（实数，不造总分） ── */}
      {profile && (
        <div className="gw-self">
          <div className="gw-self-head">
            {t('你的成分')}
            <span className="gw-hint">{t('这些是已经固化下来的，不是估算')}</span>
          </div>
          <div className="gw-self-stats">
            <div className="gw-self-stat">
              <b>{adoptedTotal}</b>
              <span>{t('已采纳经验')}</span>
            </div>
            <div className="gw-self-stat">
              <b>{rulesTotal}</b>
              <span>{t('卡里的口径')}</span>
            </div>
            <div className="gw-self-stat">
              <b>{profile.memories.agent}</b>
              <span>{t('条记忆归你')}</span>
            </div>
            <div className="gw-self-stat">
              <b>{prefixPct === null ? '—' : `${prefixPct}%`}</b>
              <span>{t('前缀占上下文')}</span>
            </div>
          </div>
          <p className="gw-self-note">
            {t('口径与语料写在卡里，每轮都生效；采纳得越多，它越像你。')}
          </p>
        </div>
      )}
    </div>
  );
}
